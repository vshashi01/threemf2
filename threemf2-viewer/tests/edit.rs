//! Changing values of a file.

use glam::{Vec2, Vec3};
use pretty_assertions::assert_eq;
use threemf2::model::builder::ModelBuilder;
use threemf2::model::domain::boolean::BooleanOperation;
use threemf2::model::domain::material::ColorGroup;
use threemf2::model::domain::model::Unit;
use threemf2::model::domain::transform::Transform;
use threemf2::model::domain::types::{Color, PathResource};
use threemf2::package::ThreemfPackage;
use threemf2::package::builder::ThreemfPackageBuilder;
use threemf2_viewer::{
    Camera, Content, FieldKey, FieldKind, FieldPage, Graph, Shown, restore_field, set_field,
};

const PART: &str = "/3D/part.model";
const MATERIALS: u32 = 1;
const COLORS: u32 = 50;
const MESH: u32 = 2;
const SHAPE: u32 = 3;
const ASSEMBLY: u32 = 4;

/// An assembly of a boolean shape that cuts a mesh with itself, and a second model part.
fn package() -> ThreemfPackage {
    let mut model = ModelBuilder::new(Unit::Millimeter, true);
    model.add_base_materials(|group| {
        group.add_base("Red", "#FF0000").add_base("Odd", "reddish");
    });
    let mesh = |model: &mut ModelBuilder, name: &str| {
        let result = model.add_mesh_object(|mesh| {
            mesh.name(name)
                .add_vertices(&[[0.0; 3], [10.0, 0.0, 0.0], [0.0, 10.0, 0.0]])
                .add_triangle(&[0, 1, 2]);
            Ok(())
        });
        result.unwrap()
    };
    let part = mesh(&mut model, "Mesh");
    let shape = model
        .add_booleanshape_object(|shape| {
            shape
                .name("Shape")
                .base_object(part, BooleanOperation::Difference);
            shape.add_boolean(part);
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
    model.add_build_item(assembly).unwrap();
    model.add_build_item(part).unwrap();

    let mut other = ModelBuilder::new(Unit::Millimeter, false);
    mesh(&mut other, "Other");
    let mut package = ThreemfPackageBuilder::new();
    package.set_root_model(model.build().unwrap());
    package.add_model(PART, other.build().unwrap()).unwrap();
    let mut package = package.build().unwrap();
    package.root.resources.colorgroup.push(ColorGroup {
        id: COLORS,
        color: vec![threemf2::model::domain::material::ColorElement {
            color: Color::with_alpha(1, 2, 3, 128),
        }],
        any_extensions: Default::default(),
    });
    package
}

fn key(id: impl Into<Option<u32>>, name: &str) -> FieldKey {
    FieldKey {
        part: None,
        id: id.into(),
        name: name.into(),
    }
}

/// Returns the fields of a node as `group / label = value`.
fn fields(package: &ThreemfPackage, id: Option<u32>) -> Vec<String> {
    let page = FieldPage::new(package, None, id, 0, usize::MAX);
    let fields = page.fields.iter();
    fields
        .map(|field| format!("{} / {} = {}", field.group, field.label, field.value))
        .collect()
}

#[test]
fn test_fields_of_nodes() {
    let package = package();
    assert_eq!(
        fields(&package, None),
        [
            "Item 1: Object 4 / Position = 0 0 0",
            "Item 1: Object 4 / Rotation = 0 0 0",
            "Item 1: Object 4 / Part number = ",
            "Item 2: Mesh / Position = 0 0 0",
            "Item 2: Mesh / Rotation = 0 0 0",
            "Item 2: Mesh / Part number = ",
        ]
    );
    assert_eq!(
        fields(&package, Some(MESH)),
        [
            " / Name = Mesh",
            " / Part number = ",
            " / Type = model",
            "Item 2 of the build / Position = 0 0 0",
            "Item 2 of the build / Rotation = 0 0 0",
            "Item 2 of the build / Part number = ",
            "Base of Shape / Position = 0 0 0",
            "Base of Shape / Rotation = 0 0 0",
            "Operand 1 of Shape / Position = 0 0 0",
            "Operand 1 of Shape / Rotation = 0 0 0",
        ]
    );
    assert_eq!(
        fields(&package, Some(SHAPE))[3..],
        [
            " / Operation = difference",
            "Component 1 of Object 4 / Position = 0 0 0",
            "Component 1 of Object 4 / Rotation = 0 0 0",
            "Base: Mesh / Position = 0 0 0",
            "Base: Mesh / Rotation = 0 0 0",
            "Operand 1: Mesh / Position = 0 0 0",
            "Operand 1: Mesh / Rotation = 0 0 0",
        ]
    );
    assert_eq!(
        fields(&package, Some(MATERIALS)),
        [
            "Material 1 / Name = Red",
            "Material 1 / Color = #FF0000",
            "Material 2 / Name = Odd",
            "Material 2 / Color = ",
        ]
    );
    let colors = ["Color 1 / Color = #01020380"];
    assert_eq!(fields(&package, Some(COLORS)), colors);
    assert_eq!(fields(&package, Some(99)), [""; 0]);
}

#[test]
fn test_fields_come_in_pages() {
    let package = package();
    let page = FieldPage::new(&package, None, Some(MESH), 1, 2);
    assert_eq!(page.group_count, 4);
    let groups: Vec<_> = page.fields.iter().map(|field| &field.group).collect();
    let item = "Item 2 of the build";
    assert_eq!(groups, [item, item, item, "Base of Shape", "Base of Shape"]);
}

/// Every field can be changed, is read back as it was written, and leaves no trace once it is restored.
#[test]
fn test_every_field_can_be_changed_and_restored() {
    let original = package();
    let mut package = original.clone();
    let part = PathResource::try_from(PART).unwrap();
    let ids = [None, Some(MATERIALS), Some(MESH), Some(SHAPE)]
        .into_iter()
        .chain([Some(ASSEMBLY), Some(COLORS)]);
    let mut nodes: Vec<_> = ids.map(|id| (None, id)).collect();
    nodes.push((Some(part), Some(1)));

    let mut undo = Vec::new();
    for (part, id) in nodes {
        let read = |package: &ThreemfPackage| {
            FieldPage::new(package, part.as_ref(), id, 0, usize::MAX).fields
        };
        for (i, field) in read(&package).into_iter().enumerate() {
            let value = match field.kind {
                FieldKind::Text => "New",
                // The boolean shape needs it as it is
                FieldKind::ObjectType if id == Some(MESH) => "model",
                FieldKind::ObjectType => "support",
                FieldKind::Operation => "intersection",
                FieldKind::ColorNumber => "1",
                FieldKind::Color => "#0A0B0C0D",
                FieldKind::Position => "1.25 -3 0.46748745",
                FieldKind::Rotation => "10.5 -20 135",
                FieldKind::Length => "1.5",
                FieldKind::Channel => "B",
                FieldKind::TileStyle => "clamp",
                FieldKind::Filter => "linear",
            };
            let old = set_field(&mut package, &field.key, value).unwrap();
            assert_eq!(read(&package)[i].value, value, "{field:?}");
            undo.push((field.key, old));
        }
    }
    assert!(package != original);
    for (key, old) in undo.iter().rev() {
        restore_field(&mut package, key, old).unwrap();
    }
    assert!(package == original);
}

#[test]
fn test_position_keeps_the_rotation() {
    let mut package = package();
    let turned = [0.0, 1.0, 0.0, -1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 5.0, 6.0, 7.0];
    let item = &mut package.root.build.item[0];
    item.transform = Some(Transform(turned));
    let old = set_field(&mut package, &key(None, "item.0.position"), "1 2 3").unwrap();
    assert_eq!(old, "5 6 7");
    let transform = package.root.build.item[0].transform.as_ref().unwrap();
    assert_eq!(transform.0[..9], turned[..9]);
    assert_eq!(transform.0[9..], [1.0, 2.0, 3.0]);
}

#[test]
fn test_rotation_keeps_position_and_scale() {
    let mut package = package();
    let scaled = [2.0, 0.0, 0.0, 0.0, 3.0, 0.0, 0.0, 0.0, 4.0, 5.0, 6.0, 7.0];
    let turned = [0.0, 2.0, 0.0, -3.0, 0.0, 0.0, 0.0, 0.0, 4.0, 5.0, 6.0, 7.0];
    package.root.build.item[0].transform = Some(Transform(scaled));
    let key = key(None, "item.0.rotation");
    let old = set_field(&mut package, &key, "0 0 90").unwrap();
    assert_eq!(old, "2 0 0 0 3 0 0 0 4");
    let transform = |package: &ThreemfPackage| package.root.build.item[0].transform.clone();
    assert_eq!(transform(&package), Some(Transform(turned)));
    assert_eq!(
        fields(&package, None)[1],
        "Item 1: Object 4 / Rotation = 0 0 90"
    );
    restore_field(&mut package, &key, &old).unwrap();
    assert_eq!(transform(&package), Some(Transform(scaled)));

    // Nothing says how something flat is turned
    package.root.build.item[0].transform = Some(Transform([0.0; 12]));
    assert!(set_field(&mut package, &key, "0 0 90").is_err());
    assert!(!fields(&package, None)[1].contains("Rotation"));
}

#[test]
fn test_wrong_values_change_nothing() {
    let original = package();
    let mut package = original.clone();
    for (id, name, value) in [
        (None, "item.0.position", "1 2"),
        (None, "item.0.position", ""),
        (None, "item.0.position", "1 2 NaN"),
        (None, "item.0.position", "1 2 inf"),
        (None, "item.0.position", "1 2 x"),
        (None, "item.9.position", "1 2 3"),
        (None, "item.0.rotation", ""),
        (None, "item.0.rotation", "1 2"),
        (None, "item.0.rotation", "1 2 inf"),
        (None, "item.0.rotation", "1 0 0 0 1 0 0 0"),
        (None, "item.0.rotation", "1 0 0 0 1 0 0 0 NaN"),
        (None, "item.0.scale", "1 2 3"),
        (Some(MESH), "type", "unknown"),
        // It is in the build
        (Some(MESH), "type", "other"),
        // The boolean shape uses it
        (Some(MESH), "type", "support"),
        (Some(MESH), "component.0.position", "1 2 3"),
        (Some(MATERIALS), "base.0.color", "red"),
        (Some(MATERIALS), "base.0.name", " "),
        (Some(COLORS), "color.0", ""),
        (Some(COLORS), "color.1", "#000000"),
        (Some(99), "name", "New"),
    ] {
        let result = set_field(&mut package, &key(id, name), value);
        assert!(result.is_err(), "{name} = {value}");
        assert!(package == original, "{name} = {value}");
    }
    // This one is only used by the assembly
    set_field(&mut package, &key(SHAPE, "type"), "other").unwrap();
}

/// The page keeps the places of the nodes, so they have to stay in the same order.
#[test]
fn test_changes_keep_the_nodes_and_links() {
    let mut package = package();
    let before = Graph::new(&package);
    set_field(&mut package, &key(MESH, "name"), "New").unwrap();
    set_field(&mut package, &key(SHAPE, "base.position"), "1 2 3").unwrap();
    let after = Graph::new(&package);
    let ends = |graph: &Graph| -> Vec<_> {
        graph
            .links
            .iter()
            .map(|l| (l.source, l.user, l.role))
            .collect()
    };
    assert_eq!(ends(&before), ends(&after));
    assert_eq!(after.nodes[1].name, "New");
    assert!(after.links.iter().any(|link| {
        link.places
            .iter()
            .any(|place| place.position == [1.0, 2.0, 3.0])
    }));
}

/// Moving something changes the center of the scene, but everything else stays where it is in the image.
#[test]
fn test_camera_keeps_its_view() {
    let mut package = package();
    let bounds = |package: &ThreemfPackage| match Content::from_build(package).unwrap().shown {
        Shown::Scene(data) => *data.bounds(),
        Shown::Layers(_) => unreachable!(),
    };
    for perspective in [false, true] {
        let mut camera = Camera::around(&bounds(&package));
        camera.set_perspective(perspective);
        camera.fit(1.5);
        camera.zoom(2.0, Vec2::new(0.1, 0.2));
        let point = Vec3::new(10.0, 0.0, 0.0);
        let before = camera.project(point, 1.5).unwrap();

        set_field(&mut package, &key(None, "item.1.position"), "40 -30 20").unwrap();
        camera.keep_view(&bounds(&package));
        let after = camera.project(point, 1.5).unwrap();
        assert!((after - before).length() < 1e-4, "{before} {after}");
        set_field(&mut package, &key(None, "item.1.position"), "0 0 0").unwrap();
    }
}
