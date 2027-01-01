//! Writing and reading project files.

use std::io::{Cursor, Read, Write};
use std::path::Path;

use pretty_assertions::assert_eq;
use threemf2::model::domain::model::Unit;
use threemf2::package::{ReadLimits, ThreemfPackage};
use threemf2_viewer::{
    Error, ImportItems, NodeKey, Project, ProjectOrigin, ProjectPlatform, ProjectSettings,
    empty_package, list_objects, save_package,
};
use zip::write::SimpleFileOptions;
use zip::{ZipArchive, ZipWriter};

const EMPTY: &str = r#"{ "version": 1, "settings": {}, "resources": [] }"#;

fn sample(name: &str) -> Vec<u8> {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../threemf2-tests/tests/data");
    std::fs::read(folder.join(name)).unwrap()
}

fn read_package(file: &[u8]) -> ThreemfPackage {
    ThreemfPackage::from_reader(Cursor::new(file), true).unwrap()
}

fn content() -> Vec<u8> {
    save_package(&empty_package(Unit::Inch).unwrap()).unwrap()
}

fn archive(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut archive = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, bytes) in files {
        let options = SimpleFileOptions::default();
        archive.start_file(*name, options).unwrap();
        archive.write_all(bytes).unwrap();
    }
    archive.finish().unwrap().into_inner()
}

/// Returns a project file with this description.
fn with_manifest(manifest: &str) -> Vec<u8> {
    archive(&[
        ("project.json", manifest.as_bytes()),
        ("content.3mf", &content()),
        ("resources/1.stl", b"solid"),
        ("other.txt", b"other"),
    ])
}

fn error(file: &[u8]) -> String {
    Project::read(file).unwrap_err().to_string()
}

#[test]
fn test_everything_is_in_the_file() {
    let source = sample("mesh-composedpart-beamlattice-separate-model-files.3mf");
    // As a file has it, because numbers are rounded when they are written for the first time
    let package = read_package(&save_package(&read_package(&source)).unwrap());
    for (unit, platform) in [
        (None, None),
        (
            Some(Unit::Micron),
            Some(ProjectPlatform::Cuboid {
                width: 250.0,
                depth: 210.5,
                height: 0.1,
                origin: ProjectOrigin::Corner,
            }),
        ),
        (
            Some(Unit::Foot),
            Some(ProjectPlatform::RoundedCuboid {
                width: 254.0,
                depth: 210.0,
                height: 200.0,
                corner_radius: 0.0,
                origin: ProjectOrigin::Center,
            }),
        ),
        (
            Some(Unit::Inch),
            Some(ProjectPlatform::Cylinder {
                diameter: 300.0,
                height: 400.0,
                origin: ProjectOrigin::Center,
            }),
        ),
    ] {
        let mut project = Project::new(package.clone());
        project.settings = ProjectSettings { unit, platform };
        project.add_resource("part.3mf", source.clone()).unwrap();
        project.add_resource("Süß/名.STL", vec![0; 100]).unwrap();
        project.add_resource("no extension", Vec::new()).unwrap();

        let file = project.write().unwrap();
        assert!(Project::is_project(&file));
        let read = Project::read(&file).unwrap();
        assert!(read.content == project.content);
        assert_eq!(read.settings, project.settings);
        assert_eq!(read.resources(), project.resources());
        // Nothing changes when it is saved again
        assert_eq!(
            Project::read(&read.write().unwrap()).unwrap().resources(),
            read.resources()
        );
    }
}

#[test]
fn test_files_in_the_archive() {
    let mut project = Project::new(empty_package(Unit::Millimeter).unwrap());
    project.settings.unit = Some(Unit::Inch);
    project.settings.platform = Some(ProjectPlatform::RoundedCuboid {
        width: 250.0,
        depth: 210.0,
        height: 200.0,
        corner_radius: 20.0,
        origin: ProjectOrigin::Corner,
    });
    project.add_resource("../a.STL", b"solid".to_vec()).unwrap();
    let mut archive = ZipArchive::new(Cursor::new(project.write().unwrap())).unwrap();
    let names: Vec<_> = archive
        .file_names()
        .map(|name| name.unwrap().into_owned())
        .collect();
    assert_eq!(names, ["project.json", "content.3mf", "resources/1.stl"]);

    let mut manifest = String::new();
    let mut entry = archive.by_name("project.json").unwrap();
    entry.read_to_string(&mut manifest).unwrap();
    // Projects that were saved depend on this. Any change needs a new version
    let expected = r#"{
  "version": 1,
  "settings": {
    "unit": "inch",
    "platform": {
      "shape": "roundedCuboid",
      "width": 250.0,
      "depth": 210.0,
      "height": 200.0,
      "cornerRadius": 20.0,
      "origin": "corner"
    }
  },
  "resources": [
    {
      "id": 1,
      "name": "../a.STL",
      "file": "resources/1.stl"
    }
  ]
}"#;
    assert_eq!(manifest, expected);
}

#[test]
fn test_same_file_is_kept_once() {
    let mut project = Project::new(empty_package(Unit::Millimeter).unwrap());
    assert_eq!(project.add_resource("a.stl", vec![1]).unwrap(), 1);
    assert_eq!(project.add_resource("b.stl", vec![2]).unwrap(), 2);
    assert_eq!(project.add_resource("c.stl", vec![1]).unwrap(), 1);
    let names: Vec<_> = project
        .resources()
        .iter()
        .map(|r| r.name.as_str())
        .collect();
    assert_eq!(names, ["a.stl", "b.stl"]);
}

/// Returns what was written to `project.json`.
fn manifest(project: &Project) -> String {
    let mut archive = ZipArchive::new(Cursor::new(project.write().unwrap())).unwrap();
    let mut text = String::new();
    let mut entry = archive.by_name("project.json").unwrap();
    entry.read_to_string(&mut text).unwrap();
    text
}

#[test]
fn test_taken_objects_are_remembered() {
    const UUID: &str = "11111111-2222-4333-8444-555555555550";
    let bytes = sample("mesh-composedpart-beamlattice-separate-model-files.3mf");
    let source = read_package(&bytes);
    let object = list_objects(&source).remove(0);
    let key = NodeKey {
        part: object.part.clone(),
        id: Some(object.id),
    };
    let mut project = Project::new(empty_package(Unit::Millimeter).unwrap());
    let id = project.add_resource("part.3mf", bytes).unwrap();
    // Older versions can still read it
    assert!(manifest(&project).contains(r#""version": 1"#));

    let take = |project: &mut Project| {
        let keys = std::slice::from_ref(&key);
        project.use_objects(id, &source, keys, ImportItems::One, UUID)
    };
    let before = project.shared_resources();
    let used = take(&mut project).unwrap();
    assert!(manifest(&project).contains(r#""version": 2"#));
    let count = list_objects(&project.content).len();

    // Also after it was saved
    let mut saved = Project::read(&project.write().unwrap()).unwrap();
    assert_eq!(saved.resources(), project.resources());
    assert_eq!(take(&mut saved).unwrap().ids, used.ids);
    assert_eq!(list_objects(&saved.content).len(), count);
    assert_eq!(saved.content.root.build.item.len(), 2);

    // Ids of objects that are gone are not used for others
    saved.content.root.resources.object.clear();
    saved.forget_missing_copies();
    assert!(saved.resources()[0].copies.is_empty());

    used.undo.apply(&mut project.content);
    project.restore_resources(before);
    assert!(project.resource(id).unwrap().copies.is_empty());
    assert!(list_objects(&project.content).is_empty());
}

#[test]
fn test_resources_can_be_renamed_and_removed() {
    let mut project = Project::new(empty_package(Unit::Millimeter).unwrap());
    let first = project.add_resource("a.3mf", vec![1]).unwrap();
    let second = project.add_resource("b.3mf", vec![2]).unwrap();
    let before = project.shared_resources();
    project.rename_resource(first, " Bracket ").unwrap();
    assert!(project.rename_resource(first, " ").is_err());
    assert_eq!(project.resource(first).unwrap().name, "Bracket");
    project.remove_resource(first).unwrap();
    assert!(project.resource(first).is_err());
    assert!(project.remove_resource(first).is_err());
    assert!(project.rename_resource(first, "c").is_err());
    assert_eq!(project.resources()[0].id, second);
    project.restore_resources(before);
    assert_eq!(project.resource(first).unwrap().name, "a.3mf");
}

#[test]
fn test_other_files_are_no_projects() {
    let content = content();
    let only_manifest = archive(&[("project.json", EMPTY.as_bytes())]);
    for file in [&[][..], b"PK", &content] {
        assert!(!Project::is_project(file));
        assert!(matches!(Project::read(file), Err(Error::Project(_))));
    }
    assert!(error(&only_manifest).contains("content.3mf is missing"));

    let file = with_manifest(EMPTY);
    assert!(Project::read(&file).is_ok());
    assert!(matches!(
        Project::read(&file[..file.len() / 2]),
        Err(Error::Project(_))
    ));
    let broken = archive(&[("project.json", EMPTY.as_bytes()), ("content.3mf", b"no")]);
    assert!(matches!(Project::read(&broken), Err(Error::Package(_))));
}

#[test]
fn test_newer_version_is_refused() {
    // Also if nothing else in it makes sense to this version
    let file = archive(&[("project.json", br#"{ "version": 3, "content": [] }"#)]);
    assert!(error(&file).contains("newer version"));
    assert!(
        error(&with_manifest(
            r#"{ "version": 0, "settings": {}, "resources": [] }"#
        ))
        .contains("version 0")
    );
}

#[test]
fn test_wrong_descriptions_are_refused() {
    let cylinder = |values: &str| {
        format!(
            r#"{{ "version": 1, "settings": {{ "platform": {{ "shape": "cylinder", {values} }} }}, "resources": [] }}"#
        )
    };
    let resources =
        |list: &str| format!(r#"{{ "version": 1, "settings": {{}}, "resources": [{list}] }}"#);
    let one = r#"{ "id": 1, "name": "a", "file": "resources/1.stl" }"#;
    assert!(Project::read(&with_manifest(&resources(one))).is_ok());
    for (manifest, expected) in [
        ("{".into(), "EOF"),
        (r#"{ "settings": {}, "resources": [] }"#.into(), "version"),
        (r#"{ "version": 1, "settings": {} }"#.into(), "resources"),
        (
            r#"{ "version": 1, "settings": {}, "resources": [], "view": 1 }"#.into(),
            "view",
        ),
        (
            r#"{ "version": 1, "settings": { "unit": "mile" }, "resources": [] }"#.into(),
            "no unit mile",
        ),
        (
            cylinder(r#""diameter": 0, "height": 1, "origin": "center""#),
            "impossible size",
        ),
        (
            cylinder(r#""diameter": 1, "height": -1, "origin": "center""#),
            "impossible size",
        ),
        (
            cylinder(r#""diameter": 1, "height": 1, "origin": "top""#),
            "top",
        ),
        (
            cylinder(r#""diameter": 1, "height": 1, "origin": "center", "width": 1"#),
            "width",
        ),
        (resources(&format!("{one}, {one}")), "id 1"),
        (
            resources(r#"{ "id": 1, "name": "a", "file": "resources/2.stl" }"#),
            "missing",
        ),
        (
            resources(r#"{ "id": 1, "name": "a", "file": "other.txt" }"#),
            "not a resource",
        ),
    ] {
        let error = error(&with_manifest(&manifest));
        assert!(error.contains(expected), "{error} for {manifest}");
    }

    let mut project = Project::new(empty_package(Unit::Millimeter).unwrap());
    project.settings.platform = Some(ProjectPlatform::Cylinder {
        diameter: f64::NAN,
        height: 1.0,
        origin: ProjectOrigin::Center,
    });
    assert!(matches!(project.write(), Err(Error::Project(_))));
}

#[test]
fn test_limits() {
    let mut project = Project::new(empty_package(Unit::Millimeter).unwrap());
    // Tiny in the archive
    project.add_resource("a.stl", vec![0; 1_000_000]).unwrap();
    project.add_resource("b.stl", vec![1; 1_000_000]).unwrap();
    let file = project.write().unwrap();
    assert!(file.len() < 20_000);
    let read = |file_size, all| {
        Project::read_with_limits(&file, ReadLimits::new(file_size, all))
            .map_err(|error| error.to_string())
    };
    assert!(read(1_000_000, 2_100_000).is_ok());
    assert!(
        read(999_999, 2_100_000)
            .unwrap_err()
            .contains("1.stl is too large")
    );
    assert!(
        read(1_000_000, 1_900_000)
            .unwrap_err()
            .contains("2.stl is too large")
    );
}

#[test]
fn test_incomplete_project_is_not_opened_as_its_content() {
    let source = sample("mesh-composedpart.3mf");
    let mut project = Project::new(read_package(&source));
    project.add_resource("part.3mf", source).unwrap();
    let file = project.write().unwrap();
    // The 3MF files inside can still be complete, and be found by a ZIP reader
    for size in [file.len() * 3 / 4, file.len() - 100] {
        let part = &file[..size];
        assert!(Project::is_project(part));
        assert!(matches!(Project::read(part), Err(Error::Project(_))));
    }

    let manifest = EMPTY.as_bytes();
    let reordered = archive(&[("content.3mf", &content()), ("project.json", manifest)]);
    assert!(Project::is_project(&reordered));
    assert!(Project::read(&reordered).is_ok());
}
