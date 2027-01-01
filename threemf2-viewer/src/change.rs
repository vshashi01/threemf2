//! Changes of a package that can be undone: values, links between nodes, and new or deleted nodes.

use std::collections::HashSet;
use std::iter::once;

use threemf2::model::domain::beamlattice::BeamLattice;
use threemf2::model::domain::boolean::{Boolean, BooleanOperation, BooleanShape};
use threemf2::model::domain::build::Item;
use threemf2::model::domain::component::{Component, Components};
use threemf2::model::domain::material::{ColorElement, ColorGroup, Texture2D, TextureContentType};
use threemf2::model::domain::model::{Model, ThreemfExtensions};
use threemf2::model::domain::object::{Object, ObjectKind, ObjectType};
use threemf2::model::domain::resources::Resources;
use threemf2::model::domain::resources::{Base, BaseMaterials};
use threemf2::model::domain::transform::Transform;
use threemf2::model::domain::types::{
    OptionalResourceId, OptionalResourceIndex, PathResource, ResourceId, UuidResource,
};
use threemf2::package::ThreemfPackage;
use threemf2::package::domain::relationship::RelationshipType;
use threemf2::threemf_namespaces::ThreemfNamespace;
use threemf2_thumbnail::parts::Texture;

use crate::copies::{moved, place_copies};
use crate::edit::{FieldKey, places, resolve, restore_field, set_field};
use crate::import::TEXTURE_TYPE;
use crate::layer_rules::LayerGuard;
use crate::layers::{from_dmat4, to_dmat4};
use crate::{Error, Graph};

/// Names a node of a [`Graph`](crate::Graph), except for files.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct NodeKey {
    /// The path of the model part, or `None` for the root model.
    pub part: Option<PathResource>,
    /// The id of the resource, or `None` for the build.
    pub id: Option<ResourceId>,
}

/// Names a [`GraphLink`](crate::GraphLink), which stands for all places where a node uses another one the same way.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkKey {
    /// The node that is used.
    pub source: NodeKey,
    /// The node that uses it.
    pub user: NodeKey,
    /// See [`GraphLink::role`](crate::GraphLink::role).
    pub role: String,
}

/// What [`Change::Create`] adds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NewNode {
    /// Base materials with a single one, in the model part of the given node.
    Material,
    /// A color group with a single one, in the model part of the given node.
    Colors,
    /// An assembly of the given object.
    Assembly,
    /// A boolean shape that has the given mesh as its base and as an operand.
    BooleanShape,
}

/// A change of a package, see [`apply_change`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change {
    /// Sets the value of a [`Field`](crate::Field), see [`set_field`].
    Set { key: FieldKey, value: String },
    /// Sets several values together.
    SetAll(Vec<(FieldKey, String)>),
    /// Lets a node use another one. What for depends on both: an object becomes an item of the build, a component or
    /// an operand, colors become the default ones of a mesh, and slices replace those of an object. A boolean shape that
    /// has the same object as its base and only operand, as a new one does, uses the other object instead of one of them.
    Connect { source: NodeKey, user: NodeKey },
    /// Lets all places of a link use another node.
    Reconnect { link: LinkKey, source: NodeKey },
    /// Removes all places of a link.
    Disconnect(LinkKey),
    /// Sets how many places a link to the build or an assembly stands for. New ones are copies of the last one, next to
    /// everything that is there. If there are too many, the last ones are removed.
    SetCount { link: LinkKey, count: usize },
    /// Removes a single place, for the key of one of its fields such as `component.2.position`.
    RemovePlace(FieldKey),
    /// Removes items of the build by their positions there.
    RemoveItems(Vec<usize>),
    /// Copies items of the build together, next to all others. The copies are the last items then.
    CopyItems(Vec<usize>),
    /// Replaces items of the build, by their positions there, with a single boolean shape of their objects. It is the last
    /// item then, and everything stays where it is. Only the base can be a boolean shape or have a displacement. If the
    /// order does not matter, such an operand becomes the base.
    Combine {
        base: usize,
        operands: Vec<usize>,
        operation: BooleanOperation,
    },
    /// Adds a node that nothing uses yet.
    Create { node: NewNode, from: NodeKey },
    /// Adds a texture to the root model, for a PNG or JPEG file. The `name` is that of the file.
    AddTexture { name: String, bytes: Vec<u8> },
    /// Lets a displacement or texture use another image, a PNG or JPEG file. The `name` is that of the file. The image
    /// from before is removed if nothing else uses it.
    ReplaceImage {
        node: NodeKey,
        name: String,
        bytes: Vec<u8>,
    },
    /// Deletes a node and all links to it.
    Delete(NodeKey),
}

pub(crate) type Step = Box<dyn FnOnce(&mut ThreemfPackage) + Send>;

/// Takes a [`Change`] back. The package has to be as it was right after it.
#[derive(Default)]
pub struct Undo(pub(crate) Vec<Step>);

impl Undo {
    pub fn apply(self, package: &mut ThreemfPackage) {
        for step in self.0.into_iter().rev() {
            step(package);
        }
    }
}

/// Applies a change, and returns how to undo it and the node that it has added. Nothing changes if it is not possible.
///
/// Slices show an object as a whole. While it has some, what it is made of cannot be changed, and it can only be turned
/// around Z where it is used. While the build has toolpaths, nothing that it consists of can be changed, except for names
/// and colors.
///
/// New places and objects get `uuid` if others in the model part have one.
pub fn apply_change(
    package: &mut ThreemfPackage,
    change: &Change,
    uuid: &str,
) -> Result<(Undo, Option<NodeKey>), Error> {
    let slices = LayerGuard::new(package);
    let mut editor = Editor {
        package,
        undo: Vec::new(),
        uuid,
    };
    let created = editor.apply(change);
    match created.and_then(|created| slices.check(editor.package).map(|()| created)) {
        Ok(created) => Ok((Undo(editor.undo), created)),
        Err(error) => undo_failed(editor, error),
    }
}

/// Takes back what a change has done before it failed.
pub(crate) fn undo_failed<T>(editor: Editor, error: Error) -> Result<T, Error> {
    Undo(editor.undo).apply(editor.package);
    Err(error)
}

pub(crate) fn problem<T>(text: impl Into<String>) -> Result<T, Error> {
    Err(Error::InvalidEdit(text.into()))
}

/// What a node is, as far as it matters for links.
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Build,
    Mesh,
    Assembly,
    BooleanShape,
    UnknownObject,
    Colors,
    Slices,
    Toolpath,
    Texture,
    DisplacementImage,
    DisplacementGroup,
    Other,
}

impl Kind {
    fn is_object(self) -> bool {
        use Kind::*;
        matches!(self, Mesh | Assembly | BooleanShape | UnknownObject)
    }
}

pub(crate) struct Editor<'a> {
    pub(crate) package: &'a mut ThreemfPackage,
    pub(crate) undo: Vec<Step>,
    pub(crate) uuid: &'a str,
}

impl Editor<'_> {
    fn apply(&mut self, change: &Change) -> Result<Option<NodeKey>, Error> {
        match change {
            Change::Set { key, value } => self.set(key, value)?,
            Change::SetAll(values) => {
                for (key, value) in values {
                    self.set(key, value)?;
                }
            }
            Change::Connect { source, user } => self.connect(source, user)?,
            Change::Reconnect { link, source } => self.reconnect(link, source)?,
            Change::Disconnect(link) => self.disconnect(link)?,
            Change::SetCount { link, count } => self.set_count(link, *count)?,
            Change::RemovePlace(key) => {
                let user = NodeKey {
                    part: key.part.clone(),
                    id: key.id,
                };
                let mut names = key.name.split('.');
                let role = names.next().unwrap_or_default();
                let index = names.next().and_then(|index| index.parse().ok());
                self.remove_places(&user, role, &Vec::from_iter(index))?;
            }
            Change::RemoveItems(items) => {
                self.remove_places(&BUILD, "item", &sorted(items))?;
            }
            Change::CopyItems(items) => self.copy(&BUILD, "item", &sorted(items), 1)?,
            Change::Combine {
                base,
                operands,
                operation,
            } => return self.combine(*base, &sorted(operands), *operation).map(Some),
            Change::Create { node, from } => return self.create(*node, from).map(Some),
            Change::AddTexture { name, bytes } => return self.add_texture(name, bytes).map(Some),
            Change::ReplaceImage { node, name, bytes } => self.replace_image(node, name, bytes)?,
            Change::Delete(node) => self.delete(node)?,
        }
        Ok(None)
    }

    fn set(&mut self, key: &FieldKey, value: &str) -> Result<(), Error> {
        let old = set_field(self.package, key, value)?;
        let key = key.clone();
        self.undo.push(Box::new(move |package| {
            // It was there right after the change
            let _ = restore_field(package, &key, &old);
        }));
        Ok(())
    }

    fn connect(&mut self, source: &NodeKey, user: &NodeKey) -> Result<(), Error> {
        let source_kind = self.kind(source)?;
        match (source_kind, self.kind(user)?) {
            (kind, Kind::Build) if kind.is_object() => {
                self.check_item(source)?;
                let path = self.path(source, user)?;
                let item = Item {
                    objectid: source.id.unwrap_or_default(),
                    path,
                    uuid: self.new_uuid(user),
                    ..Item::default()
                };
                self.push(user, items, item)
            }
            (Kind::Toolpath, Kind::Build) => {
                self.check_same_part(source, user)?;
                self.set_toolpath(source.id)
            }
            (kind, Kind::Assembly) if kind.is_object() => {
                self.check_circle(source, user)?;
                let component = self.new_component(source, user)?;
                self.push(user, components, component)
            }
            (kind, Kind::BooleanShape) if kind.is_object() => {
                self.check_circle(source, user)?;
                let link = |role: &str, source| LinkKey {
                    source,
                    user: user.clone(),
                    role: role.into(),
                };
                if let Some(same) = self.only_placeholder(user).filter(|same| same != source) {
                    let is_base_only =
                        self.check_operand(source).is_err() && self.check_base(source).is_ok();
                    let role = if is_base_only { "base" } else { "operand" };
                    return self.reconnect(&link(role, same), source);
                }
                self.check_operand(source)?;
                let operand = Boolean {
                    objectid: source.id.unwrap_or_default(),
                    transform: None,
                    path: self.path(source, user)?,
                    any_extensions: Default::default(),
                };
                self.push(user, operands, operand)
            }
            (kind, Kind::Mesh) if kind.is_object() => problem(
                "a mesh cannot contain other objects, only assemblies and boolean shapes can",
            ),
            (Kind::Colors, Kind::Mesh) => {
                self.check_same_part(source, user)?;
                self.set_default_colors(source, user)
            }
            (Kind::Colors, kind) if kind.is_object() => {
                problem("only meshes have colors of their own")
            }
            (Kind::Slices, kind) if kind.is_object() => self.set_slices(user, Some(source)),
            (Kind::DisplacementImage, Kind::DisplacementGroup) => {
                self.set_displacement_image(user, source)
            }
            (Kind::Texture, Kind::Colors) => self.set_texture(user, source),
            (Kind::Texture, kind) if kind.is_object() => problem(
                "a mesh needs a texture group with the position of each corner in the image. Textures can only be linked to those",
            ),
            _ => problem("these two cannot be linked"),
        }
    }

    fn reconnect(&mut self, link: &LinkKey, source: &NodeKey) -> Result<(), Error> {
        let LinkKey { user, role, .. } = link;
        if link.source == *source {
            return Ok(());
        }
        let kind = self.kind(source)?;
        match role.as_str() {
            "item" | "component" | "base" | "operand" if kind.is_object() => {
                match role.as_str() {
                    "item" => self.check_item(source)?,
                    "component" => {}
                    "base" => self.check_base(source)?,
                    _ => self.check_operand(source)?,
                }
                self.check_circle(source, user)?;
                let path = self.path(source, user)?;
                let places = self.find_places(link);
                if places.is_empty() {
                    return problem("this link is not there anymore");
                }
                let id = source.id.unwrap_or_default();
                let new = places.into_iter().map(|place| (place, id, path.clone()));
                let new = new.collect();
                let old = write_targets(self.package, user, role, new);
                let (user, role) = (user.clone(), role.clone());
                self.undo.push(Box::new(move |package| {
                    write_targets(package, &user, &role, old);
                }));
                Ok(())
            }
            "colors" if kind == Kind::Colors => {
                self.check_same_part(source, user)?;
                self.replace_colors(link, source)
            }
            "slices" if kind == Kind::Slices && self.kind(user)?.is_object() => {
                self.set_slices(user, Some(source))
            }
            "toolpath" if kind == Kind::Toolpath => {
                self.check_same_part(source, user)?;
                self.set_toolpath(source.id)
            }
            "clipping mesh" | "representation mesh" if kind.is_object() => {
                if kind != Kind::Mesh {
                    return problem(format!("the {role} has to be a mesh"));
                }
                self.check_same_part(source, user)?;
                self.check_circle(source, user)?;
                self.set_lattice_mesh(user, role, source.id)
            }
            "displacement image" if kind == Kind::DisplacementImage => {
                self.set_displacement_image(user, source)
            }
            "texture" if kind == Kind::Texture => self.set_texture(user, source),
            "item"
            | "component"
            | "base"
            | "operand"
            | "colors"
            | "slices"
            | "toolpath"
            | "clipping mesh"
            | "representation mesh"
            | "displacement image"
            | "texture" => problem(format!("this cannot be used as {role}")),
            _ => problem("this link cannot be changed yet"),
        }
    }

    fn disconnect(&mut self, link: &LinkKey) -> Result<(), Error> {
        let LinkKey { user, role, .. } = link;
        match role.as_str() {
            "item" | "component" | "base" | "operand" => {
                let places = self.find_places(link);
                self.remove_places(user, role, &places)
            }
            "colors" => self.remove_colors(link),
            "slices" if self.kind(user)?.is_object() => self.set_slices(user, None),
            "toolpath" => self.set_toolpath(None),
            "clipping mesh" | "representation mesh" => self.set_lattice_mesh(user, role, None),
            "displacement image" => problem(
                "a displacement group needs an image. Drag another displacement to it instead",
            ),
            "texture" => {
                problem("a texture group needs an image. Drag another texture to it instead")
            }
            _ => problem("this link cannot be removed yet"),
        }
    }

    fn set_count(&mut self, link: &LinkKey, count: usize) -> Result<(), Error> {
        let LinkKey { user, role, .. } = link;
        if !matches!(role.as_str(), "item" | "component") {
            return problem("only objects in the build and in assemblies can be copied");
        }
        if !(1..=MAX_COUNT).contains(&count) {
            return problem(format!("the count has to be between 1 and {MAX_COUNT}"));
        }
        let found = self.find_places(link);
        let Some(last) = found.last().copied() else {
            return problem("this link is not there anymore");
        };
        if count <= found.len() {
            return match &found[count..] {
                [] => Ok(()),
                rest => self.remove_places(user, role, rest),
            };
        }
        self.copy(user, role, &[last], count - found.len())
    }

    /// Adds copies of places, next to all others of the node.
    fn copy(
        &mut self,
        user: &NodeKey,
        role: &str,
        copied: &[usize],
        count: usize,
    ) -> Result<(), Error> {
        let places = places(self.package)
            .filter(|place| place.part == user.part && place.owner == user.id)
            .filter(|place| place.name.starts_with(role));
        let places = Vec::from_iter(places);
        let find = |index: &usize| {
            let name = format!("{role}.{index}");
            places.iter().find(|place| place.name == name)
        };
        let found: Option<Vec<_>> = copied.iter().map(find).collect();
        let Some(found) = found.filter(|found| !found.is_empty()) else {
            return problem("what should be copied is not there anymore");
        };
        let offsets = place_copies(self.package, user, &places, &found, count);
        let uuid = UuidResource::from(self.uuid);
        let uuids = |old: &Option<UuidResource>, i| old.as_ref().map(|_| next_uuid(&uuid, i));
        if role == "item" {
            self.push_copies(user, items, copied, &offsets, |item, offset, i| {
                item.uuid = uuids(&item.uuid, i);
                item.transform = Some(moved(item.transform.as_ref(), offset));
            })
        } else {
            self.push_copies(
                user,
                components,
                copied,
                &offsets,
                |component, offset, i| {
                    component.uuid = uuids(&component.uuid, i);
                    component.transform = Some(moved(component.transform.as_ref(), offset));
                },
            )
        }
    }

    /// Adds copies of entries for each offset, and changes each with a function that also gets its number.
    fn push_copies<T: Clone + 'static>(
        &mut self,
        user: &NodeKey,
        list: Entries<T>,
        copied: &[usize],
        offsets: &[[f64; 2]],
        change: impl Fn(&mut T, [f64; 2], u64),
    ) -> Result<(), Error> {
        let Some(entries) = list(self.package, user) else {
            return problem("this cannot contain anything");
        };
        let count = entries.len();
        for offset in offsets {
            for index in copied {
                let mut copy = entries[*index].clone();
                change(&mut copy, *offset, (entries.len() - count) as u64);
                entries.push(copy);
            }
        }
        let user = user.clone();
        self.undo.push(Box::new(move |package| {
            if let Some(entries) = list(package, &user) {
                entries.truncate(count);
            }
        }));
        Ok(())
    }

    /// Removes places by their role and ascending indices.
    fn remove_places(&mut self, user: &NodeKey, role: &str, places: &[usize]) -> Result<(), Error> {
        match role {
            "item" => self.remove(user, items, places, None),
            "component" => {
                let needed = "an assembly needs at least one object. Delete the assembly instead";
                self.remove(user, components, places, Some(needed))
            }
            "operand" => {
                let needed = "a boolean shape needs at least one operand. Delete the shape instead";
                self.remove(user, operands, places, Some(needed))
            }
            "base" => problem("a boolean shape needs a base. Drag another object to it instead"),
            _ => problem("this cannot be removed"),
        }
    }

    fn create(&mut self, node: NewNode, from: &NodeKey) -> Result<NodeKey, Error> {
        let id = self.new_id(&from.part)?;
        let key = NodeKey {
            part: from.part.clone(),
            id: Some(id),
        };
        if node == NewNode::Material {
            let group = BaseMaterials {
                id,
                base: vec![Base {
                    name: "New material".into(),
                    displaycolor: "#E08030".into(),
                    any_extensions: Default::default(),
                }],
                any_extensions: Default::default(),
            };
            self.push_resource(&key.part, |resources| &mut resources.basematerials, group)?;
            return Ok(key);
        }
        if node == NewNode::Colors {
            let group = ColorGroup {
                id,
                color: vec![ColorElement {
                    color: "#E08030".to_string().into(),
                }],
                any_extensions: Default::default(),
            };
            self.push_resource(&key.part, |resources| &mut resources.colorgroup, group)?;
            return Ok(key);
        }

        let (name, kind) = if node == NewNode::Assembly {
            if !self.kind(from)?.is_object() {
                return problem("an assembly needs an object to start with");
            }
            let component = self.new_component(from, &key)?;
            let components = Components {
                component: vec![component],
                any_extensions: Default::default(),
            };
            ("New assembly", ObjectKind::Components(components))
        } else {
            self.check_operand(from)?;
            let objectid = from.id.unwrap_or_default();
            let shape = BooleanShape {
                objectid,
                operation: BooleanOperation::Union,
                transform: None,
                path: None,
                booleans: vec![Boolean {
                    objectid,
                    transform: None,
                    path: None,
                    any_extensions: Default::default(),
                }],
                any_extensions: Default::default(),
            };
            self.require(&key.part, ThreemfNamespace::Boolean)?;
            ("New boolean shape", ObjectKind::BooleanShape(shape))
        };
        self.push_object(&key, name.into(), kind)?;
        Ok(key)
    }

    fn push_object(&mut self, key: &NodeKey, name: String, kind: ObjectKind) -> Result<(), Error> {
        let object = Object {
            id: key.id.unwrap_or_default(),
            objecttype: None,
            thumbnail: None,
            partnumber: None,
            name: Some(name.into()),
            pid: OptionalResourceId::none(),
            pindex: OptionalResourceIndex::none(),
            uuid: self.new_uuid(key).map(|uuid| next_uuid(&uuid, 1)),
            slicestackid: OptionalResourceId::none(),
            slicepath: None,
            meshresolution: None,
            metadatagroup: None,
            kind: Some(kind),
            any_extensions: Default::default(),
        };
        self.push_resource(&key.part, |resources| &mut resources.object, object)
    }

    /// Returns the object that a boolean shape has as its base and only operand in the same place. The result does not
    /// need it twice.
    fn only_placeholder(&self, user: &NodeKey) -> Option<NodeKey> {
        let shape = self.object(user)?.get_boolean_shape_object()?;
        let [operand] = &shape.booleans[..] else {
            return None;
        };
        let is_same = (operand.objectid, &operand.path, &operand.transform)
            == (shape.objectid, &shape.path, &shape.transform);
        let path = shape.path.as_ref();
        let (part, id) = resolve(self.package, user.part.as_ref(), path, shape.objectid);
        is_same.then_some(NodeKey { part, id: Some(id) })
    }

    fn combine(
        &mut self,
        base: usize,
        operands: &[usize],
        operation: BooleanOperation,
    ) -> Result<NodeKey, Error> {
        if operands.is_empty() || operands.contains(&base) {
            return problem("a boolean shape needs at least two items of the build");
        }
        let all = &self.package.root.build.item;
        let mut chosen = Vec::with_capacity(operands.len() + 1);
        for index in once(&base).chain(operands) {
            let Some(item) = all.get(*index) else {
                return problem("an item is not there anymore");
            };
            let (part, id) = resolve(self.package, None, item.path.as_ref(), item.objectid);
            chosen.push((NodeKey { part, id: Some(id) }, item.clone()));
        }
        if operation != BooleanOperation::Difference {
            let needed = chosen
                .iter()
                .position(|(object, _)| self.check_operand(object).is_err());
            chosen.swap(0, needed.unwrap_or(0));
        }

        let (base_object, base_item) = chosen.remove(0);
        self.check_base(&base_object)?;
        let to_base = to_dmat4(base_item.transform.as_ref()).inverse();
        if !to_base.is_finite() {
            return problem("the base is flattened by its transform");
        }
        let id = self.new_id(&None)?;
        let key = NodeKey {
            part: None,
            id: Some(id),
        };
        let mut booleans = Vec::with_capacity(chosen.len());
        for (object, item) in &chosen {
            self.check_operand(object)?;
            let is_same_place = item.transform == base_item.transform;
            let transform = to_base * to_dmat4(item.transform.as_ref());
            booleans.push(Boolean {
                objectid: item.objectid,
                transform: (!is_same_place).then(|| from_dmat4(&transform)),
                path: self.path(object, &key)?,
                any_extensions: Default::default(),
            });
        }
        let names = [base_object.clone()]
            .into_iter()
            .chain(chosen.into_iter().map(|(o, _)| o));
        let names: Vec<_> = names.map(|object| self.name(&object)).collect();
        let others = match &names[1..] {
            [name] => name.clone(),
            names => format!("{} others", names.len()),
        };
        let name = match operation {
            BooleanOperation::Union => format!("{} with {others}", names[0]),
            BooleanOperation::Difference => format!("{} without {others}", names[0]),
            BooleanOperation::Intersection => format!("Overlap of {} and {others}", names[0]),
        };
        let shape = BooleanShape {
            objectid: base_item.objectid,
            operation,
            transform: None,
            path: self.path(&base_object, &key)?,
            booleans,
            any_extensions: Default::default(),
        };
        self.require(&None, ThreemfNamespace::Boolean)?;
        self.push_object(&key, name, ObjectKind::BooleanShape(shape))?;

        let removed: Vec<_> = once(&base).chain(operands).copied().collect();
        self.remove_places(&BUILD, "item", &sorted(&removed))?;
        let item = Item {
            objectid: id,
            path: None,
            ..base_item
        };
        self.push(&BUILD, items, item)?;
        Ok(key)
    }

    /// Returns the name of an object, or what it is called without one.
    fn name(&self, object: &NodeKey) -> String {
        let name = self.object(object).and_then(|object| object.name.as_ref());
        let name = name
            .map(ToString::to_string)
            .filter(|name| !name.is_empty());
        name.unwrap_or_else(|| format!("Object {}", object.id.unwrap_or_default()))
    }

    fn delete(&mut self, node: &NodeKey) -> Result<(), Error> {
        let Some(id) = node.id else {
            return problem("the build cannot be deleted");
        };
        let kind = self.kind(node).ok();
        use Kind::{DisplacementGroup, DisplacementImage, Other, Toolpath};
        if matches!(
            kind,
            Some(Toolpath | DisplacementImage | DisplacementGroup | Other)
        ) {
            return problem("this cannot be deleted yet");
        }
        let graph = Graph::new(self.package);
        let key = |index: usize| {
            let node = &graph.nodes[index];
            NodeKey {
                part: node.part.clone(),
                id: node.id,
            }
        };
        for link in &graph.links {
            if key(link.source) != *node || graph.nodes[link.source].id.is_none() {
                continue;
            }
            let link_key = LinkKey {
                source: node.clone(),
                user: key(link.user),
                role: link.role.to_string(),
            };
            self.disconnect(&link_key).or_else(|error| {
                let user = &graph.nodes[link.user].name;
                problem(format!("it is still used by {user}, and {error}"))
            })?;
        }
        // Without it, there were only links to something that is missing
        if kind.is_none() {
            if self.undo.is_empty() {
                return problem("it is not there anymore");
            }
            return Ok(());
        }
        self.take_node(&node.part, id)
    }

    /// Removes something that nothing uses, except for toolpaths.
    pub(crate) fn take_node(
        &mut self,
        part: &Option<PathResource>,
        id: ResourceId,
    ) -> Result<(), Error> {
        let resources = &self.model(part)?.resources;
        if resources.object.iter().any(|object| object.id == id) {
            return self.take_resource(part, |r| &mut r.object, |object| object.id == id);
        }
        if resources.slicestack.iter().any(|stack| stack.id == id) {
            return self.take_resource(part, |r| &mut r.slicestack, |stack| stack.id == id);
        }
        if let Some(image) = resources.displacement2d.iter().find(|i| i.id == id) {
            let path = image.path.clone();
            self.take_resource(part, |r| &mut r.displacement2d, |image| image.id == id)?;
            return self.remove_unused_image(part, &path);
        }
        if resources.disp2dgroup.iter().any(|group| group.id == id) {
            return self.take_resource(part, |r| &mut r.disp2dgroup, |group| group.id == id);
        }
        if resources.normvectorgroup.iter().any(|group| group.id == id) {
            return self.take_resource(part, |r| &mut r.normvectorgroup, |group| group.id == id);
        }
        if let Some(texture) = resources.texture2d.iter().find(|t| t.id == id) {
            let path = texture.path.clone();
            self.take_resource(part, |r| &mut r.texture2d, |texture| texture.id == id)?;
            return self.remove_unused_image(part, &path);
        }
        if resources.basematerials.iter().any(|group| group.id == id) {
            self.take_resource(part, |r| &mut r.basematerials, |group| group.id == id)
        } else if resources.colorgroup.iter().any(|group| group.id == id) {
            self.take_resource(part, |r| &mut r.colorgroup, |group| group.id == id)
        } else if resources.texture2dgroup.iter().any(|group| group.id == id) {
            self.take_resource(part, |r| &mut r.texture2dgroup, |group| group.id == id)
        } else if (resources.compositematerials.iter()).any(|group| group.id == id) {
            self.take_resource(part, |r| &mut r.compositematerials, |group| group.id == id)
        } else {
            self.take_resource(part, |r| &mut r.multiproperties, |group| group.id == id)
        }
    }

    // ---- What is there

    fn model(&self, part: &Option<PathResource>) -> Result<&Model, Error> {
        let model = match part {
            None => Some(&self.package.root),
            Some(path) => self.package.sub_models.get(path),
        };
        model.map_or_else(|| problem("its model file is missing"), Ok)
    }

    fn object(&self, node: &NodeKey) -> Option<&Object> {
        let model = self.model(&node.part).ok()?;
        let mut objects = model.resources.object.iter();
        objects.find(|object| Some(object.id) == node.id)
    }

    fn kind(&self, node: &NodeKey) -> Result<Kind, Error> {
        let Some(id) = node.id else {
            return Ok(Kind::Build);
        };
        if let Some(object) = self.object(node) {
            return Ok(match object.kind {
                Some(ObjectKind::Mesh(_) | ObjectKind::DisplacementMesh(_)) => Kind::Mesh,
                Some(ObjectKind::Components(_)) => Kind::Assembly,
                Some(ObjectKind::BooleanShape(_)) => Kind::BooleanShape,
                _ => Kind::UnknownObject,
            });
        }
        let resources = &self.model(&node.part)?.resources;
        if color_count(resources, id).is_some() {
            return Ok(Kind::Colors);
        }
        if resources.slicestack.iter().any(|stack| stack.id == id) {
            return Ok(Kind::Slices);
        }
        if (resources.toolpathresource.iter()).any(|toolpath| toolpath.id == id) {
            return Ok(Kind::Toolpath);
        }
        if resources.displacement2d.iter().any(|image| image.id == id) {
            return Ok(Kind::DisplacementImage);
        }
        if resources.disp2dgroup.iter().any(|group| group.id == id) {
            return Ok(Kind::DisplacementGroup);
        }
        if resources.texture2d.iter().any(|texture| texture.id == id) {
            return Ok(Kind::Texture);
        }
        if resources.normvectorgroup.iter().any(|group| group.id == id) {
            return Ok(Kind::Other);
        }
        problem("what should be used is missing")
    }

    /// Returns the ascending indices of the places of a link.
    fn find_places(&self, link: &LinkKey) -> Vec<usize> {
        let LinkKey { source, user, role } = link;
        let places = places(self.package).filter(|place| {
            place.part == user.part
                && place.owner == user.id
                && (&place.used.0, Some(place.used.1)) == (&source.part, source.id)
        });
        places
            .filter_map(|place| match place.name.split_once('.') {
                None => (place.name == *role).then_some(0),
                Some((name, index)) => (name == role).then(|| index.parse().ok())?,
            })
            .collect()
    }

    // ---- What is allowed

    fn check_same_part(&self, source: &NodeKey, user: &NodeKey) -> Result<(), Error> {
        if source.part != user.part {
            return problem("both have to be in the same model file");
        }
        Ok(())
    }

    fn check_item(&self, source: &NodeKey) -> Result<(), Error> {
        let object = self.object(source);
        if object.and_then(|object| object.objecttype.as_ref()) == Some(&ObjectType::Other) {
            return problem("objects of the type \"other\" cannot be in the build");
        }
        Ok(())
    }

    fn check_base(&self, source: &NodeKey) -> Result<(), Error> {
        if !matches!(self.kind(source)?, Kind::Mesh | Kind::BooleanShape) {
            return problem(
                "the base of a boolean shape has to be a mesh or another boolean shape",
            );
        }
        self.check_solid(source)
    }

    fn check_operand(&self, source: &NodeKey) -> Result<(), Error> {
        if self.kind(source)? != Kind::Mesh {
            return problem(
                "the operands of a boolean shape have to be meshes. Only its base can be another boolean shape",
            );
        }
        let object = self.object(source);
        if object.is_some_and(|object| object.get_displacement_mesh().is_some()) {
            return problem(
                "the operands of a boolean shape cannot be displaced. Only its base can",
            );
        }
        self.check_solid(source)
    }

    fn check_solid(&self, source: &NodeKey) -> Result<(), Error> {
        let object = self.object(source);
        let object_type = object.and_then(|object| object.objecttype.as_ref());
        if object_type.is_some_and(|object_type| *object_type != ObjectType::Model) {
            return problem("boolean shapes can only use objects of the type \"model\"");
        }
        Ok(())
    }

    /// Fails if an object is or uses the one that is about to use it.
    fn check_circle(&self, source: &NodeKey, user: &NodeKey) -> Result<(), Error> {
        let mut seen = HashSet::from([source.clone()]);
        let mut open = vec![source.clone()];
        while let Some(node) = open.pop() {
            if node == *user {
                return problem("an object cannot contain itself, which this would lead to");
            }
            let object = self.object(&node);
            for used in object.map_or(Vec::new(), |o| used_objects(self.package, &node.part, o)) {
                if seen.insert(used.clone()) {
                    open.push(used);
                }
            }
        }
        Ok(())
    }

    /// Returns the path to use an object with. Only the root model can use those of other model parts.
    fn path(&mut self, source: &NodeKey, user: &NodeKey) -> Result<Option<PathResource>, Error> {
        if source.part == user.part {
            return Ok(None);
        }
        if user.part.is_some() {
            return problem("only the main model file can use objects of other ones");
        }
        self.require(&user.part, ThreemfNamespace::Prod)?;
        Ok(source.part.clone())
    }

    // ---- New content

    /// Returns an id that nothing has or refers to.
    pub(crate) fn new_id(&self, part: &Option<PathResource>) -> Result<ResourceId, Error> {
        self.model(part)?;
        let nodes = Graph::new(self.package).nodes;
        let ids = nodes.iter().filter(|node| node.part == *part);
        let last = ids.filter_map(|node| node.id).max().unwrap_or(0);
        if last >= i32::MAX as u32 {
            return problem("the file has no ids left");
        }
        Ok(last + 1)
    }

    /// Returns the given UUID if others in the model part have one.
    pub(crate) fn new_uuid(&self, user: &NodeKey) -> Option<UuidResource> {
        let model = self.model(&user.part).ok()?;
        let extensions = model.requiredextensions.get();
        let has_uuids = extensions.contains(&ThreemfNamespace::Prod)
            || model.build.uuid.is_some()
            || (model.resources.object.iter()).any(|object| object.uuid.is_some());
        has_uuids.then(|| self.uuid.into())
    }

    fn new_component(&mut self, source: &NodeKey, user: &NodeKey) -> Result<Component, Error> {
        Ok(Component {
            objectid: source.id.unwrap_or_default(),
            transform: None,
            path: self.path(source, user)?,
            uuid: self.new_uuid(user),
            any_extensions: Default::default(),
        })
    }

    /// Lists an extension as required.
    pub(crate) fn require(
        &mut self,
        part: &Option<PathResource>,
        extension: ThreemfNamespace,
    ) -> Result<(), Error> {
        let old = self.model(part)?.requiredextensions.clone();
        if old.get().contains(&extension) {
            return Ok(());
        }
        let new = ThreemfExtensions::new_from_iter(old.get().iter().chain(once(&extension)));
        let part = part.clone();
        if let Some(model) = model_mut(self.package, &part) {
            model.requiredextensions = new;
        }
        self.undo.push(Box::new(move |package| {
            if let Some(model) = model_mut(package, &part) {
                model.requiredextensions = old;
            }
        }));
        Ok(())
    }

    pub(crate) fn push<T: 'static>(
        &mut self,
        user: &NodeKey,
        list: Entries<T>,
        new: T,
    ) -> Result<(), Error> {
        let Some(entries) = list(self.package, user) else {
            return problem("this cannot contain anything");
        };
        entries.push(new);
        let user = user.clone();
        self.undo.push(Box::new(move |package| {
            list(package, &user).and_then(Vec::pop);
        }));
        Ok(())
    }

    /// Removes entries by their ascending indices. `needed` tells why there has to be one left.
    fn remove<T: Send + 'static>(
        &mut self,
        user: &NodeKey,
        list: Entries<T>,
        indices: &[usize],
        needed: Option<&str>,
    ) -> Result<(), Error> {
        let missing = || Error::InvalidEdit("this link is not there anymore".to_string());
        let entries = list(self.package, user).ok_or_else(missing)?;
        if indices.last().is_none_or(|last| *last >= entries.len()) {
            return Err(missing());
        }
        if let Some(needed) = needed.filter(|_| indices.len() == entries.len()) {
            return problem(needed);
        }
        let mut removed = Vec::with_capacity(indices.len());
        let mut wanted = indices.iter().peekable();
        let mut kept = Vec::with_capacity(entries.len() - indices.len());
        for (i, entry) in std::mem::take(entries).into_iter().enumerate() {
            if wanted.next_if_eq(&&i).is_some() {
                removed.push((i, entry));
            } else {
                kept.push(entry);
            }
        }
        *entries = kept;
        let user = user.clone();
        self.undo.push(Box::new(move |package| {
            let Some(entries) = list(package, &user) else {
                return;
            };
            let mut kept = std::mem::take(entries).into_iter();
            for (i, entry) in removed {
                let missing = i - entries.len();
                entries.extend(kept.by_ref().take(missing));
                entries.push(entry);
            }
            entries.extend(kept);
        }));
        Ok(())
    }

    /// Sets the data of an object of the root model. Its id and UUID stay.
    pub(crate) fn replace_object(&mut self, mut new: Object) -> Result<(), Error> {
        let mut objects = self.package.root.resources.object.iter_mut();
        let Some(object) = objects.find(|object| object.id == new.id) else {
            return problem("an object is not there anymore");
        };
        new.uuid = object.uuid.clone();
        let old = std::mem::replace(object, new);
        self.undo.push(Box::new(move |package| {
            let mut objects = package.root.resources.object.iter_mut();
            if let Some(object) = objects.find(|object| object.id == old.id) {
                *object = old;
            }
        }));
        Ok(())
    }

    pub(crate) fn push_resource<T: 'static>(
        &mut self,
        part: &Option<PathResource>,
        list: fn(&mut Resources) -> &mut Vec<T>,
        new: T,
    ) -> Result<(), Error> {
        self.model(part)?;
        let part = part.clone();
        if let Some(model) = model_mut(self.package, &part) {
            list(&mut model.resources).push(new);
        }
        self.undo.push(Box::new(move |package| {
            if let Some(model) = model_mut(package, &part) {
                list(&mut model.resources).pop();
            }
        }));
        Ok(())
    }

    fn take_resource<T: Send + 'static>(
        &mut self,
        part: &Option<PathResource>,
        list: fn(&mut Resources) -> &mut Vec<T>,
        is_it: impl Fn(&T) -> bool,
    ) -> Result<(), Error> {
        let part = part.clone();
        let model = model_mut(self.package, &part);
        let entries = model.map(|model| list(&mut model.resources));
        let index = entries.and_then(|entries| {
            let index = entries.iter().position(is_it)?;
            Some((index, entries.remove(index)))
        });
        let Some((index, resource)) = index else {
            return problem("it is not there anymore");
        };
        self.undo.push(Box::new(move |package| {
            if let Some(model) = model_mut(package, &part) {
                list(&mut model.resources).insert(index, resource);
            }
        }));
        Ok(())
    }

    // ---- Single references

    fn set_toolpath(&mut self, id: Option<ResourceId>) -> Result<(), Error> {
        let new = id.map_or(OptionalResourceId::none(), OptionalResourceId::new);
        let old = std::mem::replace(&mut self.package.root.build.toolpathid, new);
        self.undo.push(Box::new(move |package| {
            package.root.build.toolpathid = old;
        }));
        Ok(())
    }

    fn set_slices(&mut self, user: &NodeKey, source: Option<&NodeKey>) -> Result<(), Error> {
        let path = match source {
            Some(source) if source.part != user.part => {
                if user.part.is_some() {
                    return problem("only the main model file can use slices of other ones");
                }
                source.part.clone()
            }
            _ => None,
        };
        let id = source.and_then(|source| source.id);
        let Some(object) = object_mut(self.package, user) else {
            return problem("the object is missing");
        };
        let old = (
            object.slicestackid,
            std::mem::replace(&mut object.slicepath, path),
            object.meshresolution,
        );
        object.slicestackid = id.map_or(OptionalResourceId::none(), OptionalResourceId::new);
        if id.is_none() {
            // It tells how the mesh relates to the slices
            object.meshresolution = None;
        }
        let user = user.clone();
        self.undo.push(Box::new(move |package| {
            if let Some(object) = object_mut(package, &user) {
                (object.slicestackid, object.slicepath, object.meshresolution) = old;
            }
        }));
        Ok(())
    }

    fn set_lattice_mesh(
        &mut self,
        user: &NodeKey,
        role: &str,
        id: Option<ResourceId>,
    ) -> Result<(), Error> {
        let Some(lattice) = object_mut(self.package, user).and_then(lattice_mut) else {
            return problem("the object has no beam lattice");
        };
        let old = (
            lattice.clippingmesh,
            lattice.representationmesh,
            lattice.clippingmode.clone(),
        );
        let new = id.map_or(OptionalResourceId::none(), OptionalResourceId::new);
        if role == "clipping mesh" {
            lattice.clippingmesh = new;
            if id.is_none() {
                lattice.clippingmode = None;
            }
        } else {
            lattice.representationmesh = new;
        }
        let user = user.clone();
        self.undo.push(Box::new(move |package| {
            if let Some(lattice) = object_mut(package, &user).and_then(lattice_mut) {
                (
                    lattice.clippingmesh,
                    lattice.representationmesh,
                    lattice.clippingmode,
                ) = old;
            }
        }));
        Ok(())
    }

    // ---- Displacements

    fn set_displacement_image(&mut self, user: &NodeKey, source: &NodeKey) -> Result<(), Error> {
        self.check_same_part(source, user)?;
        fn image<'a>(
            package: &'a mut ThreemfPackage,
            user: &NodeKey,
        ) -> Option<&'a mut ResourceId> {
            let resources = &mut model_mut(package, &user.part)?.resources;
            let mut groups = resources.disp2dgroup.iter_mut();
            let group = groups.find(|group| Some(group.id) == user.id)?;
            Some(&mut group.dispid)
        }
        let Some(used) = image(self.package, user) else {
            return problem("the displacement group is missing");
        };
        let old = std::mem::replace(used, source.id.unwrap_or_default());
        let user = user.clone();
        self.undo.push(Box::new(move |package| {
            if let Some(used) = image(package, &user) {
                *used = old;
            }
        }));
        Ok(())
    }

    /// Changes the image of a displacement or texture, and returns the one from before.
    fn set_image(&mut self, node: &NodeKey, new: PathResource) -> Option<PathResource> {
        fn image(
            package: &mut ThreemfPackage,
            node: &NodeKey,
            new: PathResource,
        ) -> Option<PathResource> {
            let resources = &mut model_mut(package, &node.part)?.resources;
            let mut images = resources.displacement2d.iter_mut();
            if let Some(image) = images.find(|image| Some(image.id) == node.id) {
                return Some(std::mem::replace(&mut image.path, new));
            }
            let mut textures = resources.texture2d.iter_mut();
            let texture = textures.find(|texture| Some(texture.id) == node.id)?;
            texture.contenttype = content_type(&new);
            Some(std::mem::replace(&mut texture.path, new))
        }
        let old = image(self.package, node, new)?;
        let (node, before) = (node.clone(), old.clone());
        self.undo.push(Box::new(move |package| {
            image(package, &node, before);
        }));
        Some(old)
    }

    pub(crate) fn replace_image(
        &mut self,
        node: &NodeKey,
        name: &str,
        bytes: &[u8],
    ) -> Result<(), Error> {
        let resources = &self.model(&node.part)?.resources;
        let mut images = resources.displacement2d.iter();
        let mut textures = resources.texture2d.iter();
        let image = images.find(|image| Some(image.id) == node.id);
        let texture = textures.find(|texture| Some(texture.id) == node.id);
        let old = match (image, texture) {
            (Some(image), _) => image.path.clone(),
            (_, Some(texture)) => texture.path.clone(),
            _ => return problem("only the image of a displacement or texture can be replaced"),
        };
        let new = self.add_image_file(&node.part, name, bytes)?;
        if new == old {
            return Ok(());
        }
        self.set_image(node, new);
        self.remove_unused_image(&node.part, &old)
    }

    /// Adds a PNG or JPEG file with the name of a file of the user, and returns its path.
    fn add_image_file(
        &mut self,
        part: &Option<PathResource>,
        name: &str,
        bytes: &[u8],
    ) -> Result<PathResource, Error> {
        let Some(extension) = image_extension(bytes) else {
            return problem("the image has to be a PNG or JPEG file");
        };
        let name = simple_name(name);
        let path = PathResource::try_from(format!("/3D/Textures/{name}.{extension}"))
            .map_err(|error| Error::InvalidEdit(error.to_string()))?;
        let texture = new_texture(0, path.clone());
        if Texture::new(&texture, bytes.to_vec()).levels().is_empty() {
            return problem("the image cannot be read. It may be damaged or too large");
        }
        let texture_type = RelationshipType::Unknown(TEXTURE_TYPE.into());
        self.add_image(part, &path, bytes, texture_type)
    }

    // ---- Textures

    fn add_texture(&mut self, name: &str, bytes: &[u8]) -> Result<NodeKey, Error> {
        let id = self.new_id(&None)?;
        let path = self.add_image_file(&None, name, bytes)?;
        let texture = new_texture(id, path);
        self.push_resource(&None, |resources| &mut resources.texture2d, texture)?;
        Ok(NodeKey {
            part: None,
            id: Some(id),
        })
    }

    /// Lets a texture group use another texture.
    fn set_texture(&mut self, user: &NodeKey, source: &NodeKey) -> Result<(), Error> {
        self.check_same_part(source, user)?;
        fn replace(
            package: &mut ThreemfPackage,
            user: &NodeKey,
            id: ResourceId,
        ) -> Option<ResourceId> {
            let resources = &mut model_mut(package, &user.part)?.resources;
            let mut groups = resources.texture2dgroup.iter_mut();
            let group = groups.find(|group| Some(group.id) == user.id)?;
            Some(std::mem::replace(&mut group.texid, id))
        }
        let Some(old) = replace(self.package, user, source.id.unwrap_or_default()) else {
            return problem("only texture groups can use textures");
        };
        let user = user.clone();
        self.undo.push(Box::new(move |package| {
            replace(package, &user, old);
        }));
        Ok(())
    }

    // ---- Colors

    /// Gives a mesh colors for everything that has none of its own.
    fn set_default_colors(&mut self, source: &NodeKey, user: &NodeKey) -> Result<(), Error> {
        let (id, count) = self.colors(source)?;
        let old = self.object(user).and_then(|object| object.pid.get());
        if old == Some(id) {
            return problem("the object uses these colors already");
        }
        let mut is_too_small = false;
        self.change_colors(user, |slot, _, colors| {
            if slot == 0 {
                colors.pid = OptionalResourceId::new(id);
                colors.indices[0] = OptionalResourceIndex::new(0);
            } else if colors.pid.is_none() {
                is_too_small |= colors.exceeds(count);
            }
        })?;
        if is_too_small {
            return problem(TOO_FEW_COLORS);
        }
        Ok(())
    }

    fn replace_colors(&mut self, link: &LinkKey, source: &NodeKey) -> Result<(), Error> {
        let (id, count) = self.colors(source)?;
        let old = link.source.id;
        let mut is_too_small = false;
        self.change_colors(&link.user, |slot, used, colors| {
            if used != old {
                return;
            }
            if colors.pid.get() == old {
                colors.pid = OptionalResourceId::new(id);
            }
            if colors.exceeds(count) {
                if slot == 0 {
                    colors.indices[0] = OptionalResourceIndex::new(0);
                } else {
                    is_too_small = true;
                }
            }
        })?;
        if is_too_small {
            return problem(TOO_FEW_COLORS);
        }
        Ok(())
    }

    fn remove_colors(&mut self, link: &LinkKey) -> Result<(), Error> {
        let old = link.source.id;
        self.change_colors(&link.user, |_, used, colors| {
            if used == old {
                *colors = Colors::default();
            }
        })
    }

    /// Returns the id of a group and how many colors it has.
    fn colors(&self, source: &NodeKey) -> Result<(ResourceId, usize), Error> {
        let resources = &self.model(&source.part)?.resources;
        let id = source.id.unwrap_or_default();
        match color_count(resources, id) {
            Some(count) if count > 0 => Ok((id, count)),
            _ => problem("it has no colors"),
        }
    }

    /// Calls a function with everything in an object that can have colors, see [`visit_colors`].
    fn change_colors(
        &mut self,
        user: &NodeKey,
        mut change: impl FnMut(usize, Option<ResourceId>, &mut Colors),
    ) -> Result<(), Error> {
        let Some(object) = object_mut(self.package, user) else {
            return problem("the object is missing");
        };
        // Only what has changed, as the mesh can be very large
        let mut old = Vec::new();
        visit_colors(object, |slot, used, colors| {
            let before = *colors;
            change(slot, used, colors);
            if *colors != before {
                old.push((slot, before));
            }
        });
        let user = user.clone();
        self.undo.push(Box::new(move |package| {
            let mut old = old.into_iter().peekable();
            if let Some(object) = object_mut(package, &user) {
                visit_colors(object, |slot, _, colors| {
                    if let Some((_, before)) = old.next_if(|(changed, _)| *changed == slot) {
                        *colors = before;
                    }
                });
            }
        }));
        Ok(())
    }
}

pub(crate) const BUILD: NodeKey = NodeKey {
    part: None,
    id: None,
};

fn sorted(indices: &[usize]) -> Vec<usize> {
    let mut indices = indices.to_vec();
    indices.sort_unstable();
    indices.dedup();
    indices
}

/// More would take too long to show.
const MAX_COUNT: usize = 10_000;

const TOO_FEW_COLORS: &str = "the object uses more colors than there are in this group";

/// A reference to a group of colors, and to some in it.
#[derive(Clone, Copy, PartialEq, Default)]
pub(crate) struct Colors {
    pub(crate) pid: OptionalResourceId,
    indices: [OptionalResourceIndex; 3],
}

impl Colors {
    fn exceeds(&self, count: usize) -> bool {
        let mut indices = self.indices.iter().filter_map(|index| index.get());
        indices.any(|index| index as usize >= count)
    }
}

/// Lets a function change the colors of an object, its lattice, triangles, beams and balls. It gets a number for each,
/// which is 0 for the object itself, and the group that it used before anything changed.
pub(crate) fn visit_colors(
    object: &mut Object,
    mut visit: impl FnMut(usize, Option<ResourceId>, &mut Colors),
) {
    let mut slot = 0;
    let mut visit = |inherited: Option<ResourceId>,
                     pid: &mut OptionalResourceId,
                     indices: &mut [&mut OptionalResourceIndex]| {
        let mut colors = Colors {
            pid: *pid,
            ..Colors::default()
        };
        for (copy, index) in colors.indices.iter_mut().zip(indices.iter()) {
            *copy = **index;
        }
        visit(slot, pid.get().or(inherited), &mut colors);
        slot += 1;
        *pid = colors.pid;
        for (index, copy) in indices.iter_mut().zip(colors.indices) {
            **index = copy;
        }
    };
    let own = object.pid.get();
    visit(None, &mut object.pid, &mut [&mut object.pindex]);
    let lattice = match &mut object.kind {
        Some(ObjectKind::Mesh(mesh)) => {
            for t in &mut mesh.triangles.triangle {
                visit(own, &mut t.pid, &mut [&mut t.p1, &mut t.p2, &mut t.p3]);
            }
            &mut mesh.beamlattice
        }
        Some(ObjectKind::DisplacementMesh(mesh)) => {
            for t in &mut mesh.triangles.triangle {
                visit(own, &mut t.pid, &mut [&mut t.p1, &mut t.p2, &mut t.p3]);
            }
            &mut mesh.beamlattice
        }
        _ => return,
    };
    if let Some(lattice) = lattice {
        let inherited = lattice.pid.get().or(own);
        visit(own, &mut lattice.pid, &mut [&mut lattice.pindex]);
        for beam in &mut lattice.beams.beam {
            visit(inherited, &mut beam.pid, &mut [&mut beam.p1, &mut beam.p2]);
        }
        for ball in lattice.balls.iter_mut().flat_map(|balls| &mut balls.ball) {
            visit(inherited, &mut ball.pid, &mut [&mut ball.p]);
        }
    }
}

/// Returns how many colors a group has, or `None` if there is no group of colors with this id.
pub(crate) fn color_count(resources: &Resources, id: ResourceId) -> Option<usize> {
    let materials = resources.basematerials.iter().map(|g| (g.id, g.base.len()));
    let colors = resources.colorgroup.iter().map(|g| (g.id, g.color.len()));
    let textures = resources.texture2dgroup.iter();
    let textures = textures.map(|g| (g.id, g.tex2coord.len()));
    let mixtures = resources.compositematerials.iter();
    let mixtures = mixtures.map(|g| (g.id, g.composite.len()));
    let layers = resources.multiproperties.iter();
    let layers = layers.map(|g| (g.id, g.multi.len()));
    let mut groups = materials
        .chain(colors)
        .chain(textures)
        .chain(mixtures)
        .chain(layers);
    groups.find(|group| group.0 == id).map(|group| group.1)
}

/// Returns the objects that another one in a model part uses.
pub(crate) fn used_objects(
    package: &ThreemfPackage,
    part: &Option<PathResource>,
    object: &Object,
) -> Vec<NodeKey> {
    let places = used_places(package, part, object).into_iter();
    let mut nodes: Vec<_> = places.map(|(node, _)| node).collect();
    let lattice = match &object.kind {
        Some(ObjectKind::Mesh(mesh)) => &mesh.beamlattice,
        Some(ObjectKind::DisplacementMesh(mesh)) => &mesh.beamlattice,
        _ => return nodes,
    };
    let meshes = lattice
        .iter()
        .flat_map(|lattice| [lattice.clippingmesh.get(), lattice.representationmesh.get()]);
    nodes.extend(meshes.flatten().map(|id| {
        let (part, id) = resolve(package, part.as_ref(), None, id);
        NodeKey { part, id: Some(id) }
    }));
    nodes
}

/// Returns the objects that are in an assembly or boolean shape, and where they are.
pub(crate) fn used_places<'a>(
    package: &ThreemfPackage,
    part: &Option<PathResource>,
    object: &'a Object,
) -> Vec<(NodeKey, Option<&'a Transform>)> {
    let node = |path: &Option<PathResource>, id| {
        let (part, id) = resolve(package, part.as_ref(), path.as_ref(), id);
        NodeKey { part, id: Some(id) }
    };
    match &object.kind {
        Some(ObjectKind::Components(components)) => {
            let components = components.component.iter();
            components
                .map(|c| (node(&c.path, c.objectid), c.transform.as_ref()))
                .collect()
        }
        Some(ObjectKind::BooleanShape(shape)) => {
            let operands = shape.booleans.iter();
            let operands = operands.map(|o| (node(&o.path, o.objectid), o.transform.as_ref()));
            let base = (node(&shape.path, shape.objectid), shape.transform.as_ref());
            once(base).chain(operands).collect()
        }
        _ => Vec::new(),
    }
}

fn model_mut<'a>(
    package: &'a mut ThreemfPackage,
    part: &Option<PathResource>,
) -> Option<&'a mut Model> {
    match part {
        None => Some(&mut package.root),
        Some(path) => package.sub_models.get_mut(path),
    }
}

fn object_mut<'a>(package: &'a mut ThreemfPackage, node: &NodeKey) -> Option<&'a mut Object> {
    let mut objects = model_mut(package, &node.part)?.resources.object.iter_mut();
    objects.find(|object| Some(object.id) == node.id)
}

fn lattice_mut(object: &mut Object) -> Option<&mut BeamLattice> {
    match object.kind.as_mut()? {
        ObjectKind::Mesh(mesh) => mesh.beamlattice.as_mut(),
        ObjectKind::DisplacementMesh(mesh) => mesh.beamlattice.as_mut(),
        _ => None,
    }
}

/// Finds the places of one kind in a node.
pub(crate) type Entries<T> = for<'a> fn(&'a mut ThreemfPackage, &NodeKey) -> Option<&'a mut Vec<T>>;

pub(crate) fn items<'a>(
    package: &'a mut ThreemfPackage,
    user: &NodeKey,
) -> Option<&'a mut Vec<Item>> {
    let is_build = user.id.is_none() && user.part.is_none();
    is_build.then_some(&mut package.root.build.item)
}

fn components<'a>(
    package: &'a mut ThreemfPackage,
    user: &NodeKey,
) -> Option<&'a mut Vec<Component>> {
    match object_mut(package, user)?.kind.as_mut()? {
        ObjectKind::Components(components) => Some(&mut components.component),
        _ => None,
    }
}

fn operands<'a>(package: &'a mut ThreemfPackage, user: &NodeKey) -> Option<&'a mut Vec<Boolean>> {
    match object_mut(package, user)?.kind.as_mut()? {
        ObjectKind::BooleanShape(shape) => Some(&mut shape.booleans),
        _ => None,
    }
}

/// The index of a place, and the id and path of the object there.
type Target = (usize, ResourceId, Option<PathResource>);

/// Lets places of a node use other objects, and returns those from before.
fn write_targets(
    package: &mut ThreemfPackage,
    user: &NodeKey,
    role: &str,
    new: Vec<Target>,
) -> Vec<Target> {
    let mut old = Vec::with_capacity(new.len());
    for (index, id, path) in new {
        let target = match role {
            "item" => items(package, user)
                .and_then(|items| items.get_mut(index))
                .map(|item| (&mut item.objectid, &mut item.path)),
            "component" => components(package, user)
                .and_then(|components| components.get_mut(index))
                .map(|component| (&mut component.objectid, &mut component.path)),
            "operand" => operands(package, user)
                .and_then(|operands| operands.get_mut(index))
                .map(|operand| (&mut operand.objectid, &mut operand.path)),
            _ => match object_mut(package, user).and_then(|object| object.kind.as_mut()) {
                Some(ObjectKind::BooleanShape(shape)) => {
                    Some((&mut shape.objectid, &mut shape.path))
                }
                _ => None,
            },
        };
        if let Some((old_id, old_path)) = target {
            let id = std::mem::replace(old_id, id);
            old.push((index, id, std::mem::replace(old_path, path)));
        }
    }
    old
}

/// Returns another UUID for each number, for things that are created together.
pub(crate) fn next_uuid(uuid: &UuidResource, number: u64) -> UuidResource {
    const DIGITS: usize = 12;
    let text = uuid.to_string().unwrap_or_default();
    let split = text.len().saturating_sub(DIGITS);
    let end = text
        .get(split..)
        .and_then(|end| u64::from_str_radix(end, 16).ok());
    match (text.get(..split), end) {
        (Some(start), Some(end)) => {
            let end = (end + number) % (1 << (4 * DIGITS));
            format!("{start}{end:012x}").into()
        }
        _ => uuid.clone(),
    }
}

/// Returns the name of an image file without its extension, and without characters that are not allowed in a path.
pub(crate) fn simple_name(name: &str) -> String {
    let name = name.rsplit_once('.').map_or(name, |(name, _)| name);
    let is_simple = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_');
    let name = name.chars().map(|c| if is_simple(c) { c } else { '_' });
    let name: String = name.take(100).collect();
    if name.is_empty() {
        "image".into()
    } else {
        name
    }
}

/// Returns the extension for the bytes of a PNG or JPEG file, or `None` for something else.
pub(crate) fn image_extension(bytes: &[u8]) -> Option<&'static str> {
    match bytes {
        [0x89, b'P', b'N', b'G', ..] => Some("png"),
        [0xFF, 0xD8, 0xFF, ..] => Some("jpg"),
        _ => None,
    }
}

fn content_type(path: &PathResource) -> TextureContentType {
    match path.as_str().to_ascii_lowercase().ends_with(".png") {
        true => TextureContentType::Png,
        false => TextureContentType::Jpeg,
    }
}

pub(crate) fn new_texture(id: ResourceId, path: PathResource) -> Texture2D {
    Texture2D {
        id,
        contenttype: content_type(&path),
        path,
        tilestyleu: None,
        tilestylev: None,
        filter: None,
        any_extensions: Default::default(),
    }
}
