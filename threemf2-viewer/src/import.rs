//! Copies objects from another package, with everything that they use.

use std::collections::{HashMap, HashSet, VecDeque};

use threemf2::model::domain::beamlattice::BeamLattice;
use threemf2::model::domain::build::Item;
use threemf2::model::domain::metadata::MetadataGroup;
use threemf2::model::domain::model::Model;
use threemf2::model::domain::object::{Object, ObjectKind, ObjectType};
use threemf2::model::domain::slice::{Slice, SliceStack};
use threemf2::model::domain::transform::Transform;
use threemf2::model::domain::types::{
    Double, OptionalResourceId, PathResource, ResourceId, ResourceIdCollection, UuidResource,
};
use threemf2::package::ThreemfPackage;
use threemf2::package::domain::relationship::{Relationship, RelationshipType, Relationships};
use threemf2::threemf_namespaces::ThreemfNamespace;

use crate::change::{BUILD, Editor, items, next_uuid, problem, undo_failed, visit_colors};
use crate::copies::{moved, place_copies};
use crate::edit::{find_model, places, resolve};
use crate::layer_rules::LayerGuard;
use crate::layers::millimeters;
use crate::{Error, NodeKey, Undo, list_objects};

pub(crate) const TEXTURE_TYPE: &str =
    "http://schemas.microsoft.com/3dmanufacturing/2013/01/3dtexture";

/// An object of another package that was copied into the root model of a package.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObjectCopy {
    /// The path of the model part in the other package, or `None` for the root model.
    pub part: Option<PathResource>,
    pub id: ResourceId,
    /// The id of the copy.
    pub copy: ResourceId,
}

/// What [`import_objects`] adds to the build. New items are next to everything else, and the last ones.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImportItems {
    None,
    /// One for each object, turned like the first one in the build of the other package.
    One,
    /// Those that the objects have in the build of the other package, or one for objects that have none there.
    AsInBuild,
}

/// The result of [`import_objects`].
pub struct Imported {
    pub undo: Undo,
    /// How many items the build has got.
    pub item_count: usize,
    /// All objects that were copied now or before, with those inside of the wanted ones.
    pub copies: Vec<ObjectCopy>,
}

/// Copies objects of another package into the root model, with everything that they use, such as components, colors,
/// images and slices. Nothing changes if it is not possible.
///
/// Objects in `known` were copied before, and are used again if the copy is still there. Sizes are converted if the unit
/// is another one. Everything that has a UUID gets a new one, starting at `uuid`.
pub fn import_objects(
    package: &mut ThreemfPackage,
    source: &ThreemfPackage,
    objects: &[NodeKey],
    known: &[ObjectCopy],
    items: ImportItems,
    uuid: &str,
) -> Result<Imported, Error> {
    let layers = LayerGuard::new(package);
    let mut editor = Editor {
        package,
        undo: Vec::new(),
        uuid,
    };
    let imported = import(&mut editor, source, objects, known, &[], items);
    match imported.and_then(|imported| layers.check(editor.package).map(|()| imported)) {
        Ok((item_count, copies)) => Ok(Imported {
            undo: Undo(editor.undo),
            item_count,
            copies,
        }),
        Err(error) => undo_failed(editor, error),
    }
}

/// The same as [`import_objects`]. The copies in `replaced` get the data that they have now in the other package.
pub(crate) fn import(
    editor: &mut Editor,
    source: &ThreemfPackage,
    objects: &[NodeKey],
    known: &[ObjectCopy],
    replaced: &[ObjectCopy],
    new_items: ImportItems,
) -> Result<(usize, Vec<ObjectCopy>), Error> {
    if objects.is_empty() && replaced.is_empty() {
        return problem("nothing was chosen");
    }
    let unit = |package: &ThreemfPackage| millimeters(package.root.unit.as_ref());
    let has_uuids = editor.new_uuid(&BUILD).is_some();
    let there = editor.package.root.resources.object.iter();
    let there: HashSet<ResourceId> = there.map(|object| object.id).collect();
    let known = known.iter().filter(|known| there.contains(&known.copy));
    let known = known.map(|known| ((known.part.clone(), known.id), known.copy));
    let mut importer = Importer {
        next_id: editor.new_id(&None)?,
        target_unit: unit(editor.package),
        editor,
        source,
        ids: known.collect(),
        open: VecDeque::new(),
        images: HashMap::new(),
        has_uuids,
        uuid_count: 0,
        replaced: replaced.iter().map(|object| object.copy).collect(),
    };
    for ObjectCopy { part, id, copy } in replaced {
        importer.open.push_back((part.clone(), *id, *copy));
    }
    for NodeKey { part, id } in objects {
        importer.new_id(part.as_ref(), None, id.unwrap_or_default());
    }
    if importer.open.is_empty() && new_items == ImportItems::None {
        return problem("it was added before");
    }
    let mut parts = HashSet::new();
    while let Some((part, id, new_id)) = importer.open.pop_front() {
        let Some(model) = find_model(source, part.as_ref()) else {
            return problem("a model file that the objects use is missing");
        };
        importer.copy(part.as_ref(), model, id, new_id)?;
        parts.insert(part);
    }
    if importer.next_id > i32::MAX as u32 {
        return problem("the file has no ids left");
    }
    let count = match new_items {
        ImportItems::None => 0,
        _ => importer.add_items(objects, new_items == ImportItems::One)?,
    };
    if new_items == ImportItems::One && count == 0 {
        return problem("objects of the type \"other\" can only be used inside of others");
    }
    let copies = list_objects(source).into_iter().filter_map(|object| {
        let key = (object.part, object.id);
        let copy = *importer.ids.get(&key)?;
        let (part, id) = key;
        Some(ObjectCopy { part, id, copy })
    });
    let copies = copies.collect();

    let used = editor.package.root.used_namespaces();
    let models = parts
        .iter()
        .filter_map(|part| find_model(source, part.as_ref()));
    for extension in models.flat_map(|model| model.requiredextensions.get()) {
        let is_needed = match extension {
            // Everything is in a single model part
            ThreemfNamespace::Prod | ThreemfNamespace::Toolpath => false,
            ThreemfNamespace::Unknown { .. } => true,
            known => used.contains(known),
        };
        if is_needed {
            editor.require(&None, extension.clone())?;
        }
    }
    Ok((count, copies))
}

/// The model part and id of a resource.
type Key = (Option<PathResource>, ResourceId);

struct Importer<'a, 'b> {
    editor: &'a mut Editor<'b>,
    source: &'a ThreemfPackage,
    /// The new ids of all resources that are used, by their old ones.
    ids: HashMap<Key, ResourceId>,
    next_id: ResourceId,
    /// What still has to be copied, with the new id.
    open: VecDeque<(Option<PathResource>, ResourceId, ResourceId)>,
    /// The new paths of images.
    images: HashMap<PathResource, PathResource>,
    /// How many millimeters the unit of the target has.
    target_unit: f64,
    has_uuids: bool,
    uuid_count: u64,
    /// The ids of objects that are there already, and get other data.
    replaced: HashSet<ResourceId>,
}

impl Importer<'_, '_> {
    /// Returns the new id of a resource, which is copied later if it is not yet.
    fn new_id(
        &mut self,
        part: Option<&PathResource>,
        path: Option<&PathResource>,
        id: ResourceId,
    ) -> ResourceId {
        let key = resolve(self.source, part, path, id);
        if let Some(new) = self.ids.get(&key) {
            return *new;
        }
        let new = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        self.open.push_back((key.0.clone(), key.1, new));
        self.ids.insert(key, new);
        new
    }

    fn replace(&mut self, part: Option<&PathResource>, id: &mut OptionalResourceId) {
        if let Some(old) = id.get() {
            *id = OptionalResourceId::new(self.new_id(part, None, old));
        }
    }

    fn new_uuid(&mut self, old: &Option<UuidResource>) -> Option<UuidResource> {
        if !self.has_uuids && old.is_none() {
            return None;
        }
        self.uuid_count += 1;
        Some(next_uuid(&self.editor.uuid.into(), self.uuid_count))
    }

    /// Returns by how much sizes in a model part have to grow.
    fn scale(&self, model: &Model) -> f64 {
        millimeters(model.unit.as_ref()) / self.target_unit
    }

    fn copy(
        &mut self,
        part: Option<&PathResource>,
        model: &Model,
        id: ResourceId,
        new_id: ResourceId,
    ) -> Result<(), Error> {
        let resources = &model.resources;
        let scale = self.scale(model);
        // Copies the resource from a list if it is there, after a change
        macro_rules! copy {
            ($list:ident, |$new:ident| $change:block) => {
                if let Some(old) = resources.$list.iter().find(|resource| resource.id == id) {
                    #[allow(unused_mut)]
                    let mut $new = old.clone();
                    $new.id = new_id;
                    $change
                    return self.editor.push_resource(&None, |r| &mut r.$list, $new);
                }
            };
        }
        copy!(object, |object| {
            self.change_object(part, &mut object, scale)?;
            if self.replaced.contains(&new_id) {
                return self.editor.replace_object(object);
            }
        });
        copy!(basematerials, |group| {});
        copy!(colorgroup, |group| {});
        copy!(texture2dgroup, |group| {
            group.texid = self.new_id(part, None, group.texid);
        });
        copy!(compositematerials, |group| {
            group.matid = self.new_id(part, None, group.matid);
        });
        copy!(multiproperties, |group| {
            let ids = group.pids.iter().map(|id| self.new_id(part, None, *id));
            group.pids = ResourceIdCollection::from_vec(ids.collect());
        });
        copy!(texture2d, |texture| {
            texture.path = self.copy_image(&texture.path)?;
        });
        copy!(displacement2d, |image| {
            image.path = self.copy_image(&image.path)?;
        });
        copy!(normvectorgroup, |group| {});
        copy!(disp2dgroup, |group| {
            group.dispid = self.new_id(part, None, group.dispid);
            group.nid = self.new_id(part, None, group.nid);
            grow(&mut group.height, scale);
            group.offset.iter_mut().for_each(|size| grow(size, scale));
        });
        copy!(slicestack, |stack| {
            self.change_slices(part, &mut stack, scale)?;
        });
        problem(format!(
            "the other file has no resource with the id {id}, but uses it"
        ))
    }

    fn change_object(
        &mut self,
        part: Option<&PathResource>,
        object: &mut Object,
        scale: f64,
    ) -> Result<(), Error> {
        object.uuid = self.new_uuid(&object.uuid);
        // Its image is not copied
        object.thumbnail = None;
        object.metadatagroup = own_metadata(object.metadatagroup.take());
        if let Some(id) = object.slicestackid.get() {
            let path = object.slicepath.take();
            object.slicestackid = OptionalResourceId::new(self.new_id(part, path.as_ref(), id));
        }
        // Most triangles use the same group as the one before
        let mut last = None;
        visit_colors(object, |_, _, colors| {
            let Some(old) = colors.pid.get() else {
                return;
            };
            let new = match last {
                Some((known, new)) if known == old => new,
                _ => self.new_id(part, None, old),
            };
            last = Some((old, new));
            colors.pid = OptionalResourceId::new(new);
        });
        match &mut object.kind {
            Some(ObjectKind::Mesh(mesh)) => {
                for vertex in &mut mesh.vertices.vertex {
                    grow_all([&mut vertex.x, &mut vertex.y, &mut vertex.z], scale);
                }
                self.change_lattice(part, mesh.beamlattice.as_mut(), scale);
            }
            Some(ObjectKind::DisplacementMesh(mesh)) => {
                for vertex in &mut mesh.vertices.vertex {
                    grow_all([&mut vertex.x, &mut vertex.y, &mut vertex.z], scale);
                }
                self.replace(part, &mut mesh.triangles.did);
                for triangle in &mut mesh.triangles.triangle {
                    self.replace(part, &mut triangle.did);
                }
                self.change_lattice(part, mesh.beamlattice.as_mut(), scale);
            }
            Some(ObjectKind::Components(components)) => {
                for component in &mut components.component {
                    let path = component.path.take();
                    component.objectid = self.new_id(part, path.as_ref(), component.objectid);
                    component.uuid = self.new_uuid(&component.uuid);
                    grow_transform(&mut component.transform, scale);
                }
            }
            Some(ObjectKind::BooleanShape(shape)) => {
                let path = shape.path.take();
                shape.objectid = self.new_id(part, path.as_ref(), shape.objectid);
                grow_transform(&mut shape.transform, scale);
                for operand in &mut shape.booleans {
                    let path = operand.path.take();
                    operand.objectid = self.new_id(part, path.as_ref(), operand.objectid);
                    grow_transform(&mut operand.transform, scale);
                }
            }
            _ => {
                let name = object.name.as_ref().map_or("one of them", |name| name);
                return problem(format!("{name} has a shape that the viewer does not know"));
            }
        }
        Ok(())
    }

    fn change_lattice(
        &mut self,
        part: Option<&PathResource>,
        lattice: Option<&mut BeamLattice>,
        scale: f64,
    ) {
        let Some(lattice) = lattice else {
            return;
        };
        self.replace(part, &mut lattice.clippingmesh);
        self.replace(part, &mut lattice.representationmesh);
        grow_all([&mut lattice.minlength, &mut lattice.radius], scale);
        grow_all(&mut lattice.ballradius, scale);
        for beam in &mut lattice.beams.beam {
            grow_all(beam.r1.iter_mut().chain(&mut beam.r2), scale);
        }
        for ball in lattice.balls.iter_mut().flat_map(|balls| &mut balls.ball) {
            grow_all(&mut ball.r, scale);
        }
    }

    /// Changes a copy of slices, which also gets those that it refers to in other model parts.
    fn change_slices(
        &mut self,
        part: Option<&PathResource>,
        stack: &mut SliceStack,
        scale: f64,
    ) -> Result<(), Error> {
        grow_all(&mut stack.zbottom, scale);
        for slice in &mut stack.slice {
            self.change_slice(part, slice, scale);
        }
        for reference in std::mem::take(&mut stack.sliceref) {
            let (part, id) = resolve(
                self.source,
                part,
                Some(&reference.slicepath),
                reference.slicestackid,
            );
            let model = find_model(self.source, part.as_ref());
            let stacks = model.map(|model| (model, model.resources.slicestack.iter()));
            let found = stacks.and_then(|(model, mut s)| Some((model, s.find(|s| s.id == id)?)));
            let Some((model, other)) = found else {
                return problem("slices that an object uses are missing in the other file");
            };
            let scale = self.scale(model);
            for slice in &other.slice {
                let mut slice = slice.clone();
                self.change_slice(part.as_ref(), &mut slice, scale);
                stack.slice.push(slice);
            }
        }
        Ok(())
    }

    fn change_slice(&mut self, part: Option<&PathResource>, slice: &mut Slice, scale: f64) {
        grow(&mut slice.ztop, scale);
        for vertex in slice.vertices.iter_mut().flat_map(|v| &mut v.vertex) {
            grow_all([&mut vertex.x, &mut vertex.y], scale);
        }
        for segment in slice.polygon.iter_mut().flat_map(|p| &mut p.segment) {
            self.replace(part, &mut segment.pid);
        }
    }

    /// Copies an image and returns its new path. An image that is there already is used again.
    fn copy_image(&mut self, path: &PathResource) -> Result<PathResource, Error> {
        if let Some(new) = self.images.get(path) {
            return Ok(new.clone());
        }
        let bytes = self.source.unknown_parts.get(path);
        let image = self.source.thumbnails.get(path);
        let Some(bytes) = bytes.or_else(|| image.map(|image| &image.data)) else {
            return problem(format!("the image {path} is missing in the other file"));
        };
        let types = self.source.relationships.values();
        let mut types = types
            .flat_map(|r| &r.relationships)
            .filter(|relationship| relationship.target == *path)
            .map(|relationship| &relationship.relationship_type);
        let known = types.find(|t| matches!(t, RelationshipType::Unknown(_)));
        let relationship_type = known.cloned();
        let relationship_type =
            relationship_type.unwrap_or_else(|| RelationshipType::Unknown(TEXTURE_TYPE.into()));
        let new = self
            .editor
            .add_image(&None, path, bytes, relationship_type)?;
        self.images.insert(path.clone(), new.clone());
        Ok(new)
    }

    /// Adds items of the build for objects, and returns how many.
    fn add_items(&mut self, objects: &[NodeKey], is_single: bool) -> Result<usize, Error> {
        let source = self.source;
        let scale = self.scale(&source.root);
        let key = |item: &Item| resolve(source, None, item.path.as_ref(), item.objectid);
        let mut wanted: Vec<Key> = Vec::new();
        for NodeKey { part, id } in objects {
            let node = (part.clone(), id.unwrap_or_default());
            let model = find_model(source, part.as_ref());
            let mut all = model.iter().flat_map(|model| &model.resources.object);
            let object = all.find(|object| object.id == node.1);
            let is_other =
                object.is_some_and(|object| object.objecttype == Some(ObjectType::Other));
            if !is_other && !wanted.contains(&node) {
                wanted.push(node);
            }
        }
        let lookup: HashSet<&Key> = wanted.iter().collect();
        let own = source.root.build.item.iter();
        let mut new: Vec<(Key, Item)> = own
            .map(|item| (key(item), item.clone()))
            .filter(|(node, _)| lookup.contains(node))
            .collect();
        let mut there = HashSet::new();
        new.retain(|(node, _)| there.insert(node.clone()) || !is_single);
        let rest = wanted.iter().filter(|node| !there.contains(node));
        new.extend(rest.map(|node| (node.clone(), Item::default())));

        let count = new.len();
        let old_count = self.editor.package.root.build.item.len();
        for (node, mut item) in new {
            item.objectid = self.ids.get(&node).copied().unwrap_or_default();
            item.path = None;
            item.uuid = self.new_uuid(&item.uuid);
            item.metadatagroup = own_metadata(item.metadatagroup);
            grow_transform(&mut item.transform, scale);
            self.editor.push(&BUILD, items, item)?;
        }
        if old_count > 0 {
            let all = places(self.editor.package).take_while(|place| place.owner.is_none());
            let all = Vec::from_iter(all);
            let (old, new) = all.split_at(old_count.min(all.len()));
            let new = Vec::from_iter(new);
            let offsets = place_copies(self.editor.package, &BUILD, old, &new, 1);
            if let Some(offset) = offsets.first() {
                for item in &mut self.editor.package.root.build.item[old_count..] {
                    item.transform = Some(moved(item.transform.as_ref(), *offset));
                }
            }
        }
        Ok(count)
    }
}

impl Editor<'_> {
    /// Adds an image that a model part uses, and returns its path. That is another one if `path` is taken.
    pub(crate) fn add_image(
        &mut self,
        part: &Option<PathResource>,
        path: &PathResource,
        bytes: &[u8],
        relationship_type: RelationshipType,
    ) -> Result<PathResource, Error> {
        let file = self.relationships_file(part)?;
        let own = self.package.relationships.get(&file);
        // Another model part may use the same path, but a part can only be written for one of them
        let is_own = own.is_some_and(|own| own.relationships.iter().any(|r| r.target == *path));
        if is_own && self.package.unknown_parts.get(path).map(Vec::as_slice) == Some(bytes) {
            return Ok(path.clone());
        }

        let taken = self.taken_paths();
        let text = path.as_str();
        let dot = text.rfind('.').filter(|dot| !text[*dot..].contains('/'));
        let (name, extension) = text.split_at(dot.unwrap_or(text.len()));
        let mut names = (1..).map(|number| match number {
            1 => text.to_string(),
            number => format!("{name}-{number}{extension}"),
        });
        let free = names.find(|name| !taken.contains(&name.to_ascii_lowercase()));
        let Some(Ok(new)) = free.map(PathResource::try_from) else {
            return problem(format!("there is no free path for the image {path}"));
        };

        let old = own.cloned();
        let mut relationships = old.clone().unwrap_or(Relationships {
            relationships: Vec::new(),
        });
        let entries = &mut relationships.relationships;
        let mut ids = (1..).map(|number| format!("import{number}"));
        let id = ids.find(|id| entries.iter().all(|entry| *entry.id != **id));
        entries.push(Relationship {
            id: id.unwrap_or_default().into(),
            target: new.clone(),
            relationship_type,
        });
        self.package
            .relationships
            .insert(file.clone(), relationships);
        self.package
            .unknown_parts
            .insert(new.clone(), bytes.to_vec());
        let added = new.clone();
        self.undo.push(Box::new(move |package| {
            package.unknown_parts.remove(&added);
            match old {
                Some(old) => package.relationships.insert(file, old),
                None => package.relationships.remove(&file),
            };
        }));
        Ok(new)
    }

    /// Removes an image that a model part does not use anymore. It stays if something else may need it.
    pub(crate) fn remove_unused_image(
        &mut self,
        part: &Option<PathResource>,
        path: &PathResource,
    ) -> Result<(), Error> {
        let uses = |model: &Model| {
            let resources = &model.resources;
            resources.texture2d.iter().any(|t| t.path == *path)
                || resources.displacement2d.iter().any(|i| i.path == *path)
        };
        let is_used = find_model(self.package, part.as_ref()).is_none_or(uses);
        // Files can leave the relationships of other model parts out
        let is_used_elsewhere =
            uses(&self.package.root) || self.package.sub_models.values().any(uses);
        let file = self.relationships_file(part)?;
        let Some(own) = self
            .package
            .relationships
            .get_mut(&file)
            .filter(|_| !is_used)
        else {
            return Ok(());
        };
        let old = own.clone();
        let is_texture = |relationship: &Relationship| {
            relationship.target == *path
                && matches!(&relationship.relationship_type,
                    RelationshipType::Unknown(text) if **text == *TEXTURE_TYPE)
        };
        own.relationships.retain(|r| !is_texture(r));
        let mut others = self.package.relationships.values();
        let is_needed =
            is_used_elsewhere || others.any(|r| r.relationships.iter().any(|r| r.target == *path));
        let bytes = match is_needed {
            true => None,
            false => self.package.unknown_parts.remove_entry(path),
        };
        self.undo.push(Box::new(move |package| {
            package.unknown_parts.extend(bytes);
            package.relationships.insert(file, old);
        }));
        Ok(())
    }

    /// Returns the path of the file with the relationships of a model part.
    fn relationships_file(&self, part: &Option<PathResource>) -> Result<PathResource, Error> {
        let file = |part: &PathResource| {
            let (folder, name) = part.as_str().rsplit_once('/')?;
            PathResource::try_from(format!("{folder}/_rels/{name}.rels")).ok()
        };
        if let Some(part) = part {
            return file(part).map_or_else(|| problem("its model file has no valid path"), Ok);
        }
        let files = self.package.relationships.iter();
        let mut root = files
            .filter(|(file, _)| file.as_str() == "/_rels/.rels")
            .flat_map(|(_, relationships)| &relationships.relationships)
            .filter(|relationship| relationship.relationship_type == RelationshipType::Model);
        let path = root
            .next()
            .and_then(|relationship| file(&relationship.target));
        path.map_or_else(|| problem("the file does not name its main model"), Ok)
    }

    fn taken_paths(&self) -> HashSet<String> {
        let package = &self.package;
        let paths = package
            .unknown_parts
            .keys()
            .chain(package.unknown_unrelated_parts.keys())
            .chain(package.thumbnails.keys())
            .chain(package.toolpath_layers.keys())
            .chain(package.sub_models.keys());
        let relationships = package.relationships.values();
        let targets = relationships.flat_map(|r| &r.relationships);
        paths
            .chain(targets.map(|relationship| &relationship.target))
            .map(|path| path.as_str().to_ascii_lowercase())
            .collect()
    }
}

/// Returns metadata without the entries of vendors, whose prefixes can mean something else in the other file.
fn own_metadata(group: Option<MetadataGroup>) -> Option<MetadataGroup> {
    let mut group = group?;
    group.metadata.retain(|entry| !entry.name.contains(':'));
    (!group.metadata.is_empty()).then_some(group)
}

fn grow(size: &mut Double, scale: f64) {
    if scale != 1.0 {
        *size = Double::new(size.value() * scale);
    }
}

fn grow_all<'a>(sizes: impl IntoIterator<Item = &'a mut Double>, scale: f64) {
    sizes.into_iter().for_each(|size| grow(size, scale));
}

fn grow_transform(transform: &mut Option<Transform>, scale: f64) {
    if let Some(transform) = transform.as_mut().filter(|_| scale != 1.0) {
        for value in &mut transform.0[9..] {
            *value *= scale;
        }
    }
}
