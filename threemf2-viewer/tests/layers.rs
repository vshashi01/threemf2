//! Tests the slices and toolpaths. Those that draw need a GPU. Without one they do nothing.

#![cfg(not(target_arch = "wasm32"))]

use std::sync::{Mutex, OnceLock};

use pretty_assertions::assert_eq;
use threemf2::model::builder::{LayerBuilder, ModelBuilder, ObjectId, SliceBuilder};
use threemf2::model::domain::model::Unit;
use threemf2::model::domain::toolpath::ToolpathType;
use threemf2::model::domain::toolpath_layer::{Layer, SegmentType};
use threemf2::model::domain::transform::Transform;
use threemf2::package::ThreemfPackage;
use threemf2::package::builder::ThreemfPackageBuilder;
use threemf2_viewer::{
    Camera, Error, LayerData, LayerKind, LayerView, LineColors, Renderer, Settings, has_slices,
    has_toolpaths, request_device,
};

const SIZE: u32 = 200;
const TOP: [f32; 2] = [90.0, 90.0];
const FRONT: [f32; 2] = [90.0, 0.0];
const BACKGROUND: [u8; 3] = [245, 245, 245];

const UUIDS: [&str; 6] = [
    "11111111-1111-1111-1111-111111111111",
    "22222222-2222-2222-2222-222222222222",
    "33333333-3333-3333-3333-333333333333",
    "44444444-4444-4444-4444-444444444444",
    "55555555-5555-5555-5555-555555555555",
    "66666666-6666-6666-6666-666666666666",
];

/// Draws layers with a renderer that all tests share. Returns `None` without a GPU.
fn draw(data: &LayerData, [yaw, pitch]: [f32; 2], layers: LayerView) -> Option<Vec<u8>> {
    static RENDERER: OnceLock<Option<Mutex<Renderer>>> = OnceLock::new();
    let renderer = RENDERER.get_or_init(|| {
        pollster::block_on(async {
            let instance =
                wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
            let adapter = instance.request_adapter(&Default::default()).await.ok()?;
            let (device, queue) = request_device(&adapter).await.ok()?;
            let format = wgpu::TextureFormat::Rgba8Unorm;
            Some(Mutex::new(Renderer::new(device, queue, format)))
        })
    });
    let Some(renderer) = renderer else {
        eprintln!("skipped: there is no GPU");
        return None;
    };
    let mut renderer = renderer.lock().unwrap_or_else(|error| error.into_inner());
    pollster::block_on(renderer.set_layers(data)).unwrap();
    let mut camera = Camera::around(data.bounds());
    camera.set_angles(yaw, pitch);
    camera.fit(1.0);
    let settings = Settings {
        layers,
        ..Default::default()
    };
    let pixels = renderer.render_to_pixels([SIZE; 2], &camera, &settings);
    Some(pixels.unwrap())
}

fn only(layer: usize) -> LayerView {
    LayerView {
        first: layer,
        last: layer,
        ..Default::default()
    }
}

/// Returns the color at a point, given by fractions of the image from its middle to the right and top.
fn color_at(pixels: &[u8], x: f32, y: f32) -> [u8; 3] {
    let place = |value: f32| ((0.5 + value) * SIZE as f32) as usize;
    let start = 4 * (place(-y) * SIZE as usize + place(x));
    pixels[start..start + 3].try_into().unwrap()
}

fn is_drawn(pixels: &[u8], x: f32, y: f32) -> bool {
    color_at(pixels, x, y) != BACKGROUND
}

/// Adds a square around the origin. Clockwise ones are holes.
fn add_square(slice: &mut SliceBuilder, first: u32, half: f64, is_hole: bool) {
    let corners = [(-half, -half), (half, -half), (half, half), (-half, half)];
    slice.add_vertices(&corners);
    slice.add_polygon(|polygon| {
        let order = if is_hole { [3, 2, 1, 0] } else { [1, 2, 3, 0] };
        polygon.start_vertex(first);
        for corner in order {
            polygon.add_segment(first + corner);
        }
    });
}

/// Adds a mesh object without triangles that has slices: a layer with a hole, below one without.
fn add_sliced(model: &mut ModelBuilder) -> ObjectId {
    let stack = model
        .add_slice_stack(|stack| {
            stack.zbottom(0.0);
            stack.add_slice(|slice| {
                slice.ztop(2.0);
                add_square(slice, 0, 5.0, false);
                add_square(slice, 4, 2.0, true);
            });
            stack.add_slice(|slice| {
                slice.ztop(4.0);
                add_square(slice, 0, 5.0, false);
            });
            Ok(())
        })
        .unwrap();
    model
        .add_mesh_object(|object| {
            object.slice_stack_id(stack);
            Ok(())
        })
        .unwrap()
}

fn build(mut model: ModelBuilder, items: &[(ObjectId, [f64; 12])]) -> ThreemfPackage {
    model.add_build(None).unwrap();
    for (object, transform) in items {
        model
            .add_build_item_advanced(*object, |item| {
                item.transform(&Transform(*transform).to_column_major_matrix());
                Ok(())
            })
            .unwrap();
    }
    let mut package = ThreemfPackageBuilder::new();
    package.set_root_model(model.build().unwrap());
    package.build().unwrap()
}

fn moved(x: f64, y: f64, z: f64) -> [f64; 12] {
    [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, x, y, z]
}

#[test]
fn test_slices_are_filled() {
    let mut model = ModelBuilder::new(Unit::Millimeter, true);
    let object = add_sliced(&mut model);
    let package = build(model, &[(object, moved(100.0, 50.0, 10.0))]);
    assert!(has_slices(&package) && !has_toolpaths(&package));
    let data = LayerData::from_slices(&package).unwrap();
    assert_eq!(data.kind(), LayerKind::Slices);
    assert_eq!(data.heights(), [12.0, 14.0]);
    assert_eq!(data.notes().len(), 0);

    let Some(all) = draw(&data, TOP, LayerView::default()) else {
        return;
    };
    let lower = draw(&data, TOP, only(0)).unwrap();
    // Next to the hole, and in it
    assert!(is_drawn(&all, 0.3, 0.0) && is_drawn(&all, 0.0, 0.0));
    assert!(is_drawn(&lower, 0.3, 0.0) && !is_drawn(&lower, 0.0, 0.0));
    // From below, the hole ends at the upper layer
    let below = draw(&data, [90.0, -90.0], LayerView::default()).unwrap();
    assert!(is_drawn(&below, 0.0, 0.0));
    assert!(color_at(&below, 0.0, 0.0) != color_at(&below, 0.3, 0.0));

    // The sides of both layers, of which the highest one stands out
    let front = draw(&data, FRONT, LayerView::default()).unwrap();
    assert!(color_at(&front, 0.0, 0.1) != color_at(&front, 0.0, -0.1));
    let front = draw(&data, FRONT, only(1)).unwrap();
    assert!(is_drawn(&front, 0.0, 0.1) && !is_drawn(&front, 0.0, -0.1));
}

#[test]
fn test_layers_of_objects_at_different_heights() {
    let mut model = ModelBuilder::new(Unit::Millimeter, true);
    let object = add_sliced(&mut model);
    let assembly = model
        .add_components_object(|assembly| {
            assembly.add_component(object);
            Ok(())
        })
        .unwrap();
    let mut stretched = moved(20.0, 0.0, 1.0);
    stretched[8] = 1.5;
    let package = build(
        model,
        &[(object, moved(0.0, 0.0, 0.0)), (assembly, stretched)],
    );
    let data = LayerData::from_slices(&package).unwrap();
    // 2 and 4 from the first one, 1 + 3 and 1 + 6 from the second one
    assert_eq!(data.heights(), [2.0, 4.0, 7.0]);

    let Some(second) = draw(&data, TOP, only(1)) else {
        return;
    };
    // The hole is in the lower layer of the right one
    assert!(is_drawn(&second, -0.3, 0.0) && !is_drawn(&second, 0.3, 0.0));
    let third = draw(&data, TOP, only(2)).unwrap();
    assert!(!is_drawn(&third, -0.3, 0.0) && is_drawn(&third, 0.3, 0.0));
}

#[test]
fn test_slices_of_another_model_part() {
    const PART: &str = "/2D/slices.model";
    let mut other = ModelBuilder::new(Unit::Millimeter, false);
    add_sliced(&mut other);
    let mut model = ModelBuilder::new(Unit::Millimeter, true);
    let stack = model
        .add_slice_stack(|stack| {
            stack.add_sliceref(1, PART)?;
            Ok(())
        })
        .unwrap();
    let object = model
        .add_mesh_object(|object| {
            object.slice_stack_id(stack);
            Ok(())
        })
        .unwrap();
    model.add_build(None).unwrap();
    model.add_build_item(object).unwrap();
    let mut package = ThreemfPackageBuilder::new();
    package.set_root_model(model.build().unwrap());
    package.add_model(PART, other.build().unwrap()).unwrap();
    let mut package = package.build().unwrap();
    let data = LayerData::from_slices(&package).unwrap();
    assert_eq!(data.heights(), [2.0, 4.0]);

    package.sub_models.clear();
    let error = LayerData::from_slices(&package).err();
    assert!(matches!(error, Some(Error::InvalidLayers(_))), "{error:?}");
}

#[test]
fn test_objects_without_usable_slices() {
    let mut model = ModelBuilder::new(Unit::Millimeter, true);
    let sliced = add_sliced(&mut model);
    let plain = model.add_mesh_object(|_| Ok(())).unwrap();
    let mut tilted = moved(0.0, 0.0, 0.0);
    // A quarter turn around X
    tilted[3..9].copy_from_slice(&[0.0, 0.0, 1.0, 0.0, -1.0, 0.0]);
    let place = moved(0.0, 0.0, 0.0);
    let package = build(model, &[(sliced, place), (plain, place), (sliced, tilted)]);
    let data = LayerData::from_slices(&package).unwrap();
    assert_eq!(data.heights(), [2.0, 4.0]);
    assert_eq!(
        data.notes(),
        [
            "1 object without slices is not shown",
            "1 tilted object is not shown, as its slices do not fit"
        ]
    );

    let mut model = ModelBuilder::new(Unit::Millimeter, true);
    let plain = model.add_mesh_object(|_| Ok(())).unwrap();
    let package = build(model, &[(plain, place)]);
    assert!(!has_slices(&package));
    assert!(matches!(
        LayerData::from_slices(&package),
        Err(Error::Empty)
    ));
    assert!(matches!(
        LayerData::from_toolpaths(&package),
        Err(Error::Empty)
    ));
}

/// A contour of 10 mm, and a hatch through its middle: along X in the first layer and Y in the second.
fn toolpath_layer(number: i32) -> Layer {
    let mut builder = LayerBuilder::new(ToolpathType::Planar);
    let part = builder.add_part(UUIDS[0]);
    let contour = builder.add_profile(UUIDS[1]);
    let hatch = builder.add_profile(UUIDS[2]);
    builder
        .add_segment(SegmentType::Loop, contour, part, |segment| {
            segment.points(&[[0, 0], [1000, 0], [1000, 1000], [0, 1000]]);
        })
        .unwrap();
    let line = match number {
        0 => [100, 500, 900, 500],
        _ => [500, 100, 500, 900],
    };
    builder
        .add_segment(SegmentType::Hatch, hatch, part, |segment| {
            segment.laser_index(1).hatches_flat(&line);
        })
        .unwrap();
    builder.build()
}

#[test]
fn test_toolpaths() {
    let paths = ["/Toolpath/layer1.xml", "/Toolpath/layer2.xml"];
    let mut model = ModelBuilder::new(Unit::Millimeter, true);
    model.make_production_extension_required().unwrap();
    let object = model
        .add_mesh_object(|object| {
            object.uuid(UUIDS[3]);
            Ok(())
        })
        .unwrap();
    model.add_build(Some(UUIDS[4].into())).unwrap();
    model
        .add_build_item_advanced(object, |item| {
            item.uuid(UUIDS[0]);
            Ok(())
        })
        .unwrap();
    let toolpath = model
        .add_toolpath_resource(|toolpath| {
            toolpath
                .uuid(UUIDS[5])
                .unit_factor(0.01)
                .add_laser_source(0, "left", |_| {})
                .add_laser_source(1, "right", |_| {})
                .default_laser(0)
                .add_profile(UUIDS[1], "contour", |profile| {
                    profile.spot_radius(0.25);
                })
                .add_profile(UUIDS[2], "infill", |profile| {
                    profile.bead_width(1.0);
                });
            for (path, top) in paths.iter().zip([20, 40]) {
                toolpath.add_layer(path, Some(top))?;
            }
            Ok(())
        })
        .unwrap();
    model.build_toolpath_id(toolpath).unwrap();
    let mut package = ThreemfPackageBuilder::new();
    package.set_root_model(model.build().unwrap());
    for (number, path) in paths.iter().enumerate() {
        let layer = toolpath_layer(number as i32);
        package.add_toolpath_layer(path, &layer).unwrap();
    }
    let package = package.build().unwrap();

    assert!(has_toolpaths(&package) && !has_slices(&package));
    let data = LayerData::from_toolpaths(&package).unwrap();
    assert_eq!(data.kind(), LayerKind::Toolpaths);
    let heights = data.heights().iter().zip([0.2, 0.4]);
    assert!(heights.clone().all(|(a, b)| (a - b).abs() < 1e-9));
    assert_eq!(heights.len(), 2);
    let names = |colors| -> Vec<&str> {
        let legend = data.legend(colors).iter();
        legend.map(|entry| entry.name.as_str()).collect()
    };
    assert_eq!(names(LineColors::Profile), ["contour", "infill"]);
    assert_eq!(names(LineColors::Laser), ["left", "right"]);
    assert_eq!(names(LineColors::Kind), ["Loops", "Hatches"]);

    let infill = data.legend(LineColors::Profile)[1].color;
    let contour = data.legend(LineColors::Profile)[0].color;
    let is_near = |a: [u8; 3], b: [u8; 3]| a.iter().zip(b).all(|(a, b)| a.abs_diff(b) < 30);
    let Some(first) = draw(&data, TOP, only(0)) else {
        return;
    };
    assert!(is_near(color_at(&first, 0.2, 0.0), infill));
    assert!(!is_drawn(&first, 0.0, 0.2));
    // The width of a line is the one of its profile, here 1 of about 11.6 mm that are visible
    assert!(is_drawn(&first, 0.2, 0.035) && !is_drawn(&first, 0.2, 0.06));
    // The loop is closed on its left side
    let left = (0..30).map(|x| color_at(&first, -0.5 + x as f32 / SIZE as f32, 0.2));
    assert!(left.into_iter().any(|color| is_near(color, contour)));

    // Below the second layer, the first one is faded
    let both = draw(&data, TOP, LayerView::default()).unwrap();
    assert!(is_near(color_at(&both, 0.0, 0.2), infill));
    assert!(is_drawn(&both, 0.2, 0.0) && !is_near(color_at(&both, 0.2, 0.0), infill));
}
