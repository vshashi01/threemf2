//! Changing links between nodes, and adding and deleting nodes.

use std::io::Cursor;

use pretty_assertions::assert_eq;
use threemf2::model::builder::{ModelBuilder, ObjectId};
use threemf2::model::domain::beamlattice::ClippingMode;
use threemf2::model::domain::boolean::BooleanOperation;
use threemf2::model::domain::model::Unit;
use threemf2::model::domain::slice::SliceStack;
use threemf2::model::domain::transform::Transform;
use threemf2::model::domain::types::{OptionalResourceId, OptionalResourceIndex, PathResource};
use threemf2::package::ThreemfPackage;
use threemf2::package::builder::ThreemfPackageBuilder;
use threemf2::threemf_namespaces::ThreemfNamespace;
use threemf2_viewer::{
    Change, Content, FieldKey, FieldPage, Graph, ImportItems, LinkKey, NewNode, NodeKey, Undo,
    apply_change, import_objects, save_package,
};

const PART: &str = "/3D/part.model";
const UUID: &str = "11111111-2222-4333-8444-555555555550";

const RED: u32 = 1;
const TWO: u32 = 2;
const MESH: u32 = 3;
const PAINTED: u32 = 4;
const LATTICE: u32 = 5;
const SHAPE: u32 = 6;
const ASSEMBLY: u32 = 7;
const OUTER: u32 = 8;
const SLICES: u32 = 20;
/// The mesh of the other model part.
const OTHER: u32 = 1;

fn add_mesh(model: &mut ModelBuilder, name: &str, colors: &[(u32, u32)]) -> ObjectId {
    let mesh = model.add_mesh_object(|mesh| {
        mesh.name(name)
            .add_vertices(&[[0.0; 3], [10.0, 0.0, 0.0], [0.0, 10.0, 0.0]]);
        for (group, index) in colors {
            let index = OptionalResourceIndex::new(*index);
            let group = OptionalResourceId::new(*group);
            mesh.add_triangle_with_properties(&[0, 1, 2], index, index, index, group);
        }
        mesh.add_triangle(&[0, 1, 2]);
        Ok(())
    });
    mesh.unwrap()
}

fn package() -> ThreemfPackage {
    let mut model = ModelBuilder::new(Unit::Millimeter, true);
    let red = model.add_base_materials(|group| {
        group.add_base("Red", "#FF0000");
    });
    let two = model.add_base_materials(|group| {
        group
            .add_base("Green", "#00FF00")
            .add_base("Blue", "#0000FF");
    });
    let mesh = add_mesh(&mut model, "Mesh", &[]);
    add_mesh(&mut model, "Painted", &[(red, 0), (two, 1), (red, 0)]);
    let lattice = model.add_mesh_object(|object| {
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
    });
    lattice.unwrap();
    let shape = model.add_booleanshape_object(|shape| {
        shape
            .name("Shape")
            .base_object(mesh, BooleanOperation::Difference);
        shape.add_boolean(mesh);
        Ok(())
    });
    let shape = shape.unwrap();
    let mut assembly = |name: &str, parts: &[ObjectId]| {
        let assembly = model.add_components_object(|components| {
            components.name(name);
            for part in parts {
                components.add_component(*part);
            }
            Ok(())
        });
        assembly.unwrap()
    };
    let inner = assembly("Assembly", &[mesh, shape, mesh]);
    let outer = assembly("Outer", &[inner]);
    model.add_build(None).unwrap();
    for object in [outer, mesh, outer] {
        model.add_build_item(object).unwrap();
    }

    let mut other = ModelBuilder::new(Unit::Millimeter, false);
    add_mesh(&mut other, "Other", &[]);
    let mut package = ThreemfPackageBuilder::new();
    package.set_root_model(model.build().unwrap());
    package.add_model(PART, other.build().unwrap()).unwrap();
    let mut package = package.build().unwrap();
    package.root.resources.slicestack.push(SliceStack {
        id: SLICES,
        zbottom: None,
        slice: Vec::new(),
        sliceref: Vec::new(),
        any_extensions: Default::default(),
    });
    package
}

fn node(id: impl Into<Option<u32>>) -> NodeKey {
    NodeKey {
        part: None,
        id: id.into(),
    }
}

fn other() -> NodeKey {
    NodeKey {
        part: Some(PathResource::try_from(PART).unwrap()),
        id: Some(OTHER),
    }
}

fn link(source: u32, user: impl Into<Option<u32>>, role: &str) -> LinkKey {
    LinkKey {
        source: node(source),
        user: node(user),
        role: role.into(),
    }
}

fn connect(source: u32, user: impl Into<Option<u32>>) -> Change {
    Change::Connect {
        source: node(source),
        user: node(user),
    }
}

fn reconnect(link: LinkKey, source: u32) -> Change {
    Change::Reconnect {
        link,
        source: node(source),
    }
}

fn place(id: impl Into<Option<u32>>, name: &str) -> Change {
    Change::RemovePlace(FieldKey {
        part: None,
        id: id.into(),
        name: name.into(),
    })
}

/// Returns what a node uses as `role: name × count`, sorted.
fn inputs(package: &ThreemfPackage, id: impl Into<Option<u32>>) -> Vec<String> {
    let graph = Graph::new(package);
    let id = id.into();
    let nodes = &graph.nodes;
    let user = nodes.iter().position(|n| n.id == id && n.part.is_none());
    let links = graph.links.iter().filter(|link| Some(link.user) == user);
    let mut inputs: Vec<_> = links
        .map(|link| {
            format!(
                "{}: {} × {}",
                link.role, nodes[link.source].name, link.count
            )
        })
        .collect();
    inputs.sort();
    inputs
}

/// Applies a change, and checks that it can be undone and saved.
fn apply(package: &mut ThreemfPackage, change: &Change) -> Option<NodeKey> {
    let before = package.root.clone();
    let (undo, _) = apply_change(package, change, UUID).unwrap();
    assert!(package.root != before, "{change:?} changes nothing");
    undo.apply(package);
    assert!(package.root == before, "{change:?} is not undone");
    let (_, created) = apply_change(package, change, UUID).unwrap();

    let file = save_package(package).unwrap();
    let saved = ThreemfPackage::from_reader(Cursor::new(file), true).unwrap();
    let mut seen = Vec::new();
    for object in &saved.root.resources.object {
        for component in object
            .get_components_object()
            .iter()
            .flat_map(|c| &c.component)
        {
            assert!(component.path.is_some() || seen.contains(&component.objectid));
        }
        seen.push(object.id);
    }
    assert_eq!(
        Graph::new(&saved).links.len(),
        Graph::new(package).links.len()
    );
    created
}

fn error(package: &mut ThreemfPackage, change: &Change) -> String {
    let before = package.root.clone();
    let result = apply_change(package, change, UUID);
    assert!(package.root == before, "{change:?} changes something");
    match result {
        Ok(_) => panic!("{change:?} is possible"),
        Err(error) => error.to_string(),
    }
}

#[test]
fn test_objects_can_be_added() {
    let mut package = package();
    apply(&mut package, &connect(SHAPE, None));
    assert_eq!(
        inputs(&package, None),
        ["item: Mesh × 1", "item: Outer × 2", "item: Shape × 1"]
    );
    // The base does not need to be there twice
    apply(&mut package, &connect(PAINTED, SHAPE));
    assert_eq!(
        inputs(&package, SHAPE),
        ["base: Mesh × 1", "operand: Painted × 1"]
    );
    apply(&mut package, &connect(MESH, SHAPE));
    assert_eq!(
        inputs(&package, SHAPE),
        [
            "base: Mesh × 1",
            "operand: Mesh × 1",
            "operand: Painted × 1"
        ]
    );
    // Only the base can be another shape
    let outer = Change::Create {
        node: NewNode::BooleanShape,
        from: node(PAINTED),
    };
    let outer = apply(&mut package, &outer).unwrap().id.unwrap();
    apply(&mut package, &connect(SHAPE, outer));
    assert_eq!(
        inputs(&package, outer),
        ["base: Shape × 1", "operand: Painted × 1"]
    );
    apply(&mut package, &connect(LATTICE, ASSEMBLY));
    assert_eq!(
        inputs(&package, ASSEMBLY),
        [
            "component: Lattice × 1",
            "component: Mesh × 2",
            "component: Shape × 1"
        ]
    );
    Content::from_build(&package).unwrap();
}

#[test]
fn test_objects_can_be_replaced() {
    let mut package = package();
    apply(&mut package, &reconnect(link(OUTER, None, "item"), LATTICE));
    assert_eq!(
        inputs(&package, None),
        ["item: Lattice × 2", "item: Mesh × 1"]
    );
    // Only the places with the same role
    apply(&mut package, &reconnect(link(MESH, SHAPE, "base"), PAINTED));
    assert_eq!(
        inputs(&package, SHAPE),
        ["base: Painted × 1", "operand: Mesh × 1"]
    );
    let clipping = link(MESH, LATTICE, "clipping mesh");
    apply(&mut package, &reconnect(clipping, PAINTED));
    assert_eq!(inputs(&package, LATTICE), ["clipping mesh: Painted × 1"]);
    apply(
        &mut package,
        &reconnect(link(MESH, ASSEMBLY, "component"), LATTICE),
    );
    assert_eq!(
        inputs(&package, ASSEMBLY),
        ["component: Lattice × 2", "component: Shape × 1"]
    );
}

#[test]
fn test_links_and_places_can_be_removed() {
    let mut package = package();
    apply(&mut package, &place(None, "item.0.position"));
    assert_eq!(
        inputs(&package, None),
        ["item: Mesh × 1", "item: Outer × 1"]
    );
    apply(
        &mut package,
        &Change::Disconnect(link(MESH, ASSEMBLY, "component")),
    );
    assert_eq!(inputs(&package, ASSEMBLY), ["component: Shape × 1"]);
    let clipping = link(MESH, LATTICE, "clipping mesh");
    apply(&mut package, &Change::Disconnect(clipping));
    let lattice = package.root.resources.object[2].get_mesh().unwrap();
    assert_eq!(lattice.beamlattice.as_ref().unwrap().clippingmode, None);
}

fn combine(base: usize, operands: &[usize], operation: BooleanOperation) -> Change {
    Change::Combine {
        base,
        operands: operands.to_vec(),
        operation,
    }
}

#[test]
fn test_items_can_be_combined() {
    let mut package = package();
    for object in [PAINTED, SHAPE] {
        apply(&mut package, &connect(object, None));
    }
    apply(
        &mut package,
        &Change::Connect {
            source: other(),
            user: node(None),
        },
    );
    // The mesh is turned around Z
    let transforms = [
        (1, [0., 1., 0., -1., 0., 0., 0., 0., 1., 5., 6., 7.]),
        (3, [1., 0., 0., 0., 1., 0., 0., 0., 1., 5., 8., 7.]),
    ];
    for (i, transform) in transforms {
        package.root.build.item[i].transform = Some(Transform(transform));
    }

    let cut = combine(1, &[5, 3], BooleanOperation::Difference);
    let cut = apply(&mut package, &cut).unwrap().id.unwrap();
    let items = &package.root.build.item;
    let ids: Vec<_> = items.iter().map(|item| item.objectid).collect();
    assert_eq!(ids, [OUTER, OUTER, SHAPE, cut]);
    assert_eq!(items[3].transform, Some(Transform(transforms[0].1)));
    let object = package.root.resources.object.last().unwrap();
    assert_eq!(
        object.name.as_ref().unwrap().to_string(),
        "Mesh without 2 others"
    );
    let shape = object.get_boolean_shape_object().unwrap();
    assert_eq!(shape.operation, BooleanOperation::Difference);
    assert_eq!((shape.objectid, &shape.transform), (MESH, &None));
    // 2 further in Y is 2 further in X before the turn
    let back = [0., -1., 0., 1., 0., 0., 0., 0., 1., 2., 0., 0.];
    assert_eq!(shape.booleans[0].objectid, PAINTED);
    assert_eq!(shape.booleans[0].transform, Some(Transform(back)));
    assert_eq!(shape.booleans[1].path, other().part);
    Content::from_build(&package).unwrap();

    // A shape can only be the base, so it is if the order does not matter
    apply(&mut package, &connect(MESH, None));
    let text = error(
        &mut package,
        &combine(4, &[3], BooleanOperation::Difference),
    );
    assert!(text.contains("Only its base"), "{text}");
    let join = combine(4, &[3], BooleanOperation::Union);
    let join = apply(&mut package, &join).unwrap().id;
    let object = package.root.resources.object.last().unwrap();
    let shape = object.get_boolean_shape_object().unwrap();
    assert_eq!(shape.objectid, cut);
    assert_eq!(package.root.build.item[3].objectid, join.unwrap());

    for (base, operands) in [
        (0, vec![]),
        (0, vec![0]),
        (0, vec![9]),
        (0, vec![2]),
        (9, vec![1]),
    ] {
        error(
            &mut package,
            &combine(base, &operands, BooleanOperation::Union),
        );
    }
}

fn count(link: LinkKey, count: usize) -> Change {
    Change::SetCount { link, count }
}

#[test]
fn test_copies_are_next_to_each_other() {
    let mut package = package();
    let boxes = |package: &ThreemfPackage| -> Vec<[f64; 4]> {
        let items = package.root.build.item.iter();
        let positions = items.filter(|item| item.objectid == MESH).map(|item| {
            let transform = item.transform.as_ref();
            transform.map_or([0.0; 2], |t| [t.0[9], t.0[10]])
        });
        // The mesh is 10 wide and deep
        positions.map(|[x, y]| [x, y, x + 10.0, y + 10.0]).collect()
    };
    apply(&mut package, &count(link(MESH, None, "item"), 3));
    assert_eq!(
        boxes(&package)[..2],
        [[0.0, 0.0, 10.0, 10.0], [15.0, 0.0, 25.0, 10.0]]
    );
    assert_eq!(boxes(&package)[2], [30.0, 0.0, 40.0, 10.0]);

    // They are in several rows
    apply(&mut package, &count(link(MESH, None, "item"), 100));
    let all = boxes(&package);
    assert_eq!(all.len(), 100);
    assert!(all.iter().any(|a| a[1] > 50.0));
    for (i, a) in all.iter().enumerate() {
        for b in &all[..i] {
            let gap = (a[0] - b[2]).max(b[0] - a[2]);
            let gap = gap.max(a[1] - b[3]).max(b[1] - a[3]);
            assert!(gap > 4.999, "{a:?} {b:?}");
        }
    }
    apply(&mut package, &count(link(MESH, None, "item"), 2));
    assert_eq!(boxes(&package), all[..2]);
    // The other items stay
    assert_eq!(
        inputs(&package, None),
        ["item: Mesh × 2", "item: Outer × 2"]
    );

    apply(&mut package, &count(link(SHAPE, ASSEMBLY, "component"), 4));
    assert!(inputs(&package, ASSEMBLY).contains(&"component: Shape × 4".to_string()));
    for (link, wrong) in [
        (link(MESH, None, "item"), 0),
        (link(MESH, None, "item"), 10_001),
        (link(MESH, SHAPE, "operand"), 2),
        (link(LATTICE, None, "item"), 2),
    ] {
        error(&mut package, &count(link, wrong));
    }
}

#[test]
fn test_items_can_be_copied_and_removed_together() {
    let mut package = package();
    let x = |package: &ThreemfPackage| -> Vec<(u32, f64)> {
        let items = package.root.build.item.iter();
        let x = items.map(|item| {
            (
                item.objectid,
                item.transform.as_ref().map_or(0.0, |t| t.0[9]),
            )
        });
        x.collect()
    };
    let mut shift = package.root.build.item[0].clone();
    shift.objectid = MESH;
    shift.transform = Some(Transform([1., 0., 0., 0., 1., 0., 0., 0., 1., 20., 0., 0.]));
    package.root.build.item = vec![package.root.build.item[1].clone(), shift];
    // They keep the distance to each other, and the order does not matter
    apply(&mut package, &Change::CopyItems(vec![1, 0, 1]));
    assert_eq!(
        x(&package),
        [(MESH, 0.0), (MESH, 20.0), (MESH, 35.0), (MESH, 55.0)]
    );
    apply(&mut package, &Change::RemoveItems(vec![3, 0]));
    assert_eq!(x(&package), [(MESH, 20.0), (MESH, 35.0)]);
    for wrong in [vec![], vec![2]] {
        error(&mut package, &Change::CopyItems(wrong.clone()));
        error(&mut package, &Change::RemoveItems(wrong));
    }
    // The build can be empty
    apply(&mut package, &Change::RemoveItems(vec![0, 1]));
    assert_eq!(inputs(&package, None), [""; 0]);
}

#[test]
fn test_copies_have_their_own_uuids() {
    let mut package = package();
    package.root.build.item[1].uuid = Some(UUID.into());
    // Close to the end of the last digits
    let uuid = "11111111-2222-4333-8444-fffffffffffe";
    let change = count(link(MESH, None, "item"), 5);
    apply_change(&mut package, &change, uuid).unwrap();
    let items = package.root.build.item.iter();
    let uuids: Vec<_> = items
        .filter_map(|item| item.uuid.as_ref()?.to_string())
        .collect();
    assert_eq!(uuids.len(), 5);
    assert_eq!(uuids[1], uuid);
    assert_eq!(uuids[3], "11111111-2222-4333-8444-000000000000");
}

#[test]
fn test_objects_of_other_model_files_can_be_used() {
    let mut package = package();
    let change = Change::Connect {
        source: other(),
        user: node(ASSEMBLY),
    };
    let extensions = package.root.requiredextensions.clone();
    assert!(!extensions.get().contains(&ThreemfNamespace::Prod));
    apply(&mut package, &change);
    assert!(inputs(&package, ASSEMBLY).contains(&"component: Other × 1".to_string()));
    let extensions = package.root.requiredextensions.get();
    assert!(extensions.contains(&ThreemfNamespace::Prod));
    let assembly = package.root.resources.object[4].get_components_object();
    let component = assembly.unwrap().component.last().unwrap();
    let uuid = component.uuid.as_ref().and_then(|uuid| uuid.to_string());
    assert_eq!(uuid.as_deref(), Some(UUID));
}

#[test]
fn test_colors_can_be_changed() {
    let mut package = package();
    apply(&mut package, &connect(TWO, MESH));
    assert_eq!(inputs(&package, MESH), ["colors: Green + 1 × 1"]);
    let mut pindex = FieldKey {
        part: None,
        id: Some(MESH),
        name: "pindex".into(),
    };
    let fields = FieldPage::new(&package, None, Some(MESH), 0, 1).fields;
    let field = fields.iter().find(|field| field.key == pindex);
    assert_eq!(field.unwrap().value, "1");
    let set = |key: &FieldKey, value: &str| Change::Set {
        key: key.clone(),
        value: value.into(),
    };
    apply(&mut package, &set(&pindex, "2"));
    for wrong in ["0", "3", "", "x"] {
        let text = error(&mut package, &set(&pindex, wrong));
        assert_eq!(text, "the number has to be between 1 and 2");
    }
    pindex.id = Some(PAINTED);
    error(&mut package, &set(&pindex, "1"));

    // The other colors of the triangles stay
    apply(&mut package, &reconnect(link(RED, PAINTED, "colors"), TWO));
    assert_eq!(inputs(&package, PAINTED), ["colors: Green + 1 × 1"]);
    let too_few = reconnect(link(TWO, PAINTED, "colors"), RED);
    assert!(error(&mut package, &too_few).contains("more colors than there are"));
    apply(
        &mut package,
        &Change::Disconnect(link(TWO, PAINTED, "colors")),
    );
    assert_eq!(inputs(&package, PAINTED), [""; 0]);
}

#[test]
fn test_slices_can_be_changed() {
    let mut package = package();
    apply(&mut package, &connect(SLICES, MESH));
    assert_eq!(
        inputs(&package, MESH),
        [format!("slices: Slices {SLICES} × 1")]
    );
    apply(
        &mut package,
        &Change::Disconnect(link(SLICES, MESH, "slices")),
    );
    assert_eq!(inputs(&package, MESH), [""; 0]);
}

fn set_place(id: impl Into<Option<u32>>, name: &str, value: &str) -> Change {
    Change::Set {
        key: FieldKey {
            part: None,
            id: id.into(),
            name: name.into(),
        },
        value: value.into(),
    }
}

#[test]
fn test_every_object_can_have_slices() {
    let mut package = package();
    for id in [MESH, SHAPE, ASSEMBLY, LATTICE] {
        apply(&mut package, &connect(SLICES, id));
        let slices = format!("slices: Slices {SLICES} × 1");
        assert!(inputs(&package, id).contains(&slices));
        apply(
            &mut package,
            &Change::Disconnect(link(SLICES, id, "slices")),
        );
    }
}

#[test]
fn test_slices_keep_objects_upright() {
    let mut package = package();
    // The build has the outer assembly, the mesh, and the outer assembly again
    apply(&mut package, &connect(SLICES, ASSEMBLY));
    for tilt in [
        set_place(None, "item.0.rotation", "30 0 0"),
        set_place(None, "item.2.rotation", "0 180 0"),
        set_place(OUTER, "component.0.rotation", "0 30 0"),
    ] {
        let text = error(&mut package, &tilt);
        assert!(text.contains("only be turned around Z"), "{text}");
    }
    apply(&mut package, &set_place(None, "item.0.rotation", "0 0 30"));
    apply(&mut package, &set_place(None, "item.0.position", "5 6 7"));
    // Others can be tilted, but get no slices then
    apply(&mut package, &set_place(None, "item.1.rotation", "30 0 0"));
    let text = error(&mut package, &connect(SLICES, MESH));
    assert!(text.contains("Mesh is tilted"), "{text}");
    let higher = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 2.0, 0.0, 0.0, 0.0];
    package.root.build.item[1].transform = Some(Transform(higher));
    let text = error(&mut package, &connect(SLICES, MESH));
    assert!(text.contains("scaled in height"), "{text}");

    apply(
        &mut package,
        &Change::Disconnect(link(SLICES, ASSEMBLY, "slices")),
    );
    apply(&mut package, &set_place(None, "item.0.rotation", "30 0 0"));
}

#[test]
fn test_sliced_objects_are_saved_with_exact_zeros() {
    let mut package = package();
    apply(&mut package, &connect(SLICES, MESH));
    // Those are what turning around Z can lead to
    let turned = "0 1 -0 -1 0 -1e-17 -0 -0 0.9999999999999999";
    let turn = set_place(None, "item.1.rotation", turned);
    apply_change(&mut package, &turn, UUID).unwrap();
    let file = save_package(&package).unwrap();
    let saved = ThreemfPackage::from_reader(Cursor::new(file), true).unwrap();
    let Transform(values) = saved.root.build.item[1].transform.as_ref().unwrap();
    let exact = [0.0, 1.0, 0.0, -1.0, 0.0, 0.0, 0.0, 0.0, 1.0f64];
    assert_eq!(values[..9], exact);
    for i in [2, 5, 6, 7] {
        assert!(values[i].is_sign_positive(), "{values:?}");
    }

    // It can be moved in all directions
    let change = set_place(None, "item.1.position", "1 2 3");
    apply(&mut package, &change);
}

#[test]
fn test_slices_keep_what_an_object_is_made_of() {
    let mut package = package();
    apply(&mut package, &connect(SLICES, ASSEMBLY));
    let changes = [
        connect(MESH, ASSEMBLY),
        reconnect(link(MESH, ASSEMBLY, "component"), PAINTED),
        Change::Disconnect(link(SHAPE, ASSEMBLY, "component")),
        place(ASSEMBLY, "component.0.position"),
        set_place(ASSEMBLY, "component.0.position", "1 2 3"),
        // Also of what is inside
        connect(PAINTED, SHAPE),
        set_place(SHAPE, "operand.0.position", "1 2 3"),
        set_place(SHAPE, "operation", "union"),
        Change::Delete(node(SHAPE)),
    ];
    for change in &changes {
        let text = error(&mut package, change);
        assert!(text.contains("has slices"), "{change:?}: {text}");
    }
    // These do not change the shape
    apply(&mut package, &set_place(ASSEMBLY, "name", "Other"));
    apply(&mut package, &connect(RED, MESH));
    apply(&mut package, &connect(ASSEMBLY, None));
    apply(&mut package, &connect(MESH, OUTER));

    apply(
        &mut package,
        &Change::Disconnect(link(SLICES, ASSEMBLY, "slices")),
    );
    for change in &changes[..2] {
        apply(&mut package, change);
    }
}

#[test]
fn test_toolpaths_keep_the_build() {
    const TOOLPATH: u32 = 30;
    let mut model = ModelBuilder::new(Unit::Millimeter, true);
    model.make_production_extension_required().unwrap();
    let toolpath = model.add_toolpath_resource(|toolpath| {
        toolpath
            .uuid(UUID)
            .unit_factor(0.01)
            .add_profile(UUID, "contour", |_| {});
        Ok(())
    });
    toolpath.unwrap();
    model.add_build(Some(UUID.into())).unwrap();
    let mut toolpath = model.build().unwrap().resources.toolpathresource.remove(0);
    toolpath.id = TOOLPATH;
    let mut package = package();
    package.root.resources.toolpathresource.push(toolpath);
    apply(&mut package, &connect(TOOLPATH, None));

    let changes = [
        set_place(None, "item.0.position", "1 2 3"),
        set_place(None, "item.0.rotation", "0 0 30"),
        set_place(SHAPE, "operand.0.position", "1 2 3"),
        set_place(ASSEMBLY, "type", "support"),
        connect(PAINTED, None),
        connect(SLICES, MESH),
        Change::RemoveItems(vec![1]),
        Change::CopyItems(vec![1]),
        Change::Delete(node(OUTER)),
    ];
    for change in &changes {
        let text = error(&mut package, change);
        assert!(text.contains("toolpaths"), "{change:?}: {text}");
    }
    let source = self::package();
    for (items, is_possible) in [(ImportItems::One, false), (ImportItems::None, true)] {
        let before = package.root.clone();
        let result = import_objects(&mut package, &source, &[node(MESH)], &[], items, UUID);
        assert_eq!(result.is_ok(), is_possible);
        assert_eq!(package.root == before, !is_possible);
        if let Ok(imported) = result {
            imported.undo.apply(&mut package);
        }
    }

    // Names, colors and what is not in the build do not matter
    apply(&mut package, &set_place(MESH, "name", "Other"));
    apply(&mut package, &connect(RED, MESH));
    apply(&mut package, &connect(SLICES, PAINTED));

    apply(
        &mut package,
        &Change::Disconnect(link(TOOLPATH, None, "toolpath")),
    );
    apply(&mut package, &changes[0]);
}

#[test]
fn test_nodes_can_be_created() {
    let mut package = package();
    let create = |node, from| Change::Create { node, from };
    let assembly = create(NewNode::Assembly, node(OUTER));
    let assembly = apply(&mut package, &assembly).unwrap();
    // Slices have the highest id
    assert_eq!(assembly, node(SLICES + 1));
    assert_eq!(inputs(&package, SLICES + 1), ["component: Outer × 1"]);
    // It comes later in the file than what uses it now
    apply(&mut package, &create(NewNode::Assembly, node(MESH)));
    apply(&mut package, &connect(SLICES + 2, ASSEMBLY));

    let shape = create(NewNode::BooleanShape, node(PAINTED));
    let shape = apply(&mut package, &shape).unwrap().id;
    assert_eq!(
        inputs(&package, shape),
        ["base: Painted × 1", "operand: Painted × 1"]
    );
    let set = Change::Set {
        key: FieldKey {
            part: None,
            id: shape,
            name: "operation".into(),
        },
        value: "intersection".into(),
    };
    apply(&mut package, &set);

    let material = create(NewNode::Material, node(None));
    let material = apply(&mut package, &material).unwrap().id.unwrap();
    apply(&mut package, &connect(material, MESH));
    assert_eq!(inputs(&package, MESH), ["colors: New material × 1"]);
    let colors = create(NewNode::Colors, node(None));
    let colors = apply(&mut package, &colors).unwrap().id.unwrap();
    apply(&mut package, &connect(colors, MESH));
    assert_eq!(package.root.resources.colorgroup.len(), 1);

    let in_part = create(NewNode::Assembly, other());
    let (_, in_part) = apply_change(&mut package, &in_part, UUID).unwrap();
    let in_part = in_part.unwrap();
    assert_eq!((in_part.part, in_part.id), (other().part, Some(OTHER + 1)));
}

#[test]
fn test_nodes_can_be_deleted() {
    let mut package = package();
    apply(&mut package, &Change::Delete(node(RED)));
    assert_eq!(inputs(&package, PAINTED), ["colors: Green + 1 × 1"]);
    apply(&mut package, &Change::Delete(node(OUTER)));
    assert_eq!(inputs(&package, None), ["item: Mesh × 1"]);
    // Everything stays if a part of it is not possible
    let text = error(&mut package, &Change::Delete(node(MESH)));
    assert!(text.contains("it is still used by Shape"), "{text}");
    for id in [ASSEMBLY, SHAPE, MESH, SLICES] {
        apply(&mut package, &Change::Delete(node(id)));
    }
    assert_eq!(inputs(&package, None), [""; 0]);

    // Also links to something that is missing
    package.root.resources.object[0].pid = OptionalResourceId::new(77);
    apply(&mut package, &Change::Delete(node(77)));
    error(&mut package, &Change::Delete(node(None)));
    error(&mut package, &Change::Delete(node(77)));
}

#[test]
fn test_wrong_links_change_nothing() {
    let mut package = package();
    let from_part = Change::Connect {
        source: node(MESH),
        user: other(),
    };
    let base = |user| link(MESH, user, "base");
    for (change, text) in [
        (connect(OUTER, ASSEMBLY), "cannot contain itself"),
        (connect(ASSEMBLY, ASSEMBLY), "cannot contain itself"),
        (
            reconnect(link(SHAPE, ASSEMBLY, "component"), OUTER),
            "cannot contain itself",
        ),
        (connect(ASSEMBLY, SHAPE), "cannot contain itself"),
        (reconnect(base(SHAPE), ASSEMBLY), "has to be a mesh or"),
        (reconnect(base(SHAPE), RED), "cannot be used as base"),
        (
            reconnect(link(MESH, LATTICE, "clipping mesh"), SHAPE),
            "has to be a mesh",
        ),
        (
            reconnect(link(MESH, LATTICE, "clipping mesh"), LATTICE),
            "cannot contain itself",
        ),
        (connect(SHAPE, MESH), "a mesh cannot contain"),
        (connect(RED, ASSEMBLY), "only meshes have colors"),
        (connect(SLICES, RED), "cannot be linked"),
        (connect(RED, None), "cannot be linked"),
        (connect(99, None), "missing"),
        (from_part, "a mesh cannot contain"),
        (Change::Disconnect(base(SHAPE)), "needs a base"),
        (
            Change::Disconnect(link(MESH, SHAPE, "operand")),
            "at least one operand",
        ),
        (
            Change::Disconnect(link(RED, None, "item")),
            "not there anymore",
        ),
        (place(OUTER, "component.0"), "at least one object"),
        (place(ASSEMBLY, "component.9"), "not there anymore"),
        (
            Change::Create {
                node: NewNode::BooleanShape,
                from: node(SHAPE),
            },
            "have to be meshes",
        ),
        (
            Change::Create {
                node: NewNode::Assembly,
                from: node(RED),
            },
            "needs an object",
        ),
    ] {
        let error = error(&mut package, &change);
        assert!(error.contains(text), "{change:?}: {error}");
    }
}

#[test]
fn test_all_changes_can_be_undone() {
    let mut package = package();
    let before = package.root.clone();
    let changes = [
        Change::Disconnect(link(OUTER, None, "item")),
        connect(LATTICE, ASSEMBLY),
        place(ASSEMBLY, "component.1"),
        Change::Create {
            node: NewNode::Assembly,
            from: node(MESH),
        },
        connect(SLICES + 1, None),
        connect(TWO, PAINTED),
        Change::Delete(node(TWO)),
        Change::Delete(node(SLICES + 1)),
    ];
    let undo: Vec<Undo> = changes
        .iter()
        .map(|change| apply_change(&mut package, change, UUID).unwrap().0)
        .collect();
    undo.into_iter()
        .rev()
        .for_each(|undo| undo.apply(&mut package));
    assert!(package.root == before);
}
