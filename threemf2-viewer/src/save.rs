//! Writing a changed package as a new file.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::io::Cursor;

use threemf2::model::builder::ModelBuilder;
use threemf2::model::domain::model::{Model, Unit};
use threemf2::model::domain::object::ObjectKind;
use threemf2::model::domain::transform::Transform;
use threemf2::model::domain::types::PathResource;
use threemf2::package::ThreemfPackage;
use threemf2::package::builder::ThreemfPackageBuilder;
use threemf2::package::domain::content_types::{DefaultContentTypeEnum, DefaultContentTypes};

use crate::change::used_objects;
use crate::edit::set_field;
use crate::layer_rules::exact_rotations;
use crate::{Error, NodeKey};

/// Returns a package without objects and with an empty build.
pub fn empty_package(unit: Unit) -> Result<ThreemfPackage, Error> {
    let failed = |error: String| Error::Save(error);
    let mut model = ModelBuilder::new(unit, true);
    model.add_build(None).map_err(|e| failed(e.to_string()))?;
    let model = model.build().map_err(|e| failed(e.to_string()))?;
    let mut package = ThreemfPackageBuilder::new();
    package.set_root_model(model);
    package.build().map_err(|e| failed(e.to_string()))
}

/// Writes a package as a 3MF file. See [`list_losses`] for what is not in it.
pub fn save_package(package: &ThreemfPackage) -> Result<Vec<u8>, Error> {
    // Every part has a place of its own in the file, but only one relationship can write it
    let mut targets = HashSet::new();
    let mut has_repeated = false;
    for relationships in package.relationships.values() {
        let mut own = HashSet::new();
        for relationship in &relationships.relationships {
            let target = relationship.target.as_str_without_leading_slash();
            if !own.insert((target, &relationship.relationship_type)) {
                has_repeated = true;
            } else if !targets.insert(target) {
                return Err(Error::Save(format!(
                    "{} is used by several parts of the file, which cannot be written yet",
                    relationship.target
                )));
            }
        }
    }

    let types = missing_types(package);
    let rotations = exact_rotations(package);
    let changed;
    let has_order = std::iter::once((None, &package.root))
        .chain(package.sub_models.iter().map(|(p, m)| (Some(p.clone()), m)))
        .all(|(part, model)| object_order(package, &part, model).is_none());
    let package = if types.is_empty() && rotations.is_empty() && !has_repeated && has_order {
        package
    } else {
        let mut copy = package.clone();
        copy.content_types.defaults.extend(types);
        for (key, value) in rotations {
            set_field(&mut copy, &key, &value)?;
        }
        for relationships in copy.relationships.values_mut() {
            let mut own = HashSet::new();
            relationships
                .relationships
                .retain(|r| own.insert((r.target.clone(), r.relationship_type.clone())));
        }
        for part in std::iter::once(None).chain(package.sub_models.keys().cloned().map(Some)) {
            let model = match &part {
                None => &mut copy.root,
                Some(path) => copy.sub_models.get_mut(path).unwrap_or(&mut copy.root),
            };
            if let Some(order) = object_order(package, &part, model) {
                let objects = std::mem::take(&mut model.resources.object);
                let mut objects: Vec<_> = objects.into_iter().map(Some).collect();
                let ordered = order.into_iter().filter_map(|index| objects[index].take());
                model.resources.object = ordered.collect();
            }
        }
        changed = copy;
        &changed
    };
    let mut file = Cursor::new(Vec::new());
    package.write(&mut file)?;
    Ok(file.into_inner())
}

/// Returns what a file loses when it is written by [`save_package`], as texts for the user.
pub fn list_losses(package: &ThreemfPackage) -> Vec<String> {
    let mut losses = Vec::new();

    let mut namespaces = BTreeSet::new();
    for model in models(package) {
        let unwritten = model.unwritten_content();
        namespaces.extend(unwritten.namespaces().map(ToString::to_string));
    }
    let skipped = package.skipped_content.values();
    namespaces.extend(skipped.flat_map(|skipped| skipped.namespaces().map(ToString::to_string)));
    for namespace in namespaces {
        losses.push(match namespace.as_str() {
            "" => "Unknown values that name no extension are not kept".to_string(),
            namespace => format!("Unknown values of this extension are not kept: {namespace}"),
        });
    }

    let types = missing_types(package);
    let types = types
        .iter()
        .filter(|new| new.content_type == unknown_type());
    for new in types {
        losses.push(format!(
            "The type of files ending in .{} is not kept",
            new.extension
        ));
    }

    let rounded = models(package).flat_map(transforms).filter(|transform| {
        let mut values = transform.0.iter();
        values.any(|value| format!("{value:.6}").parse() != Ok(*value))
    });
    match rounded.count() {
        0 => {}
        1 => losses.push("1 position or rotation is rounded to 6 decimals".to_string()),
        count => losses.push(format!(
            "{count} positions or rotations are rounded to 6 decimals"
        )),
    }
    losses
}

/// Returns the indices of the objects so that each one comes after those that it uses, as 3MF requires. The others stay
/// where they are. Returns `None` if this is so already.
fn object_order(
    package: &ThreemfPackage,
    part: &Option<PathResource>,
    model: &Model,
) -> Option<Vec<usize>> {
    let objects = &model.resources.object;
    let mut indices = HashMap::new();
    for (i, object) in objects.iter().enumerate() {
        indices.entry(object.id).or_insert(i);
    }
    let used = |index: usize| -> Vec<usize> {
        let nodes = used_objects(package, part, &objects[index]).into_iter();
        let inside = nodes.filter(|NodeKey { part: other, .. }| other == part);
        let inside = inside.filter_map(|node| indices.get(&node.id?).copied());
        inside.rev().collect()
    };
    let mut order = Vec::with_capacity(objects.len());
    let mut is_seen = vec![false; objects.len()];
    // Not recursive, as the file decides how deep this goes
    for start in 0..objects.len() {
        if is_seen[start] {
            continue;
        }
        is_seen[start] = true;
        let mut open = vec![(start, used(start))];
        while let Some((index, inputs)) = open.last_mut() {
            match inputs.pop() {
                Some(input) if is_seen[input] => {}
                Some(input) => {
                    is_seen[input] = true;
                    open.push((input, used(input)));
                }
                None => {
                    order.push(*index);
                    open.pop();
                }
            }
        }
    }
    (!order.is_sorted()).then_some(order)
}

fn models(package: &ThreemfPackage) -> impl Iterator<Item = &Model> {
    std::iter::once(&package.root).chain(package.sub_models.values())
}

fn transforms(model: &Model) -> impl Iterator<Item = &Transform> {
    let items = model.build.item.iter().map(|item| &item.transform);
    let inside = model.resources.object.iter().flat_map(|object| {
        let transforms: Vec<_> = match &object.kind {
            Some(ObjectKind::Components(components)) => {
                components.component.iter().map(|c| &c.transform).collect()
            }
            Some(ObjectKind::BooleanShape(shape)) => {
                let operands = shape.booleans.iter().map(|operand| &operand.transform);
                std::iter::once(&shape.transform).chain(operands).collect()
            }
            _ => Vec::new(),
        };
        transforms
    });
    items.chain(inside).flatten()
}

/// Returns types for the parts that have none. Those of a single part are not read, but every part needs one.
fn missing_types(package: &ThreemfPackage) -> Vec<DefaultContentTypes> {
    let known = package.content_types.defaults.iter();
    let mut known: HashSet<String> = known.map(|t| t.extension.to_ascii_lowercase()).collect();
    let mut missing = BTreeSet::new();
    let relationships = package.relationships.values();
    for relationship in relationships.flat_map(|relationships| &relationships.relationships) {
        let name = relationship.target.as_str().rsplit('/').next();
        if let Some((_, extension)) = name.and_then(|name| name.rsplit_once('.')) {
            let extension = extension.to_ascii_lowercase();
            if known.insert(extension.clone()) {
                missing.insert(extension);
            }
        }
    }
    let types = missing.into_iter().map(|extension| DefaultContentTypes {
        content_type: match extension.as_str() {
            "model" => DefaultContentTypeEnum::Model,
            "png" => DefaultContentTypeEnum::ImagePng,
            "jpg" | "jpeg" => DefaultContentTypeEnum::ImageJPEG,
            _ => unknown_type(),
        },
        extension: extension.into(),
    });
    types.collect()
}

fn unknown_type() -> DefaultContentTypeEnum {
    DefaultContentTypeEnum::Unknown("application/octet-stream".into())
}
