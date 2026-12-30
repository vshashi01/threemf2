//! Writing a changed package as a new file.

use std::collections::{BTreeSet, HashSet};
use std::io::Cursor;

use threemf2::model::domain::model::Model;
use threemf2::model::domain::object::ObjectKind;
use threemf2::model::domain::transform::Transform;
use threemf2::package::ThreemfPackage;
use threemf2::package::domain::content_types::{DefaultContentTypeEnum, DefaultContentTypes};

use crate::Error;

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
    let changed;
    let package = if types.is_empty() && !has_repeated {
        package
    } else {
        let mut copy = package.clone();
        copy.content_types.defaults.extend(types);
        for relationships in copy.relationships.values_mut() {
            let mut own = HashSet::new();
            relationships
                .relationships
                .retain(|r| own.insert((r.target.clone(), r.relationship_type.clone())));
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
