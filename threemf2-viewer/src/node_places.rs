//! Where the objects of a scene are used in the file.

use std::collections::HashMap;

use glam::DMat4;
use threemf2::model::domain::transform::Transform;
use threemf2::model::domain::types::PathResource;
use threemf2::package::ThreemfPackage;

use crate::layer_rules::LayeredObjects;
use crate::places::{IDENTITY, places};
use crate::transfer::transfer_struct;
use crate::transforms::{is_upright, matrix, numbers};
use crate::{NodeRole, ObjectTree};

/// Where a node of the [`ObjectTree`] is used in the file.
#[derive(Debug, Clone, PartialEq)]
pub struct NodePlace {
    /// The path of the model part of the user, or `None` for the root model.
    pub part: Option<PathResource>,
    /// The object that uses it, or `None` for the build.
    pub id: Option<u32>,
    /// What the names of its [fields](crate::FieldKey) start with, such as `item.0`.
    pub name: String,
    /// The numbers of its transform in the file.
    pub transform: [f64; 12],
    /// The transform of everything around it.
    pub around: [f64; 12],
    /// How many nodes change with it, including this one.
    pub copies: usize,
    /// The object around it whose slices keep it from changing.
    pub locked_by: Option<String>,
    /// The object in it, or itself, whose slices keep it from being tilted.
    pub upright_for: Option<String>,
    /// Whether the toolpaths of the build keep it from changing.
    pub is_built: bool,
}

transfer_struct!(NodePlace {
    part,
    id,
    name,
    transform,
    around,
    copies,
    locked_by,
    upright_for,
    is_built,
});

/// Returns the places of all nodes. An object that is shown on its own has none.
pub(crate) fn node_places(
    package: &ThreemfPackage,
    tree: &ObjectTree,
    is_build: bool,
) -> Vec<Option<NodePlace>> {
    let slices = LayeredObjects::new(package);
    let mut used = HashMap::<_, Vec<_>>::new();
    for place in places(package) {
        let key = (place.part.clone(), place.owner);
        used.entry(key).or_default().push(place);
    }

    /// An object around the next nodes, and how many of those inside of it came already.
    struct Around {
        user: (Option<PathResource>, Option<u32>),
        transform: DMat4,
        count: usize,
    }
    let mut around = vec![Around {
        user: (None, None),
        transform: DMat4::IDENTITY,
        count: 0,
    }];
    let mut found = Vec::with_capacity(tree.nodes().len());
    for node in tree.nodes() {
        around.truncate(node.depth + 1);
        let mut inside = DMat4::IDENTITY;
        let place = around.last_mut().and_then(|user| {
            inside = user.transform;
            if node.role == NodeRole::Item && !is_build {
                return None;
            }
            // They are in the same order
            let place = used.get(&user.user)?.get(user.count)?;
            user.count += 1;
            let Transform(transform) = place.transform.unwrap_or(&IDENTITY);
            inside = user.transform * matrix(transform);
            Some(NodePlace {
                part: place.part.clone(),
                id: place.owner,
                name: place.name.clone(),
                transform: *transform,
                around: numbers(&user.transform),
                copies: 1,
                locked_by: slices.locked_by(place).map(str::to_string),
                // One that is tilted already can be turned back
                upright_for: slices
                    .upright_for(place)
                    .filter(|_| is_upright(&matrix(transform)))
                    .map(str::to_string),
                is_built: slices.is_built(place),
            })
        });
        found.push(place);
        around.push(Around {
            user: (node.object.part.clone(), Some(node.object.id)),
            transform: inside,
            count: 0,
        });
    }

    let mut copies = HashMap::new();
    for place in found.iter().flatten() {
        *copies
            .entry((place.part.clone(), place.id, place.name.clone()))
            .or_insert(0) += 1;
    }
    for place in found.iter_mut().flatten() {
        place.copies = copies[&(place.part.clone(), place.id, place.name.clone())];
    }
    found
}
