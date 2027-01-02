//! What is prepared of a file in a web worker, and what is found wrong with it.

use pretty_assertions::assert_eq;
use threemf2::model::builder::ModelBuilder;
use threemf2::model::domain::material::TextureContentType;
use threemf2::model::domain::mesh::Vertex;
use threemf2::model::domain::model::Unit;
use threemf2::model::domain::object::ObjectKind;
use threemf2::model::domain::types::{OptionalResourceId, OptionalResourceIndex};
use threemf2::package::ThreemfPackage;
use threemf2::package::builder::ThreemfPackageBuilder;
use threemf2::package::domain::relationship::{Relationship, RelationshipType, Relationships};
use threemf2::threemf_namespaces::ThreemfNamespace;
use threemf2_viewer::{Content, Error, SceneCache, Shown, list_objects, list_problems};

const BROKEN: &str = "/3D/Textures/broken.png";
const MISSING: &str = "/3D/Textures/missing.png";

/// A tetrahedron in inches whose triangles have a color, an unreadable and a missing image, and a group that does
/// not exist. Another triangle has no area.
fn package() -> ThreemfPackage {
    let mut model = ModelBuilder::new(Unit::Inch, true);
    model.add_required_extension(ThreemfNamespace::Unknown {
        prefix: "x".into(),
        uri: "http://example.com/x".into(),
    });
    let materials = model.add_base_materials(|group| {
        group.add_base("Red", "#FF0000").add_base("Odd", "reddish");
    });
    let [broken, missing] = [BROKEN, MISSING].map(|path| {
        let texture = model
            .add_texture2d(|texture| {
                texture.path(path)?.content_type(TextureContentType::Png);
                Ok(())
            })
            .unwrap();
        model
            .add_texture2d_group(|group| {
                let corners = [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0)];
                group.texid(texture).add_tex_coords(&corners);
            })
            .unwrap()
    });
    let object = model
        .add_mesh_object(|mesh| {
            mesh.name("Part")
                .part_number("P-1")
                .pid(materials)
                .pindex(0)
                .add_vertices(&[
                    [0.0; 3],
                    [10.0, 0.0, 0.0],
                    [0.0, 10.0, 0.0],
                    [0.0, 0.0, 10.0],
                ]);
            let triangles = [
                ([0, 2, 1], materials, 7),
                ([0, 1, 3], broken, 0),
                ([0, 3, 2], missing, 0),
                ([1, 2, 3], 99, 0),
                ([1, 1, 2], materials, 0),
            ];
            for (corners, group, index) in triangles {
                let index = OptionalResourceIndex::new(index);
                let group = OptionalResourceId::new(group);
                mesh.add_triangle_with_properties(&corners, index, index, index, group);
            }
            Ok(())
        })
        .unwrap();
    model.add_build(None).unwrap();
    model
        .add_build_item_advanced(object, |item| {
            item.partnumber("P-1-copy");
            Ok(())
        })
        .unwrap();

    let mut package = ThreemfPackageBuilder::new();
    package.set_root_model(model.build().unwrap());
    package
        .add_unknown_opc_part(BROKEN, "image/png", b"not an image".to_vec())
        .unwrap();
    let mut package = package.build().unwrap();
    let relationship = Relationship {
        id: "rel0".into(),
        target: BROKEN.try_into().unwrap(),
        relationship_type: RelationshipType::Unknown(
            "http://schemas.microsoft.com/3dmanufacturing/2013/01/3dtexture".into(),
        ),
    };
    let relationships = Relationships {
        relationships: vec![relationship],
    };
    let path = "/3D/_rels/3Dmodel.model.rels".try_into().unwrap();
    package.relationships.insert(path, relationships);

    // The same as the page would read
    let mut file = std::io::Cursor::new(Vec::new());
    package.write(&mut file).unwrap();
    if let Some(path) = std::env::var_os("VIEWER_TEST_FILE") {
        std::fs::write(path, file.get_ref()).unwrap();
    }
    ThreemfPackage::from_reader(file, true).unwrap()
}

#[test]
fn test_problems_are_listed() {
    let package = package();
    let expected = [
        "The file requires an extension that is not supported: http://example.com/x",
        "The material \"Odd\" has a color that is not valid: \"reddish\"",
        "The image /3D/Textures/missing.png is missing",
        "Part (object 6, mesh): its colors are missing: 99",
        "Part (object 6, mesh): 1 place uses a color that does not exist",
        "Part (object 6, mesh): 1 triangle uses the same corner twice and is not drawn",
    ];
    assert_eq!(list_problems(&package), expected);

    let content = Content::from_build(&package).unwrap();
    let expected = ["The image /3D/Textures/broken.png cannot be read"];
    assert_eq!(content.problems(), expected);
}

#[test]
fn test_samples_have_no_problems() {
    for name in [
        "mesh-composedpart",
        "mesh-composedpart-beamlattice",
        "mesh-composedpart-separate-model-files",
    ] {
        let path = format!(
            "{}/../threemf2/tests/data/{name}.3mf",
            env!("CARGO_MANIFEST_DIR")
        );
        let file = std::fs::File::open(path).unwrap();
        let package = ThreemfPackage::from_reader(file, true).unwrap();
        assert_eq!(list_problems(&package), Vec::<String>::new(), "{name}");
        // It has to be the same after it was sent to another thread
        assert_same_after_transfer(|| Content::from_build(&package));
        for object in list_objects(&package) {
            assert_same_after_transfer(|| Content::from_object(&package, &object));
        }
    }
}

fn assert_same_after_transfer(content: impl Fn() -> Result<Content, Error>) {
    let original = format!("{:?}", content().unwrap());
    let (bytes, words) = content().unwrap().into_parts();
    let copy = Content::from_parts(&bytes, words.clone()).unwrap();
    // The differences would be too long to show
    assert!(format!("{copy:?}") == original);

    assert!(Content::from_parts(&bytes[..bytes.len() - 1], words.clone()).is_none());
    assert!(Content::from_parts(&[&bytes[..], &[0]].concat(), words).is_none());
}

#[test]
fn test_cached_meshes_change_nothing() {
    let cache = SceneCache::default();
    for name in [
        "mesh-composedpart-beamlattice",
        "mesh-booleans-operations-material",
        "mgx-core-prod-beamlattice-material-displacement-mesh",
    ] {
        let path = format!(
            "{}/../threemf2/tests/data/{name}.3mf",
            env!("CARGO_MANIFEST_DIR")
        );
        let file = std::fs::File::open(path).unwrap();
        let mut package = ThreemfPackage::from_reader(file, true).unwrap();
        let assert_same = |package: &ThreemfPackage| {
            let expected = Content::from_build(package).unwrap().into_parts();
            // The second time, everything is in the cache
            for _ in 0..2 {
                let content = Content::from_build_with(package, &cache).unwrap();
                assert!(content.into_parts() == expected, "{name}");
            }
            for object in list_objects(package) {
                let expected = Content::from_object(package, &object).unwrap();
                let content = Content::from_object_with(package, &object, &cache).unwrap();
                assert!(content.into_parts() == expected.into_parts(), "{object}");
            }
        };
        assert_same(&package);

        // The same mesh in memory, with another shape
        let models = std::iter::once(&mut package.root).chain(package.sub_models.values_mut());
        let objects = models.flat_map(|model| &mut model.resources.object);
        for object in objects {
            if let Some(ObjectKind::Mesh(mesh)) = &mut object.kind
                && let Some(vertex) = mesh.vertices.vertex.first_mut()
            {
                *vertex = Vertex::new(vertex.x.value() + 0.5, vertex.y.value(), vertex.z.value());
            }
        }
        assert_same(&package);
    }
}

#[test]
fn test_slices_can_be_transferred() {
    let path = format!(
        "{}/../threemf2/tests/data/mesh-slice.3mf",
        env!("CARGO_MANIFEST_DIR")
    );
    let package = ThreemfPackage::from_reader(std::fs::File::open(path).unwrap(), true).unwrap();
    assert_same_after_transfer(|| Content::from_slices(&package));
}

#[test]
fn test_details_of_items() {
    let package = package();
    let content = Content::from_build(&package).unwrap();
    assert_eq!(content.unit, Unit::Inch);
    assert!(!content.is_object);
    let Shown::Scene(data) = &content.shown else {
        panic!("there are no layers");
    };
    assert_eq!(data.tree().nodes().len(), content.details.len());
    assert_eq!(content.details[0].part_number.as_deref(), Some("P-1-copy"));
    assert_eq!(content.details[0].material.as_deref(), Some("Red"));

    let object = &list_objects(&package)[0];
    let content = Content::from_object(&package, object).unwrap();
    assert!(content.is_object);
    assert_eq!(content.details[0].part_number.as_deref(), Some("P-1"));
}
