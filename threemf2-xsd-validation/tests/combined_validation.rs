//! Combined extension XSD validation tests
//!
//! Tests validation of 3MF models that use multiple extensions simultaneously.

use std::io::Cursor;
use threemf2::{
    model::{
        OptionalResourceId, OptionalResourceIndex,
        domain::{
            beamlattice::{Ball, BallMode, Balls, Beam, BeamLattice, Beams, CapMode},
            build::{Build, Item},
            mesh::{Mesh, Triangle, Triangles, Vertex, Vertices},
            model::{Model, ThreemfExtensions, Unit},
            object::{Object, ObjectKind, ObjectType},
            resources::Resources,
            triangle_set::{TriangleRef, TriangleSet, TriangleSets},
        },
    },
    package::ThreemfPackageBuilder,
    threemf_namespaces::ThreemfNamespace,
};

mod validation_utils;
use validation_utils::validation::{extract_model_xml, validate_or_panic};

const CORE_XSD: &str = include_str!("data/xsd/3mf-core-1.3.0.xsd");
const BEAM_LATTICE_XSD: &str = include_str!("data/xsd/3mf-beamlattice-1.2.0.xsd");
const BEAM_LATTICE_BALLS_XSD: &str = include_str!("data/xsd/3mf-beamlattice-balls-2020-07.xsd");
const TRIANGLE_SETS_XSD: &str = include_str!("data/xsd/3mf-trianglesets-2021-07.xsd");
const PRODUCTION_XSD: &str = include_str!("data/xsd/3mf-production-1.2.0.xsd");

fn validate_combined_model(model_xml: &str) {
    validate_or_panic(
        model_xml,
        &[
            (threemf2::threemf_namespaces::CORE_NS, CORE_XSD.as_bytes()),
            (
                threemf2::threemf_namespaces::BEAM_LATTICE_NS,
                BEAM_LATTICE_XSD.as_bytes(),
            ),
            (
                threemf2::threemf_namespaces::BEAM_LATTICE_BALLS_NS,
                BEAM_LATTICE_BALLS_XSD.as_bytes(),
            ),
            (
                threemf2::threemf_namespaces::CORE_TRIANGLESET_NS,
                TRIANGLE_SETS_XSD.as_bytes(),
            ),
            (
                threemf2::threemf_namespaces::PROD_NS,
                PRODUCTION_XSD.as_bytes(),
            ),
        ],
        "All Schema",
    );
}

#[test]
fn validate_beamlattice_with_trianglesets() {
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

    let beamlattice = BeamLattice {
        minlength: 0.0001.into(),
        radius: 1.0.into(),
        cap: Some(CapMode::Sphere),
        beams: Beams {
            beam: vec![Beam {
                v1: 0,
                v2: 1,
                r1: Some(0.5.into()),
                r2: Some(0.8.into()),
                cap1: None,
                cap2: None,
                p1: OptionalResourceIndex::none(),
                p2: OptionalResourceIndex::none(),
                pid: OptionalResourceId::none(),
            }],
            any_extensions: Default::default(),
            beam_any_extensions: Default::default(),
        },
        ballmode: Some(BallMode::Mixed),
        ballradius: Some(0.3.into()),
        balls: Some(Balls {
            ball: vec![Ball {
                vindex: 0,
                r: Some(0.5.into()),
                p: OptionalResourceIndex::none(),
                pid: OptionalResourceId::none(),
            }],
            any_extensions: Default::default(),
            ball_any_extensions: Default::default(),
        }),
        beamsets: None,
        clippingmode: None,
        clippingmesh: OptionalResourceId::none(),
        representationmesh: OptionalResourceId::none(),
        pid: OptionalResourceId::none(),
        pindex: OptionalResourceIndex::none(),
        any_extensions: Default::default(),
    };

    let triangle_sets = TriangleSets {
        trianglesets: vec![
            TriangleSet {
                name: "Beam Lattice Surface".into(),
                identifier: "trianglessetscombined".into(),
                triangle_ref: vec![TriangleRef { index: 0 }],
                triangle_refrange: vec![],
                any_extensions: Default::default(),
                triangle_refrange_any_extensions: Default::default(),
                triangle_ref_any_extensions: Default::default(),
            },
            TriangleSet {
                name: "Mesh Surface".into(),
                identifier: "trianglesetscombined2".into(),
                triangle_ref: vec![TriangleRef { index: 1 }],
                triangle_refrange: vec![],
                any_extensions: Default::default(),
                triangle_refrange_any_extensions: Default::default(),
                triangle_ref_any_extensions: Default::default(),
            },
        ],
        any_extensions: Default::default(),
    };

    let mesh = Mesh {
        triangles,
        vertices,
        trianglesets: Some(triangle_sets),
        beamlattice: Some(beamlattice),
        any_extensions: Default::default(),
    };

    let model = Model {
        lang: None,
        unit: Some(Unit::Millimeter),
        requiredextensions: ThreemfExtensions::new(&[
            ThreemfNamespace::BeamLattice,
            ThreemfNamespace::BeamLatticeBalls,
        ]),
        recommendedextensions: ThreemfExtensions::new(&[ThreemfNamespace::CoreTriangleSet]),
        metadata: vec![],
        resources: Resources {
            object: vec![Object {
                id: 1,
                objecttype: Some(ObjectType::Model),
                thumbnail: None,
                partnumber: None,
                name: Some("Beam Lattice with Triangle Sets".into()),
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

    validate_combined_model(&model_xml);
}
