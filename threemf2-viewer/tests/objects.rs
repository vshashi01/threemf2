//! The objects of a file and their data as it is stored.

use std::collections::BTreeSet;

use glam::{Mat4, Vec3};
use pretty_assertions::assert_eq;
use threemf2::model::builder::{ModelBuilder, ObjectId};
use threemf2::model::domain::beamlattice::ClippingMode;
use threemf2::model::domain::boolean::BooleanOperation;
use threemf2::model::domain::model::Unit;
use threemf2::model::domain::object::ObjectType;
use threemf2::model::domain::transform::Transform;
use threemf2::package::ThreemfPackage;
use threemf2::package::builder::ThreemfPackageBuilder;
use threemf2_thumbnail::Scene;
use threemf2_viewer::{
    Counts, Error, NodeRole, ObjectInfo, SceneData, SelectionMode, list_objects,
};

fn shift(x: f64) -> [f64; 16] {
    Transform([1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, x, 0.0, 0.0]).to_column_major_matrix()
}

fn add_tetrahedron(model: &mut ModelBuilder, name: &str) -> ObjectId {
    model
        .add_mesh_object(|mesh| {
            mesh.name(name)
                .add_vertices(&[
                    [0.0; 3],
                    [10.0, 0.0, 0.0],
                    [0.0, 10.0, 0.0],
                    [0.0, 0.0, 10.0],
                ])
                .add_triangles(&[[0, 2, 1], [0, 1, 3], [0, 3, 2], [1, 2, 3]]);
            Ok(())
        })
        .unwrap()
}

/// Objects 1 to 4 are a mesh, a lattice clipped by it, a boolean shape of both and an assembly of the
/// shape. Only the assembly is in the build. Another model part has a mesh.
fn package() -> ThreemfPackage {
    let mut model = ModelBuilder::new(Unit::Millimeter, true);
    let mesh = add_tetrahedron(&mut model, "Corner");
    let lattice = model
        .add_mesh_object(|object| {
            object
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
                .base_object(lattice, BooleanOperation::Difference)
                .base_transform(&shift(1.0));
            shape.add_boolean_advanced(mesh, |operand| {
                operand.transform(&shift(2.0));
                Ok(())
            })?;
            Ok(())
        })
        .unwrap();
    let assembly = model
        .add_components_object(|components| {
            components.add_component(shape);
            Ok(())
        })
        .unwrap();
    model.add_build(None).unwrap();
    model
        .add_build_item_advanced(assembly, |item| {
            item.transform(&shift(100.0));
            Ok(())
        })
        .unwrap();

    let mut part = ModelBuilder::new(Unit::Millimeter, false);
    add_tetrahedron(&mut part, " ");

    let mut package = ThreemfPackageBuilder::new();
    package.set_root_model(model.build().unwrap());
    package
        .add_model("/3D/part.model", part.build().unwrap())
        .unwrap();
    package.build().unwrap()
}

#[test]
fn test_all_objects_are_listed() {
    let names: Vec<_> = list_objects(&package())
        .iter()
        .map(ObjectInfo::to_string)
        .collect();
    let expected = [
        "Corner (object 1, mesh)",
        "Object 2 (beam lattice)",
        "Object 3 (boolean shape)",
        "Object 4 (components)",
        "Object 1 (mesh) in /3D/part.model",
    ];
    assert_eq!(names, expected);
}

#[test]
fn test_types_are_listed() {
    let mut model = ModelBuilder::new(Unit::Millimeter, true);
    let support = model
        .add_mesh_object(|mesh| {
            mesh.object_type(ObjectType::SolidSupport)
                .add_vertices(&[[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]])
                .add_triangles(&[[0, 1, 2]]);
            Ok(())
        })
        .unwrap();
    model.add_build(None).unwrap();
    model.add_build_item(support).unwrap();
    let mut package = ThreemfPackageBuilder::new();
    package.set_root_model(model.build().unwrap());
    let objects = list_objects(&package.build().unwrap());
    assert_eq!(objects[0].to_string(), "Object 1 (solid support, mesh)");
}

#[test]
fn test_objects_are_shown_as_stored() {
    let package = package();
    let objects = list_objects(&package);

    // The boolean shape, on its own and as a component, without the transform of the build
    for index in [2, 3] {
        let scene = objects[index].scene(&package).unwrap();
        assert!(scene.booleans().is_empty());
        let [lattice] = scene.lattices() else {
            panic!("{} lattices", scene.lattices().len());
        };
        assert_eq!(lattice.transform, Mat4::from_translation(Vec3::X));
        assert!(lattice.lattice.as_ref().unwrap().clip.is_none());
        // The mesh of the lattice has no triangles
        let transforms: Vec<_> = scene
            .meshes()
            .iter()
            .filter(|(mesh, _)| !mesh.triangles.triangle.is_empty())
            .flat_map(|(_, copies)| copies.iter().map(|copy| copy.transform))
            .collect();
        assert_eq!(transforms, [Mat4::from_translation(2.0 * Vec3::X)]);
    }

    // An object of another part
    let scene = objects[4].scene(&package).unwrap();
    assert_eq!(scene.meshes().len(), 1);

    // The build has the result
    let build = Scene::from_package(&package).unwrap();
    assert!(build.meshes().is_empty() && build.lattices().is_empty());
    let [shape] = build.booleans() else {
        panic!("{} boolean shapes", build.booleans().len());
    };
    assert_eq!(shape.transform, Mat4::from_translation(100.0 * Vec3::X));
}

#[test]
fn test_missing_objects_are_errors() {
    let package = package();
    let object = &list_objects(&package)[4];
    let wrong_id = ObjectInfo {
        id: 9,
        ..object.clone()
    };
    assert!(matches!(wrong_id.scene(&package), Err(Error::Package(_))));
    let wrong_part = ObjectInfo {
        part: Some("/3D/other.model".try_into().unwrap()),
        ..object.clone()
    };
    assert!(matches!(wrong_part.scene(&package), Err(Error::Package(_))));
}

#[test]
fn test_tree_follows_the_references() {
    let package = package();
    let build = Scene::from_package(&package).unwrap();
    let data = SceneData::new(&build, &[]).unwrap();
    let tree = data.tree();
    let nodes: Vec<_> = tree
        .nodes()
        .iter()
        .map(|node| (node.object.id, node.role, node.depth))
        .collect();
    let expected = [
        (4, NodeRole::Item, 0),
        (3, NodeRole::Component, 1),
        (2, NodeRole::Base, 2),
        (1, NodeRole::Operand, 2),
    ];
    assert_eq!(nodes, expected);
    // The object as it is stored has the same parts
    let stored = list_objects(&package)[3].scene(&package).unwrap();
    let stored = SceneData::new(&stored, &[]).unwrap();
    assert_eq!(stored.tree().nodes(), tree.nodes());

    assert_eq!(tree.inside(1), 1..4);
    assert_eq!(tree.inside(2), 2..3);
    assert_eq!(tree.parent(3), Some(1));
    assert_eq!(tree.parent(0), None);
    assert_eq!(tree.to_select(3, SelectionMode::Item), 0);
    assert_eq!(tree.to_select(3, SelectionMode::Object), 1);
    assert_eq!(tree.to_select(3, SelectionMode::Part), 3);
}

#[test]
fn test_details_of_objects() {
    let mut model = ModelBuilder::new(Unit::Millimeter, true);
    let materials = model.add_base_materials(|materials| {
        materials
            .add_base("Steel", "#808080")
            .add_base("Brass", "#FFCC00");
    });
    model
        .add_mesh_object(|mesh| {
            mesh.pid(materials)
                .pindex(1)
                .part_number("P-1")
                .uuid("f47ac10b-58cc-4372-a567-0e02b2c3d479")
                .add_metadata("Color", Some("gold"))
                .add_metadata("Empty", None)
                .add_vertices(&[[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]])
                .add_triangles(&[[0, 1, 2]]);
            Ok(())
        })
        .unwrap();
    add_tetrahedron(&mut model, "Plain");
    model.add_build(None).unwrap();
    let mut package = ThreemfPackageBuilder::new();
    package.set_root_model(model.build().unwrap());
    let package = package.build().unwrap();

    let objects = list_objects(&package);
    let [object, plain] = objects.as_slice() else {
        panic!("{} objects", objects.len());
    };
    assert_eq!(object.part_number.as_deref(), Some("P-1"));
    let uuid = "f47ac10b-58cc-4372-a567-0e02b2c3d479";
    assert_eq!(object.uuid.as_deref(), Some(uuid));
    let metadata = [("Color", "gold"), ("Empty", "")];
    let metadata = metadata.map(|(name, value)| (name.to_string(), value.to_string()));
    assert_eq!(object.metadata, metadata);
    assert_eq!(object.material(&package).as_deref(), Some("Brass"));

    assert_eq!(plain.part_number, None);
    assert_eq!(plain.material(&package), None);
    let shape = &list_objects(&self::package())[2];
    assert_eq!(shape.operation, Some(BooleanOperation::Difference));
}

#[test]
fn test_counts_and_sizes_of_nodes() {
    let package = package();
    let build = Scene::from_package(&package).unwrap();
    let data = SceneData::new(&build, &[]).unwrap();
    let size = |data: &SceneData, nodes: &[usize]| {
        let nodes: BTreeSet<_> = nodes.iter().copied().collect();
        let (min, max) = data.tree().bounds(&nodes, data.boxes()).unwrap();
        max - min
    };
    let assert_size = |actual: Vec3, expected: [f32; 3]| {
        assert!(
            actual.abs_diff_eq(expected.into(), 1e-3),
            "{actual} is not {expected:?}"
        );
    };

    // The operand reaches further than the shape that is left
    for node in [0, 1] {
        assert_size(size(&data, &[node]), [10.0, 1.0, 1.0]);
    }
    assert_size(size(&data, &[3]), [10.0; 3]);
    // The shape starts at 101 and the operand at 102
    assert_size(size(&data, &[1, 3]), [11.0, 10.0, 10.0]);

    let whole = Counts {
        vertices: 6,
        triangles: 4,
        beams: 1,
        balls: 0,
    };
    // Nothing counts twice
    for nodes in [vec![0], vec![0, 3], vec![2, 3]] {
        let (counts, open_edges) = data.tree().counts(&nodes.into_iter().collect());
        assert_eq!((counts, open_edges), (whole, 0));
    }

    // Uncut, and with all of the operand
    let stored = list_objects(&package)[2].scene(&package).unwrap();
    let stored = SceneData::new(&stored, &[]).unwrap();
    assert_size(size(&stored, &[1]), [22.0, 2.0, 2.0]);
    assert_size(size(&stored, &[0]), [22.0, 11.0, 11.0]);
}

#[test]
fn test_sizes_of_turned_objects_are_exact() {
    let mut model = ModelBuilder::new(Unit::Millimeter, true);
    let mesh = add_tetrahedron(&mut model, "Turned");
    model.add_build(None).unwrap();
    let half = std::f64::consts::FRAC_1_SQRT_2;
    let turn = Transform([
        half, half, 0.0, -half, half, 0.0, 0.0, 0.0, 1.0, 5.0, 0.0, 0.0,
    ]);
    model
        .add_build_item_advanced(mesh, |item| {
            item.transform(&turn.to_column_major_matrix());
            Ok(())
        })
        .unwrap();
    let model = model.build().unwrap();
    let data = SceneData::new(&Scene::from_model(&model).unwrap(), &[]).unwrap();
    let (min, max) = data.tree().bounds(&[0].into(), data.boxes()).unwrap();
    let expected = Vec3::new(14.1421, 7.0711, 10.0);
    assert!((max - min).abs_diff_eq(expected, 1e-3), "{}", max - min);
}
