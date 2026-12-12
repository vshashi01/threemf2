//! Toolpath extension XSD validation tests
//!
//! Validates the root model of a written toolpath package against the core, Production and
//! Toolpath schemas, and the layer parts against the Toolpath layer schema.

use std::io::{Cursor, Read};

use threemf2::{
    model::{
        builder::{LayerBuilder, ModelBuilder, Unit},
        domain::{
            model::Model,
            toolpath::{ModifierFactor, ModifierType, ToolpathType},
            toolpath_layer::{Hatch, Layer, Point, SegmentType, Sub},
        },
    },
    package::ThreemfPackageBuilder,
    threemf_namespaces::{CORE_NS, PROD_NS, TOOLPATH_NS},
};

mod validation_utils;
use validation_utils::validation::{extract_model_xml, validate_or_panic};

const CORE_XSD: &str = include_str!("data/xsd/3mf-core-1.3.0.xsd");
const PRODUCTION_XSD: &str = include_str!("data/xsd/3mf-production-1.2.0.xsd");
const TOOLPATH_XSD: &str = include_str!("data/xsd/3mf-toolpath-1.0.0.xsd");
const TOOLPATH_LAYER_XSD: &str = include_str!("data/xsd/3mf-toolpath-layer-1.0.0.xsd");

const ITEM_UUID: &str = "66666666-6666-6666-6666-666666666666";
const CONTOUR_UUID: &str = "33333333-3333-3333-3333-333333333333";
const HATCH_UUID: &str = "44444444-4444-4444-4444-444444444444";
const LAYERS: [&str; 2] = ["/Toolpath/Layers/layer1.xml", "/Toolpath/Layers/layer2.xml"];

fn validate_model(xml: &str, case_name: &str) {
    validate_or_panic(
        xml,
        &[
            (CORE_NS, CORE_XSD.as_bytes()),
            (PROD_NS, PRODUCTION_XSD.as_bytes()),
            (TOOLPATH_NS, TOOLPATH_XSD.as_bytes()),
        ],
        case_name,
    );
}

fn validate_layer(xml: &str, case_name: &str) {
    validate_or_panic(
        xml,
        &[(TOOLPATH_NS, TOOLPATH_LAYER_XSD.as_bytes())],
        case_name,
    );
}

/// A root model with a triangle and a planar toolpath resource using every modelled element,
/// selected by the build.
fn model_builder() -> ModelBuilder {
    let mut builder = ModelBuilder::new(Unit::Millimeter, true);
    builder.make_production_extension_required().unwrap();
    let object = builder
        .add_mesh_object(|obj| {
            obj.uuid("11111111-1111-1111-1111-111111111111")
                .add_vertices(&[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]])
                .add_triangle(&[0, 1, 2]);
            Ok(())
        })
        .unwrap();
    builder
        .add_build(Some("55555555-5555-5555-5555-555555555555".into()))
        .unwrap();
    builder
        .add_build_item_advanced(object, |item| {
            item.uuid(ITEM_UUID);
            Ok(())
        })
        .unwrap();
    builder
}

fn add_toolpath_resource(builder: &mut ModelBuilder) -> u32 {
    let id = builder
        .add_toolpath_resource(|tp| {
            tp.uuid("22222222-2222-2222-2222-222222222222")
                .unit_factor(0.001)
                .toolpath_type(ToolpathType::Planar)
                .add_laser_source(0, "left", |laser| {
                    laser.bounds(-100, -50, 100, 50).corner_radius(5);
                })
                .add_laser_source(1, "right", |laser| {
                    laser.center(200, 0);
                })
                .default_laser(1)
                .add_sync_group(1, &[0, 1])
                .add_profile(CONTOUR_UUID, "contour", |p| {
                    p.laser_power(200.0)
                        .laser_speed(800.0)
                        .jump_speed(2000.0)
                        .laser_focus(-0.5)
                        .spot_radius(0.05)
                        .laser_index(0)
                        .pre_wait_time(10.0)
                        .post_wait_time(20.0)
                        .add_modifier(
                            "laserpower",
                            ModifierType::Linear,
                            0.0,
                            300.0,
                            ModifierFactor::E,
                        )
                        .add_modifier(
                            "laserspeed",
                            ModifierType::Nonlinear,
                            100.0,
                            900.0,
                            ModifierFactor::H,
                        );
                })
                .add_profile(HATCH_UUID, "hatch", |p| {
                    p.laser_power(150.0)
                        .deposition_speed(25.0)
                        .bead_width(0.4)
                        .bead_height(0.2);
                })
                .z_bottom(0);
            for (ztop, path) in (1..).zip(LAYERS) {
                tp.add_layer(path, Some(ztop * 30))?;
            }
            Ok(())
        })
        .unwrap();
    builder.build_toolpath_id(id).unwrap();
    id
}

fn model() -> Model {
    let mut builder = model_builder();
    add_toolpath_resource(&mut builder);
    builder.build().unwrap()
}

/// A planar layer with loops, polylines and hatches, all segment attributes and the modifier
/// factors and `<sub>` points of the entries.
fn planar_layer() -> Layer {
    let mut builder = LayerBuilder::new(ToolpathType::Planar);
    let part = builder.add_part(ITEM_UUID);
    let contour = builder.add_profile(CONTOUR_UUID);
    let hatch = builder.add_profile(HATCH_UUID);
    builder
        .add_segment(SegmentType::Loop, contour, part, |s| {
            s.laser_index(0)
                .laser_sync(1)
                .time_prediction(1500)
                .jump_prediction(300)
                .tag(7)
                .add_point(Point {
                    tag: Some(1),
                    e: Some(0.5.into()),
                    ..Default::default()
                })
                .add_point(Point {
                    x: 10000,
                    e1: Some(0.25.into()),
                    e2: Some(0.75.into()),
                    ..Default::default()
                })
                .add_point(Point {
                    x: 5000,
                    y: 8000,
                    sub: vec![Sub {
                        t: 0.5.into(),
                        h: Some(0.1.into()),
                        ..Default::default()
                    }],
                    ..Default::default()
                });
        })
        .unwrap()
        .add_segment(SegmentType::Polyline, contour, part, |s| {
            s.points_flat(&[0, 0, 10000, 0, 10000, 5000]);
        })
        .unwrap()
        .add_segment(SegmentType::Hatch, hatch, part, |s| {
            s.add_hatch(Hatch {
                x2: 10000,
                tag: Some(3),
                f: Some(1.0.into()),
                ..Default::default()
            })
            .hatches(&[[0, -200, 10000, -200], [0, -400, 10000, -400]]);
        })
        .unwrap();
    builder.build()
}

#[test]
fn validate_toolpath_model_document() {
    let mut package = ThreemfPackageBuilder::new();
    package.set_root_model(model());
    for path in LAYERS {
        package.add_toolpath_layer(path, &planar_layer()).unwrap();
    }
    let mut bytes = Cursor::new(Vec::new());
    package.build().unwrap().write(&mut bytes).unwrap();

    let xml = extract_model_xml(bytes.get_ref()).unwrap();
    assert!(xml.contains("<tp:toolpathresource"), "{xml}");
    assert!(xml.contains("tp:toolpathid="), "{xml}");
    validate_model(&xml, "Toolpath model document");
}

#[test]
fn validate_toolpath_layer_parts() {
    validate_layer(&planar_layer().to_xml().unwrap(), "Planar layer");

    // The layer part as written into a package.
    let mut package = ThreemfPackageBuilder::new();
    package.set_root_model(model());
    for path in LAYERS {
        package.add_toolpath_layer(path, &planar_layer()).unwrap();
    }
    let mut bytes = Cursor::new(Vec::new());
    package.build().unwrap().write(&mut bytes).unwrap();
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes.into_inner())).unwrap();
    let mut xml = String::new();
    archive
        .by_name(LAYERS[0].trim_start_matches('/'))
        .unwrap()
        .read_to_string(&mut xml)
        .unwrap();
    validate_layer(&xml, "Planar layer part in a package");

    let mut builder = LayerBuilder::new(ToolpathType::ThreeAxis);
    let (part, profile) = (
        builder.add_part(ITEM_UUID),
        builder.add_profile(CONTOUR_UUID),
    );
    builder
        .add_segment(SegmentType::Polyline3d, profile, part, |s| {
            s.points3d(&[[0, 0, 0], [10000, 0, 500], [20000, 0, 1000]]);
        })
        .unwrap();
    validate_layer(&builder.build().to_xml().unwrap(), "3-axis layer");

    let mut builder = LayerBuilder::new(ToolpathType::SixAxis);
    let (part, profile) = (
        builder.add_part(ITEM_UUID),
        builder.add_profile(CONTOUR_UUID),
    );
    builder
        .add_segment(SegmentType::Polyline6d, profile, part, |s| {
            s.points6d(&[
                ([0, 0, 0], [0.0, 0.0, 0.0, 1.0]),
                ([10000, 0, 500], [0.0, 0.6, 0.0, 0.8]),
            ]);
        })
        .unwrap();
    validate_layer(&builder.build().to_xml().unwrap(), "6-axis layer");

    validate_layer(&Layer::default().to_xml().unwrap(), "Empty layer");
}

#[cfg(feature = "any")]
#[test]
fn validate_toolpath_with_foreign_content() {
    use threemf2::model::domain::any::AnyElement;

    const SKY_NS: &str = "http://schemas.scanlab.com/skywriting/2023/01";

    let mut builder = model_builder();
    builder
        .add_toolpath_resource(|tp| {
            tp.uuid("22222222-2222-2222-2222-222222222222")
                .unit_factor(0.001)
                .add_profile(CONTOUR_UUID, "contour", |p| {
                    p.laser_power(200.0).add_modifier(
                        "laserpower",
                        ModifierType::Constant,
                        0.0,
                        300.0,
                        ModifierFactor::E,
                    );
                    p.any_extensions_mut()
                        .attributes_mut()
                        .set(SKY_NS, "mode", "3")
                        .unwrap();
                    p.modifier_any_extensions_mut(0)
                        .unwrap()
                        .attributes_mut()
                        .set(SKY_NS, "curve", "s")
                        .unwrap();
                })
                .add_layer(LAYERS[0], Some(30))?;
            tp.any_extensions_mut()
                .attributes_mut()
                .set(SKY_NS, "machine", "m1")
                .unwrap();
            tp.layer_any_extensions_mut(0)
                .unwrap()
                .attributes_mut()
                .set(SKY_NS, "power", "9")
                .unwrap();
            tp.data_any_extensions_mut()
                .push_element(AnyElement::new(SKY_NS, "settings").unwrap())
                .unwrap();
            Ok(())
        })
        .unwrap();
    let model = builder.build().unwrap();
    validate_model(
        &written_root_model(&model),
        "Toolpath model with foreign content",
    );

    let mut builder = LayerBuilder::new(ToolpathType::Planar);
    let (part, profile) = (
        builder.add_part(ITEM_UUID),
        builder.add_profile(CONTOUR_UUID),
    );
    builder
        .add_segment(SegmentType::Hatch, profile, part, |s| {
            s.add_hatch(Hatch {
                x2: 10,
                sub: vec![Sub {
                    t: 0.5.into(),
                    e: Some(0.2.into()),
                    ..Default::default()
                }],
                ..Default::default()
            })
            .hatch(0, 5, 10, 5);
            s.any_extensions_mut()
                .attributes_mut()
                .set(SKY_NS, "mode", "2")
                .unwrap();
            s.entry_any_extensions_mut()
                .entry(1)
                .set(SKY_NS, "delay", "5")
                .unwrap();
        })
        .unwrap();
    builder
        .any_extensions_mut()
        .attributes_mut()
        .set(SKY_NS, "machine", "m1")
        .unwrap();
    builder
        .segments_any_extensions_mut()
        .attributes_mut()
        .set(SKY_NS, "count", "1")
        .unwrap();
    builder
        .data_any_extensions_mut()
        .push_element(AnyElement::new(SKY_NS, "snapshot").unwrap())
        .unwrap();
    validate_layer(
        &builder.build().to_xml().unwrap(),
        "Layer with foreign content",
    );
}

/// The root model written as a package and extracted again, as the other tests validate it.
#[cfg(feature = "any")]
fn written_root_model(model: &Model) -> String {
    let mut package = ThreemfPackageBuilder::new();
    package.set_root_model(model.clone());
    package
        .add_toolpath_layer(LAYERS[0], &Layer::default())
        .unwrap();
    let mut bytes = Cursor::new(Vec::new());
    package.build().unwrap().write(&mut bytes).unwrap();
    extract_model_xml(bytes.get_ref()).unwrap()
}
