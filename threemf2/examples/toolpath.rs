use threemf2::{
    model::{
        builder::{LayerBuilder, ModelBuilder, Unit},
        domain::{
            toolpath::{ModifierFactor, ModifierType, ToolpathType},
            toolpath_layer::{Layer, SegmentType},
        },
        query::get_toolpath_resources_from_model,
    },
    package::{ThreemfPackage, ThreemfPackageBuilder, query::get_toolpath_layer},
};

use std::io::Cursor;

const ITEM_UUID: &str = "66666666-6666-6666-6666-666666666666";
const CONTOUR_UUID: &str = "33333333-3333-3333-3333-333333333333";
const HATCH_UUID: &str = "44444444-4444-4444-4444-444444444444";

/// This example writes a 3MF package with a Toolpath extension resource and two layer parts,
/// then reads it back and walks the layers.
///
/// - The toolpath resource holds the laser, the process profiles and the references to the layer
///   parts. It lives in the model, which must require the Production extension.
/// - Each layer part is its own XML part of the package: the parts and profiles it uses, and the
///   segments (contours as loops, infill as hatch lines) in integer device units.
///
/// Run with:
/// `cargo run --example toolpath`
///
fn main() {
    let layer_paths = ["/Toolpath/Layers/layer1.xml", "/Toolpath/Layers/layer2.xml"];

    // The model: a 10 mm square plate in the build, and the toolpath resource that fabricates it.
    let mut builder = ModelBuilder::new(Unit::Millimeter, true);
    builder.make_production_extension_required().unwrap();
    let plate = builder
        .add_mesh_object(|obj| {
            obj.uuid("11111111-1111-1111-1111-111111111111")
                .name("Plate")
                .add_vertices(&[
                    [0.0, 0.0, 0.0],
                    [10.0, 0.0, 0.0],
                    [10.0, 10.0, 0.0],
                    [0.0, 10.0, 0.0],
                ])
                .add_triangles(&[[0, 1, 2], [0, 2, 3]]);
            Ok(())
        })
        .unwrap();
    builder
        .add_build(Some("55555555-5555-5555-5555-555555555555".into()))
        .unwrap();
    builder
        .add_build_item_advanced(plate, |item| {
            item.uuid(ITEM_UUID);
            Ok(())
        })
        .unwrap();

    let toolpath_id = builder
        .add_toolpath_resource(|tp| {
            // Coordinates are in micrometers: 0.001 mm per device unit.
            tp.uuid("22222222-2222-2222-2222-222222222222")
                .unit_factor(0.001)
                .toolpath_type(ToolpathType::Planar)
                .add_laser_source(0, "laser", |laser| {
                    laser.bounds(-150_000, -150_000, 150_000, 150_000);
                })
                .default_laser(0)
                .add_profile(CONTOUR_UUID, "contour", |p| {
                    p.laser_power(200.0)
                        .laser_speed(800.0)
                        .jump_speed(2000.0)
                        .spot_radius(0.05)
                        // A per-point factor `e` ramps the power between 150 and 250 W.
                        .add_modifier(
                            "laserpower",
                            ModifierType::Linear,
                            150.0,
                            250.0,
                            ModifierFactor::E,
                        );
                })
                .add_profile(HATCH_UUID, "hatch", |p| {
                    p.laser_power(300.0).laser_speed(1200.0);
                })
                .z_bottom(0);
            for (layer, path) in (1..).zip(layer_paths) {
                // 30 micrometers per layer.
                tp.add_layer(path, Some(layer * 30))?;
            }
            Ok(())
        })
        .unwrap();
    builder.build_toolpath_id(toolpath_id).unwrap();
    let model = builder.build().unwrap();

    // The layer parts, added to the package with their relationship from the model.
    let mut package = ThreemfPackageBuilder::new();
    package.set_root_model(model);
    for (layer, path) in layer_paths.iter().enumerate() {
        package
            .add_toolpath_layer(path, &square_layer(layer as i32))
            .unwrap();
    }
    let mut bytes = Cursor::new(Vec::new());
    package.build().unwrap().write(&mut bytes).unwrap();
    println!(
        "Wrote a toolpath package of {} bytes",
        bytes.get_ref().len()
    );

    // Read the package back and walk the layers of each toolpath resource.
    bytes.set_position(0);
    let package = ThreemfPackage::from_reader(bytes, true).unwrap();
    for resource in get_toolpath_resources_from_model(&package.root) {
        println!(
            "Toolpath resource {}: {} profiles, {} layers, unit factor {}",
            resource.id(),
            resource.profile_count(),
            resource.layer_count(),
            resource.unit_factor()
        );
        for layer_ref in resource.layers() {
            let (layer, skipped) = get_toolpath_layer(&package, layer_ref.path()).unwrap();
            assert!(skipped.is_empty());

            // Tied to the resource, the view resolves profiles, lasers and document units.
            let view = resource.layer_view(&layer);
            println!(
                "  Layer {} (top at z = {:?} device units): {} segments",
                layer_ref.path(),
                layer_ref.z_top(),
                view.segment_count()
            );
            for segment in view.segments() {
                let profile = segment.profile().map(|p| p.name()).unwrap_or("?");
                let entries = match segment.segment_type() {
                    SegmentType::Hatch => segment.hatches().len(),
                    _ => segment.points().len(),
                };
                println!(
                    "    {:?} with profile {profile} on laser {:?}: {entries} entries",
                    segment.segment_type(),
                    segment.effective_laser_index()
                );
            }
            if let Some(second) = view
                .segments()
                .next()
                .and_then(|segment| segment.points_scaled())
                .and_then(|mut points| points.nth(1))
            {
                println!("    Second contour point in mm: {second:?}");
            }
        }
    }
}

/// A layer of the 10 mm square: a contour loop and hatch lines 100 micrometers apart, rotated by
/// 90 degrees on every other layer.
fn square_layer(layer: i32) -> Layer {
    let mut builder = LayerBuilder::new(ToolpathType::Planar);
    let part = builder.add_part(ITEM_UUID);
    let contour = builder.add_profile(CONTOUR_UUID);
    let hatch = builder.add_profile(HATCH_UUID);

    builder
        .add_segment(SegmentType::Loop, contour, part, |s| {
            s.points(&[[0, 0], [10_000, 0], [10_000, 10_000], [0, 10_000]]);
        })
        .unwrap();

    // Hatch lines inside the contour, as a flat buffer of x1, y1, x2, y2 values.
    let mut lines = Vec::new();
    for step in (100..10_000).step_by(100) {
        if layer % 2 == 0 {
            lines.extend_from_slice(&[100, step, 9_900, step]);
        } else {
            lines.extend_from_slice(&[step, 100, step, 9_900]);
        }
    }
    builder
        .add_segment(SegmentType::Hatch, hatch, part, |s| {
            s.hatches_flat(&lines);
        })
        .unwrap();

    builder.build()
}
