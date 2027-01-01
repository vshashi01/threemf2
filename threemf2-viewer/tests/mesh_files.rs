//! STL and OBJ files as resources, and replacing resources with newer versions.

use std::io::Cursor;

use image::{DynamicImage, GrayImage, ImageFormat};
use pretty_assertions::assert_eq;
use threemf2::model::domain::model::Unit;
use threemf2::model::domain::object::{Object, ObjectKind};
use threemf2::model::domain::types::OptionalResourceId;
use threemf2::package::ThreemfPackage;
use threemf2_viewer::{
    Change, CompanionFile, Content, FieldKey, ImportItems, LinkKey, NewNode, NodeKey, ObjectInfo,
    Project, ProjectResource, Replacement, ResourceFile, ResourceFormat, apply_change,
    empty_package, list_companions, list_objects, save_package,
};

const UUID: &str = "11111111-2222-4333-8444-555555555550";

const TETRAHEDRON: [[usize; 3]; 4] = [[0, 2, 1], [0, 1, 3], [1, 2, 3], [2, 0, 3]];

fn corners(size: f32) -> [[f32; 3]; 4] {
    [
        [0.0, 0.0, 0.0],
        [size, 0.0, 0.0],
        [0.0, size, 0.0],
        [0.0, 0.0, size],
    ]
}

fn stl(size: f32) -> Vec<u8> {
    // Some programs start binary files like a text
    let mut bytes = b"solid binary facet".to_vec();
    bytes.resize(80, 0);
    bytes.extend(4u32.to_le_bytes());
    for triangle in TETRAHEDRON {
        bytes.extend([0; 12]);
        for corner in triangle {
            for number in corners(size)[corner] {
                bytes.extend(number.to_le_bytes());
            }
        }
        bytes.extend([0; 2]);
    }
    bytes
}

fn text_stl() -> Vec<u8> {
    let mut text = String::from("solid vertex 1\n");
    for triangle in TETRAHEDRON {
        text += " facet normal 0 0 0\n  outer loop\n";
        for [x, y, z] in triangle.map(|corner| corners(0.1)[corner]) {
            text += &format!("   vertex {x} {y} {z}\n");
        }
        text += "  endloop\n endfacet\n";
    }
    (text + "endsolid\n").into_bytes()
}

fn read(name: &str, file: impl Into<ResourceFile>) -> (ThreemfPackage, Vec<String>) {
    ProjectResource::new(1, name, file.into()).read().unwrap()
}

fn error(bytes: &[u8]) -> String {
    let resource = ProjectResource::new(1, "a", bytes.to_vec().into());
    resource.read().unwrap_err().to_string()
}

fn png(width: u32, height: u32) -> Vec<u8> {
    let mut bytes = Cursor::new(Vec::new());
    let image = DynamicImage::ImageLuma8(GrayImage::from_pixel(width, height, [90].into()));
    image.write_to(&mut bytes, ImageFormat::Png).unwrap();
    bytes.into_inner()
}

fn file(name: &str, bytes: impl Into<Vec<u8>>) -> CompanionFile {
    CompanionFile {
        name: name.into(),
        bytes: bytes.into().into(),
    }
}

fn mesh(object: &Object) -> &threemf2::model::domain::mesh::Mesh {
    match &object.kind {
        Some(ObjectKind::Mesh(mesh)) => mesh,
        other => panic!("{other:?}"),
    }
}

#[test]
fn test_stl_files() {
    for bytes in [stl(0.1), text_stl()] {
        assert_eq!(ResourceFormat::of(&bytes), ResourceFormat::Stl);
        let file = ResourceFile {
            bytes,
            unit: Some(Unit::Inch),
            files: Vec::new(),
        };
        let (package, notes) = read("bracket.v2.stl", file);
        assert!(notes.is_empty());
        assert_eq!(package.root.unit, Some(Unit::Inch));
        let object = &package.root.resources.object[0];
        assert_eq!(object.name.as_deref(), Some("bracket.v2"));
        // Corners at the same position are one, and have the digits that were meant
        let mesh = mesh(object);
        assert_eq!(mesh.vertices.vertex.len(), 4);
        assert_eq!(mesh.triangles.triangle.len(), 4);
        let largest = mesh.vertices.vertex.iter().map(|v| v.x.value());
        assert_eq!(largest.fold(0.0, f64::max), 0.1);
    }
}

#[test]
fn test_wrong_mesh_files() {
    let mut incomplete = stl(1.0);
    incomplete.pop();
    assert!(error(&incomplete).contains("no triangles"));
    assert!(error(b"PNG").contains("not a 3MF, STL or OBJ"));
    let mut wrong = stl(1.0);
    wrong[96..100].copy_from_slice(&f32::NAN.to_le_bytes());
    assert!(error(&wrong).contains("damaged"));
    assert!(error(b"solid\nfacet\nvertex 1 2\nendloop").contains("damaged"));
    assert!(error(b"solid\nfacet\nvertex 1 2 3").contains("incomplete"));
    assert!(error(b"solid\nfacet\nendsolid").contains("no triangles"));
    assert!(error(b"v 1 2 3\nf 1 2 3").contains("not there"));
    assert!(error(b"v 1 2 3\nf 1 -9 1").contains("not there"));
    assert!(error(b"v 1 2 3\nf 1 0 1").contains("not there"));
    assert!(error(b"v 1 2\nf 1 1 1").contains("damaged"));
    assert!(error(b"v 1 2 3\nf 1 1 1").contains("no triangles"));
}

const OBJ: &str = "
mtllib colors.mtl
o Left
v 0 0 0
v 10 0 0
v 10 10 0
v 0 10 0 # the last one
vt 0 0
vt 1 0
vt 1 1
vt 0 1
usemtl Red paint
f 1 2 3
usemtl Wood
f 1/1 3/3 4/4
o Right
v 0 0 5
v 9 0 5
v 9 9 5
v 3 3 5
v 0 9 5
usemtl unknown
f -5 -4 -3 -2 \\
 -1
";

const MTL: &str = "
newmtl Red paint
Kd 1 0 0
d 0.5
newmtl Not used
Kd 0 1 0
newmtl Wood
map_Kd -s 1 1 1 -clamp on C:\\textures\\old wood.png
";

fn obj(files: Vec<CompanionFile>) -> ResourceFile {
    ResourceFile {
        bytes: OBJ.into(),
        unit: None,
        files,
    }
}

#[test]
fn test_obj_files_with_materials() {
    let files = vec![
        file("Colors.MTL", MTL),
        file("old wood.png", png(4, 4)),
        file("other.png", png(2, 2)),
    ];
    let used = list_companions(OBJ.as_bytes(), &files);
    assert_eq!(used, ["Colors.MTL", "old wood.png"]);
    let resource = ProjectResource::new(1, "parts.obj", obj(files));
    assert_eq!(resource.format, ResourceFormat::Obj);
    assert_eq!(resource.files.len(), 2);
    let (package, notes) = resource.read().unwrap();
    assert_eq!(notes, [""; 0]);

    let resources = &package.root.resources;
    let bases = resources.basematerials[0].base.iter();
    let bases = bases.map(|base| (base.name.to_string(), base.displaycolor.to_string()));
    assert_eq!(
        Vec::from_iter(bases),
        [
            ("Red paint".to_string(), "#FF000080".to_string()),
            ("Wood".into(), "#CCCCCC".into()),
            ("No material".into(), "#CCCCCC".into())
        ]
    );
    let names = resources.object.iter().map(|o| o.name.as_deref().unwrap());
    assert_eq!(Vec::from_iter(names), ["Left", "Right", "parts"]);
    let left = mesh(&resources.object[0]);
    assert_eq!(left.vertices.vertex.len(), 4);
    let [red, wood] = [0, 1].map(|i| left.triangles.triangle[i].clone());
    assert_eq!(red.pid.get(), Some(resources.basematerials[0].id));
    assert_eq!(wood.pid.get(), Some(resources.texture2dgroup[0].id));
    let points = resources.texture2dgroup[0].tex2coord.iter();
    let points = points.map(|point| (point.u.value(), point.v.value()));
    assert_eq!(Vec::from_iter(points), [(0.0, 0.0), (1.0, 1.0), (0.0, 1.0)]);
    // All with an area, although one corner points inwards
    let right = mesh(&resources.object[1]);
    assert_eq!(right.triangles.triangle.len(), 3);
    let area = right.triangles.triangle.iter().map(|triangle| {
        let [a, b, c] = [triangle.v1, triangle.v2, triangle.v3]
            .map(|i| &right.vertices.vertex[i as usize])
            .map(|v| [v.x.value(), v.y.value()]);
        ((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])) / 2.0
    });
    let area = Vec::from_iter(area);
    assert!(area.iter().all(|area| *area > 0.0), "{area:?}");
    assert!((area.iter().sum::<f64>() - 54.0).abs() < 1e-9, "{area:?}");

    // It can be shown, used and saved
    let objects = list_objects(&package);
    Content::from_import(&package, objects.last().unwrap(), Unit::Inch).unwrap();
    let mut project = Project::new(empty_package(Unit::Inch).unwrap());
    let files = resource.files.clone();
    let id = project.add_resource("parts.obj", obj(files)).unwrap();
    take(&mut project, id, 2);
    assert_eq!(project.content.root.resources.object.len(), 3);
    assert_eq!(project.content.root.resources.texture2d.len(), 1);
    let saved = Project::read(&project.write().unwrap()).unwrap();
    assert_eq!(saved.resources(), project.resources());
}

#[test]
fn test_missing_materials_are_named() {
    let (package, notes) = read("a.obj", obj(Vec::new()));
    assert!(notes[0].contains("colors.mtl"), "{notes:?}");
    assert!(package.root.resources.basematerials.is_empty());
    let (package, notes) = read("a.obj", obj(vec![file("colors.mtl", MTL)]));
    assert!(notes[0].contains("old wood.png"), "{notes:?}");
    assert!(package.root.resources.texture2dgroup.is_empty());
    let files = vec![file("colors.mtl", MTL), file("old wood.png", "GIF")];
    let (_, notes) = read("a.obj", obj(files));
    assert!(notes[0].contains("PNG or JPEG"), "{notes:?}");
}

// ---- Replacing

fn source(project: &Project, id: u32) -> (ThreemfPackage, Vec<ObjectInfo>) {
    let (package, _) = project.resource(id).unwrap().read().unwrap();
    let objects = list_objects(&package);
    (package, objects)
}

/// Adds an item for an object of a resource, and returns its id.
fn take(project: &mut Project, id: u32, index: usize) -> u32 {
    let (package, objects) = source(project, id);
    let key = NodeKey {
        part: objects[index].part.clone(),
        id: Some(objects[index].id),
    };
    let used = project.use_objects(id, &package, &[key], ImportItems::One, UUID);
    used.unwrap().ids[0]
}

fn replace(project: &mut Project, name: &str, file: ResourceFile) -> Result<Replacement, String> {
    let id = project.resources()[0].id;
    let new = ProjectResource::new(id, name, file);
    let is_image = new.format == ResourceFormat::Image;
    let result = match is_image {
        true => project.replace_resource(new, None, None, UUID),
        false => {
            let (old, _) = source(project, id);
            let (package, _) = new.read().unwrap();
            project.replace_resource(new, Some(&old), Some(&package), UUID)
        }
    };
    // What it makes can always be saved
    save_package(&project.content).unwrap();
    result.map_err(|error| error.to_string())
}

fn node(id: u32) -> NodeKey {
    NodeKey {
        part: None,
        id: Some(id),
    }
}

fn change(project: &mut Project, change: Change) -> Option<u32> {
    let (_, created) = apply_change(&mut project.content, &change, UUID).unwrap();
    created.and_then(|node| node.id)
}

fn set(id: u32, name: &str, value: &str) -> Change {
    let name = name.into();
    let (part, id) = (None, Some(id));
    Change::Set {
        key: FieldKey { part, id, name },
        value: value.into(),
    }
}

fn project() -> Project {
    Project::new(empty_package(Unit::Millimeter).unwrap())
}

/// The size of the first object, and its name.
fn first(project: &Project) -> (f64, String) {
    let object = &project.content.root.resources.object[0];
    let largest = mesh(object).vertices.vertex.iter().map(|v| v.x.value());
    let name = object.name.clone().unwrap_or_default().to_string();
    (largest.fold(0.0, f64::max), name)
}

#[test]
fn test_slices_and_toolpaths_keep_the_old_version() {
    let mut project = project();
    let id = project.add_resource("part v1.stl", stl(10.0)).unwrap();
    let part = take(&mut project, id, 0);
    let create = Change::Create {
        node: NewNode::Assembly,
        from: node(part),
    };
    let assembly = change(&mut project, create).unwrap();
    let object = |project: &mut Project, id: u32| {
        let mut objects = project.content.root.resources.object.iter_mut();
        objects.position(|object| object.id == id).unwrap()
    };
    let index = object(&mut project, assembly);
    let objects = &mut project.content.root.resources.object;
    objects[index].slicestackid = OptionalResourceId::new(99);
    let replaced = replace(&mut project, "part v2.stl", stl(12.0).into()).unwrap();
    assert!(
        replaced.warnings[0].contains("has slices"),
        "{:?}",
        replaced.warnings
    );
    assert!(replaced.updated.is_empty());

    let mut project = self::project();
    let id = project.add_resource("part v1.stl", stl(10.0)).unwrap();
    take(&mut project, id, 0);
    project.content.root.build.toolpathid = OptionalResourceId::new(98);
    let replaced = replace(&mut project, "part v2.stl", stl(12.0).into()).unwrap();
    assert!(
        replaced.warnings[0].contains("toolpaths"),
        "{:?}",
        replaced.warnings
    );
    assert_eq!(first(&project).0, 10.0);
}

#[test]
fn test_new_version_keeps_the_use() {
    let mut project = project();
    let id = project.add_resource("part v1.stl", stl(10.0)).unwrap();
    let part = take(&mut project, id, 0);
    change(&mut project, set(part, "name", "Mine"));
    let red = change(
        &mut project,
        Change::Create {
            node: NewNode::Colors,
            from: node(part),
        },
    );
    let (source, user) = (node(red.unwrap()), node(part));
    change(&mut project, Change::Connect { source, user });
    let key = FieldKey {
        part: None,
        id: None,
        name: "item.0.position".into(),
    };
    let value = "1 2 3".into();
    change(&mut project, Change::Set { key, value });
    let before = project.content.clone();
    let resources = project.shared_resources();

    let replaced = replace(&mut project, "part v2.stl", stl(12.0).into()).unwrap();
    assert_eq!(replaced.updated, ["Mine"]);
    assert_eq!(replaced.warnings, [""; 0]);
    assert_eq!(first(&project), (12.0, "Mine".into()));
    let root = &project.content.root;
    assert_eq!(root.build, before.root.build);
    assert_eq!(
        root.resources.object[0].pid,
        before.root.resources.object[0].pid
    );
    assert_eq!(root.resources.colorgroup.len(), 1);
    let resource = &project.resources()[0];
    assert_eq!((resource.id, resource.name.as_str()), (id, "part v2.stl"));
    assert_eq!(resource.copies[0].copy, part);

    replaced.undo.apply(&mut project.content);
    project.restore_resources(resources);
    assert_eq!(project.content.root, before.root);
    let text = replace(&mut project, "a.stl", stl(10.0).into())
        .err()
        .unwrap();
    assert!(text.contains("the same file"), "{text}");
    let text = replace(&mut project, "a.png", png(2, 2).into())
        .err()
        .unwrap();
    assert!(text.contains("image"), "{text}");
}

#[test]
fn test_much_larger_objects_are_flagged() {
    let mut project = project();
    let id = project.add_resource("part.stl", stl(1.0)).unwrap();
    take(&mut project, id, 0);
    let file = ResourceFile {
        bytes: stl(1.0),
        unit: Some(Unit::Inch),
        files: Vec::new(),
    };
    let replaced = replace(&mut project, "part.stl", file).unwrap();
    assert_eq!(first(&project).0, 25.4);
    // This is meant
    assert_eq!(replaced.warnings, [""; 0]);
    let replaced = replace(&mut project, "part.stl", stl(254.0).into()).unwrap();
    assert!(replaced.warnings[0].contains("10 times larger"));
}

const TWO: &str = "v 0 0 0\nv 5 0 0\nv 0 5 0\nv 0 7 0\n";

#[test]
fn test_missing_objects_are_flagged() {
    let mut project = project();
    let both = format!("{TWO}o A\nf 1 2 3\no B\nf 1 2 4\n");
    let id = project.add_resource("a.obj", both.into_bytes()).unwrap();
    take(&mut project, id, 1);
    // Another object, and the assembly is gone
    let other = format!("{TWO}o C\nf 1 2 3\no A\nf 1 2 4\n");
    let replaced = replace(&mut project, "a.obj", other.into_bytes().into()).unwrap();
    assert!(replaced.warnings[0].starts_with("B is not in the new file"));
    assert!(replaced.updated.is_empty());
    assert_eq!(first(&project).1, "B");
    assert!(project.resources()[0].copies.is_empty());
}

#[test]
fn test_assemblies_get_new_parts() {
    let mut project = project();
    let both = format!("{TWO}o A\nf 1 2 3\no B\nf 1 2 4\n");
    let id = project.add_resource("a.obj", both.into_bytes()).unwrap();
    let all = take(&mut project, id, 2);
    let other = format!("{TWO}o C\nf 1 2 4\no A\nf 1 2 3\n");
    let replaced = replace(&mut project, "a v2.obj", other.into_bytes().into()).unwrap();
    assert_eq!(replaced.warnings, [""; 0]);
    assert_eq!(replaced.updated, ["a"]);
    assert_eq!(replaced.unchanged, 1);
    // B was only needed for the assembly
    let objects = project.content.root.resources.object.iter();
    let mut names = Vec::from_iter(objects.map(|o| o.name.clone().unwrap().to_string()));
    names.sort();
    assert_eq!(names, ["A", "C", "a v2"]);
    assert_eq!(project.content.root.build.item[0].objectid, all);
}

#[test]
fn test_changes_and_misfits_are_flagged() {
    let mut project = project();
    let id = project.add_resource("a.obj", obj_one("A", 5)).unwrap();
    let part = take(&mut project, id, 0);
    let shape = change(
        &mut project,
        Change::Create {
            node: NewNode::BooleanShape,
            from: node(part),
        },
    );
    assert!(shape.is_some());
    // An assembly with the same name cannot be an operand
    let two = format!("{TWO}o B\nf 1 2 3\no C\nf 1 2 4\n");
    let replaced = replace(&mut project, "A.obj", two.into_bytes().into()).unwrap();
    assert!(
        replaced.warnings[0].contains("stays as it is"),
        "{:?}",
        replaced.warnings
    );
    assert!(
        replaced.warnings[0].contains("is not a mesh") || replaced.warnings[0].contains("neither")
    );
    assert_eq!(first(&project), (5.0, "A".into()));

    // Slots of the components of an assembly that were moved
    let mut project = self::project();
    let both = format!("{TWO}o A\nf 1 2 3\no B\nf 1 2 4\n");
    let id = project.add_resource("a.obj", both.into_bytes()).unwrap();
    let all = take(&mut project, id, 2);
    let link = LinkKey {
        source: node(project.resources()[0].copies[1].copy),
        user: node(all),
        role: "component".into(),
    };
    change(&mut project, Change::Disconnect(link));
    let other = format!("{TWO}o A\nf 1 2 4\no B\nf 1 2 4\no C\nf 1 2 3\n");
    let replaced = replace(&mut project, "a.obj", other.into_bytes().into()).unwrap();
    assert_eq!(replaced.warnings.len(), 1, "{:?}", replaced.warnings);
    assert!(replaced.warnings[0].contains("You have changed a."));
}

fn obj_one(name: &str, size: u32) -> Vec<u8> {
    format!("v 0 0 0\nv {size} 0 0\nv 0 {size} 0\no {name}\nf 1 2 3\n").into_bytes()
}

#[test]
fn test_images_are_replaced_where_they_are_used() {
    let mut project = project();
    project.add_resource("wood.png", png(4, 4)).unwrap();
    let (name, bytes) = ("wood.png".into(), png(4, 4));
    change(&mut project, Change::AddTexture { name, bytes });
    let replaced = replace(&mut project, "stone.png", png(8, 4).into()).unwrap();
    assert_eq!(replaced.updated.len(), 1);
    assert!(replaced.warnings[0].contains("8 × 4 instead of 4 × 4"));
    let path = &project.content.root.resources.texture2d[0].path;
    assert_eq!(project.content.unknown_parts[path], png(8, 4));
}
