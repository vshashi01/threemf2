//! The nodes and links of a file.

use pretty_assertions::assert_eq;
use threemf2::model::builder::{ModelBuilder, ObjectId};
use threemf2::model::domain::beamlattice::ClippingMode;
use threemf2::model::domain::boolean::BooleanOperation;
use threemf2::model::domain::model::Unit;
use threemf2::model::domain::object::ObjectKind;
use threemf2::model::domain::transform::Transform;
use threemf2::model::domain::types::{OptionalResourceId, OptionalResourceIndex, PathResource};
use threemf2::package::ThreemfPackage;
use threemf2::package::builder::ThreemfPackageBuilder;
use threemf2_viewer::{Graph, GraphNodeKind, LinkPlace, list_objects};

const PART: &str = "/3D/part.model";

fn shift(x: f64) -> [f64; 16] {
    Transform([1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, x, 0.0, 0.0]).to_column_major_matrix()
}

fn add_triangle(model: &mut ModelBuilder, name: &str, colors: &[u32]) -> ObjectId {
    model
        .add_mesh_object(|mesh| {
            mesh.name(name)
                .add_vertices(&[[0.0; 3], [10.0, 0.0, 0.0], [0.0, 10.0, 0.0]]);
            for group in colors {
                let index = OptionalResourceIndex::new(0);
                let group = OptionalResourceId::new(*group);
                mesh.add_triangle_with_properties(&[0, 1, 2], index, index, index, group);
            }
            Ok(())
        })
        .unwrap()
}

/// An assembly has the same boolean shape 2 times and a mesh of another model part. The shape cuts a mesh from
/// a beam lattice that is clipped by the same mesh.
fn package() -> ThreemfPackage {
    let mut model = ModelBuilder::new(Unit::Millimeter, true);
    let materials = model.add_base_materials(|group| {
        group.add_base("Red", "#FF0000").add_base("Blue", "#0000FF");
    });
    let mesh = add_triangle(&mut model, "Mesh", &[materials, 77, materials]);
    let lattice = model
        .add_mesh_object(|object| {
            object
                .name("Lattice")
                .add_vertices(&[[0.0; 3], [20.0, 0.0, 0.0]])
                .add_beam_lattice(|lattice| {
                    lattice
                        .radius(1.0)
                        .add_beams(&[(0, 1)])
                        .clippingmode(ClippingMode::Inside)
                        .clippingmesh(mesh);
                });
            Ok(())
        })
        .unwrap();
    let shape = model
        .add_booleanshape_object(|shape| {
            shape
                .name("Shape")
                .base_object(lattice, BooleanOperation::Difference);
            shape.add_boolean(mesh);
            Ok(())
        })
        .unwrap();
    let assembly = model
        .add_components_object(|components| {
            components.name("Assembly").add_component(shape);
            components.add_component_advanced(shape, |component| {
                component.transform(&shift(5.0));
                Ok(())
            })?;
            components.add_component(mesh);
            Ok(())
        })
        .unwrap();
    model.add_build(None).unwrap();
    model.add_build_item(assembly).unwrap();

    let mut part = ModelBuilder::new(Unit::Millimeter, false);
    add_triangle(&mut part, "Other", &[]);

    let mut package = ThreemfPackageBuilder::new();
    package.set_root_model(model.build().unwrap());
    package.add_model(PART, part.build().unwrap()).unwrap();
    let mut package = package.build().unwrap();

    // The builder only allows this with a UUID for everything
    let assembly = package.root.resources.object.last_mut().unwrap();
    let ObjectKind::Components(components) = assembly.kind.as_mut().unwrap() else {
        unreachable!()
    };
    components.component[2].path = Some(PathResource::try_from(PART).unwrap());
    components.component[2].objectid = 1;
    package
}

/// Returns links as `source > user: role`, with how often if it is more than once.
fn links(graph: &Graph) -> Vec<String> {
    let name = |index: usize| &graph.nodes[index].name;
    let links = graph.links.iter().map(|link| {
        let count = match link.count {
            1 => String::new(),
            count => format!(" x{count}"),
        };
        let circle = if link.is_circular { ", circular" } else { "" };
        let (source, user) = (name(link.source), name(link.user));
        format!("{source} > {user}: {}{count}{circle}", link.role)
    });
    links.collect()
}

#[test]
fn test_every_reference_is_a_link() {
    let package = package();
    let graph = Graph::new(&package);
    let expected = [
        "Assembly > Build: item",
        "Red + 1 > Mesh: colors",
        "Id 77 > Mesh: colors",
        "Mesh > Lattice: clipping mesh",
        "Lattice > Shape: base",
        "Mesh > Shape: operand",
        "Shape > Assembly: component x2",
        "Other > Assembly: component",
    ];
    assert_eq!(links(&graph), expected);
    let places = [[0.0; 3], [5.0, 0.0, 0.0]].map(|position| LinkPlace {
        position,
        is_turned_or_scaled: false,
    });
    assert_eq!(graph.links[6].places, places);

    let kinds = graph
        .nodes
        .iter()
        .map(|node| (node.name.as_str(), node.kind));
    let missing: Vec<_> = kinds
        .filter(|(_, kind)| *kind == GraphNodeKind::Missing)
        .collect();
    assert_eq!(missing, [("Id 77", GraphNodeKind::Missing)]);
}

#[test]
fn test_objects_are_those_of_the_list() {
    let package = package();
    let objects = list_objects(&package);
    let graph = Graph::new(&package);
    let nodes: Vec<_> = graph
        .nodes
        .iter()
        .filter(|node| node.kind == GraphNodeKind::Object)
        .collect();
    assert_eq!(nodes.len(), objects.len());
    for node in nodes {
        let object = &objects[node.object.unwrap()];
        assert_eq!((&node.part, node.id), (&object.part, Some(object.id)));
    }
}

/// A file can have objects that contain themselves
#[test]
fn test_circles_are_marked() {
    let mut package = package();
    let ids: Vec<_> = package.root.resources.object.iter().map(|o| o.id).collect();
    let shape = &mut package.root.resources.object[2];
    let Some(ObjectKind::BooleanShape(shape)) = &mut shape.kind else {
        unreachable!()
    };
    shape.booleans[0].objectid = ids[3];

    let circular: Vec<_> = links(&Graph::new(&package))
        .into_iter()
        .filter(|link| link.contains("circular"))
        .collect();
    assert_eq!(circular, ["Assembly > Shape: operand, circular"]);
}
