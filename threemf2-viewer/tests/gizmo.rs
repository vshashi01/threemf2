//! Dragging objects, from what is shown to the changed file.

use std::collections::BTreeSet;

use glam::{DMat4, DVec3, Vec2, Vec3};
use pretty_assertions::assert_eq;
use threemf2::model::builder::{ModelBuilder, ObjectId};
use threemf2::model::domain::boolean::BooleanOperation;
use threemf2::model::domain::model::Unit;
use threemf2::model::domain::transform::Transform;
use threemf2::model::domain::types::OptionalResourceId;
use threemf2::package::ThreemfPackage;
use threemf2::package::builder::ThreemfPackageBuilder;
use threemf2_viewer::{
    Camera, Change, Content, DragAmount, DragSteps, FieldKey, Gizmo, GizmoHandle, NodePlace, Shown,
    apply_change, center_to_move, list_objects, places_to_move,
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

#[test]
fn test_places_that_cannot_change() {
    let mut package = package();
    let locks = |package: &ThreemfPackage| {
        let content = Content::from_build(package).unwrap();
        let places = content.details.into_iter().map(|node| {
            let place = node.place.unwrap();
            let upright = place.upright_for.is_some();
            (place.locked_by.is_some(), upright, place.is_built)
        });
        places.collect::<Vec<_>>()
    };
    assert_eq!(locks(&package), [(false, false, false); 11]);

    // The slices do not matter for what is shown here
    let assembly = package.root.resources.object.last_mut().unwrap();
    assembly.slicestackid = OptionalResourceId::new(99);
    let item = (false, true, false);
    let inside = (true, false, false);
    let mut expected = vec![(false, false, false)];
    for _ in 0..2 {
        expected.push(item);
        expected.extend([inside; 4]);
    }
    assert_eq!(locks(&package), expected);

    package.root.build.toolpathid = OptionalResourceId::new(98);
    assert!(locks(&package).iter().all(|(_, _, is_built)| *is_built));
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
            assert_ne!(drag.transforms[0], place.transform);

            let (key, value) = match drag.amount {
                DragAmount::Move(_) => ("position", &drag.transforms[0][9..]),
                DragAmount::Turn(..) => ("rotation", &drag.transforms[0][..9]),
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
            assert_eq!(changed.transform, drag.transforms[0]);
            assert_eq!(changed.around, place.around);
            if let DragAmount::Move(_) = drag.amount {
                let (new, _) = look(&after, node);
                for (old, new) in old.into_iter().zip(new) {
                    let expected = drag.moved[0].transform_point3(old.as_dvec3()).as_vec3();
                    assert!((expected - new).length() < 1e-3, "{node}: {expected} {new}");
                }
            }
        }
    }
}

#[test]
fn test_what_moves_together() {
    let package = package();
    let content = Content::from_build(&package).unwrap();
    let Shown::Scene(data) = &content.shown else {
        panic!("it is no scene");
    };
    let together = |nodes: &[usize]| {
        let nodes = nodes.iter().copied().collect();
        let places = places_to_move(data.tree(), &content.details, &nodes)?;
        Some(places.iter().map(|(node, _)| *node).collect::<Vec<_>>())
    };
    assert_eq!(together(&[]), None);
    assert_eq!(together(&[0, 1, 6]), Some(vec![0, 1, 6]));
    assert_eq!(together(&[2, 3]), Some(vec![2, 3]));
    assert_eq!(together(&[4, 5]), Some(vec![4, 5]));
    // What is inside of another one moves with it
    assert_eq!(together(&[0, 1, 2, 5]), Some(vec![0, 1]));
    // An item and a part of another one, parts of two copies, and parts of different objects
    assert_eq!(together(&[0, 2]), None);
    assert_eq!(together(&[2, 8]), None);
    assert_eq!(together(&[2, 4]), None);
}

fn matrix(transform: &[f64; 12]) -> DMat4 {
    DMat4::from_cols_array(&Transform(*transform).to_column_major_matrix()).transpose()
}

#[test]
fn test_several_nodes_are_dragged_together() {
    let turn = GizmoHandle::Turn(2);
    for nodes in [vec![0, 1, 6], vec![2, 3], vec![4, 5]] {
        for (handle, turns_each) in [
            (GizmoHandle::Move(0), false),
            (GizmoHandle::MoveAcross(1), false),
            (turn, false),
            (turn, true),
        ] {
            let mut package = package();
            let original = package.clone();
            let before = Content::from_build(&package).unwrap();
            let Shown::Scene(data) = &before.shown else {
                panic!("it is no scene");
            };
            let selected: BTreeSet<_> = nodes.iter().copied().collect();
            let places = places_to_move(data.tree(), &before.details, &selected).unwrap();
            let around = places[0].1.around;
            let (min, max) = data.tree().bounds(&selected, data.boxes()).unwrap();
            let middle = data.bounds().center();
            let center = center_to_move((min + middle, max + middle), &around);
            let visible = matrix(&around).transform_point3(DVec3::from_array(center));
            let expected = (middle + (min + max) / 2.0).as_dvec3();
            assert!(visible.distance(expected) < 0.01, "{visible} {expected}");

            let (_, camera) = look(&before, nodes[0]);
            let transforms: Vec<_> = places.iter().map(|(_, place)| place.transform).collect();
            let gizmo =
                Gizmo::around_center(&camera, SIZE, transforms.clone(), around, center).unwrap();
            let gizmo = gizmo.with_turns_each(turns_each);
            let steps = DragSteps {
                unit: 1.0,
                is_round: false,
            };
            let shapes = gizmo.shapes();
            let shape = shapes.iter().find(|shape| shape.handle == handle).unwrap();
            let from = shape.points[0];
            let to = from + Vec2::new(0.05, 0.08);
            let drag = gizmo.drag(handle, from, to, steps).unwrap();

            // They keep their arrangement, unless each turns on its own
            let is_same = drag
                .moved
                .iter()
                .all(|moved| moved.abs_diff_eq(drag.moved[0], 1e-9));
            assert_eq!(is_same, !turns_each, "{nodes:?}");
            let moved_center = matrix(&around).transform_point3(DVec3::from_array(drag.center));
            if !turns_each {
                let expected = drag.moved[0].transform_point3(visible);
                assert!(moved_center.distance(expected) < 1e-9);
            }

            let mut values = Vec::new();
            for (i, (_, place)) in places.iter().enumerate() {
                let (old, new) = (&transforms[i], &drag.transforms[i]);
                assert_ne!(old, new);
                if turns_each {
                    assert_eq!(old[9..], new[9..]);
                }
                // The preview is where the file says
                let preview = drag.moved[i] * matrix(&around) * matrix(old);
                assert!(preview.abs_diff_eq(matrix(&around) * matrix(new), 1e-8));
                for (key, numbers) in [("rotation", &new[..9]), ("position", &new[9..])] {
                    let numbers: Vec<_> = numbers.iter().map(ToString::to_string).collect();
                    let key = FieldKey {
                        part: place.part.clone(),
                        id: place.id,
                        name: format!("{}.{key}", place.name),
                    };
                    values.push((key, numbers.join(" ")));
                }
            }

            let change = Change::SetAll(values.clone());
            let (undo, _) = apply_change(&mut package, &change, "").unwrap();
            let after = Content::from_build(&package).unwrap();
            for (node, transform) in nodes.iter().zip(&drag.transforms) {
                let place = after.details[*node].place.as_ref().unwrap();
                assert_eq!(place.transform, *transform);
            }
            undo.apply(&mut package);
            assert_eq!(package, original);

            // All or nothing
            values.last_mut().unwrap().1 = "1 2".to_string();
            assert!(apply_change(&mut package, &Change::SetAll(values), "").is_err());
            assert_eq!(package, original);
        }
    }
}
