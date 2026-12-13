//! Production extension XSD validation tests
//!
//! Tests validation of 3MF models with Production extension features (UUIDs, paths)
//! against the Production extension XSD schemas.

use std::io::Cursor;
use threemf2::{
    model::{
        OptionalResourceId, OptionalResourceIndex, UuidResource,
        domain::{
            build::{Build, Item},
            component::{self, Component},
            mesh::{Mesh, Triangle, Triangles, Vertex, Vertices},
            model::{Model, ThreemfExtensions, Unit},
            object::{Object, ObjectKind, ObjectType},
            resources::Resources,
        },
    },
    package::ThreemfPackageBuilder,
    threemf_namespaces::ThreemfNamespace,
};

mod validation_utils;
use validation_utils::validation::{extract_model_xml, validate_or_panic};

const CORE_XSD: &str = include_str!("data/xsd/3mf-core-1.3.0.xsd");
const PRODUCTION_XSD: &str = include_str!("data/xsd/3mf-production-1.2.0.xsd");
// const PRODUCTION_ALTERNATIVES_XSD: &str =
//     include_str!("data/xsd/3mf-production-alternatives-2021-04.xsd");

fn validate_production_model(model_xml: &str) {
    validate_or_panic(
        model_xml,
        &[
            (threemf2::threemf_namespaces::CORE_NS, CORE_XSD.as_bytes()),
            (
                threemf2::threemf_namespaces::PROD_NS,
                PRODUCTION_XSD.as_bytes(),
            ),
        ],
        "Production Schema",
    );
}

#[test]
fn validate_simple_production_model_with_uuids() {
    let vertices = Vertices {
        vertex: vec![
            Vertex::new(0.0, 0.0, 0.0),
            Vertex::new(1.0, 0.0, 0.0),
            Vertex::new(0.5, 1.0, 0.0),
            Vertex::new(0.5, 0.5, 1.0),
        ],
        any_extensions: Default::default(),
        vertex_any_extensions: Default::default(),
    };

    let triangles = Triangles {
        triangle: vec![
            Triangle {
                v1: 0,
                v2: 1,
                v3: 2,
                p1: OptionalResourceIndex::none(),
                p2: OptionalResourceIndex::none(),
                p3: OptionalResourceIndex::none(),
                pid: OptionalResourceId::none(),
            },
            Triangle {
                v1: 0,
                v2: 2,
                v3: 3,
                p1: OptionalResourceIndex::none(),
                p2: OptionalResourceIndex::none(),
                p3: OptionalResourceIndex::none(),
                pid: OptionalResourceId::none(),
            },
            Triangle {
                v1: 0,
                v2: 1,
                v3: 2,
                p1: OptionalResourceIndex::none(),
                p2: OptionalResourceIndex::none(),
                p3: OptionalResourceIndex::none(),
                pid: OptionalResourceId::none(),
            },
            Triangle {
                v1: 0,
                v2: 2,
                v3: 3,
                p1: OptionalResourceIndex::none(),
                p2: OptionalResourceIndex::none(),
                p3: OptionalResourceIndex::none(),
                pid: OptionalResourceId::none(),
            },
        ],
        any_extensions: Default::default(),
        triangle_any_extensions: Default::default(),
    };

    let mesh = Mesh {
        triangles,
        vertices,
        trianglesets: None,
        beamlattice: None,
        any_extensions: Default::default(),
    };

    let model = Model {
        lang: None,
        unit: Some(Unit::Millimeter),
        requiredextensions: ThreemfExtensions::new(&[ThreemfNamespace::Prod]),
        recommendedextensions: ThreemfExtensions::default(),
        metadata: vec![],
        resources: Resources {
            object: vec![Object {
                id: 1,
                objecttype: Some(ObjectType::Model),
                thumbnail: None,
                partnumber: None,
                name: Some("Production Model".into()),
                pid: OptionalResourceId::none(),
                pindex: OptionalResourceIndex::none(),
                uuid: Some(UuidResource::from("01cbb956-1d24-062d-fbe6-7362e5727594")),
                kind: Some(ObjectKind::Mesh(mesh)),
                meshresolution: None,
                slicestackid: OptionalResourceId::none(),
                slicepath: None,
                any_extensions: Default::default(),
                metadatagroup: Default::default(),
            }],
            basematerials: vec![],
            slicestack: vec![],
            colorgroup: vec![],
            compositematerials: vec![],
            texture2dgroup: vec![],
            multiproperties: vec![],
            texture2d: Vec::new(),
            displacement2d: Vec::new(),
            normvectorgroup: Vec::new(),
            disp2dgroup: Vec::new(),
            toolpathresource: Default::default(),
            any_extensions: Default::default(),
        },
        build: Build {
            uuid: Some(UuidResource::from("96681a5d-5b0f-e592-8c51-da7ed587cb5f")),
            toolpathid: Default::default(),
            item: vec![Item {
                objectid: 1,
                transform: None,
                partnumber: None,
                path: None,
                uuid: Some(UuidResource::from("b3de5826-ccb6-3dbc-d6c4-29a2d730766c")),
                ..Default::default()
            }],
            any_extensions: Default::default(),
        },
        any_extensions: Default::default(),
    };

    let mut builder = ThreemfPackageBuilder::new();
    builder.set_root_model(model);
    let write_package = builder.build().expect("Error building package");

    let mut buf = Cursor::new(Vec::new());
    write_package
        .write(&mut buf)
        .expect("Error writing package");

    let model_xml =
        extract_model_xml(buf.get_ref()).expect("Failed to extract model XML from package");

    validate_production_model(&model_xml);
}

#[test]
fn validate_production_model_with_components() {
    // Create two objects that will be referenced as components
    let vertices1 = Vertices {
        vertex: vec![
            Vertex::new(0.0, 0.0, 0.0),
            Vertex::new(1.0, 0.0, 0.0),
            Vertex::new(0.5, 1.0, 0.0),
            Vertex::new(0.5, 0.5, 1.0),
        ],
        any_extensions: Default::default(),
        vertex_any_extensions: Default::default(),
    };

    let triangles1 = Triangles {
        triangle: vec![
            Triangle {
                v1: 0,
                v2: 1,
                v3: 2,
                p1: OptionalResourceIndex::none(),
                p2: OptionalResourceIndex::none(),
                p3: OptionalResourceIndex::none(),
                pid: OptionalResourceId::none(),
            };
            4
        ],
        any_extensions: Default::default(),
        triangle_any_extensions: Default::default(),
    };

    let vertices2 = Vertices {
        vertex: vec![
            Vertex::new(2.0, 0.0, 0.0),
            Vertex::new(3.0, 0.0, 0.0),
            Vertex::new(2.5, 1.0, 0.0),
            Vertex::new(2.5, 0.5, 1.0),
        ],
        any_extensions: Default::default(),
        vertex_any_extensions: Default::default(),
    };

    let triangles2 = Triangles {
        triangle: vec![
            Triangle {
                v1: 0,
                v2: 1,
                v3: 2,
                p1: OptionalResourceIndex::none(),
                p2: OptionalResourceIndex::none(),
                p3: OptionalResourceIndex::none(),
                pid: OptionalResourceId::none(),
            };
            4
        ],
        any_extensions: Default::default(),
        triangle_any_extensions: Default::default(),
    };

    let mesh1 = Mesh {
        triangles: triangles1,
        vertices: vertices1,
        trianglesets: None,
        beamlattice: None,
        any_extensions: Default::default(),
    };

    let mesh2 = Mesh {
        triangles: triangles2,
        vertices: vertices2,
        trianglesets: None,
        beamlattice: None,
        any_extensions: Default::default(),
    };

    let component = Component {
        objectid: 1,
        transform: None,
        path: None,
        uuid: Some(UuidResource::from("comp-uuid-1234-5678-90ab-cdef12345678")),
        any_extensions: Default::default(),
    };

    let model = Model {
        lang: None,
        unit: Some(Unit::Millimeter),
        requiredextensions: ThreemfExtensions::new(&[ThreemfNamespace::Prod]),
        recommendedextensions: ThreemfExtensions::default(),
        metadata: vec![],
        resources: Resources {
            object: vec![
                Object {
                    id: 1,
                    objecttype: Some(ObjectType::Model),
                    thumbnail: None,
                    partnumber: None,
                    name: Some("Component Part 1".into()),
                    pid: OptionalResourceId::none(),
                    pindex: OptionalResourceIndex::none(),
                    uuid: Some(UuidResource::from("uuid-part1-1234-5678-90ab-cdef12345678")),
                    kind: Some(ObjectKind::Mesh(mesh1)),
                    meshresolution: None,
                    slicestackid: OptionalResourceId::none(),
                    slicepath: None,
                    any_extensions: Default::default(),
                    metadatagroup: Default::default(),
                },
                Object {
                    id: 2,
                    objecttype: Some(ObjectType::Model),
                    thumbnail: None,
                    partnumber: None,
                    name: Some("Component Part 2".into()),
                    pid: OptionalResourceId::none(),
                    pindex: OptionalResourceIndex::none(),
                    uuid: Some(UuidResource::from("uuid-part2-1234-5678-90ab-cdef12345678")),
                    kind: Some(ObjectKind::Mesh(mesh2)),
                    meshresolution: None,
                    slicestackid: OptionalResourceId::none(),
                    slicepath: None,
                    any_extensions: Default::default(),
                    metadatagroup: Default::default(),
                },
                Object {
                    id: 3,
                    objecttype: Some(ObjectType::Model),
                    thumbnail: None,
                    partnumber: None,
                    name: Some("Assembly".into()),
                    pid: OptionalResourceId::none(),
                    pindex: OptionalResourceIndex::none(),
                    uuid: Some(UuidResource::from(
                        "uuid-assembly-1234-5678-90ab-cdef12345678",
                    )),
                    kind: Some(ObjectKind::Components(component::Components {
                        component: vec![component],
                        any_extensions: Default::default(),
                    })),
                    meshresolution: None,
                    slicestackid: OptionalResourceId::none(),
                    slicepath: None,
                    any_extensions: Default::default(),
                    metadatagroup: Default::default(),
                },
            ],
            basematerials: vec![],
            slicestack: vec![],
            colorgroup: vec![],
            compositematerials: vec![],
            texture2dgroup: vec![],
            multiproperties: vec![],
            texture2d: Vec::new(),
            displacement2d: Vec::new(),
            normvectorgroup: Vec::new(),
            disp2dgroup: Vec::new(),
            toolpathresource: Default::default(),
            any_extensions: Default::default(),
        },
        build: Build {
            uuid: Some(UuidResource::from("build-uuid-1234-5678-90ab-cdef12345678")),
            toolpathid: Default::default(),
            item: vec![Item {
                objectid: 3,
                transform: None,
                partnumber: None,
                path: None,
                uuid: Some(UuidResource::from("item-uuid-1234-5678-90ab-cdef12345678")),
                ..Default::default()
            }],
            any_extensions: Default::default(),
        },
        any_extensions: Default::default(),
    };

    let mut builder = ThreemfPackageBuilder::new();
    builder.set_root_model(model);
    let write_package = builder.build().expect("Error building package");

    let mut buf = Cursor::new(Vec::new());
    write_package
        .write(&mut buf)
        .expect("Error writing package");

    let model_xml =
        extract_model_xml(buf.get_ref()).expect("Failed to extract model XML from package");

    validate_production_model(&model_xml);
}
