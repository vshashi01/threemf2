//! Keeps objects as their slices show them, and the build as its toolpaths were made for.
//!
//! Slices stand for a whole object, with everything in it. They stay flat only if it is not tilted. Toolpaths stand for
//! the whole build, with the place of everything in it.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};

use threemf2::model::domain::transform::Transform;
use threemf2::model::domain::types::{PathResource, ResourceId};
use threemf2::package::ThreemfPackage;

use crate::error::problem;
use crate::layers::has_slices;
use crate::places::{IDENTITY, Place, find_model, places};
use crate::transforms::{is_upright, to_dmat4};
use crate::{Error, FieldKey, Graph};

/// The model part and id of a resource.
type Key = (Option<PathResource>, ResourceId);

const HOW_TO_UNLINK: &str = "remove the link from the slices to it in the Nodes view first";

const LOCKED_BUILD: &str = "the build has toolpaths, which only fit what is in it now. To change it, remove the link from \
                            the toolpaths to the build in the Nodes view first";

/// Which objects slices and toolpaths show. All of it is empty if the file has none.
#[derive(Default)]
pub(crate) struct LayeredObjects {
    /// Those with slices of their own.
    sliced: Vec<Sliced>,
    /// Objects that bring slices to where they are used: those with slices and the assemblies of these. The value is the
    /// name of the one with slices.
    carriers: HashMap<Key, String>,
    names: HashMap<Key, String>,
    built: Option<Built>,
}

/// What the toolpaths of the build were made for.
struct Built {
    toolpath: ResourceId,
    contents: HashSet<Key>,
}

struct Sliced {
    key: Key,
    name: String,
    /// What the slices are.
    stack: Key,
    /// Everything that the shape of the object is made of.
    contents: HashSet<Key>,
}

/// Returns true if a link brings a shape to what uses it.
fn is_shape(role: &str) -> bool {
    !matches!(
        role,
        "slices" | "colors" | "texture" | "materials" | "layer" | "image" | "toolpath"
    )
}

impl LayeredObjects {
    pub(crate) fn new(package: &ThreemfPackage) -> Self {
        let toolpath = package.root.build.toolpathid.get();
        if toolpath.is_none() && !has_slices(package) {
            return Self::default();
        }
        let graph = Graph::new(package);
        let key = |index: usize| {
            let node = &graph.nodes[index];
            Some((node.part.clone(), node.id?))
        };
        let mut inputs = HashMap::<_, Vec<_>>::new();
        let mut users = HashMap::<_, Vec<_>>::new();
        for link in graph.links.iter().filter(|link| is_shape(link.role)) {
            inputs.entry(link.user).or_default().push(link.source);
            if link.role == "component" {
                users.entry(link.source).or_default().push(link.user);
            }
        }

        // The build is the first node
        let built = toolpath.map(|toolpath| Built {
            toolpath,
            contents: reach(0, &inputs).into_iter().filter_map(key).collect(),
        });
        let mut found = Self {
            built,
            ..Self::default()
        };
        for link in graph.links.iter().filter(|link| link.role == "slices") {
            let (Some(stack), Some(user)) = (key(link.source), key(link.user)) else {
                continue;
            };
            let model = find_model(package, user.0.as_ref());
            // Slices can also refer to others
            let is_object = |model: &threemf2::model::domain::model::Model| {
                model.resources.object.iter().any(|o| o.id == user.1)
            };
            if !model.is_some_and(is_object) {
                continue;
            }
            let name = graph.nodes[link.user].name.clone();
            for index in reach(link.user, &users) {
                if let Some(key) = key(index) {
                    found.carriers.entry(key).or_insert_with(|| name.clone());
                }
            }
            found.carriers.insert(user.clone(), name.clone());
            found.sliced.push(Sliced {
                key: user,
                name,
                stack,
                contents: reach(link.user, &inputs)
                    .into_iter()
                    .filter_map(key)
                    .collect(),
            });
        }
        let indices = 0..graph.nodes.len();
        found.names = indices
            .filter_map(|index| Some((key(index)?, graph.nodes[index].name.clone())))
            .collect();
        found
    }

    /// Returns true if toolpaths keep a place from changing.
    pub(crate) fn is_built(&self, place: &Place) -> bool {
        self.built.as_ref().is_some_and(|built| {
            let owner = place.owner.map(|id| (place.part.clone(), id));
            owner.is_none_or(|owner| built.contents.contains(&owner))
        })
    }

    /// Returns true if toolpaths keep an object from being replaced.
    pub(crate) fn is_in_build(&self, object: &Key) -> bool {
        let mut built = self.built.iter();
        built.any(|built| built.contents.contains(object))
    }

    /// Returns the name of the object with slices if they keep a place of it from changing.
    pub(crate) fn locked_by(&self, place: &Place) -> Option<&str> {
        let owner = (place.part.clone(), place.owner?);
        self.showing(&owner).map(|sliced| sliced.name.as_str())
    }

    /// Returns the name of the object with slices if they keep a place from being tilted. The transforms in boolean
    /// shapes do not matter, as only the slices of the whole shape are used.
    pub(crate) fn upright_for(&self, place: &Place) -> Option<&str> {
        let is_placed = place.name.starts_with("item") || place.name.starts_with("component");
        let name = self.carriers.get(&place.used).filter(|_| is_placed);
        name.map(String::as_str)
    }

    /// Returns what has slices that show an object.
    fn showing(&self, object: &Key) -> Option<&Sliced> {
        let mut sliced = self.sliced.iter();
        sliced.find(|sliced| sliced.contents.contains(object))
    }

    /// Returns the name of an object with slices that an object is in, unless this is one of those to be `replaced`.
    pub(crate) fn container_of(&self, object: &Key, replaced: &HashSet<Key>) -> Option<&str> {
        let mut sliced = self.sliced.iter();
        let found = sliced
            .find(|sliced| sliced.contents.contains(object) && !replaced.contains(&sliced.key));
        found.map(|sliced| sliced.name.as_str())
    }
}

/// Returns a node and all that it leads to.
fn reach(from: usize, links: &HashMap<usize, Vec<usize>>) -> HashSet<usize> {
    let mut found = HashSet::from([from]);
    let mut open = vec![from];
    while let Some(index) = open.pop() {
        for other in links.get(&index).into_iter().flatten() {
            if found.insert(*other) {
                open.push(*other);
            }
        }
    }
    found
}

/// What slices depend on before a change, to check it afterwards.
pub(crate) struct LayerGuard {
    objects: LayeredObjects,
    /// The shape of each object with slices, in the same order.
    shapes: Vec<BTreeMap<String, String>>,
    /// All of the build, if it has toolpaths.
    build: BTreeMap<String, String>,
    /// What was tilted already. A file can have this, and its other objects can still be changed.
    tilted: HashSet<(Key, [u64; 5])>,
}

impl LayerGuard {
    pub(crate) fn new(package: &ThreemfPackage) -> Self {
        let objects = LayeredObjects::new(package);
        let shapes = objects.sliced.iter();
        let shapes = shapes.map(|sliced| describe(package, &sliced.contents));
        let build = objects.built.as_ref();
        Self {
            build: build.map_or_else(BTreeMap::new, |built| describe_build(package, built)),
            shapes: shapes.collect(),
            tilted: tilted(package, &objects).collect(),
            objects,
        }
    }

    /// Returns an error if slices do not match their objects anymore.
    pub(crate) fn check(&self, package: &ThreemfPackage) -> Result<(), Error> {
        let now = Self::new(package);
        let [before, after] = [self, &now].map(|guard| guard.objects.built.as_ref());
        if let (Some(before), Some(after)) = (before, after)
            && before.toolpath == after.toolpath
            && self.build != now.build
        {
            return problem(LOCKED_BUILD);
        }
        for (before, shape) in self.objects.sliced.iter().zip(&self.shapes) {
            let mut all = now.objects.sliced.iter().zip(&now.shapes);
            let same = all
                .find(|(sliced, _)| (&sliced.key, &sliced.stack) == (&before.key, &before.stack));
            if same.is_some_and(|(_, other)| other != shape) {
                let name = &before.name;
                return problem(format!(
                    "{name} has slices that show it as a whole, and they would not match anymore. To change what it is \
                     made of, {HOW_TO_UNLINK}"
                ));
            }
        }
        let new = tilted(package, &now.objects).find(|place| !self.tilted.contains(place));
        let Some((key, _)) = new else {
            return Ok(());
        };
        let name = now.objects.names.get(&key).cloned().unwrap_or_default();
        if !self.objects.carriers.contains_key(&key) {
            return problem(format!(
                "{name} is tilted or scaled in height where it is used, which slices do not fit"
            ));
        }
        let sliced = &now.objects.carriers[&key];
        let reason = match *sliced == name {
            true => format!("{name} has slices"),
            false => format!("{name} contains {sliced}, which has slices"),
        };
        problem(format!(
            "{reason}, so it can only be turned around Z. To tilt it, {HOW_TO_UNLINK}"
        ))
    }
}

/// Returns fields that have to be set before saving, as transforms of objects with slices need exact zeros and ones for
/// what would tilt or scale them in height. Calculating a turn around Z can leave others, such as -0.
pub(crate) fn exact_rotations(package: &ThreemfPackage) -> Vec<(FieldKey, String)> {
    const EXACT: [(usize, f64); 5] = [(2, 0.0), (5, 0.0), (6, 0.0), (7, 0.0), (8, 1.0)];
    let objects = LayeredObjects::new(package);
    let tilted: HashSet<_> = tilted(package, &objects).map(|(key, _)| key).collect();
    let mut fields = Vec::new();
    for place in places(package).filter(|place| objects.upright_for(place).is_some()) {
        let Some(Transform(values)) = place.transform else {
            continue;
        };
        let is_exact = EXACT
            .iter()
            .all(|(i, exact)| values[*i].to_bits() == exact.to_bits());
        if is_exact || tilted.contains(&place.used) {
            continue;
        }
        let mut values: [f64; 9] = std::array::from_fn(|i| values[i]);
        for (i, exact) in EXACT {
            values[i] = exact;
        }
        let key = FieldKey {
            part: place.part,
            id: place.owner,
            name: format!("{}.rotation", place.name),
        };
        fields.push((key, values.map(|value| value.to_string()).join(" ")));
    }
    fields
}

/// Returns the objects with slices that are tilted or scaled in height where they are used, and how.
fn tilted<'a>(
    package: &'a ThreemfPackage,
    objects: &'a LayeredObjects,
) -> impl Iterator<Item = (Key, [u64; 5])> + 'a {
    let is_empty = objects.sliced.is_empty();
    let places = (!is_empty).then(|| places(package)).into_iter().flatten();
    places
        .filter(|place| objects.upright_for(place).is_some())
        .filter_map(|place| {
            let transform = to_dmat4(place.transform);
            let height = transform.z_axis.z;
            let is_flat = is_upright(&transform) && (height - 1.0).abs() <= 1e-5;
            // Only what matters for the slices
            let [x, y, z] = [transform.x_axis, transform.y_axis, transform.z_axis];
            let tilt = [x.z, y.z, z.x, z.y, height].map(f64::to_bits);
            (!is_flat).then_some((place.used, tilt))
        })
}

/// Describes all that can be changed about the build, except for names and colors.
fn describe_build(package: &ThreemfPackage, built: &Built) -> BTreeMap<String, String> {
    let mut all = describe(package, &built.contents);
    for place in places(package).filter(|place| place.owner.is_none()) {
        let Transform(values) = place.transform.unwrap_or(&IDENTITY);
        all.insert(place.name, format!("{:?} {values:?}", place.used));
    }
    for (part, id) in &built.contents {
        let objects = find_model(package, part.as_ref()).map(|model| &model.resources.object);
        let object = objects.and_then(|objects| objects.iter().find(|object| object.id == *id));
        if let Some(object) = object {
            // Supports are not built like models
            let text = format!(
                "{:?} {:?} {:?}",
                object.objecttype,
                object.slicestackid.get(),
                object.slicepath
            );
            all.insert(format!("object {part:?} {id}"), text);
        }
    }
    all
}

/// Describes all that can be changed about the shape that some resources make up.
fn describe(package: &ThreemfPackage, contents: &HashSet<Key>) -> BTreeMap<String, String> {
    let name = |(part, id): &Key| {
        let part = part.as_ref().map(ToString::to_string);
        format!("{} {id}", part.unwrap_or_default())
    };
    let mut shape = BTreeMap::new();
    for place in places(package) {
        let Some(owner) = place.owner else {
            continue;
        };
        let owner = (place.part.clone(), owner);
        if contents.contains(&owner) {
            let Transform(values) = place.transform.unwrap_or(&IDENTITY);
            let used = format!("{} {values:?}", name(&place.used));
            shape.insert(format!("{} {}", name(&owner), place.name), used);
        }
    }
    for key in contents {
        let Some(model) = find_model(package, key.0.as_ref()) else {
            continue;
        };
        let (resources, id) = (&model.resources, key.1);
        let object = resources.object.iter().find(|object| object.id == id);
        let boolean = object.and_then(|object| object.get_boolean_shape_object());
        let group = resources.disp2dgroup.iter().find(|group| group.id == id);
        let image = resources.displacement2d.iter().find(|image| image.id == id);
        let text = if let Some(shape) = boolean {
            format!("{:?}", shape.operation)
        } else if let Some(group) = group {
            format!("{:?} {:?} {}", group.height, group.offset, group.dispid)
        } else if let Some(image) = image {
            let mut hasher = DefaultHasher::new();
            package.unknown_parts.get(&image.path).hash(&mut hasher);
            format!(
                "{:?} {:?} {:?} {:?} {}",
                image.channel,
                image.tilestyleu,
                image.tilestylev,
                image.filter,
                hasher.finish()
            )
        } else {
            String::new()
        };
        shape.insert(name(key), text);
    }
    shape
}
