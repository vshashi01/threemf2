//! Replaces what was taken from a file with what is in a newer version of it.

use std::collections::{HashMap, HashSet};

use threemf2::model::domain::model::Unit;
use threemf2::model::domain::object::{Object, ObjectKind, ObjectType};
use threemf2::model::domain::types::{PathResource, ResourceId};
use threemf2::package::ThreemfPackage;
use threemf2_thumbnail::parts::Texture;

use crate::copies::object_size;
use crate::editor::{Editor, undo_failed};
use crate::error::problem;
use crate::images::new_texture;
use crate::import::import;
use crate::layer_rules::{LayerGuard, LayeredObjects};
use crate::mesh_file::file_stem;
use crate::places::find_model;
use crate::{
    Error, Graph, ImportItems, NodeKey, ObjectCopy, ObjectInfo, Undo, empty_package,
    import_objects, list_objects,
};

/// What happened when a resource was replaced.
pub struct Replacement {
    /// How to undo it, except for the resource itself.
    pub undo: Undo,
    /// The names of everything that has new data.
    pub updated: Vec<String>,
    /// How many of the used objects are the same in both files. They keep all changes that were made to them.
    pub unchanged: usize,
    /// What the user may not expect, such as objects that are missing in the new file.
    pub warnings: Vec<String>,
    /// The objects of the new file that are in the package.
    pub copies: Vec<ObjectCopy>,
}

/// How much larger or smaller an object can get without a warning.
const SIZE_CHANGE: f64 = 2.0;

/// An object that was taken from the old file, and is in the new one as well.
struct Pair {
    old: ObjectCopy,
    /// Where it is in the new file, with the same copy.
    new: ObjectCopy,
    name: String,
    /// Nothing of it has to be replaced.
    is_same: bool,
    /// The old and the new object, until they are compared with the one in the package.
    closures: Option<(Result<Closure, Error>, Result<Closure, Error>)>,
    edit: Edit,
}

/// What the user has changed since an object was taken from a file.
#[derive(Default)]
struct Edit {
    /// Keeps what does not depend on the shape.
    keeps: Vec<fn(&Object, &mut Object)>,
    is_lost: bool,
}

/// Replaces the `copies` of objects. `files` are the packages of the old and the new file with their names. Large changes
/// of sizes are only told if `checks_size` is set, as they are meant if the user changes the unit.
pub(crate) fn replace_objects(
    package: &mut ThreemfPackage,
    files: [(&ThreemfPackage, &str); 2],
    copies: &[ObjectCopy],
    checks_size: bool,
    uuid: &str,
) -> Result<Replacement, Error> {
    let mut editor = Editor {
        package,
        undo: Vec::new(),
        uuid,
    };
    match replace(&mut editor, files, copies, checks_size) {
        Ok(replacement) => Ok(Replacement {
            undo: Undo(editor.undo),
            ..replacement
        }),
        Err(error) => undo_failed(editor, error),
    }
}

fn replace(
    editor: &mut Editor,
    [(source, old_name), (new_source, new_name)]: [(&ThreemfPackage, &str); 2],
    copies: &[ObjectCopy],
    checks_size: bool,
) -> Result<Replacement, Error> {
    let (old, new) = (list_objects(source), list_objects(new_source));
    if new.is_empty() {
        return problem("it has no objects");
    }
    let matches = match_objects(&old, &new, [old_name, new_name].map(file_stem));
    let before = Graph::new(editor.package);
    let names: HashMap<ResourceId, String> = list_objects(editor.package)
        .into_iter()
        .filter(|object| object.part.is_none())
        .map(|object| (object.id, object_name(&object)))
        .collect();
    let name = |copy: &ObjectCopy| names.get(&copy.copy).cloned().unwrap_or_default();

    let mut warnings = Vec::new();
    let mut pairs = Vec::new();
    let mut missing = Vec::new();
    for copy in copies {
        let mut all = old.iter().zip(&matches);
        let found = all.find(|(object, _)| (&object.part, object.id) == (&copy.part, copy.id));
        let Some((_, Some(index))) = found else {
            missing.push(copy);
            continue;
        };
        let other = ObjectCopy {
            part: new[*index].part.clone(),
            id: new[*index].id,
            copy: copy.copy,
        };
        pairs.push(Pair {
            old: copy.clone(),
            new: other,
            name: name(copy),
            is_same: false,
            closures: None,
            edit: Edit::default(),
        });
    }

    let unit = editor.package.root.unit.clone();
    let unit = unit.unwrap_or(Unit::Millimeter);
    for pair in &mut pairs {
        let old = Closure::new(source, &pair.old.part, pair.old.id, &unit);
        let new = Closure::new(new_source, &pair.new.part, pair.new.id, &unit);
        pair.is_same = matches!((&old, &new), (Ok(old), Ok(new)) if old.equals(new));
        pair.closures = (!pair.is_same).then_some((old, new));
    }

    // Slices of something around an object would not match a new version of it
    let slices = LayeredObjects::new(editor.package);
    let changed = pairs.iter().filter(|pair| !pair.is_same);
    let replaced = changed.map(|pair| (None, pair.old.copy)).collect();
    pairs.retain(|pair| {
        if !pair.is_same && slices.is_in_build(&(None, pair.old.copy)) {
            warnings.push(format!(
                "{} stays as it is, because the build has toolpaths, which would not match anymore. Remove their link to \
                 the build first to replace it",
                pair.name
            ));
            return false;
        }
        let container = slices.container_of(&(None, pair.old.copy), &replaced);
        let Some(container) = container.filter(|_| !pair.is_same) else {
            return true;
        };
        warnings.push(format!(
            "{} stays as it is, because {container} contains it and has slices, which would not match anymore. Remove \
             their link first to replace it",
            pair.name
        ));
        false
    });

    // Those that do not fit stay as they are, which can be a reason for others that they use
    let users = |id: ResourceId, pairs: &[Pair]| -> Vec<(&'static str, String)> {
        let links = before.links.iter().filter(|link| {
            let source = &before.nodes[link.source];
            let user = &before.nodes[link.user];
            source.part.is_none()
                && source.id == Some(id)
                && !(user.part.is_none() && pairs.iter().any(|p| Some(p.old.copy) == user.id))
        });
        links
            .map(|link| (link.role, before.nodes[link.user].name.clone()))
            .collect()
    };
    loop {
        let misfit = pairs.iter().enumerate().find_map(|(i, pair)| {
            let object = find_object(new_source, &pair.new)?;
            let mut users = users(pair.old.copy, &pairs).into_iter();
            users.find_map(|(role, user)| Some((i, misfit(object, role)?, user)))
        });
        let Some((index, reason, user)) = misfit else {
            break;
        };
        let pair = pairs.remove(index);
        warnings.push(format!(
            "{} stays as it is, because {user} uses it. The new one {reason}",
            pair.name
        ));
    }
    for copy in missing {
        // Without others, it is removed if nothing needs it anymore
        let is_part = before.links.iter().any(|link| {
            let source = &before.nodes[link.source];
            source.part.is_none() && source.id == Some(copy.copy)
        });
        if !is_part || !users(copy.copy, &pairs).is_empty() {
            warnings.push(format!(
                "{} is not in the new file. It stays as it is, without a link to the file",
                name(copy)
            ));
        }
    }

    let mut kept_sizes = Vec::new();
    for pair in &mut pairs {
        let Some((old, new)) = pair.closures.take() else {
            continue;
        };
        let current = Closure::new(editor.package, &None, pair.old.copy, &unit);
        pair.edit = match (old, new, current) {
            (Ok(old), Ok(new), Ok(current)) => Edit::find(old, &new, current),
            _ => Edit {
                is_lost: true,
                ..Default::default()
            },
        };
        if pair.edit.is_lost {
            warnings.push(format!(
                "You have changed {}. Its new version does not have these changes",
                pair.name
            ));
        }
        let node = node(pair.old.copy);
        if let (Some(size), Some(object)) = (
            object_size(editor.package, &node),
            find_object(editor.package, &copy_of(pair.old.copy)),
        ) {
            kept_sizes.push((pair.old.copy, size, object.clone()));
        }
    }

    let known = Vec::from_iter(pairs.iter().map(|pair| pair.new.clone()));
    let changed = pairs.iter().filter(|pair| !pair.is_same);
    let replaced = Vec::from_iter(changed.clone().map(|pair| pair.new.clone()));
    // What only these have used is not needed anymore
    let mut unused = HashSet::new();
    let mut open = Vec::from_iter(
        changed
            .clone()
            .filter(|pair| !pair.edit.is_lost)
            .map(|pair| pair.old.copy),
    );
    while let Some(id) = open.pop() {
        for link in &before.links {
            let (user, source) = (&before.nodes[link.user], &before.nodes[link.source]);
            let (None, Some(used)) = (&source.part, source.id) else {
                continue;
            };
            let is_wanted = known.iter().any(|copy| copy.copy == used);
            if (&user.part, user.id) == (&None, Some(id)) && !is_wanted && unused.insert(used) {
                open.push(used);
            }
        }
    }

    let mut copies = known.clone();
    if !replaced.is_empty() {
        let none = ImportItems::None;
        (_, copies) = import(editor, new_source, &[], &known, &replaced, none)?;
    }
    for pair in pairs.iter().filter(|pair| !pair.is_same) {
        let Some((id, size, old)) = kept_sizes.iter().find(|(id, ..)| *id == pair.old.copy) else {
            continue;
        };
        let mut objects = editor.package.root.resources.object.iter_mut();
        // Undoing it sets the whole object back
        if let Some(object) = objects.find(|object| object.id == *id) {
            for keep in &pair.edit.keeps {
                keep(old, object);
            }
        }
        // Once for everything that is in it
        if users(*id, &pairs).is_empty() && before_users(&before, *id) {
            continue;
        }
        let largest = |size: [f64; 3]| size.into_iter().fold(0.0, f64::max);
        let new = object_size(editor.package, &node(*id)).map_or(0.0, largest);
        let change = new / largest(*size);
        if checks_size && change.is_finite() && !(1.0 / SIZE_CHANGE..=SIZE_CHANGE).contains(&change)
        {
            let (factor, word) = match change < 1.0 {
                true => (1.0 / change, "smaller"),
                false => (change, "larger"),
            };
            let factor = match factor.is_finite() {
                true => format!("about {} times ", (factor * 10.0).round() / 10.0),
                false => "much ".into(),
            };
            warnings.push(format!(
                "{} gets {factor}{word}. The file may use another unit",
                pair.name
            ));
        }
    }
    let mut graph = Graph::new(editor.package);
    if graph.links.iter().any(|link| link.is_circular)
        && !before.links.iter().any(|link| link.is_circular)
    {
        return problem("an object would contain itself, because of changes that you have made");
    }
    loop {
        let is_used = |id| {
            let mut links = graph.links.iter().map(|link| &graph.nodes[link.source]);
            links.any(|source| source.part.is_none() && source.id == Some(id))
        };
        let free = Vec::from_iter(unused.iter().copied().filter(|id| !is_used(*id)));
        if free.is_empty() {
            break;
        }
        for id in free {
            unused.remove(&id);
            editor.take_node(&None, id)?;
        }
        graph = Graph::new(editor.package);
    }

    let changed = pairs.iter().filter(|pair| !pair.is_same);
    Ok(Replacement {
        undo: Undo::default(),
        updated: changed.map(|pair| pair.name.clone()).collect(),
        unchanged: pairs.iter().filter(|pair| pair.is_same).count(),
        warnings,
        copies,
    })
}

fn node(id: ResourceId) -> NodeKey {
    NodeKey {
        part: None,
        id: Some(id),
    }
}

fn copy_of(id: ResourceId) -> ObjectCopy {
    ObjectCopy {
        part: None,
        id,
        copy: id,
    }
}

fn before_users(graph: &Graph, id: ResourceId) -> bool {
    graph.links.iter().any(|link| {
        let source = &graph.nodes[link.source];
        source.part.is_none() && source.id == Some(id)
    })
}

fn object_name(object: &ObjectInfo) -> String {
    let name = object.name.clone();
    name.unwrap_or_else(|| format!("Object {}", object.id))
}

fn find_object<'a>(package: &'a ThreemfPackage, copy: &ObjectCopy) -> Option<&'a Object> {
    let model = find_model(package, copy.part.as_ref())?;
    let mut objects = model.resources.object.iter();
    objects.find(|object| object.id == copy.id)
}

/// Finds the objects of the old file in the new one. Other programs can give them other ids with each export, so names
/// come first.
///
/// `stems` are the names of the files without extensions. Objects can have these instead of their own.
fn match_objects(old: &[ObjectInfo], new: &[ObjectInfo], stems: [&str; 2]) -> Vec<Option<usize>> {
    let mut matches = vec![None; old.len()];
    let mut taken = HashSet::new();
    let mut find = |is_it: &dyn Fn(&ObjectInfo, &ObjectInfo) -> bool| {
        for (i, object) in old.iter().enumerate() {
            let left = new.iter().enumerate();
            let mut left = left.filter(|(j, other)| !taken.contains(j) && is_it(object, other));
            let first = left.next();
            let is_single = left.next().is_none();
            drop(left);
            let mut same = old.iter().zip(&matches).enumerate();
            let is_clear = !same.any(|(j, (other, found))| {
                j != i && found.is_none() && first.is_some_and(|(_, new)| is_it(other, new))
            });
            if let (None, Some((j, _)), true, true) = (matches[i], first, is_single, is_clear) {
                matches[i] = Some(j);
                taken.insert(j);
            }
        }
    };
    let is_named = |a: &ObjectInfo, b: &ObjectInfo| a.name == b.name;
    let is_there = |a: &ObjectInfo, b: &ObjectInfo| (&a.part, a.id) == (&b.part, b.id);
    find(&|a, b| is_named(a, b) && is_there(a, b) && a.kind == b.kind);
    find(&|a, b| a.name.is_some() && is_named(a, b) && a.kind == b.kind);
    find(&|a, b| a.name.is_some() && is_named(a, b));
    find(&|a, b| is_named(a, b) && a.kind == b.kind);
    let has_stem = |object: &ObjectInfo, stem| object.name.as_deref() == Some(stem);
    find(&|a, b| has_stem(a, stems[0]) && has_stem(b, stems[1]) && a.kind == b.kind);
    // A single object can have the name of its file, which is often another one for each version
    if old.len() == 1 && new.len() == 1 {
        matches[0] = Some(0);
    }
    matches
}

/// Returns why an object cannot be used for something, or `None` if it can.
fn misfit(object: &Object, role: &str) -> Option<&'static str> {
    let is_model = object
        .objecttype
        .is_none_or(|kind| kind == ObjectType::Model);
    let is_mesh = matches!(object.kind, Some(ObjectKind::Mesh(_)));
    let is_displaced = matches!(object.kind, Some(ObjectKind::DisplacementMesh(_)));
    let is_boolean = matches!(object.kind, Some(ObjectKind::BooleanShape(_)));
    match role {
        "item" if object.objecttype == Some(ObjectType::Other) => {
            Some("has the type \"other\", which cannot be in the build")
        }
        "operand" | "clipping mesh" | "representation mesh" if !is_mesh => Some("is not a mesh"),
        "base" if !(is_mesh || is_displaced || is_boolean) => {
            Some("is neither a mesh nor a boolean shape")
        }
        "base" | "operand" if !is_model => Some("is a support or other helper"),
        _ => None,
    }
}

/// An object with everything that it uses, numbered in the same way for the same content.
struct Closure(ThreemfPackage);

impl Closure {
    fn new(
        source: &ThreemfPackage,
        part: &Option<PathResource>,
        id: ResourceId,
        unit: &Unit,
    ) -> Result<Self, Error> {
        let key = NodeKey {
            part: part.clone(),
            id: Some(id),
        };
        let mut package = empty_package(unit.clone())?;
        import_objects(&mut package, source, &[key], &[], ImportItems::None, "")?;
        for object in &mut package.root.resources.object {
            object.uuid = None;
            if let Some(ObjectKind::Components(components)) = &mut object.kind {
                let components = components.component.iter_mut();
                components.for_each(|component| component.uuid = None);
            }
        }
        Ok(Self(package))
    }

    fn object(&self) -> Option<&Object> {
        self.0.root.resources.object.first()
    }

    fn equals(&self, other: &Self) -> bool {
        self.0.root.resources.object == other.0.root.resources.object && self.has_same_rest(other)
    }

    /// Compares everything except objects.
    fn has_same_rest(&self, other: &Self) -> bool {
        let [a, b] = [self, other].map(|closure| &closure.0.root.resources);
        // The paths can be others
        let textures = |closure: &Self| {
            let textures = closure.0.root.resources.texture2d.iter().cloned();
            let textures = textures.map(|t| {
                let bytes = closure.0.unknown_parts.get(&t.path).cloned();
                (t.id, t.tilestyleu, t.tilestylev, t.filter, bytes)
            });
            Vec::from_iter(textures)
        };
        let displacements = |closure: &Self| {
            let images = closure.0.root.resources.displacement2d.iter().cloned();
            let images = images.map(|i| {
                let bytes = closure.0.unknown_parts.get(&i.path).cloned();
                (i.id, i.channel, i.tilestyleu, i.tilestylev, i.filter, bytes)
            });
            Vec::from_iter(images)
        };
        a.basematerials == b.basematerials
            && a.colorgroup == b.colorgroup
            && a.texture2dgroup == b.texture2dgroup
            && a.compositematerials == b.compositematerials
            && a.multiproperties == b.multiproperties
            && a.slicestack == b.slicestack
            && a.disp2dgroup == b.disp2dgroup
            && a.normvectorgroup == b.normvectorgroup
            && textures(self) == textures(other)
            && displacements(self) == displacements(other)
    }

    fn has_colors(&self) -> bool {
        let resources = &self.0.root.resources;
        !(resources.basematerials.is_empty()
            && resources.colorgroup.is_empty()
            && resources.texture2dgroup.is_empty()
            && resources.compositematerials.is_empty()
            && resources.multiproperties.is_empty())
    }
}

impl Edit {
    fn find(old: Closure, new: &Closure, mut current: Closure) -> Self {
        let mut edit = Self::default();
        let Some(before) = old.object() else {
            return edit;
        };
        let lost = Self {
            is_lost: true,
            ..Default::default()
        };
        // Colors that were given to an object without any. They are still there if the shape is another one
        let keeps_colors = !old.has_colors() && !new.has_colors() && current.has_colors();
        let Some(now) = current.0.root.resources.object.first_mut() else {
            return lost;
        };
        macro_rules! keep {
            ($($field:ident),+) => {
                $(if now.$field != before.$field {
                    edit.keeps.push(|old, new| new.$field = old.$field.clone());
                    now.$field = before.$field.clone();
                })+
            };
        }
        keep!(name, partnumber, objecttype);
        if keeps_colors {
            keep!(pid, pindex);
        }
        let is_mesh = matches!(
            now.kind,
            Some(ObjectKind::Mesh(_) | ObjectKind::DisplacementMesh(_))
        );
        // Others only use objects, which are compared on their own
        edit.is_lost = now != before || (is_mesh && !keeps_colors && !current.has_same_rest(&old));
        edit
    }
}

// ---- Images

/// Returns the textures and displacements that use an image file with these bytes.
pub(crate) fn image_users(package: &ThreemfPackage, bytes: &[u8]) -> Vec<NodeKey> {
    let models = std::iter::once((None, &package.root));
    let models = models.chain((package.sub_models.iter()).map(|(path, model)| (Some(path), model)));
    let mut users = Vec::new();
    for (part, model) in models {
        let textures = model.resources.texture2d.iter().map(|t| (t.id, &t.path));
        let displacements = model.resources.displacement2d.iter();
        let images = textures.chain(displacements.map(|image| (image.id, &image.path)));
        let same = images.filter(|(_, path)| {
            let file = package.unknown_parts.get(path);
            file.is_some_and(|file| file == bytes)
        });
        users.extend(same.map(|(id, _)| NodeKey {
            part: part.cloned(),
            id: Some(id),
        }));
    }
    users.sort_by_key(|node| (node.part.as_ref().map(ToString::to_string), node.id));
    users
}

pub(crate) fn replace_images(
    package: &mut ThreemfPackage,
    old: &[u8],
    name: &str,
    new: &[u8],
) -> Result<Replacement, Error> {
    let path = PathResource::try_from("/3D/Textures/image.png");
    let path = path.map_err(|error| Error::InvalidEdit(error.to_string()))?;
    let [before, after] = [old, new].map(|bytes| {
        let texture = Texture::new(&new_texture(0, path.clone()), bytes.to_vec());
        texture.levels().first().map(|image| image.dimensions())
    });
    let Some((width, height)) = after else {
        return problem("the image cannot be read. It may be damaged or too large");
    };
    let users = image_users(package, old);
    let mut warnings = Vec::new();
    if let Some((old_width, old_height)) = before.filter(|_| !users.is_empty()) {
        let change =
            f64::from(width) / f64::from(height) * f64::from(old_height) / f64::from(old_width);
        if !(0.99..1.01).contains(&change) {
            warnings.push(format!(
                "The new image has other proportions, {width} × {height} instead of {old_width} × {old_height} pixels, and \
                 looks stretched where it is used"
            ));
        }
    }
    let graph = Graph::new(package);
    let updated = users.iter().filter_map(|user| {
        let mut nodes = graph.nodes.iter();
        let node = nodes.find(|node| (&node.part, node.id) == (&user.part, user.id))?;
        Some(node.name.clone())
    });
    let updated = updated.collect();
    let slices = LayerGuard::new(package);
    let mut editor = Editor {
        package,
        undo: Vec::new(),
        uuid: "",
    };
    for user in &users {
        if let Err(error) = editor.replace_image(user, name, new) {
            return undo_failed(editor, error);
        }
    }
    if let Err(error) = slices.check(editor.package) {
        return undo_failed(editor, error);
    }
    Ok(Replacement {
        undo: Undo(editor.undo),
        updated,
        unchanged: 0,
        warnings,
        copies: Vec::new(),
    })
}
