//! Dragging objects, from what is shown to the changed file.

use std::collections::BTreeSet;

use glam::{Vec2, Vec3};
use pretty_assertions::assert_eq;
use threemf2::model::builder::{ModelBuilder, ObjectId};
use threemf2::model::domain::boolean::BooleanOperation;
use threemf2::model::domain::model::Unit;
use threemf2::model::domain::transform::Transform;
use threemf2::package::ThreemfPackage;
use threemf2::package::builder::ThreemfPackageBuilder;
use threemf2_viewer::{
    Camera, Change, Content, DragAmount, DragSteps, FieldKey, Gizmo, GizmoHandle, NodePlace, Shown,
    apply_change, list_objects,
};

const SIZE: [f32; 2] = [800.0, 600.0];
/// Turned around Z, and larger.
const TURNED: [f64; 12] = [
    0.0, 2.0, 0.0, -2.0, 0.0, 0.0, 0.0, 0.0, 2.0, 50.0, 10.0, 0.0,
];

fn moved(x: f64, y: f64, z: f64) -> [f64; 12] {
    [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, x, y, z]
}

/// A mesh, and an assembly of the mesh and a boolean shape that is used twice.
fn package() -> ThreemfPackage {
    let mut model = ModelBuilder::new(Unit::Millimeter, true);
    let mut mesh = |size: f64| -> ObjectId {
        let mesh = model.add_mesh_object(|mesh| {
            mesh.add_vertices(&[
                [0.0; 3],
                [size, 0.0, 0.0],
                [0.0, size, 0.0],
                [0.0, 0.0, size],
            ])
            .add_triangles(&[[0, 2, 1], [0, 1, 3], [0, 3, 2], [1, 2, 3]]);
            Ok(())
        });
        mesh.unwrap()
    };
    let (large, small) = (mesh(10.0), mesh(5.0));
    let matrix = |transform| Transform(transform).to_column_major_matrix();
    let shape = model.add_booleanshape_object(|shape| {
        shape.base_object(large, BooleanOperation::Difference);
        shape.add_boolean_advanced(small, |operand| {
            operand.transform(&matrix(moved(1.0, 1.0, -1.0)));
            Ok(())
        })?;
        Ok(())
    });
    let shape = shape.unwrap();
    let assembly = model.add_components_object(|components| {
        components.add_component(large);
        components.add_component_advanced(shape, |component| {
            component.transform(&matrix(moved(20.0, 0.0, 0.0)));
            Ok(())
        })?;
        Ok(())
    });
    let assembly = assembly.unwrap();
    model.add_build(None).unwrap();
    for (object, transform) in [
        (large, None),
        (assembly, Some(TURNED)),
        (assembly, Some(moved(0.0, -30.0, 0.0))),
    ] {
        let item = model.add_build_item_advanced(object, |item| {
            if let Some(transform) = transform {
                item.transform(&matrix(transform));
            }
            Ok(())
        });
        item.unwrap();
    }
    let mut package = ThreemfPackageBuilder::new();
    package.set_root_model(model.build().unwrap());
    package.build().unwrap()
}

fn place_names(content: &Content) -> Vec<(Option<u32>, &str, usize)> {
    let places = content.details.iter().map(|node| node.place.as_ref());
    places
        .map(|place| place.map_or((None, "", 0), |p| (p.id, p.name.as_str(), p.copies)))
        .collect()
}

#[test]
fn test_places_of_nodes() {
    let package = package();
    let content = Content::from_build(&package).unwrap();
    let (shape, assembly) = (Some(3), Some(4));
    let inside = [
        (assembly, "component.0", 2),
        (assembly, "component.1", 2),
        (shape, "base", 2),
        (shape, "operand.0", 2),
    ];
    let mut expected = vec![(None, "item.0", 1), (None, "item.1", 1)];
    expected.extend(inside);
    expected.push((None, "item.2", 1));
    expected.extend(inside);
    assert_eq!(place_names(&content), expected);

    // The page gets them from a worker
    let (bytes, words) = content.into_parts();
    let content = Content::from_parts(&bytes, words).unwrap();
    assert_eq!(place_names(&content), expected);

    // On its own, the object itself has none
    let object = &list_objects(&package)[3];
    let content = Content::from_object(&package, object).unwrap();
    let inside = inside.map(|(id, name, _)| (id, name, 1));
    assert_eq!(place_names(&content)[0], (None, "", 0));
    assert_eq!(place_names(&content)[1..], inside);
}

/// Returns the box of a node in the coordinates of the file, and a camera.
fn look(content: &Content, node: usize) -> ([Vec3; 2], Camera) {
    let Shown::Scene(data) = &content.shown else {
        panic!("it is no scene");
    };
    let nodes = BTreeSet::from([node]);
    let (min, max) = data.tree().bounds(&nodes, data.boxes()).unwrap();
    let mut camera = Camera::new(data);
    camera.fit(SIZE[0] / SIZE[1]);
    (
        [min, max].map(|corner| corner + data.bounds().center()),
        camera,
    )
}

#[test]
fn test_dragged_nodes_go_where_the_preview_is() {
    let count = Content::from_build(&package()).unwrap().details.len();
    for node in 0..count {
        for handle in [
            GizmoHandle::Move(0),
            GizmoHandle::MoveAcross(1),
            GizmoHandle::Turn(2),
        ] {
            let mut package = package();
            let before = Content::from_build(&package).unwrap();
            let place: NodePlace = before.details[node].place.clone().unwrap();
            let (old, camera) = look(&before, node);
            let gizmo = Gizmo::new(&camera, SIZE, place.transform, place.around).unwrap();
            let steps = DragSteps {
                unit: 1.0,
                is_round: false,
            };
            let shapes = gizmo.shapes();
            let shape = shapes.iter().find(|shape| shape.handle == handle).unwrap();
            let from = shape.points[0];
            let to = from + Vec2::new(0.05, 0.08);
            let drag = gizmo.drag(handle, from, to, steps).unwrap();
            assert_ne!(drag.transform, place.transform);

            let (key, value) = match drag.amount {
                DragAmount::Move(_) => ("position", &drag.transform[9..]),
                DragAmount::Turn(..) => ("rotation", &drag.transform[..9]),
            };
            let value: Vec<_> = value.iter().map(ToString::to_string).collect();
            let change = Change::Set {
                key: FieldKey {
                    part: place.part.clone(),
                    id: place.id,
                    name: format!("{}.{key}", place.name),
                },
                value: value.join(" "),
            };
            apply_change(&mut package, &change, "").unwrap();

            let after = Content::from_build(&package).unwrap();
            let changed = after.details[node].place.clone().unwrap();
            assert_eq!(changed.transform, drag.transform);
            assert_eq!(changed.around, place.around);
            if let DragAmount::Move(_) = drag.amount {
                let (new, _) = look(&after, node);
                for (old, new) in old.into_iter().zip(new) {
                    let expected = drag.moved.transform_point3(old.as_dvec3()).as_vec3();
                    assert!((expected - new).length() < 1e-3, "{node}: {expected} {new}");
                }
            }
        }
    }
}
