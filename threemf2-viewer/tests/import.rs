//! Importing objects from another file.

use std::collections::HashSet;
use std::fs::{self, File};
use std::io::Cursor;
use std::path::Path;

use pretty_assertions::assert_eq;
use threemf2::model::builder::ModelBuilder;
use threemf2::model::domain::boolean::BooleanOperation;
use threemf2::model::domain::model::Unit;
use threemf2::model::domain::object::ObjectType;
use threemf2::model::domain::slice::{Slice, SliceRef, SliceStack};
use threemf2::model::domain::transform::Transform;
use threemf2::model::domain::types::{
    Double, OptionalResourceId, OptionalResourceIndex, PathResource,
};
use threemf2::package::ThreemfPackage;
use threemf2::package::builder::ThreemfPackageBuilder;
use threemf2::threemf_namespaces::ThreemfNamespace;
use threemf2_viewer::{
    Content, Error, Graph, GraphNodeKind, ImportItems, NodeKey, ObjectCopy, ObjectKind, Shown,
    empty_package, import_objects, list_objects, save_package,
};

const PART: &str = "/3D/part.model";
const UUID: &str = "11111111-2222-4333-8444-555555555550";

fn part() -> PathResource {
    PathResource::try_from(PART).unwrap()
}

fn node(part: Option<PathResource>, id: u32) -> NodeKey {
    NodeKey { part, id: Some(id) }
}

fn add_mesh(model: &mut ModelBuilder, name: &str, group: Option<u32>) -> u32 {
    let mesh = model.add_mesh_object(|mesh| {
        mesh.name(name)
            .add_vertices(&[[0.0; 3], [10.0, 0.0, 0.0], [0.0, 10.0, 0.0]]);
        let index = OptionalResourceIndex::new(0);
        let group = group.map_or(OptionalResourceId::none(), OptionalResourceId::new);
        if group.is_some() {
            mesh.add_triangle_with_properties(&[0, 1, 2], index, index, index, group);
        } else {
            mesh.add_triangle(&[0, 1, 2]);
        }
        Ok(())
    });
    mesh.unwrap().into()
}

/// A file with a single mesh with the id 1 at the origin of the build.
fn target() -> ThreemfPackage {
    let mut model = ModelBuilder::new(Unit::Millimeter, true);
    let mesh = add_mesh(&mut model, "Mine", None);
    model.add_build(None).unwrap();
    model.add_build_item(mesh.into()).unwrap();
    let mut package = ThreemfPackageBuilder::new();
    package.set_root_model(model.build().unwrap());
    package.build().unwrap()
}

/// A file in inches with a red mesh in another model part, which an assembly and a boolean shape use.
fn source() -> ThreemfPackage {
    let mut other = ModelBuilder::new(Unit::Inch, false);
    let red = other.add_base_materials(|group| {
        group.add_base("Red", "#FF0000");
    });
    let mesh = add_mesh(&mut other, "Red mesh", Some(red));
    let mut other = other.build().unwrap();
    other.resources.slicestack.push(SliceStack {
        id: 9,
        zbottom: None,
        slice: vec![Slice {
            ztop: Double::new(1.0),
            vertices: None,
            polygon: Vec::new(),
            any_extensions: Default::default(),
        }],
        sliceref: Vec::new(),
        any_extensions: Default::default(),
    });

    let mut model = ModelBuilder::new(Unit::Inch, true);
    let unused = add_mesh(&mut model, "Unused", None);
    let shape = model.add_booleanshape_object(|shape| {
        shape
            .name("Shape")
            .base_object(unused.into(), BooleanOperation::Difference);
        shape.add_boolean(unused.into());
        Ok(())
    });
    let shape = shape.unwrap();
    let assembly = model.add_components_object(|components| {
        components.name("Assembly");
        components.add_component(unused.into());
        components.add_component(shape);
        Ok(())
    });
    let assembly = assembly.unwrap();
    model.add_build(None).unwrap();
    model.add_build_item(assembly).unwrap();
    let mut model = model.build().unwrap();
    model.requiredextensions = threemf2::model::domain::model::ThreemfExtensions::new(&[
        ThreemfNamespace::Boolean,
        ThreemfNamespace::Prod,
    ]);
    // The builder only uses objects of the same model part
    let object = |model: &mut threemf2::model::domain::model::Model, name: &str| {
        let mut objects = model.resources.object.iter();
        objects
            .position(|object| object.name.as_deref() == Some(name))
            .unwrap()
    };
    let index = object(&mut model, "Assembly");
    let Some(threemf2::model::domain::object::ObjectKind::Components(components)) =
        &mut model.resources.object[index].kind
    else {
        panic!("not an assembly");
    };
    let component = &mut components.component[0];
    component.objectid = mesh;
    component.path = Some(part());
    component.transform = Some(Transform([1., 0., 0., 0., 1., 0., 0., 0., 1., 2., 0., 0.]));
    model.resources.slicestack.push(SliceStack {
        id: 20,
        zbottom: Some(Double::new(0.5)),
        slice: Vec::new(),
        sliceref: vec![SliceRef {
            slicestackid: 9,
            slicepath: part(),
            any_extensions: Default::default(),
        }],
        any_extensions: Default::default(),
    });
    let index = object(&mut model, "Unused");
    model.resources.object[index].slicestackid = OptionalResourceId::new(20);

    let mut package = ThreemfPackageBuilder::new();
    package.set_root_model(model);
    package.add_model(PART, other).unwrap();
    package.build().unwrap()
}

fn find(package: &ThreemfPackage, name: &str) -> NodeKey {
    let objects = list_objects(package);
    let object = objects.iter().find(|o| o.name.as_deref() == Some(name));
    let object = object.unwrap();
    node(object.part.clone(), object.id)
}

/// Imports objects, and checks that this can be undone and saved, and that no ids are used twice.
fn import(
    package: &mut ThreemfPackage,
    source: &ThreemfPackage,
    objects: &[NodeKey],
    adds_items: bool,
) -> usize {
    let before = package.clone();
    let items = match adds_items {
        true => ImportItems::AsInBuild,
        false => ImportItems::None,
    };
    let run = |package: &mut _| import_objects(package, source, objects, &[], items, UUID).unwrap();
    run(package).undo.apply(package);
    assert!(*package == before, "it is not undone");
    let count = run(package).item_count;

    let graph = Graph::new(package);
    let mut ids = HashSet::new();
    let nodes = graph.nodes.iter().filter(|node| node.part.is_none());
    for id in nodes.filter_map(|node| node.id) {
        assert!(ids.insert(id), "{id} is used twice");
    }
    let file = save_package(package).unwrap();
    let saved = ThreemfPackage::from_reader(Cursor::new(file), true).unwrap();
    assert_eq!(Graph::new(&saved).links.len(), graph.links.len());
    count
}

fn missing(package: &ThreemfPackage) -> usize {
    let nodes = Graph::new(package).nodes;
    let missing = nodes.iter().filter(|n| n.kind == GraphNodeKind::Missing);
    missing.count()
}

#[test]
fn test_objects_bring_everything_that_they_use() {
    let (mut package, source) = (target(), source());
    let count = import(&mut package, &source, &[find(&source, "Assembly")], true);
    assert_eq!(count, 1);
    assert_eq!(package.sub_models.len(), 0);
    assert_eq!(missing(&package), 0);
    let mut names: Vec<_> = list_objects(&package).into_iter().map(|o| o.name).collect();
    names.sort();
    let names: Vec<_> = names.iter().flatten().collect();
    assert_eq!(names, ["Assembly", "Mine", "Red mesh", "Shape", "Unused"]);
    assert_eq!(package.root.resources.basematerials.len(), 1);

    // Everything is in one model part now
    let extensions = package.root.requiredextensions.get();
    assert!(extensions.contains(&ThreemfNamespace::Boolean));
    let stacks = &package.root.resources.slicestack;
    assert_eq!((stacks[0].slice.len(), stacks[0].sliceref.len()), (1, 0));

    // Everything has a UUID if others there have one
    let mut package = target();
    package.root.build.uuid = Some(UUID.into());
    import(&mut package, &source, &[find(&source, "Assembly")], true);
    let mut uuids = Vec::new();
    for object in &package.root.resources.object[1..] {
        uuids.push(object.uuid.clone());
        let components = object.get_components_object().into_iter();
        uuids.extend(
            components
                .flat_map(|c| &c.component)
                .map(|c| c.uuid.clone()),
        );
    }
    uuids.push(package.root.build.item[1].uuid.clone());
    let texts = uuids.iter().map(|uuid| uuid.as_ref().unwrap().to_string());
    assert_eq!(texts.collect::<HashSet<_>>().len(), 7);
}

#[test]
fn test_sizes_are_converted() {
    let (mut package, source) = (target(), source());
    import(&mut package, &source, &[find(&source, "Assembly")], true);
    let objects = &package.root.resources.object;
    let red = objects
        .iter()
        .find(|o| o.name.as_deref() == Some("Red mesh"));
    let mesh = red.unwrap().get_mesh().unwrap();
    assert_eq!(mesh.vertices.vertex[1].x.value(), 254.0);
    let mut components = objects.iter().filter_map(|o| o.get_components_object());
    let transform = components.next().unwrap().component[0].transform.as_ref();
    assert_eq!(transform.unwrap().0[9], 50.8);
    let stack = &package.root.resources.slicestack[0];
    let heights = [stack.zbottom.as_ref().unwrap(), &stack.slice[0].ztop];
    assert_eq!(heights.map(|z| z.value()), [12.7, 25.4]);

    // It is next to the mesh that is 10 wide, with a gap of 5
    let items = &package.root.build.item;
    assert_eq!(items[1].transform.as_ref().unwrap().0[9], 15.0);
}

#[test]
fn test_objects_can_stay_out_of_the_build() {
    let (mut package, mut source) = (target(), source());
    let mesh = find(&source, "Red mesh");
    assert_eq!(
        import(&mut package, &source, std::slice::from_ref(&mesh), false),
        0
    );
    assert_eq!(package.root.build.item.len(), 1);
    // Something that is not in the other build gets an item as well
    let twice = [mesh.clone(), mesh.clone()];
    assert_eq!(import(&mut package, &source, &twice, true), 1);

    let objects = &mut source.sub_models.get_mut(&part()).unwrap().resources.object;
    objects[0].objecttype = Some(ObjectType::Other);
    assert_eq!(import(&mut package, &source, &[mesh], true), 0);
}

#[test]
fn test_an_empty_project_can_be_filled() {
    let file = save_package(&empty_package(Unit::Inch).unwrap()).unwrap();
    let mut package = ThreemfPackage::from_reader(Cursor::new(file), true).unwrap();
    assert_eq!(package.root.unit, Some(Unit::Inch));
    assert_eq!(list_objects(&package).len(), 0);
    assert!(matches!(Content::from_build(&package), Err(Error::Empty)));

    let source = source();
    import(&mut package, &source, &[find(&source, "Assembly")], true);
    // There is nothing to be next to
    let transform = package.root.build.item[0].transform.as_ref();
    assert_eq!(transform.map(|t| t.0[9]), None);
    assert!(Content::from_build(&package).is_ok());
}

#[test]
fn test_what_is_missing_is_refused() {
    let (mut package, mut source) = (target(), source());
    let before = package.clone();
    let assembly = find(&source, "Assembly");
    source.sub_models.clear();
    for objects in [vec![], vec![assembly], vec![node(None, 99)]] {
        assert!(
            import_objects(&mut package, &source, &objects, &[], ImportItems::One, UUID).is_err()
        );
        assert!(package == before);
    }
}

#[test]
fn test_samples_can_be_imported() {
    let samples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../threemf2/tests/data");
    let mut image_count = 0;
    let mut file_count = 0;
    for entry in fs::read_dir(samples).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|extension| extension != "3mf") {
            continue;
        }
        let Ok(source) = ThreemfPackage::from_reader(File::open(&path).unwrap(), true) else {
            continue;
        };
        let objects = list_objects(&source);
        let known = objects.iter().filter(|o| o.kind != ObjectKind::Unknown);
        let nodes: Vec<_> = known.map(|o| node(o.part.clone(), o.id)).collect();
        if nodes.is_empty() || nodes.len() < objects.len() || missing(&source) > 0 {
            continue;
        }
        println!("{}", path.display());
        let mut package = target();
        import(&mut package, &source, &nodes, true);
        assert_eq!(missing(&package), 0);
        assert_eq!(list_objects(&package).len(), nodes.len() + 1);
        assert!(package.root.build.item.len() > source.root.build.item.len());
        let count = package.unknown_parts.len();
        // The same images are not there twice
        import(&mut package, &source, &nodes, false);
        assert_eq!(package.unknown_parts.len(), count);
        image_count += count;
        file_count += 1;
    }
    println!("{file_count} files, {image_count} images");
    assert!(file_count >= 5 && image_count > 0);
}

#[test]
fn test_objects_from_before_are_used_again() {
    let (mut package, source) = (target(), source());
    let (mesh, assembly) = (find(&source, "Red mesh"), find(&source, "Assembly"));
    let mut take = |object: &NodeKey, known: &[ObjectCopy], items| {
        let objects = std::slice::from_ref(object);
        import_objects(&mut package, &source, objects, known, items, UUID)
    };
    let first = take(&mesh, &[], ImportItems::One).unwrap();
    assert_eq!((first.item_count, first.copies.len()), (1, 1));
    assert!(take(&mesh, &first.copies, ImportItems::None).is_err());
    let again = take(&mesh, &first.copies, ImportItems::One).unwrap();
    assert_eq!(again.item_count, 1);
    assert_eq!(again.copies, first.copies);
    // It is also used inside of others
    let rest = take(&assembly, &first.copies, ImportItems::One).unwrap();
    assert!(rest.copies.contains(&first.copies[0]));

    let objects = list_objects(&package);
    let names = objects.iter().filter_map(|o| o.name.as_deref());
    assert_eq!(names.filter(|name| *name == "Red mesh").count(), 1);
    assert_eq!(package.root.build.item.len(), 4);

    // A copy that is gone is made again
    let known = [ObjectCopy {
        copy: 999,
        ..first.copies[0].clone()
    }];
    let objects = std::slice::from_ref(&mesh);
    let new = import_objects(
        &mut package,
        &source,
        objects,
        &known,
        ImportItems::None,
        UUID,
    );
    assert!(new.unwrap().copies[0].copy != 999);
}

#[test]
fn test_only_objects_for_the_build_become_items() {
    let (mut package, mut source) = (target(), source());
    let mesh = find(&source, "Red mesh");
    let objects = &mut source.sub_models.get_mut(&part()).unwrap().resources.object;
    objects[0].objecttype = Some(ObjectType::Other);
    let before = package.clone();
    let result = import_objects(&mut package, &source, &[mesh], &[], ImportItems::One, UUID);
    assert!(result.is_err());
    assert!(package == before);
}

#[test]
fn test_every_object_can_be_looked_at_before() {
    let source = source();
    for object in list_objects(&source) {
        let content = Content::from_import(&source, &object, Unit::Millimeter).unwrap();
        assert!(
            content
                .details
                .iter()
                .all(|details| details.place.is_none())
        );
        let Shown::Scene(scene) = &content.shown else {
            panic!("it is no scene");
        };
        if object.name.as_deref() == Some("Red mesh") {
            // In the unit of the package that it is for
            assert_eq!(scene.bounds().half_size().x, 127.0);
        }
    }
}
