//! Changing displacements of a file.

use std::io::Cursor;

use image::{DynamicImage, GrayImage, ImageFormat};
use pretty_assertions::assert_eq;
use threemf2::model::builder::ModelBuilder;
use threemf2::model::domain::boolean::BooleanOperation;
use threemf2::model::domain::material::Texture2DGroup;
use threemf2::model::domain::model::Unit;
use threemf2::model::domain::types::{OptionalResourceIndex, PathResource};
use threemf2::package::ThreemfPackage;
use threemf2::package::builder::ThreemfPackageBuilder;
use threemf2::package::domain::relationship::{Relationship, RelationshipType, Relationships};
use threemf2_viewer::{
    Change, Content, FieldKey, FieldPage, Graph, GraphNodeKind, LinkKey, NodeKey, apply_change,
    save_package,
};

const TEXTURE_TYPE: &str = "http://schemas.microsoft.com/3dmanufacturing/2013/01/3dtexture";
const PART: &str = "/3D/part.model";
const IMAGE: &str = "/3D/Textures/one.png";
const OTHER_IMAGE: &str = "/3D/Textures/two.png";

/// The ids in `add_to`.
const ONE: u32 = 1;
const TWO: u32 = 2;
const DIRECTIONS: u32 = 3;
const GROUP: u32 = 4;
const MESH: u32 = 5;

/// Returns a PNG file with a single color.
fn png(value: u8) -> Vec<u8> {
    let mut bytes = Cursor::new(Vec::new());
    let image = GrayImage::from_pixel(4, 4, [value].into());
    let image = DynamicImage::ImageLuma8(image);
    image.write_to(&mut bytes, ImageFormat::Png).unwrap();
    bytes.into_inner()
}

/// Adds a triangle with a displacement by the first of two images.
fn add_to(model: &mut ModelBuilder) -> threemf2::model::builder::ObjectId {
    let [image, _] = [IMAGE, OTHER_IMAGE].map(|path| {
        let image = model.add_displacement2d(|image| {
            image.path(path)?;
            Ok(())
        });
        image.unwrap()
    });
    let vectors = model.add_norm_vector_group(|group| {
        group.add_norm_vector(0.0, 0.0, 1.0);
    });
    let group = model
        .add_disp2d_group(|group| {
            group
                .displacement_map_id(image)
                .norm_vector_group_id(vectors)
                .height(2.0);
            for [u, v] in [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]] {
                group.add_coord(u, v, 0, None);
            }
        })
        .unwrap();
    model
        .add_displacement_mesh_object(|mesh| {
            mesh.displacement_id(group);
            mesh.add_vertices(&[[0.0; 3], [10.0, 0.0, 0.0], [0.0, 10.0, 0.0]]);
            mesh.add_triangle_advanced(&[0, 1, 2], |triangle| {
                triangle
                    .displacement_index_1(OptionalResourceIndex::new(0))
                    .displacement_index_2(OptionalResourceIndex::new(1))
                    .displacement_index_3(OptionalResourceIndex::new(2))
            });
            Ok(())
        })
        .unwrap()
}

/// The root model and another model part have the same displacements, but only the root model has relationships to them.
fn package() -> ThreemfPackage {
    let mut model = ModelBuilder::new(Unit::Millimeter, true);
    let mesh = add_to(&mut model);
    model.add_build(None).unwrap();
    model.add_build_item(mesh).unwrap();
    let mut other = ModelBuilder::new(Unit::Millimeter, false);
    add_to(&mut other);
    let mut package = ThreemfPackageBuilder::new();
    package.set_root_model(model.build().unwrap());
    package.add_model(PART, other.build().unwrap()).unwrap();
    for (path, value) in [(IMAGE, 100), (OTHER_IMAGE, 200)] {
        let added = package.add_unknown_opc_part(path, "image/png", png(value));
        added.unwrap();
    }
    let mut package = package.build().unwrap();
    let target = |(i, image): (usize, &str)| Relationship {
        id: format!("image{i}").into(),
        target: path(image),
        relationship_type: RelationshipType::Unknown(TEXTURE_TYPE.into()),
    };
    let images = [IMAGE, OTHER_IMAGE].into_iter().enumerate().map(target);
    let root = PathResource::try_from("/_rels/.rels").unwrap();
    let root = &package.relationships[&root].relationships;
    let model = root
        .iter()
        .find(|r| r.relationship_type == RelationshipType::Model);
    let (folder, name) = model.unwrap().target.as_str().rsplit_once('/').unwrap();
    let file = path(&format!("{folder}/_rels/{name}.rels"));
    let own = package.relationships.entry(file).or_insert(Relationships {
        relationships: Vec::new(),
    });
    own.relationships.extend(images);
    package
}

fn path(path: &str) -> PathResource {
    PathResource::try_from(path).unwrap()
}

fn node(id: u32) -> NodeKey {
    NodeKey {
        part: None,
        id: Some(id),
    }
}

fn set(id: u32, name: &str, value: &str) -> Change {
    let key = FieldKey {
        part: None,
        id: Some(id),
        name: name.into(),
    };
    Change::Set {
        key,
        value: value.into(),
    }
}

fn replace(node: NodeKey, name: &str, bytes: Vec<u8>) -> Change {
    Change::ReplaceImage {
        node,
        name: name.into(),
        bytes,
    }
}

fn fields(package: &ThreemfPackage, id: u32) -> Vec<String> {
    let page = FieldPage::new(package, None, Some(id), 0, usize::MAX);
    let fields = page.fields.iter();
    fields
        .map(|field| format!("{} = {}", field.label, field.value))
        .collect()
}

/// Applies a change, and checks that undoing it leaves no trace.
fn apply(package: &mut ThreemfPackage, change: &Change) {
    let mut copy = package.clone();
    let (undo, _) = apply_change(&mut copy, change, "").unwrap();
    assert!(copy != *package, "{change:?}");
    undo.apply(&mut copy);
    assert!(copy == *package, "{change:?}");
    apply_change(package, change, "").unwrap();
}

/// Checks that a change is refused, and returns why.
fn error(package: &mut ThreemfPackage, change: &Change) -> String {
    let before = package.clone();
    let error = apply_change(package, change, "").err().unwrap();
    assert!(*package == before);
    error.to_string()
}

/// Returns the paths of the images that the package has.
fn images(package: &ThreemfPackage) -> Vec<&str> {
    let mut paths: Vec<_> = package.unknown_parts.keys().map(|p| p.as_str()).collect();
    paths.sort();
    paths
}

/// Everything that is used is there, also after saving.
fn check_saved(package: &ThreemfPackage) -> ThreemfPackage {
    let bytes = save_package(package).unwrap();
    let saved = ThreemfPackage::from_reader(Cursor::new(bytes), true).unwrap();
    assert_eq!(images(&saved), images(package));
    saved
}

#[test]
fn test_values_can_be_changed() {
    let mut package = package();
    assert_eq!(fields(&package, GROUP), ["Height = 2", "Offset = 0"]);
    let defaults = [
        "Channel = G",
        "Tiling U = wrap",
        "Tiling V = wrap",
        "Filter = auto",
    ];
    assert_eq!(fields(&package, ONE), defaults);
    assert_eq!(fields(&package, DIRECTIONS), [""; 0]);

    for (id, name, value) in [
        (GROUP, "height", "-3.25"),
        (GROUP, "offset", "0.5"),
        (ONE, "channel", "A"),
        (ONE, "tilestyleu", "mirror"),
        (ONE, "tilestylev", "none"),
        (ONE, "filter", "nearest"),
    ] {
        apply(&mut package, &set(id, name, value));
    }
    assert_eq!(fields(&package, GROUP), ["Height = -3.25", "Offset = 0.5"]);
    let changed = [
        "Channel = A",
        "Tiling U = mirror",
        "Tiling V = none",
        "Filter = nearest",
    ];
    assert_eq!(fields(&package, ONE), changed);
    let saved = check_saved(&package);
    assert_eq!(fields(&saved, ONE), changed);

    for (id, name, value) in [
        (GROUP, "height", ""),
        (GROUP, "height", "high"),
        (GROUP, "height", "NaN"),
        (GROUP, "offset", ""),
        (GROUP, "offset", "1e300"),
        (ONE, "channel", "X"),
        (ONE, "filter", "blurry"),
        (TWO, "height", "1"),
        (GROUP, "channel", "R"),
    ] {
        error(&mut package, &set(id, name, value));
    }
}

/// The surface follows each change.
#[test]
fn test_content_changes() {
    let mut package = package();
    let words = |package: &ThreemfPackage| Content::from_build(package).unwrap().into_parts().1;
    let mut before = words(&package);
    for change in [
        set(GROUP, "height", "4"),
        set(GROUP, "offset", "1"),
        replace(node(ONE), "new.png", png(17)),
        Change::Connect {
            source: node(TWO),
            user: node(GROUP),
        },
    ] {
        apply(&mut package, &change);
        let after = words(&package);
        assert!(after != before, "{change:?}");
        before = after;
    }
}

#[test]
fn test_groups_can_use_another_image() {
    let mut package = package();
    let link = LinkKey {
        source: node(ONE),
        user: node(GROUP),
        role: "displacement image".into(),
    };
    let to = |source| Change::Reconnect {
        link: link.clone(),
        source,
    };
    for source in [node(DIRECTIONS), node(MESH), node(GROUP)] {
        error(&mut package, &to(source));
    }
    let other = NodeKey {
        part: Some(path(PART)),
        id: Some(TWO),
    };
    error(&mut package, &to(other));
    let needed = error(&mut package, &Change::Disconnect(link.clone()));
    assert!(needed.contains("needs an image"), "{needed}");
    error(&mut package, &Change::Delete(node(ONE)));

    apply(&mut package, &to(node(TWO)));
    assert_eq!(package.root.resources.disp2dgroup[0].dispid, TWO);
}

/// 3MF only allows plain meshes as operands.
#[test]
fn test_boolean_shapes_can_only_have_a_displaced_base() {
    const PLAIN: u32 = MESH + 1;
    const SHAPE: u32 = MESH + 2;
    let mut model = ModelBuilder::new(Unit::Millimeter, true);
    add_to(&mut model);
    let plain = model
        .add_mesh_object(|mesh| {
            mesh.add_vertices(&[[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]]);
            mesh.add_triangle(&[0, 1, 2]);
            Ok(())
        })
        .unwrap();
    let shape = model
        .add_booleanshape_object(|shape| {
            shape.base_object(plain, BooleanOperation::Union);
            shape.add_boolean(plain);
            Ok(())
        })
        .unwrap();
    model.add_build(None).unwrap();
    model.add_build_item(shape).unwrap();
    let mut package = ThreemfPackageBuilder::new();
    package.set_root_model(model.build().unwrap());
    let mut package = package.build().unwrap();

    let connect = |role: &str| Change::Reconnect {
        link: LinkKey {
            source: node(PLAIN),
            user: node(SHAPE),
            role: role.into(),
        },
        source: node(MESH),
    };
    let add = Change::Connect {
        source: node(MESH),
        user: node(SHAPE),
    };
    let refused = error(&mut package, &connect("operand"));
    assert!(refused.contains("cannot be displaced"), "{refused}");
    // The same mesh is there twice, so the displaced one becomes the base
    let mut other = package.clone();
    apply(&mut other, &add);
    apply(&mut package, &connect("base"));
    assert!(other == package);
    let refused = error(&mut package, &add);
    assert!(refused.contains("cannot be displaced"), "{refused}");
}

#[test]
fn test_images_can_be_replaced() {
    let mut package = package();
    package.sub_models.clear();
    let relationships = |package: &ThreemfPackage| {
        let all = package.relationships.values();
        all.map(|r| r.relationships.len()).sum::<usize>()
    };
    let count = relationships(&package);
    assert_eq!(images(&package), [IMAGE, OTHER_IMAGE]);

    apply(&mut package, &replace(node(ONE), "My höhe.v2.PNG", png(17)));
    let new = "/3D/Textures/My_h_he_v2.png";
    assert_eq!(package.root.resources.displacement2d[0].path, path(new));
    assert_eq!(package.unknown_parts[&path(new)], png(17));
    // The one from before is gone, with its relationship
    assert_eq!(images(&package), [new, OTHER_IMAGE]);
    assert_eq!(relationships(&package), count);

    // Another image with the same name does not replace that of another displacement
    apply(&mut package, &replace(node(TWO), "My höhe.v2.png", png(18)));
    let second = "/3D/Textures/My_h_he_v2-2.png";
    assert_eq!(package.root.resources.displacement2d[1].path, path(second));
    assert_eq!(package.unknown_parts[&path(new)], png(17));

    // Both use the same file now, and the second one is not needed anymore
    apply(&mut package, &replace(node(TWO), "My höhe.v2.png", png(17)));
    assert_eq!(package.root.resources.displacement2d[1].path, path(new));
    assert!(!images(&package).contains(&second));
    // It is still needed by the other one
    apply(&mut package, &replace(node(ONE), "last.png", png(19)));
    assert!(images(&package).contains(&new));
    let saved = check_saved(&package);
    let nodes = Graph::new(&saved).nodes;
    assert!(nodes.iter().all(|node| node.kind != GraphNodeKind::Missing));
}

#[test]
fn test_images_of_other_model_files_can_be_replaced() {
    let mut package = package();
    let part = Some(path(PART));
    let other = NodeKey {
        part: part.clone(),
        id: Some(ONE),
    };
    apply(&mut package, &replace(other, "new.png", png(17)));
    let model = &package.sub_models[&path(PART)];
    let new = path("/3D/Textures/new.png");
    assert_eq!(model.resources.displacement2d[0].path, new);
    let file = &package.relationships[&path("/3D/_rels/part.model.rels")];
    assert!(file.relationships.iter().any(|r| r.target == new));
    // The root model still uses the one from before
    assert!(images(&package).contains(&IMAGE));
    check_saved(&package);
}

#[test]
fn test_wrong_images_change_nothing() {
    let mut package = package();
    let mut damaged = png(17);
    damaged.truncate(40);
    for bytes in [vec![], b"GIF89a".to_vec(), damaged] {
        error(&mut package, &replace(node(ONE), "new.png", bytes));
    }
    for id in [GROUP, MESH, 99] {
        error(&mut package, &replace(node(id), "new.png", png(17)));
    }
    let bytes = b"GIF89a".to_vec();
    let name = "new.gif".into();
    error(&mut package, &Change::AddTexture { name, bytes });
}

#[test]
fn test_textures_can_be_added_and_linked() {
    let mut package = package();
    package.sub_models.clear();
    let before = images(&package).len();
    let add = |package: &mut ThreemfPackage, name: &str, value| {
        let (name, bytes) = (name.into(), png(value));
        apply(package, &Change::AddTexture { name, bytes });
        node(package.root.resources.texture2d.last().unwrap().id)
    };
    let first = add(&mut package, "wood.png", 17);
    let second = add(&mut package, "stone.png", 18);
    let textures = &package.root.resources.texture2d;
    assert_eq!(textures[0].path, path("/3D/Textures/wood.png"));
    assert_eq!(images(&package).len(), before + 2);

    let group = Texture2DGroup {
        id: 90,
        texid: first.id.unwrap(),
        tex2coord: Vec::new(),
        any_extensions: Default::default(),
        tex2coord_any_extensions: Default::default(),
    };
    package.root.resources.texture2dgroup.push(group);
    let connect = |source: &NodeKey, user| Change::Connect {
        source: source.clone(),
        user: node(user),
    };
    apply(&mut package, &connect(&second, 90));
    assert_eq!(
        package.root.resources.texture2dgroup[0].texid,
        second.id.unwrap()
    );
    assert!(error(&mut package, &connect(&first, MESH)).contains("texture group"));
    let used = Change::Delete(second.clone());
    assert!(error(&mut package, &used).contains("needs an image"));

    apply(
        &mut package,
        &replace(second.clone(), "stone2.png", png(19)),
    );
    assert!(!images(&package).contains(&"/3D/Textures/stone.png"));
    apply(&mut package, &Change::Delete(first));
    assert_eq!(package.root.resources.texture2d.len(), 1);
    assert_eq!(images(&package).len(), before + 1);
    check_saved(&package);
}

#[test]
fn test_displaced_objects_keep_their_type() {
    let mut package = package();
    let mut set = |value: &str| {
        let key = FieldKey {
            part: None,
            id: Some(MESH),
            name: "type".into(),
        };
        let value = value.to_string();
        let change = Change::Set { key, value };
        let result = apply_change(&mut package, &change, "");
        result.map(|_| ()).map_err(|error| error.to_string())
    };
    for value in ["support", "solidsupport", "surface"] {
        let text = set(value).unwrap_err();
        assert!(text.contains("displacement"), "{value}: {text}");
    }
    set("model").unwrap();
}
