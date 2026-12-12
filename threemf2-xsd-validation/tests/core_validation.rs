//! Core 3MF XSD validation tests
//!
//! Tests validation of basic 3MF models against the core specification XSD.

use std::io::Cursor;
use threemf2::{
    model::{
        OptionalResourceId, OptionalResourceIndex,
        domain::{
            build::{Build, Item},
            mesh::{Mesh, Triangle, Triangles, Vertex, Vertices},
            metadata::{Metadata, Preserve},
            model::{Model, ThreemfExtensions, Unit},
            object::{Object, ObjectKind, ObjectType},
            resources::Resources,
        },
    },
    package::ThreemfPackageBuilder,
};

mod validation_utils;
use validation_utils::validation::{extract_model_xml, validate_or_panic};

const CORE_XSD: &str = include_str!("data/xsd/3mf-core-1.3.0.xsd");

#[test]
fn validate_simple_mesh_against_core_xsd() {
    // Create a simple mesh model
    let vertices = Vertices {
        vertex: vec![
            Vertex::new(0.0, 0.0, 0.0),
            Vertex::new(0.0, 2.0, 0.0),
            Vertex::new(0.0, 1.0, 1.0),
            Vertex::new(1.0, 0.0, 0.0),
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
                v2: 1,
                v3: 2,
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
        requiredextensions: ThreemfExtensions::default(),
        recommendedextensions: ThreemfExtensions::default(),
        metadata: vec![],
        resources: Resources {
            object: vec![Object {
                id: 1,
                objecttype: Some(ObjectType::Model),
                thumbnail: None,
                partnumber: None,
                name: Some("Simple Mesh".into()),
                pid: OptionalResourceId::none(),
                pindex: OptionalResourceIndex::none(),
                uuid: None,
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
            uuid: None,
            toolpathid: Default::default(),
            item: vec![Item {
                objectid: 1,
                transform: None,
                partnumber: None,
                path: None,
                uuid: None,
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

    validate_or_panic(
        &model_xml,
        &[(threemf2::threemf_namespaces::CORE_NS, CORE_XSD.as_bytes())],
        "3MF Core Schema",
    );
}

#[test]
fn validate_model_with_metadata_against_core_xsd() {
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
                v1: 1,
                v2: 2,
                v3: 3,
                p1: OptionalResourceIndex::none(),
                p2: OptionalResourceIndex::none(),
                p3: OptionalResourceIndex::none(),
                pid: OptionalResourceId::none(),
            },
            Triangle {
                v1: 1,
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
        requiredextensions: ThreemfExtensions::default(),
        recommendedextensions: ThreemfExtensions::default(),
        metadata: vec![
            Metadata {
                name: "Title".into(),
                value: Some("Test Model".into()),
                namespace: None,
                preserve: Some(Preserve(false)),
                any_extensions: Default::default(),
            },
            Metadata {
                name: "Description".into(),
                value: Some("A test model for XSD validation".into()),
                namespace: None,
                preserve: Some(Preserve(false)),
                any_extensions: Default::default(),
            },
        ],
        resources: Resources {
            object: vec![Object {
                id: 1,
                objecttype: Some(ObjectType::Model),
                thumbnail: None,
                partnumber: None,
                name: Some("Mesh with Metadata".into()),
                pid: OptionalResourceId::none(),
                pindex: OptionalResourceIndex::none(),
                uuid: None,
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
            uuid: None,
            toolpathid: Default::default(),
            item: vec![Item {
                objectid: 1,
                transform: None,
                partnumber: None,
                path: None,
                uuid: None,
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

    validate_or_panic(
        &model_xml,
        &[(threemf2::threemf_namespaces::CORE_NS, CORE_XSD.as_bytes())],
        "3MF Core Schema",
    );
}

#[test]
fn validate_model_with_different_units() {
    for unit in [
        Unit::Micron,
        Unit::Millimeter,
        Unit::Centimeter,
        Unit::Inch,
        Unit::Foot,
        Unit::Meter,
    ] {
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
            unit: Some(unit.clone()),
            requiredextensions: ThreemfExtensions::default(),
            recommendedextensions: ThreemfExtensions::default(),
            metadata: vec![],
            resources: Resources {
                object: vec![Object {
                    id: 1,
                    objecttype: Some(ObjectType::Model),
                    thumbnail: None,
                    partnumber: None,
                    name: Some(format!("Mesh in {:?}", unit).into()),
                    pid: OptionalResourceId::none(),
                    pindex: OptionalResourceIndex::none(),
                    uuid: None,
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
                uuid: None,
                toolpathid: Default::default(),
                item: vec![Item {
                    objectid: 1,
                    transform: None,
                    partnumber: None,
                    path: None,
                    uuid: None,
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

        validate_or_panic(
            &model_xml,
            &[(threemf2::threemf_namespaces::CORE_NS, CORE_XSD.as_bytes())],
            &format!("3MF Core Schema (unit: {:?})", unit),
        );
    }
}
