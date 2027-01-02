//! Names for what is in a package, and the places where objects are used.

use std::iter::once;

use threemf2::model::domain::boolean::BooleanShape;
use threemf2::model::domain::component::Components;
use threemf2::model::domain::model::Model;
use threemf2::model::domain::object::{Object, ObjectKind};
use threemf2::model::domain::transform::Transform;
use threemf2::model::domain::types::{PathResource, ResourceId};
use threemf2::package::ThreemfPackage;
use threemf2_thumbnail::parts::is_root_part;

/// Names a node of a [`Graph`](crate::Graph), except for files.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct NodeKey {
    /// The path of the model part, or `None` for the root model.
    pub part: Option<PathResource>,
    /// The id of the resource, or `None` for the build.
    pub id: Option<ResourceId>,
}

pub(crate) const BUILD: NodeKey = NodeKey {
    part: None,
    id: None,
};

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

/// Names a value in a package that can be changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldKey {
    /// The path of the model part, or `None` for the root model.
    pub part: Option<PathResource>,
    /// The resource that has the value, or `None` for the build.
    pub id: Option<ResourceId>,
    /// Which value it is, such as `name` or `component.2.position`.
    pub name: String,
}

pub(crate) const IDENTITY: Transform =
    Transform([1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0]);

pub(crate) fn find_model<'a>(
    package: &'a ThreemfPackage,
    part: Option<&PathResource>,
) -> Option<&'a Model> {
    match part {
        None => Some(&package.root),
        Some(path) => package.sub_models.get(path),
    }
}

/// Returns the model part and id of an object that is used from a model part.
pub(crate) fn resolve(
    package: &ThreemfPackage,
    from: Option<&PathResource>,
    path: Option<&PathResource>,
    id: ResourceId,
) -> (Option<PathResource>, ResourceId) {
    match path {
        None => (from.cloned(), id),
        Some(path) if !package.sub_models.contains_key(path) && is_root_part(package, path) => {
            (None, id)
        }
        Some(path) => (Some(path.clone()), id),
    }
}

/// Where an object is used.
pub(crate) struct Place<'a> {
    /// The model part of the user.
    pub(crate) part: Option<PathResource>,
    /// The object that uses it, or `None` for the build.
    pub(crate) owner: Option<ResourceId>,
    /// The model part and id of what is used.
    pub(crate) used: (Option<PathResource>, ResourceId),
    /// What the names of its fields start with.
    pub(crate) name: String,
    pub(crate) title: String,
    pub(crate) transform: Option<&'a Transform>,
    /// Only items of the build have one.
    pub(crate) part_number: Option<String>,
}

/// Returns all places of a package: first the build, and then those in objects.
pub(crate) fn places(package: &ThreemfPackage) -> impl Iterator<Item = Place<'_>> {
    let items = package.root.build.item.iter().enumerate();
    let items = items.map(|(i, item)| Place {
        part: None,
        owner: None,
        used: resolve(package, None, item.path.as_ref(), item.objectid),
        name: format!("item.{i}"),
        title: format!("Item {}", i + 1),
        transform: item.transform.as_ref(),
        part_number: Some(
            item.partnumber
                .as_ref()
                .map(ToString::to_string)
                .unwrap_or_default(),
        ),
    });
    let mut parts: Vec<_> = package.sub_models.iter().collect();
    parts.sort_by_key(|(path, _)| path.to_string());
    let models = std::iter::once((None, &package.root))
        .chain(parts.into_iter().map(|(path, model)| (Some(path), model)));
    let inside = models.flat_map(move |(part, model)| {
        let objects = model.resources.object.iter();
        objects.flat_map(move |object| match &object.kind {
            Some(ObjectKind::Components(components)) => {
                component_places(package, part, object.id, components)
            }
            Some(ObjectKind::BooleanShape(shape)) => {
                boolean_places(package, part, object.id, shape)
            }
            _ => Vec::new(),
        })
    });
    items.chain(inside)
}

fn component_places<'a>(
    package: &'a ThreemfPackage,
    part: Option<&'a PathResource>,
    owner: ResourceId,
    components: &'a Components,
) -> Vec<Place<'a>> {
    let components = components.component.iter().enumerate();
    components
        .map(|(i, component)| Place {
            part: part.cloned(),
            owner: Some(owner),
            used: resolve(package, part, component.path.as_ref(), component.objectid),
            name: format!("component.{i}"),
            title: format!("Component {}", i + 1),
            transform: component.transform.as_ref(),
            part_number: None,
        })
        .collect()
}

fn boolean_places<'a>(
    package: &'a ThreemfPackage,
    part: Option<&'a PathResource>,
    owner: ResourceId,
    shape: &'a BooleanShape,
) -> Vec<Place<'a>> {
    let base = Place {
        part: part.cloned(),
        owner: Some(owner),
        used: resolve(package, part, shape.path.as_ref(), shape.objectid),
        name: "base".into(),
        title: "Base".into(),
        transform: shape.transform.as_ref(),
        part_number: None,
    };
    let operands = shape.booleans.iter().enumerate();
    let operands = operands.map(|(i, operand)| Place {
        part: part.cloned(),
        owner: Some(owner),
        used: resolve(package, part, operand.path.as_ref(), operand.objectid),
        name: format!("operand.{i}"),
        title: format!("Operand {}", i + 1),
        transform: operand.transform.as_ref(),
        part_number: None,
    });
    std::iter::once(base).chain(operands).collect()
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
