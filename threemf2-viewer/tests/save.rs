//! Writing changed files.

use std::io::Cursor;
use std::path::Path;

use pretty_assertions::assert_eq;
use threemf2::model::builder::ModelBuilder;
use threemf2::model::domain::any::AnyElement;
use threemf2::model::domain::model::Unit;
use threemf2::model::domain::types::PathResource;
use threemf2::package::ThreemfPackage;
use threemf2::package::builder::ThreemfPackageBuilder;
use threemf2::package::domain::relationship::{Relationship, RelationshipType, Relationships};
use threemf2_viewer::{
    FieldKey, FieldPage, Graph, list_losses, list_problems, save_package, set_field,
};

fn package() -> ThreemfPackage {
    let mut model = ModelBuilder::new(Unit::Millimeter, true);
    let mesh = model.add_mesh_object(|mesh| {
        mesh.name("Mesh")
            .add_vertices(&[[0.0; 3], [10.0, 0.0, 0.0], [0.0, 10.0, 0.0]])
            .add_triangle(&[0, 1, 2]);
        Ok(())
    });
    model.add_build(None).unwrap();
    model.add_build_item(mesh.unwrap()).unwrap();
    let mut package = ThreemfPackageBuilder::new();
    package.set_root_model(model.build().unwrap());
    package.build().unwrap()
}

fn read(file: Vec<u8>) -> ThreemfPackage {
    ThreemfPackage::from_reader(Cursor::new(file), true).unwrap()
}

fn path(path: &str) -> PathResource {
    PathResource::try_from(path).unwrap()
}

/// Adds a part that a relationships file points to.
fn relate(package: &mut ThreemfPackage, from: &str, target: &str, id: &str) {
    let relationships = package.relationships.entry(path(from));
    let relationships = relationships.or_insert(Relationships {
        relationships: Vec::new(),
    });
    relationships.relationships.push(Relationship {
        id: id.into(),
        target: path(target),
        relationship_type: RelationshipType::Unknown("http://example.com/data".into()),
    });
    package.unknown_parts.insert(path(target), vec![1, 2, 3]);
}

#[test]
fn test_changes_are_in_the_file() {
    let mut package = package();
    for (id, name, value) in [
        (Some(1), "name", "Süß <&\"> 名"),
        (Some(1), "type", "support"),
        (None, "item.0.position", "1.5 -2 3"),
        (None, "item.0.rotation", "0 90 0"),
    ] {
        let key = FieldKey {
            part: None,
            id,
            name: name.into(),
        };
        set_field(&mut package, &key, value).unwrap();
    }
    assert_eq!(list_losses(&package), [""; 0]);
    let saved = read(save_package(&package).unwrap());
    assert_eq!(saved.root, package.root);
    let fields = FieldPage::new(&saved, None, Some(1), 0, 9).fields;
    let values: Vec<_> = fields.iter().map(|field| field.value.as_str()).collect();
    assert_eq!(
        values,
        ["Süß <&\"> 名", "", "support", "1.5 -2 3", "0 90 0", ""]
    );
}

#[test]
fn test_unknown_content_is_kept() {
    let mut package = package();
    let element = AnyElement::new("http://example.com/x", "note").unwrap();
    let extensions = &mut package.root.resources.object[0].any_extensions;
    extensions.push_element(element).unwrap();
    let loose = path("/Metadata/Slic3r_PE.config");
    package
        .unknown_unrelated_parts
        .insert(loose.clone(), b"; settings".to_vec());

    assert_eq!(list_losses(&package), [""; 0]);
    let saved = read(save_package(&package).unwrap());
    assert_eq!(saved.root, package.root);
    assert_eq!(saved.unknown_unrelated_parts[&loose], b"; settings");
    assert_eq!(
        list_problems(&saved),
        ["Content of an unknown extension is not shown: http://example.com/x"]
    );
}

#[test]
fn test_losses_are_listed() {
    let mut package = package();
    let key = FieldKey {
        part: None,
        id: None,
        name: "item.0.position".into(),
    };
    set_field(&mut package, &key, "0.12345678 0 0").unwrap();
    relate(&mut package, "/_rels/.rels", "/Data/a.xyz", "extra");
    assert_eq!(
        list_losses(&package),
        [
            "The type of files ending in .xyz is not kept",
            "1 position or rotation is rounded to 6 decimals",
        ]
    );
    let saved = read(save_package(&package).unwrap());
    assert_eq!(saved.unknown_parts[&path("/Data/a.xyz")], [1, 2, 3]);
    // Now it has a type
    assert_eq!(list_losses(&saved), [""; 0]);
}

#[test]
fn test_parts_used_repeatedly() {
    let mut package = package();
    relate(&mut package, "/_rels/.rels", "/Data/a.png", "a");
    relate(&mut package, "/_rels/.rels", "/Data/a.png", "b");
    let saved = read(save_package(&package).unwrap());
    assert_eq!(saved.unknown_parts, package.unknown_parts);

    relate(
        &mut package,
        "/3D/_rels/3dmodel.model.rels",
        "/Data/a.png",
        "c",
    );
    let error = save_package(&package).unwrap_err().to_string();
    assert_eq!(
        error,
        "/Data/a.png is used by several parts of the file, which cannot be written yet"
    );
}

/// Saving the samples only changes what is listed as a loss.
#[test]
fn test_samples_stay_the_same() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../threemf2/tests/data");
    let mut count = 0;
    for entry in std::fs::read_dir(folder).unwrap() {
        let file = entry.unwrap().path();
        if file.extension().is_none_or(|extension| extension != "3mf") {
            continue;
        }
        let name = file.file_name().unwrap().to_string_lossy().to_string();
        let package = read(std::fs::read(&file).unwrap());
        let losses = list_losses(&package);
        let saved = read(save_package(&package).unwrap());
        assert_eq!(list_problems(&saved), list_problems(&package), "{name}");
        assert_eq!(
            Graph::new(&saved).links.len(),
            Graph::new(&package).links.len(),
            "{name}"
        );
        let is_same = saved.root == package.root && saved.sub_models == package.sub_models;
        assert_eq!(is_same, losses.is_empty(), "{name}: {losses:?}");
        assert!(saved.unknown_parts == package.unknown_parts, "{name}");
        assert!(saved.thumbnails == package.thumbnails, "{name}");
        assert!(
            saved.unknown_unrelated_parts == package.unknown_unrelated_parts,
            "{name}"
        );
        count += 1;
    }
    assert!(count > 5);
}
