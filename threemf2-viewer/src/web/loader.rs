//! Reads and changes files.

use std::collections::HashSet;
use std::io::Cursor;
use std::sync::Arc;

use threemf2::model::domain::model::Unit;
use threemf2::model::domain::types::{Color, PathResource};
use threemf2::package::ThreemfPackage;
use wasm_bindgen::prelude::*;

use super::js_object;
use crate::edit::operation_from_text;
use crate::places::places;
use crate::replace::image_users;
use crate::units::{unit_name, unit_with_name};
use crate::{
    Change, CompanionFile, Content, Error, FieldKey, FieldKind, FieldPage, Graph, GraphNodeKind,
    ImportItems, LinkKey, NewNode, NodeKey, ObjectInfo, Project, ProjectResource, Replacement,
    ResourceFile, ResourceFormat, SceneCache, Undo, apply_change, has_slices, has_toolpaths,
    list_companions, list_losses, list_objects, list_problems, save_package,
};

/// Reads a 3MF file and prepares what to show of it. This can take long, so it is best done in a web worker,
/// see `web/loader.js`.
///
/// The functions that prepare something return `{ description, words, problems }`. The first two are typed arrays
/// for `Viewer.show`, whose buffers can be transferred. The others are texts for the user, see `problems`.
#[wasm_bindgen]
pub struct Loader {
    /// The package is the content of a project, also if the file is not one.
    project: Project,
    is_project: bool,
    objects: Vec<ObjectInfo>,
    /// How to undo the changes, with the last one at the end, and the resources from before.
    undo: Vec<(Undo, Resources)>,
    /// The bytes and package of the resource that was read last, as it is often needed again.
    opened: Option<(FileState, Arc<ThreemfPackage>)>,
    /// Makes preparing the scene again much faster after a change.
    cache: SceneCache,
}

/// What the package of a resource depends on.
type FileState = (Arc<Vec<u8>>, Option<Unit>);

type Resources = Arc<Vec<ProjectResource>>;

impl Loader {
    fn apply(&mut self, change: Change, uuid: &str) -> Result<Option<NodeKey>, Error> {
        let (undo, created) = apply_change(&mut self.project.content, &change, uuid)?;
        self.finish(undo, self.project.shared_resources());
        Ok(created)
    }

    /// Updates everything after a change. `before` are the resources from before it.
    fn finish(&mut self, undo: Undo, before: Resources) {
        self.undo.push((undo, before));
        self.project.forget_missing_copies();
        self.objects = list_objects(&self.project.content);
    }

    /// Reads a resource.
    fn open_resource(&mut self, id: u32) -> Result<Arc<ThreemfPackage>, JsValue> {
        let resource = self.project.resource(id)?;
        let state = (resource.bytes.clone(), resource.unit.clone());
        if let Some((known, package)) = &self.opened
            && Arc::ptr_eq(&known.0, &state.0)
            && known.1 == state.1
        {
            return Ok(package.clone());
        }
        // Frees the memory first
        self.opened = None;
        let (package, _) = self.project.resource(id)?.read()?;
        let package = Arc::new(package);
        self.opened = Some((state, package.clone()));
        Ok(package)
    }

    /// Replaces a resource, see `replaceResource`.
    fn replace(
        &mut self,
        id: u32,
        file: Option<Vec<u8>>,
        name: &str,
        unit: Option<String>,
        files: &js_sys::Array,
        uuid: &str,
    ) -> Result<(Replacement, Resources, Vec<String>), JsValue> {
        let old = self.project.resource(id)?;
        let unit = unit.as_deref().and_then(unit_with_name);
        let unit = unit.or_else(|| old.unit.clone());
        let new = match file {
            Some(bytes) => {
                let mut files = read_files(files)?;
                // Those that were not chosen again are probably still the same
                let names = Vec::from_iter(files.iter().map(|file| file.name.to_lowercase()));
                let others = old.files.iter();
                let others = others.filter(|file| !names.contains(&file.name.to_lowercase()));
                files.extend(others.cloned());
                ProjectResource::new(id, name, ResourceFile { bytes, unit, files })
            }
            None => ProjectResource {
                unit: old.unit.as_ref().and(unit),
                copies: Vec::new(),
                ..old.clone()
            },
        };
        let is_image = [old.format, new.format].contains(&ResourceFormat::Image);
        let (package, new_package, notes) = match is_image {
            true => (None, None, Vec::new()),
            false => {
                let package = self.open_resource(id)?;
                let (new, notes) = new.read()?;
                (Some(package), Some(new), notes)
            }
        };
        let before = self.project.shared_resources();
        let (package, new_package) = (package.as_deref(), new_package.as_ref());
        let replacement = (self.project).replace_resource(new, package, new_package, uuid)?;
        Ok((replacement, before, notes))
    }

    /// Takes objects from a resource, by their positions in `list_objects`.
    fn take(
        &mut self,
        id: u32,
        objects: &[usize],
        items: ImportItems,
        uuid: &str,
    ) -> Result<(Undo, usize, Vec<u32>), JsValue> {
        let source = self.open_resource(id)?;
        let known = list_objects(&source);
        let nodes = objects.iter().filter_map(|index| known.get(*index));
        let nodes = nodes.map(|object| NodeKey {
            part: object.part.clone(),
            id: Some(object.id),
        });
        let nodes = Vec::from_iter(nodes);
        let used = self.project.use_objects(id, &source, &nodes, items, uuid)?;
        Ok((used.undo, used.item_count, used.ids))
    }
}

#[wasm_bindgen]
impl Loader {
    /// Reads a 3MF or project file.
    #[wasm_bindgen(constructor)]
    pub fn new(file: Vec<u8>) -> Result<Loader, JsValue> {
        let is_project = Project::is_project(&file);
        let project = match is_project {
            true => Project::read(&file)?,
            false => Project::new(read_package(file)?),
        };
        Ok(Self {
            objects: list_objects(&project.content),
            project,
            is_project,
            undo: Vec::new(),
            opened: None,
            cache: SceneCache::default(),
        })
    }

    /// Returns a description of every object in the file, also of those that are not in the build.
    pub fn objects(&self) -> Vec<String> {
        self.objects.iter().map(ToString::to_string).collect()
    }

    /// Returns the name of the unit of all lengths in the file, see `emptyFile`.
    pub fn unit(&self) -> String {
        let unit = self.project.content.root.unit.as_ref();
        unit_name(unit.unwrap_or(&Unit::Millimeter)).into()
    }

    /// Returns the settings of a project file as JSON, like in its `project.json`, or nothing for a 3MF file.
    pub fn settings(&self) -> Result<Option<String>, JsValue> {
        let settings = self.is_project.then_some(&self.project.settings);
        let settings = settings.map(serde_json::to_string).transpose();
        settings.map_err(|error| JsError::new(&error.to_string()).into())
    }

    #[wasm_bindgen(js_name = hasSlices)]
    pub fn has_slices(&self) -> bool {
        has_slices(&self.project.content)
    }

    #[wasm_bindgen(js_name = hasToolpaths)]
    pub fn has_toolpaths(&self) -> bool {
        has_toolpaths(&self.project.content)
    }

    /// Returns what is ignored or shown differently than the file intends, as texts for the user.
    pub fn problems(&self) -> Vec<String> {
        list_problems(&self.project.content)
    }

    /// Returns everything in the file as `{ nodes, links }`, where links are the references between nodes.
    ///
    /// Nodes are `{ kind, name, description, details, colors, id, part, object }`. The `kind` is `build` for the first
    /// one, or `object`, `colors`, `image`, `slices`, `toolpath`, `file` or `missing`. `object` is the position in
    /// `objects`. Links are `{ source, user, role, count, places, isCircular }`, where `source` and `user` are the
    /// positions of the nodes. `places` are the first ones as `{ position, isTurnedOrScaled }`.
    pub fn graph(&self) -> js_sys::Object {
        let graph = Graph::new(&self.project.content);
        let texts =
            |values: Vec<String>| js_sys::Array::from_iter(values.iter().map(JsValue::from));
        let nodes = graph.nodes.into_iter().map(|node| {
            let kind = match node.kind {
                GraphNodeKind::Build => "build",
                GraphNodeKind::Object => "object",
                GraphNodeKind::Colors => "colors",
                GraphNodeKind::Image => "image",
                GraphNodeKind::Slices => "slices",
                GraphNodeKind::Toolpath => "toolpath",
                GraphNodeKind::File => "file",
                GraphNodeKind::Missing => "missing",
            };
            let details = node.details.into_iter();
            let details = details.map(|(name, value)| texts(vec![name, value]));
            js_object([
                ("kind", kind.into()),
                ("name", node.name.into()),
                ("description", node.description.into()),
                ("details", js_sys::Array::from_iter(details).into()),
                (
                    "colors",
                    texts(node.colors.iter().map(Color::to_hex).collect()).into(),
                ),
                ("id", node.id.into()),
                ("part", node.part.as_ref().map(ToString::to_string).into()),
                ("object", node.object.map(|index| index as u32).into()),
            ])
        });
        let nodes = js_sys::Array::from_iter(nodes);
        let links = graph.links.into_iter().map(|link| {
            let places = link.places.iter().map(|place| {
                let position = js_sys::Float64Array::from(place.position.as_slice());
                js_object([
                    ("position", position.into()),
                    ("isTurnedOrScaled", place.is_turned_or_scaled.into()),
                ])
            });
            js_object([
                ("source", (link.source as u32).into()),
                ("user", (link.user as u32).into()),
                ("role", link.role.into()),
                ("count", (link.count as u32).into()),
                ("places", js_sys::Array::from_iter(places).into()),
                ("isCircular", link.is_circular.into()),
            ])
        });
        let links = js_sys::Array::from_iter(links);
        js_object([("nodes", nodes.into()), ("links", links.into())])
    }

    /// Returns what can be changed about a node of the graph as `{ fields, groupCount }`, for up to `count` groups of
    /// fields from `first`. `part` and `id` are those of the node.
    ///
    /// Fields are `{ group, label, kind, value, part, id, key }`. The `kind` is `text`, `type`, `operation`, `number`,
    /// `color`, `position`, `rotation`, `length`, `channel`, `tiling` or `filter`. `part`, `id` and `key` are for `set`.
    pub fn fields(
        &self,
        part: Option<String>,
        id: Option<u32>,
        first: usize,
        count: usize,
    ) -> Result<js_sys::Object, JsValue> {
        let key = field_key(part, id, String::new())?;
        let page = FieldPage::new(&self.project.content, key.part.as_ref(), id, first, count);
        let fields = page.fields.into_iter().map(|field| {
            let kind = match field.kind {
                FieldKind::Text => "text",
                FieldKind::ObjectType => "type",
                FieldKind::Operation => "operation",
                FieldKind::ColorNumber => "number",
                FieldKind::Color => "color",
                FieldKind::Position => "position",
                FieldKind::Rotation => "rotation",
                FieldKind::Length => "length",
                FieldKind::Channel => "channel",
                FieldKind::TileStyle => "tiling",
                FieldKind::Filter => "filter",
            };
            let part = field.key.part.as_ref().map(ToString::to_string);
            js_object([
                ("group", field.group.into()),
                ("label", field.label.into()),
                ("kind", kind.into()),
                ("value", field.value.into()),
                ("part", part.into()),
                ("id", field.key.id.into()),
                ("key", field.key.name.into()),
            ])
        });
        let fields = js_sys::Array::from_iter(fields);
        Ok(js_object([
            ("fields", fields.into()),
            ("groupCount", (page.group_count as u32).into()),
        ]))
    }

    /// Changes a value. Fails without changing anything if the new one is not valid. What was prepared before does
    /// not change.
    pub fn set(
        &mut self,
        part: Option<String>,
        id: Option<u32>,
        key: String,
        value: String,
    ) -> Result<(), JsValue> {
        let key = field_key(part, id, key)?;
        self.apply(Change::Set { key, value }, "")?;
        Ok(())
    }

    /// Changes several values of the same node together, like `set`.
    #[wasm_bindgen(js_name = setAll)]
    pub fn set_all(
        &mut self,
        part: Option<String>,
        id: Option<u32>,
        keys: Vec<String>,
        values: Vec<String>,
    ) -> Result<(), JsValue> {
        let keys = keys
            .into_iter()
            .map(|key| field_key(part.clone(), id, key))
            .collect::<Result<Vec<_>, _>>()?;
        self.apply(Change::SetAll(keys.into_iter().zip(values).collect()), "")?;
        Ok(())
    }

    /// Lets a node use another one, such as an assembly an object, or a mesh colors. Nodes are named by their `part`
    /// and `id`. `uuid` is for what is new, and only used in files that have them.
    pub fn connect(
        &mut self,
        source_part: Option<String>,
        source_id: Option<u32>,
        user_part: Option<String>,
        user_id: Option<u32>,
        uuid: &str,
    ) -> Result<(), JsValue> {
        let source = node_key(source_part, source_id)?;
        let user = node_key(user_part, user_id)?;
        self.apply(Change::Connect { source, user }, uuid)?;
        Ok(())
    }

    /// Lets a node use a new one instead of `source`, in all places with the `role`.
    #[allow(clippy::too_many_arguments)]
    pub fn reconnect(
        &mut self,
        source_part: Option<String>,
        source_id: Option<u32>,
        user_part: Option<String>,
        user_id: Option<u32>,
        role: String,
        new_part: Option<String>,
        new_id: Option<u32>,
    ) -> Result<(), JsValue> {
        let link = LinkKey {
            source: node_key(source_part, source_id)?,
            user: node_key(user_part, user_id)?,
            role,
        };
        let source = node_key(new_part, new_id)?;
        self.apply(Change::Reconnect { link, source }, "")?;
        Ok(())
    }

    /// Removes a link, with all places that have its `role`.
    pub fn disconnect(
        &mut self,
        source_part: Option<String>,
        source_id: Option<u32>,
        user_part: Option<String>,
        user_id: Option<u32>,
        role: String,
    ) -> Result<(), JsValue> {
        let link = LinkKey {
            source: node_key(source_part, source_id)?,
            user: node_key(user_part, user_id)?,
            role,
        };
        self.apply(Change::Disconnect(link), "")?;
        Ok(())
    }

    /// Sets how many places a link to the build or an assembly stands for. New ones are placed next to all others.
    #[allow(clippy::too_many_arguments)]
    #[wasm_bindgen(js_name = setCount)]
    pub fn set_count(
        &mut self,
        source_part: Option<String>,
        source_id: Option<u32>,
        user_part: Option<String>,
        user_id: Option<u32>,
        role: String,
        count: usize,
        uuid: &str,
    ) -> Result<(), JsValue> {
        let link = LinkKey {
            source: node_key(source_part, source_id)?,
            user: node_key(user_part, user_id)?,
            role,
        };
        self.apply(Change::SetCount { link, count }, uuid)?;
        Ok(())
    }

    /// Removes items of the build by their positions there.
    #[wasm_bindgen(js_name = removeItems)]
    pub fn remove_items(&mut self, items: Vec<usize>) -> Result<(), JsValue> {
        self.apply(Change::RemoveItems(items), "")?;
        Ok(())
    }

    /// Copies items of the build together, next to all others. The copies are the last items then.
    #[wasm_bindgen(js_name = copyItems)]
    pub fn copy_items(&mut self, items: Vec<usize>, uuid: &str) -> Result<(), JsValue> {
        self.apply(Change::CopyItems(items), uuid)?;
        Ok(())
    }

    /// Replaces items of the build, by their positions there, with a boolean shape of their objects, which is the last
    /// item then. The `operation` is `union`, `difference` or `intersection`. Only the base can be a boolean shape or have
    /// a displacement.
    #[wasm_bindgen(js_name = combineItems)]
    pub fn combine_items(
        &mut self,
        base: usize,
        operands: Vec<usize>,
        operation: &str,
        uuid: &str,
    ) -> Result<(), JsValue> {
        let operation = operation_from_text(operation)
            .ok_or_else(|| JsValue::from_str("there is no such operation"))?;
        let change = Change::Combine {
            base,
            operands,
            operation,
        };
        self.apply(change, uuid)?;
        Ok(())
    }

    /// Returns the objects of another 3MF file as `{ name, isInBuild }`, for `importObjects`.
    #[wasm_bindgen(js_name = listImport)]
    pub fn list_import(&self, file: Vec<u8>) -> Result<js_sys::Array, JsValue> {
        let source = read_package(file)?;
        let used: HashSet<_> = places(&source)
            .take_while(|place| place.owner.is_none())
            .map(|place| place.used)
            .collect();
        let objects = list_objects(&source).into_iter().map(|object| {
            let is_in_build = used.contains(&(object.part.clone(), object.id));
            js_object([
                ("name", object.to_string().into()),
                ("isInBuild", is_in_build.into()),
            ])
        });
        Ok(objects.collect())
    }

    /// Copies objects of another 3MF file with everything that they use, by their positions in `listImport`. With
    /// `addsItems`, they are also added to the build, as its last items. Returns the number of those. The file becomes a
    /// resource with this `name`, see `addResource`. Objects that were taken from it before are used again.
    #[wasm_bindgen(js_name = importObjects)]
    pub fn import_objects(
        &mut self,
        file: Vec<u8>,
        name: &str,
        objects: Vec<usize>,
        adds_items: bool,
        uuid: &str,
    ) -> Result<usize, JsValue> {
        let before = self.project.shared_resources();
        let id = self.project.add_resource(name, file)?;
        let items = match adds_items {
            true => ImportItems::AsInBuild,
            false => ImportItems::None,
        };
        match self.take(id, &objects, items, uuid) {
            Ok((undo, count, _)) => {
                self.finish(undo, before);
                Ok(count)
            }
            Err(error) => {
                self.project.restore_resources(before);
                Err(error)
            }
        }
    }

    /// Returns the files to take something from as `{ id, name, size, version, format, unit, files, copies, users }`. The `format`
    /// is `package`, `image`, `stl` or `obj`. `unit` is only there if the file does not tell it, and `files` are the names of
    /// others that it needs. The `copies` are those of its objects that are in the file, as `{ part, id, copy }`, where
    /// `copy` is the id in the root model. The `users` of an image are the textures and displacements with it, as
    /// `{ part, id }`.
    pub fn resources(&self) -> js_sys::Array {
        let resources = self.project.resources().iter().map(|resource| {
            let (format, users) = match resource.format {
                ResourceFormat::Package => ("package", Vec::new()),
                ResourceFormat::Stl => ("stl", Vec::new()),
                ResourceFormat::Obj => ("obj", Vec::new()),
                ResourceFormat::Image => {
                    ("image", image_users(&self.project.content, &resource.bytes))
                }
            };
            let users = users.into_iter().map(|user| {
                js_object([
                    ("part", user.part.as_ref().map(ToString::to_string).into()),
                    ("id", user.id.into()),
                ])
            });
            let files = resource.files.iter();
            let files = files.map(|file| JsValue::from(file.name.as_str()));
            let copies = resource.copies.iter().map(|copy| {
                js_object([
                    ("part", copy.part.as_ref().map(ToString::to_string).into()),
                    ("id", copy.id.into()),
                    ("copy", copy.copy.into()),
                ])
            });
            js_object([
                ("id", resource.id.into()),
                ("name", resource.name.as_str().into()),
                ("size", (resource.bytes.len() as f64).into()),
                // Another one for each version of the file
                (
                    "version",
                    (Arc::as_ptr(&resource.bytes) as usize as f64).into(),
                ),
                ("format", format.into()),
                ("unit", resource.unit.as_ref().map(unit_name).into()),
                ("files", js_sys::Array::from_iter(files).into()),
                ("users", js_sys::Array::from_iter(users).into()),
                ("copies", js_sys::Array::from_iter(copies).into()),
            ])
        });
        resources.collect()
    }

    /// Returns which files an OBJ file uses, by their names. `files` are names, each followed by the bytes of the file.
    #[wasm_bindgen(js_name = companionsOf)]
    pub fn companions_of(
        &self,
        file: Vec<u8>,
        files: js_sys::Array,
    ) -> Result<Vec<String>, JsValue> {
        Ok(list_companions(&file, &read_files(&files)?))
    }

    /// Adds a 3MF, STL or OBJ file to take objects from or a PNG or JPEG file, without using it yet. Fails if the same
    /// file is there already. STL and OBJ files need a `unit`, and OBJ files can use others, as in `companionsOf`. Returns
    /// what is missing, as texts for the user.
    #[wasm_bindgen(js_name = addResource)]
    pub fn add_resource(
        &mut self,
        file: Vec<u8>,
        name: &str,
        unit: Option<String>,
        files: js_sys::Array,
    ) -> Result<Vec<String>, JsValue> {
        let file = ResourceFile {
            bytes: file,
            unit: unit.as_deref().and_then(unit_with_name),
            files: read_files(&files)?,
        };
        let resource = ProjectResource::new(0, name, file.clone());
        let (package, notes) = match resource.format {
            ResourceFormat::Image => (None, Vec::new()),
            _ => {
                let (package, notes) = resource.read()?;
                (Some(Arc::new(package)), notes)
            }
        };
        if package.as_ref().is_some_and(|p| list_objects(p).is_empty()) {
            return Err(JsError::new("it has no objects").into());
        }
        let before = self.project.shared_resources();
        let id = self.project.add_resource(name, file)?;
        let resource = self.project.resource(id)?;
        if self.project.resources().len() == before.len() {
            let text = format!("it is there already, as {}", resource.name);
            return Err(JsError::new(&text).into());
        }
        if let Some(package) = package {
            let state = (resource.bytes.clone(), resource.unit.clone());
            self.opened = Some((state, package));
        }
        self.finish(Undo::default(), before);
        Ok(notes)
    }

    /// Returns what `replaceResource` would do, as `{ updated, unchanged, warnings }`. `updated` are the names of the
    /// objects or nodes with new data, and `unchanged` is how many objects are the same in both files.
    #[wasm_bindgen(js_name = checkReplacement)]
    pub fn check_replacement(
        &mut self,
        id: u32,
        file: Option<Vec<u8>>,
        name: &str,
        unit: Option<String>,
        files: js_sys::Array,
        uuid: &str,
    ) -> Result<js_sys::Object, JsValue> {
        let (replacement, before, mut notes) = self.replace(id, file, name, unit, &files, uuid)?;
        replacement.undo.apply(&mut self.project.content);
        self.project.restore_resources(before);
        notes.extend(replacement.warnings);
        let texts = |texts: Vec<String>| js_sys::Array::from_iter(texts.iter().map(JsValue::from));
        Ok(js_object([
            ("updated", texts(replacement.updated).into()),
            ("unchanged", replacement.unchanged.into()),
            ("warnings", texts(notes).into()),
        ]))
    }

    /// Replaces a resource with another version of its file, or only changes its `unit` without one. What was taken from
    /// it gets the new data wherever it is used.
    #[wasm_bindgen(js_name = replaceResource)]
    pub fn replace_resource(
        &mut self,
        id: u32,
        file: Option<Vec<u8>>,
        name: &str,
        unit: Option<String>,
        files: js_sys::Array,
        uuid: &str,
    ) -> Result<(), JsValue> {
        let (replacement, before, _) = self.replace(id, file, name, unit, &files, uuid)?;
        self.finish(replacement.undo, before);
        Ok(())
    }

    #[wasm_bindgen(js_name = renameResource)]
    pub fn rename_resource(&mut self, id: u32, name: &str) -> Result<(), JsValue> {
        let before = self.project.shared_resources();
        self.project.rename_resource(id, name)?;
        self.finish(Undo::default(), before);
        Ok(())
    }

    /// Removes a resource. Objects that were taken from it stay.
    #[wasm_bindgen(js_name = removeResource)]
    pub fn remove_resource(&mut self, id: u32) -> Result<(), JsValue> {
        let before = self.project.shared_resources();
        self.project.remove_resource(id)?;
        self.finish(Undo::default(), before);
        Ok(())
    }

    /// Returns the unchanged bytes of a resource, or of one of its other `files`.
    #[wasm_bindgen(js_name = resourceFile)]
    pub fn resource_file(&self, id: u32, file: Option<usize>) -> Result<Vec<u8>, JsValue> {
        let resource = self.project.resource(id)?;
        let Some(file) = file else {
            return Ok(resource.bytes.to_vec());
        };
        let file = resource.files.get(file);
        let file = file.ok_or_else(|| JsError::new("this file is not there"))?;
        Ok(file.bytes.to_vec())
    }

    /// Returns the objects of a resource as `{ name, kind, part, id }`, for `useResource`.
    #[wasm_bindgen(js_name = resourceObjects)]
    pub fn resource_objects(&mut self, id: u32) -> Result<js_sys::Array, JsValue> {
        let objects = list_objects(&*self.open_resource(id)?);
        let objects = objects.into_iter().map(|object| {
            js_object([
                (
                    "name",
                    object
                        .name
                        .unwrap_or_else(|| format!("Object {}", object.id))
                        .into(),
                ),
                ("kind", object.kind.to_string().into()),
                ("part", object.part.as_ref().map(ToString::to_string).into()),
                ("id", object.id.into()),
            ])
        });
        Ok(objects.collect())
    }

    /// Copies an object of a resource with everything that it uses, by its position in `resourceObjects`. If it was taken
    /// before, this is used again as it is now. With `addsItem`, the build gets an item of it, as its last one. Returns
    /// the id of the object in the root model.
    #[wasm_bindgen(js_name = useResource)]
    pub fn use_resource(
        &mut self,
        id: u32,
        object: usize,
        adds_item: bool,
        uuid: &str,
    ) -> Result<Option<u32>, JsValue> {
        let before = self.project.shared_resources();
        let items = match adds_item {
            true => ImportItems::One,
            false => ImportItems::None,
        };
        let (undo, _, ids) = self.take(id, &[object], items, uuid)?;
        self.finish(undo, before);
        Ok(ids.first().copied())
    }

    /// Removes the single place that a field with this `key` belongs to.
    #[wasm_bindgen(js_name = removePlace)]
    pub fn remove_place(
        &mut self,
        part: Option<String>,
        id: Option<u32>,
        key: String,
    ) -> Result<(), JsValue> {
        self.apply(Change::RemovePlace(field_key(part, id, key)?), "")?;
        Ok(())
    }

    /// Adds a `material`, `assembly` or `boolean` shape, and returns its id. The last two start with the object that is
    /// named by `part` and `id`. A material only needs the `part`.
    pub fn create(
        &mut self,
        kind: &str,
        part: Option<String>,
        id: Option<u32>,
        uuid: &str,
    ) -> Result<Option<u32>, JsValue> {
        let node = match kind {
            "material" => NewNode::Material,
            "colors" => NewNode::Colors,
            "assembly" => NewNode::Assembly,
            _ => NewNode::BooleanShape,
        };
        let from = node_key(part, id)?;
        let created = self.apply(Change::Create { node, from }, uuid)?;
        Ok(created.and_then(|node| node.id))
    }

    /// Uses an image of the resources in the displacement or texture with this `part` and `id`. Without an `id`, it
    /// becomes a new texture, whose id is returned.
    #[wasm_bindgen(js_name = useImage)]
    pub fn use_image(
        &mut self,
        resource: u32,
        part: Option<String>,
        id: Option<u32>,
    ) -> Result<Option<u32>, JsValue> {
        let image = self.project.resource(resource)?;
        let (name, bytes) = (image.name.clone(), image.bytes.to_vec());
        let change = match id {
            Some(_) => Change::ReplaceImage {
                node: node_key(part, id)?,
                name,
                bytes,
            },
            None => Change::AddTexture { name, bytes },
        };
        let created = self.apply(change, "")?;
        Ok(created.and_then(|node| node.id))
    }

    /// Lets a displacement or texture use another image, a PNG or JPEG file with this `name`.
    #[wasm_bindgen(js_name = replaceImage)]
    pub fn replace_image(
        &mut self,
        part: Option<String>,
        id: Option<u32>,
        name: String,
        bytes: Vec<u8>,
    ) -> Result<(), JsValue> {
        let node = node_key(part, id)?;
        self.apply(Change::ReplaceImage { node, name, bytes }, "")?;
        Ok(())
    }

    /// Deletes a node and all links to it.
    #[wasm_bindgen(js_name = deleteNode)]
    pub fn delete_node(&mut self, part: Option<String>, id: Option<u32>) -> Result<(), JsValue> {
        self.apply(Change::Delete(node_key(part, id)?), "")?;
        Ok(())
    }

    /// Takes the last change back that was not undone yet.
    pub fn undo(&mut self) {
        if let Some((undo, resources)) = self.undo.pop() {
            undo.apply(&mut self.project.content);
            self.project.restore_resources(resources);
            self.objects = list_objects(&self.project.content);
        }
    }

    /// Writes a project file with all changes, the imported files, and `settings` like those that `settings()` returns.
    #[wasm_bindgen(js_name = saveProject)]
    pub fn save_project(&mut self, settings: &str) -> Result<Vec<u8>, JsValue> {
        let settings = serde_json::from_str(settings);
        self.project.settings = settings.map_err(|error| Error::Project(error.to_string()))?;
        Ok(self.project.write()?)
    }

    /// Writes a 3MF file with all changes.
    pub fn save(&self) -> Result<Vec<u8>, JsValue> {
        Ok(save_package(&self.project.content)?)
    }

    /// Returns what the file loses when it is saved, as texts for the user.
    pub fn losses(&self) -> Vec<String> {
        list_losses(&self.project.content)
    }

    /// Prepares the final result: everything in the build, placed, clipped and with boolean operations done.
    pub fn build(&self) -> Result<js_sys::Object, JsValue> {
        Ok(content_object(Content::from_build_with(
            &self.project.content,
            &self.cache,
        )?))
    }

    /// Prepares the data of an object as it is stored: in its own coordinates, without clipping and with all
    /// parts of boolean shapes. `index` is its position in `objects`.
    pub fn object(&self, index: usize) -> Result<js_sys::Object, JsValue> {
        let object = self.objects.get(index).ok_or(Error::Empty)?;
        Ok(content_object(Content::from_object_with(
            &self.project.content,
            object,
            &self.cache,
        )?))
    }

    /// Prepares an object of a resource like `object` does, without adding it to the file. `index` is its position in
    /// `resourceObjects`.
    pub fn resource(&mut self, id: u32, index: usize) -> Result<js_sys::Object, JsValue> {
        let source = self.open_resource(id)?;
        let objects = list_objects(&source);
        let object = objects.get(index).ok_or(Error::Empty)?;
        let unit = self.project.content.root.unit.clone();
        let unit = unit.unwrap_or(Unit::Millimeter);
        Ok(content_object(Content::from_import_with(
            &source,
            object,
            unit,
            &self.cache,
        )?))
    }

    /// Prepares the slices of everything in the build. There is no tree for them, and nothing to select.
    pub fn slices(&self) -> Result<js_sys::Object, JsValue> {
        Ok(content_object(Content::from_slices(&self.project.content)?))
    }

    /// Prepares the toolpaths of the build. There is no tree for them, and nothing to select.
    pub fn toolpaths(&self) -> Result<js_sys::Object, JsValue> {
        Ok(content_object(Content::from_toolpaths(
            &self.project.content,
        )?))
    }
}

fn field_key(part: Option<String>, id: Option<u32>, name: String) -> Result<FieldKey, Error> {
    let part = part.map(PathResource::try_from).transpose();
    let part = part.map_err(|error| Error::InvalidEdit(error.to_string()))?;
    Ok(FieldKey { part, id, name })
}

/// Reads names that are each followed by the bytes of the file.
fn read_files(files: &js_sys::Array) -> Result<Vec<CompanionFile>, JsValue> {
    let entries = Vec::from_iter(files.iter());
    let files = entries.as_chunks().0.iter().map(|[name, bytes]| {
        let name = name.as_string();
        let name = name.ok_or_else(|| JsError::new("a file has no name"))?;
        let bytes = Arc::new(js_sys::Uint8Array::new(bytes).to_vec());
        Ok(CompanionFile { name, bytes })
    });
    files.collect()
}

fn read_package(file: Vec<u8>) -> Result<ThreemfPackage, JsValue> {
    if !file.starts_with(b"PK") {
        return Err(JsError::new("this is not a 3MF file").into());
    }
    if Project::is_project(&file) {
        return Err(JsError::new("this is a project. Export it as 3MF first").into());
    }
    Ok(ThreemfPackage::from_reader(Cursor::new(file), true).map_err(Error::Package)?)
}

fn node_key(part: Option<String>, id: Option<u32>) -> Result<NodeKey, Error> {
    let FieldKey { part, id, .. } = field_key(part, id, String::new())?;
    Ok(NodeKey { part, id })
}

fn content_object(content: Content) -> js_sys::Object {
    let problems = content.problems().iter().map(JsValue::from);
    let problems = js_sys::Array::from_iter(problems);
    let (description, words) = content.into_parts();
    js_object([
        (
            "description",
            js_sys::Uint8Array::from(&description[..]).into(),
        ),
        ("words", js_sys::Uint32Array::from(&words[..]).into()),
        ("problems", problems.into()),
    ])
}
