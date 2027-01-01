//! Compares the viewer with the thumbnails, whose shapes and colors have tests of their own.
//!
//! The tests need a GPU. Without one they do nothing.

#![cfg(not(target_arch = "wasm32"))]

use std::f32::consts::TAU;
use std::io::Cursor;
use std::sync::{Mutex, OnceLock};

use glam::Vec3;
use pretty_assertions::assert_eq;
use threemf2::model::builder::{BeamLatticeBuilder, ModelBuilder, ObjectId};
use threemf2::model::domain::beamlattice::{BallMode, CapMode, ClippingMode};
use threemf2::model::domain::boolean::BooleanOperation::{self, Difference, Intersection, Union};
use threemf2::model::domain::displacement::{Filter, TileStyle};
use threemf2::model::domain::material::TextureContentType;
use threemf2::model::domain::model::Unit;
use threemf2::model::domain::object::ObjectType;
use threemf2::model::domain::transform::Transform;
use threemf2::model::domain::types::{Color, OptionalResourceId, OptionalResourceIndex};
use threemf2::package::ThreemfPackage;
use threemf2::package::builder::ThreemfPackageBuilder;
use threemf2_thumbnail::{Bounds, Scene, ThumbnailConfig, ThumbnailGenerator, from_fn};
use threemf2_viewer::{
    Camera, DirectionKind, DisplacementView, Error, Platform, PlatformOrigin, PlatformShape,
    Renderer, SceneData, Section, Selection, SelectionMode, Settings, ShaderSurface,
    request_device,
};

const SIZE: u32 = 256;

type Vertices = Vec<[f64; 3]>;
type Triangles = Vec<[usize; 3]>;

/// Mirrors, stretches and skews.
const DISTORTION: [f64; 12] = [
    -2.0, 0.3, 0.0, 0.2, 0.7, 0.1, 0.0, -0.4, 1.3, 3.0, -2.0, 5.0,
];

/// Runs a test with the renderer that all tests share, one at a time. Returns `None` without a GPU.
fn with_renderer<R>(test: impl FnOnce(&mut Renderer) -> R) -> Option<R> {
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
    // A failed test does not break the renderer
    let mut renderer = renderer.lock().unwrap_or_else(|error| error.into_inner());
    Some(test(&mut renderer))
}

/// Draws a scene with the viewer.
fn draw(
    renderer: &mut Renderer,
    data: &SceneData,
    [yaw, pitch]: [f32; 2],
    settings: &Settings,
) -> Vec<u8> {
    let mut camera = Camera::new(data);
    camera.set_angles(yaw, pitch);
    camera.fit(1.0);
    // Thumbnails sample the corner of each pixel, the viewer its center
    let offset = 0.5 / (SIZE * settings.smoothing) as f32;
    camera.pan(offset, -offset);
    pollster::block_on(renderer.set_scene(data)).unwrap();
    renderer
        .render_to_pixels([SIZE; 2], &camera, settings)
        .unwrap()
}

/// Compares an image with the thumbnail of a scene. A few pixels on edges may differ.
fn compare(name: &str, scene: &Scene, config: ThumbnailConfig, pixels: &[u8]) {
    let config = config.with_dimensions(SIZE, SIZE);
    let thumbnail = ThumbnailGenerator::new(config).render(scene).unwrap();
    let thumbnail = image::load_from_memory(&thumbnail.data).unwrap().to_rgba8();

    let count = |test: &dyn Fn(&[u8], &[u8]) -> bool| {
        let pairs = pixels
            .as_chunks::<4>()
            .0
            .iter()
            .zip(thumbnail.as_raw().as_chunks::<4>().0);
        pairs.filter(|(a, b)| test(*a, *b)).count()
    };
    let background = config.background_color.0;
    let covered = count(&|_, b| *b != background);
    let different = count(&|a, b| a.iter().zip(b).any(|(a, b)| a.abs_diff(*b) > 24));
    println!("{name}: {different} of {covered} pixels differ");
    if let Ok(folder) = std::env::var("VIEWER_TEST_IMAGES") {
        let mut both = image::RgbaImage::new(2 * SIZE, SIZE);
        let viewer = image::RgbaImage::from_raw(SIZE, SIZE, pixels.to_vec()).unwrap();
        image::imageops::replace(&mut both, &viewer, 0, 0);
        image::imageops::replace(&mut both, &thumbnail, i64::from(SIZE), 0);
        both.save(format!("{folder}/{name}.png")).unwrap();
    }
    assert!(covered > 1000, "{name}: only {covered} pixels");
    assert!(
        different * 200 < covered,
        "{name}: {different} of {covered}"
    );
}

/// Compares the viewer with the thumbnail of a package, seen from one of the exact views.
fn check(name: &str, package: &ThreemfPackage) {
    let scene = Scene::from_package(package).unwrap();
    let angles = [Camera::DEFAULT_YAW, Camera::DEFAULT_PITCH];
    let data = SceneData::new(&scene, &[]).unwrap();
    let settings = Settings::default();
    if let Some(pixels) = with_renderer(|renderer| draw(renderer, &data, angles, &settings)) {
        compare(name, &scene, ThumbnailConfig::new(), &pixels);
    }
}

/// Builds a package with one object, placed with a transform.
fn package(
    transform: Option<&[f64; 12]>,
    add: impl FnOnce(&mut ModelBuilder) -> ObjectId,
) -> ThreemfPackage {
    let mut model = ModelBuilder::new(Unit::Millimeter, true);
    let object = add(&mut model);
    model.add_build(None).unwrap();
    model
        .add_build_item_advanced(object, |item| {
            if let Some(transform) = transform {
                item.transform(&Transform(*transform).to_column_major_matrix());
            }
            Ok(())
        })
        .unwrap();
    let mut package = ThreemfPackageBuilder::new();
    package.set_root_model(model.build().unwrap());
    package
        .add_unknown_opc_part(TEXTURE, "image/png", texture())
        .unwrap();
    package.build().unwrap()
}

const TEXTURE: &str = "/3D/Textures/a.png";

/// Red and green above blue and white.
fn texture() -> Vec<u8> {
    let image = image::RgbaImage::from_fn(64, 64, |x, y| {
        image::Rgba(match (x < 32, y < 32) {
            (true, true) => [255, 0, 0, 255],
            (false, true) => [0, 255, 0, 255],
            (true, false) => [0, 0, 255, 255],
            (false, false) => [255; 4],
        })
    });
    let mut bytes = Cursor::new(Vec::new());
    image.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
    bytes.into_inner()
}

fn cuboid(min: [f64; 3], max: [f64; 3]) -> (Vertices, Triangles) {
    let vertices = (0..8)
        .map(|corner| std::array::from_fn(|i| if corner >> i & 1 == 0 { min[i] } else { max[i] }));
    let triangles = [
        [0, 2, 3],
        [0, 3, 1],
        [4, 5, 7],
        [4, 7, 6],
        [0, 1, 5],
        [0, 5, 4],
        [2, 6, 7],
        [2, 7, 3],
        [0, 4, 6],
        [0, 6, 2],
        [1, 3, 7],
        [1, 7, 5],
    ];
    (vertices.collect(), triangles.to_vec())
}

/// A closed ball of triangles.
fn ball(radius: f64) -> (Vertices, Triangles) {
    const RINGS: usize = 24;
    const SEGMENTS: usize = 48;
    let mut vertices = vec![[0.0, 0.0, radius], [0.0, 0.0, -radius]];
    for ring in 1..RINGS {
        let (across, z) = (ring as f64 / RINGS as f64 * std::f64::consts::PI).sin_cos();
        for segment in 0..SEGMENTS {
            let (y, x) = (segment as f64 / SEGMENTS as f64 * std::f64::consts::TAU).sin_cos();
            vertices.push([radius * across * x, radius * across * y, radius * z]);
        }
    }
    let index = |ring: usize, segment: usize| 2 + (ring - 1) * SEGMENTS + segment % SEGMENTS;
    let mut triangles = Vec::new();
    for s in 0..SEGMENTS {
        triangles.push([0, index(1, s), index(1, s + 1)]);
        triangles.push([1, index(RINGS - 1, s + 1), index(RINGS - 1, s)]);
        for r in 1..RINGS - 1 {
            triangles.push([index(r, s), index(r + 1, s), index(r + 1, s + 1)]);
            triangles.push([index(r, s), index(r + 1, s + 1), index(r, s + 1)]);
        }
    }
    (vertices, triangles)
}

fn add_mesh(model: &mut ModelBuilder, (vertices, triangles): (Vertices, Triangles)) -> ObjectId {
    model
        .add_mesh_object(|mesh| {
            mesh.add_vertices(&vertices).add_triangles(&triangles);
            Ok(())
        })
        .unwrap()
}

fn translation(x: f64, y: f64, z: f64) -> [f64; 16] {
    Transform([1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, x, y, z]).to_column_major_matrix()
}

/// The base of a boolean shape has its real shape too, before the operation.
#[test]
fn test_displacement_in_boolean_shapes() {
    type Add = fn(&mut ModelBuilder, ObjectId) -> ObjectId;
    let cut: Add = |model, base| {
        let operand = add_mesh(model, cuboid([3.0, -2.0, 1.0], [7.0, 6.0, 9.0]));
        add_boolean(
            model,
            base,
            BooleanOperation::Difference,
            &[(operand, translation(0.0, 0.0, 0.0))],
        )
    };
    let join: Add = |model, base| {
        let operand = add_mesh(model, cuboid([2.0, 2.0, -2.0], [5.0, 5.0, 5.0]));
        add_boolean(
            model,
            base,
            BooleanOperation::Union,
            &[(operand, translation(0.0, 0.0, 0.0))],
        )
    };
    let intersect: Add = |model, base| {
        let operand = add_mesh(model, cuboid([1.0, -1.0, 1.0], [8.0, 8.0, 5.0]));
        let operands = [(operand, translation(0.0, 0.0, 0.0))];
        add_boolean(model, base, BooleanOperation::Intersection, &operands)
    };
    let nested: Add = |model, base| {
        let first = add_mesh(model, cuboid([3.0, -2.0, 1.0], [7.0, 6.0, 9.0]));
        let first = add_boolean(
            model,
            base,
            BooleanOperation::Difference,
            &[(first, translation(0.0, 0.0, 0.0))],
        );
        let second = add_mesh(model, cuboid([4.0, 1.0, -1.0], [6.0, 9.0, 4.0]));
        let operands = [(second, translation(0.5, 0.0, 0.0))];
        add_boolean(model, first, BooleanOperation::Union, &operands)
    };

    let plate = Displaced::plate(WHOLE_IMAGE, UP);
    let mut seam = plate.clone();
    seam.coordinates.push(([0.3, 0.2], 0, 0.4));
    seam.coordinates.push(([0.9, 0.5], 0, 1.3));
    seam.corners[3] = Some([4, 5, 2]);
    let both_sides = Displaced {
        height: 4.0,
        offset: -2.0,
        ..plate.clone()
    };
    let inward = Displaced {
        height: -2.0,
        offset: -0.5,
        ..plate.clone()
    };
    let slanted = Displaced::plate(WHOLE_IMAGE, [0.6, -0.3, 1.0]);
    let cases = [
        ("cut", &plate, cut),
        ("cut inward", &inward, cut),
        ("cut both sides", &both_sides, cut),
        ("cut seam", &seam, cut),
        ("cut slanted", &slanted, cut),
        ("cut octahedron", &Displaced::octahedron(), cut),
        ("join", &plate, join),
        ("join inward", &inward, join),
        ("join octahedron", &Displaced::octahedron(), join),
        ("intersect", &plate, intersect),
        ("intersect both sides", &both_sides, intersect),
        ("nested", &slanted, nested),
    ];
    let settings = Settings {
        displacement: DisplacementView::Shape,
        back_face_color: [255, 0, 0],
        ..Default::default()
    };
    with_renderer(|renderer| {
        let mut failures = Vec::new();
        for (name, shape, add) in cases {
            for (i, transform) in [None, Some(&DISTORTION)].into_iter().enumerate() {
                let [real, divided] = [false, true].map(|is| shape.data_in(transform, is, add));
                assert!(real.has_displacement());
                let open = Section {
                    is_filled: false,
                    ..Section::new(real.bounds(), [0.0, 1.0, 0.0], 0.5)
                };
                for (j, (angles, section)) in [
                    ([30.0, 40.0], None),
                    ([200.0, 15.0], None),
                    ([100.0, -35.0], None),
                    ([30.0, 40.0], Some(open)),
                ]
                .into_iter()
                .enumerate()
                {
                    let settings = Settings {
                        section,
                        ..settings
                    };
                    let [real, divided] =
                        [&real, &divided].map(|data| draw(renderer, data, angles, &settings));
                    let name = format!("displaced {name} {i} {j}");
                    save(&name, &real);
                    save(&format!("{name} divided"), &divided);
                    let different = count_different(&real, &divided);
                    println!("{name}: {different}");
                    if different >= 200 {
                        failures.push((name, different));
                    }
                }
            }
        }
        assert!(failures.is_empty(), "{failures:?}");
    });
}

/// Rays that only touch a crest find it, and there is nothing to see where displaced triangles meet.
#[test]
fn test_displacement_from_close_up() {
    const SIZE: u32 = 768;
    let shape = Displaced::plate(WHOLE_IMAGE, [0.6, -0.3, 1.0]);
    let cut = |model: &mut ModelBuilder, base: ObjectId| {
        let operand = add_mesh(model, cuboid([3.0, -2.0, 1.0], [7.0, 6.0, 9.0]));
        let operands = [(operand, translation(0.0, 0.0, 0.0))];
        add_boolean(model, base, BooleanOperation::Difference, &operands)
    };
    let settings = Settings {
        displacement: DisplacementView::Shape,
        ..Default::default()
    };
    with_renderer(|renderer| {
        let whole = [false, true].map(|is| shape.data(None, is));
        let cut = [false, true].map(|is| shape.data_in(None, is, cut));
        for (name, pair) in [("whole", &whole), ("cut", &cut)] {
            for (i, [yaw, pitch]) in [[30.0, 40.0], [120.0, 25.0]].into_iter().enumerate() {
                let [real, divided] = pair.each_ref().map(|data| {
                    let center = data.bounds().center();
                    let [min, max] = [[2.0, 1.0, 1.5], [8.0, 7.0, 5.0]].map(Vec3::from_array);
                    let mut camera = Camera::new(data);
                    camera.set_angles(yaw, pitch);
                    camera.fit_box(min - center, max - center, 1.0);
                    pollster::block_on(renderer.set_scene(data)).unwrap();
                    renderer
                        .render_to_pixels([SIZE; 2], &camera, &settings)
                        .unwrap()
                });
                // The flat triangles of the divided mesh have slightly other colors
                let pairs = real.chunks(4).zip(divided.chunks(4));
                let is_far = |(a, b): &(&u8, &u8)| a.abs_diff(**b) > 90;
                let different = pairs
                    .filter(|(a, b)| a.iter().zip(*b).any(|pair| is_far(&pair)))
                    .count();
                println!("close-up {name} {i}: {different}");
                assert!(different < 600, "{name} {i}: {different} pixels");
            }
        }
    });
}

fn add_boolean(
    model: &mut ModelBuilder,
    base: ObjectId,
    operation: BooleanOperation,
    operands: &[(ObjectId, [f64; 16])],
) -> ObjectId {
    model
        .add_booleanshape_object(|shape| {
            shape.base_object(base, operation);
            for (operand, transform) in operands {
                shape.add_boolean_advanced(*operand, |operand| {
                    operand.transform(transform);
                    Ok(())
                })?;
            }
            Ok(())
        })
        .unwrap()
}

/// Adds a cubic grid of beams, 10 apart, around the origin.
fn add_lattice(
    model: &mut ModelBuilder,
    nodes: u32,
    configure: impl FnOnce(&mut BeamLatticeBuilder),
) -> ObjectId {
    let index = |x, y, z| x + nodes * (y + nodes * z);
    let middle = f64::from(nodes - 1) * 0.5;
    let mut vertices = Vec::new();
    let mut beams = Vec::new();
    for (z, y, x) in
        (0..nodes).flat_map(|z| (0..nodes).flat_map(move |y| (0..nodes).map(move |x| (z, y, x))))
    {
        vertices.push([x, y, z].map(|e| (f64::from(e) - middle) * 10.0));
        for end in [[x + 1, y, z], [x, y + 1, z], [x, y, z + 1]] {
            if end.iter().all(|e| *e < nodes) {
                beams.push((index(x, y, z), index(end[0], end[1], end[2])));
            }
        }
    }
    model
        .add_mesh_object(|mesh| {
            mesh.add_vertices(&vertices).add_beam_lattice(|lattice| {
                lattice.radius(1.5).add_beams(&beams);
                configure(lattice);
            });
            Ok(())
        })
        .unwrap()
}

#[test]
fn test_beams_of_all_kinds() {
    let caps = [CapMode::Butt, CapMode::Sphere, CapMode::Hemisphere];
    for transform in [None, Some(&DISTORTION)] {
        let package = package(transform, |model| {
            let mut vertices = Vec::new();
            for i in 0..9 {
                let y = f64::from(i) * 10.0;
                vertices.extend([[0.0, y, 0.0], [20.0, y, f64::from(i) * 2.0]]);
            }
            model
                .add_mesh_object(|mesh| {
                    mesh.add_vertices(&vertices).add_beam_lattice(|lattice| {
                        lattice.radius(1.0);
                        for (i, cap_1) in (0..).zip(&caps) {
                            for (j, cap_2) in (0..).zip(&caps) {
                                let beam = 3 * i + j;
                                lattice.add_beam_advanced(2 * beam, 2 * beam + 1, |b| {
                                    b.radius_1(1.0 + f64::from(j) * 1.5)
                                        .radius_2(4.0 - f64::from(i) * 1.5)
                                        .cap_1(cap_1.clone())
                                        .cap_2(cap_2.clone())
                                });
                            }
                        }
                    });
                    Ok(())
                })
                .unwrap()
        });
        let name = if transform.is_some() {
            "beams-distorted"
        } else {
            "beams"
        };
        check(name, &package);
    }
}

#[test]
fn test_clipped_lattices() {
    for (name, mode) in [
        ("clipped-inside", ClippingMode::Inside),
        ("clipped-outside", ClippingMode::Outside),
    ] {
        for transform in [None, Some(&DISTORTION)] {
            let package = package(transform, |model| {
                let clip = add_mesh(model, ball(17.0));
                add_lattice(model, 4, |lattice| {
                    lattice
                        .clippingmode(mode.clone())
                        .clippingmesh(clip)
                        .ballradius(3.0)
                        .ballmode(BallMode::All);
                })
            });
            check(&format!("{name}-{}", transform.is_some()), &package);
        }
    }
}

#[test]
fn test_boolean_operations() {
    for (name, operation) in [
        ("union", Union),
        ("difference", Difference),
        ("intersection", Intersection),
    ] {
        for transform in [None, Some(&DISTORTION)] {
            let package = package(transform, |model| {
                let base = add_mesh(model, cuboid([-5.0; 3], [5.0; 3]));
                let ball = add_mesh(model, ball(5.5));
                let operands = [
                    (ball, translation(-3.0, -3.0, 2.0)),
                    (ball, translation(0.0, -4.0, 3.0)),
                ];
                add_boolean(model, base, operation, &operands)
            });
            check(&format!("{name}-{}", transform.is_some()), &package);
        }
    }
}

/// A box without a ball, cut by many holes, with a clipped lattice inside
#[test]
fn test_nested_boolean_with_a_clipped_lattice() {
    let package = package(None, |model| {
        let ball = add_mesh(model, ball(16.0));
        let lattice = add_lattice(model, 4, |lattice| {
            lattice
                .clippingmode(ClippingMode::Inside)
                .clippingmesh(ball);
        });
        let slab = add_mesh(model, cuboid([-12.0, -30.0, -30.0], [12.0, 30.0, 30.0]));
        let hole = add_mesh(model, cuboid([-20.0, -1.0, -1.0], [20.0, 1.0, 1.0]));
        let slice = add_boolean(
            model,
            lattice,
            Intersection,
            &[(slab, translation(0.0, 0.0, 0.0))],
        );
        let holes: Vec<_> = (0..49)
            .map(|i| translation(0.0, f64::from(i % 7 - 3) * 5.0, f64::from(i / 7 - 3) * 5.0))
            .map(|transform| (hole, transform))
            .collect();
        let cut = add_boolean(model, slice, Difference, &holes);
        add_boolean(model, cut, Union, &[(hole, translation(0.0, 0.0, 20.0))])
    });
    check("nested", &package);
}

/// More parts that start and end at the same depth than the shader looks at together
#[test]
fn test_parts_at_the_same_place() {
    for (name, operation) in [("same-union", Union), ("same-intersection", Intersection)] {
        let package = package(None, |model| {
            let base = add_mesh(model, cuboid([-5.0; 3], [5.0; 3]));
            let ball = add_mesh(model, ball(6.0));
            let operands = [(ball, translation(0.0, 0.0, 0.0)); 40];
            add_boolean(model, base, operation, &operands)
        });
        check(name, &package);
    }
}

/// More crossings with one mesh than the shader looks at together
#[test]
fn test_many_crossings() {
    let package = package(None, |model| {
        let (mut vertices, mut triangles) = (Vec::new(), Vec::new());
        for i in 0..60 {
            let x = f64::from(i);
            let (more, faces) = cuboid([x, 0.0, 0.0], [x + 0.5, 30.0, 30.0]);
            let first = vertices.len();
            vertices.extend(more);
            triangles.extend(faces.iter().map(|face| face.map(|corner| corner + first)));
        }
        let slabs = add_mesh(model, (vertices, triangles));
        let cut = add_mesh(model, cuboid([-1.0, 10.0, 10.0], [55.0, 40.0, 40.0]));
        let rest = add_boolean(
            model,
            slabs,
            Difference,
            &[(cut, translation(0.0, 0.0, 0.0))],
        );
        // The rays cross all slabs before they reach the ones that are left
        let front = add_mesh(model, cuboid([-5.0, 0.0, 0.0], [70.0, 31.0, 31.0]));
        let hollow = add_boolean(
            model,
            front,
            Difference,
            &[(slabs, translation(0.0, 0.0, 0.0))],
        );
        add_boolean(model, rest, Union, &[(slabs, translation(0.0, 0.0, 40.0))]);
        hollow
    });
    check("crossings", &package);
}

#[test]
fn test_colors_and_textures() {
    let some = OptionalResourceIndex::new;
    for boolean in [false, true] {
        let package = package(None, |model| {
            let materials = model.add_base_materials(|group| {
                group.add_base("red", "#FF0000").add_base("blue", "#0000FF");
            });
            let colors = model.add_color_group(|group| {
                for color in ["#FF0000", "#00FF00", "#0000FF", "#FFFF0080"] {
                    group.add_color(Color::from_hex(color).unwrap());
                }
            });
            let texture = model
                .add_texture2d(|texture| {
                    texture.path(TEXTURE)?.content_type(TextureContentType::Png);
                    Ok(())
                })
                .unwrap();
            let coordinates = model
                .add_texture2d_group(|group| {
                    // Repeats the image
                    let corners = [(-0.5, 0.0), (2.0, 0.0), (2.0, 1.5), (-0.5, 1.5)];
                    group.texid(texture).add_tex_coords(&corners);
                })
                .unwrap();
            let layers = model
                .add_multi_properties(|group| {
                    group.pids(&[materials, coordinates, colors]);
                    group.blendmethods_raw("mix multiply");
                    for corner in 0..4 {
                        group.add_multi(&[1, corner, corner]);
                    }
                })
                .unwrap();

            let (vertices, triangles) = cuboid([0.0; 3], [10.0; 3]);
            let cube = model
                .add_mesh_object(|mesh| {
                    mesh.add_vertices(&vertices);
                    for (i, triangle) in triangles.iter().enumerate() {
                        let group = [materials, colors, coordinates, layers, colors, layers][i / 2];
                        let corners = if i % 2 == 0 { [0, 1, 2] } else { [0, 2, 3] };
                        let [a, b, c] = corners.map(|c| if i < 2 { some(0) } else { some(c) });
                        let group = OptionalResourceId::new(group);
                        mesh.add_triangle_with_properties(triangle, a, b, c, group);
                    }
                    Ok(())
                })
                .unwrap();
            if !boolean {
                return cube;
            }
            // Cuts off a corner
            let cut = add_mesh(model, ball(3.0));
            add_boolean(
                model,
                cube,
                Difference,
                &[(cut, translation(0.0, 0.0, 10.0))],
            )
        });
        let scene = Scene::from_package(&package).unwrap();
        let data = SceneData::new(&scene, &[]).unwrap();
        for [yaw, pitch] in [
            [120.0, 30.0],
            [90.0, 0.0],
            [0.0, 0.0],
            [180.0, 0.0],
            [90.0, 90.0],
        ] {
            let settings = Settings::default();
            let config = ThumbnailConfig::new().with_camera_angles(yaw, pitch);
            let draw = |renderer: &mut Renderer| draw(renderer, &data, [yaw, pitch], &settings);
            if let Some(pixels) = with_renderer(draw) {
                compare(
                    &format!("colors-{boolean}-{yaw}-{pitch}"),
                    &scene,
                    config,
                    &pixels,
                );
            }
        }
    }
}

/// An open and mirrored box, whose inside has the color of back faces
#[test]
fn test_back_faces() {
    let package = package(Some(&DISTORTION), |model| {
        let (vertices, triangles) = cuboid([0.0; 3], [10.0; 3]);
        add_mesh(model, (vertices, triangles[4..].to_vec()))
    });
    check("back-faces", &package);
}

/// The same functions in Rust, for the thumbnail, and in WGSL
#[test]
fn test_implicit_surfaces() {
    let scale = TAU / 12.5;
    let gyroid = from_fn(Bounds::new([0.0; 3], [50.0; 3]), move |p| {
        let [x, y, z] = p.map(|e| e * scale);
        (x.sin() * y.cos() + y.sin() * z.cos() + z.sin() * x.cos()).abs() - 0.3
    });
    let ball = from_fn(Bounds::new([-20.0; 3], [20.0; 3]), |[x, y, z]| {
        (x * x + y * y + z * z).sqrt() - 20.0
    })
    .with_max_slope(1.0);
    let place = Transform([1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 50.0, 0.0, 50.0]);
    let orange = threemf2_thumbnail::Rgba([255, 165, 0, 255]);
    let scene = Scene::new()
        .with_implicit(gyroid, None)
        .with_colored_implicit(ball, Some(&place), orange);
    assert!(matches!(
        SceneData::new(&scene, &[]),
        Err(Error::RustSurface)
    ));

    let surfaces = [
        ShaderSurface::new(
            "fn surface_value(p: vec3f) -> f32 {
                let q = p * (6.283185307 / 12.5);
                return abs(dot(sin(q), cos(q.yzx))) - 0.3;
            }",
            [0.0; 3],
            [50.0; 3],
        ),
        ShaderSurface::new(
            "fn surface_value(p: vec3f) -> f32 { return length(p) - 20.0; }
            fn surface_gradient(p: vec3f) -> vec3f { return p; }",
            [-20.0; 3],
            [20.0; 3],
        )
        .with_max_slope(1.0)
        .with_gradient()
        .with_color(255, 165, 0)
        .with_transform(glam::Mat4::from_translation(glam::Vec3::new(
            50.0, 0.0, 50.0,
        ))),
    ];
    let data = SceneData::new(&Scene::new(), &surfaces).unwrap();
    let angles = [Camera::DEFAULT_YAW, Camera::DEFAULT_PITCH];
    let settings = Settings::default();
    if let Some(pixels) = with_renderer(|renderer| draw(renderer, &data, angles, &settings)) {
        compare("implicit", &scene, ThumbnailConfig::new(), &pixels);
    }
}

#[test]
fn test_invalid_surface_code_is_an_error() {
    let surface = ShaderSurface::new(
        "fn surface_value(p: vec3f) -> f32 { return x; }",
        [0.0; 3],
        [1.0; 3],
    );
    let data = SceneData::new(&Scene::new(), &[surface]).unwrap();
    let result = with_renderer(|renderer| pollster::block_on(renderer.set_scene(&data)));
    if let Some(result) = result {
        assert!(
            matches!(result, Err(Error::InvalidSurface(_))),
            "{result:?}"
        );
    }
}

#[test]
fn test_wrong_scenes_are_errors() {
    assert!(matches!(
        SceneData::new(&Scene::new(), &[]),
        Err(Error::Empty)
    ));
    let nothing = ShaderSurface::new("", [1.0; 3], [0.0; 3]);
    let result = SceneData::new(&Scene::new(), &[nothing]);
    assert!(matches!(result, Err(Error::InvalidBounds)));
}

/// The camera can be anywhere, also inside of the objects. Perspective shows the same middle.
#[test]
fn test_camera_movements() {
    let package = package(None, |model| add_mesh(model, cuboid([0.0; 3], [10.0; 3])));
    let scene = Scene::from_package(&package).unwrap();
    let data = SceneData::new(&scene, &[]).unwrap();
    let mut camera = Camera::new(&data);
    camera.fit(1.0);
    let start = camera;
    camera.zoom(3.0, glam::Vec2::new(0.25, -0.1));
    camera.zoom(1.0 / 3.0, glam::Vec2::new(0.25, -0.1));
    let image = |camera: Camera| {
        with_renderer(|renderer| {
            pollster::block_on(renderer.set_scene(&data)).unwrap();
            let settings = Settings::default();
            renderer
                .render_to_pixels([64; 2], &camera, &settings)
                .unwrap()
        })
    };
    let Some(before) = image(start) else {
        return;
    };
    let different = |after: Vec<u8>| {
        before
            .iter()
            .zip(after)
            .filter(|(a, b)| a.abs_diff(*b) > 24)
            .count()
    };
    assert!(different(image(camera).unwrap()) < 20);

    camera.set_perspective(true);
    camera.fit(1.0);
    let perspective = image(camera).unwrap();
    let middle = 4 * (32 * 64 + 32);
    assert_eq!(perspective[middle..middle + 2], before[middle..middle + 2]);
    assert!(different(perspective) > 100);

    camera.zoom(1000.0, glam::Vec2::ZERO);
    // Only one side of the cube is left
    let inside = image(camera).unwrap();
    assert!(
        inside
            .as_chunks::<4>()
            .0
            .iter()
            .all(|pixel| *pixel != [245, 245, 245, 255])
    );
}

/// Smoothing and the wireframe look like in thumbnails
#[test]
fn test_smoothing_and_wireframe() {
    let package = package(None, |model| {
        let base = add_mesh(model, ball(5.5));
        let bar = add_mesh(model, cuboid([-1.0, -1.0, -9.0], [1.0, 1.0, 9.0]));
        model
            .add_components_object(|components| {
                components.add_component(base).add_component(bar);
                Ok(())
            })
            .unwrap()
    });
    let scene = Scene::from_package(&package).unwrap();
    let data = SceneData::new(&scene, &[]).unwrap();
    let angles = [Camera::DEFAULT_YAW, Camera::DEFAULT_PITCH];

    let smooth = Settings {
        smoothing: 3,
        ..Default::default()
    };
    if let Some(pixels) = with_renderer(|renderer| draw(renderer, &data, angles, &smooth)) {
        let config = ThumbnailConfig::new().with_smoothing(3);
        compare("smooth", &scene, config, &pixels);
    }

    // Lines are placed differently by a fraction of a pixel, so only their number is compared
    let lines = Settings {
        wireframe: true,
        surface: false,
        ..Default::default()
    };
    let Some(pixels) = with_renderer(|renderer| draw(renderer, &data, angles, &lines)) else {
        return;
    };
    let config = ThumbnailConfig::new()
        .with_dimensions(SIZE, SIZE)
        .with_wireframe(true)
        .with_surface(false);
    let thumbnail = ThumbnailGenerator::new(config).render(&scene).unwrap();
    let thumbnail = image::load_from_memory(&thumbnail.data).unwrap().to_rgba8();
    let count = |pixels: &[u8]| {
        let background = &config.background_color.0;
        pixels
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|pixel| *pixel != background)
            .count()
    };
    let (viewer, thumbnail) = (count(&pixels), count(thumbnail.as_raw()));
    println!("wireframe: {viewer} and {thumbnail} pixels");
    assert!(thumbnail > 1000);
    assert!(
        viewer.abs_diff(thumbnail) * 4 < thumbnail,
        "{viewer} and {thumbnail}"
    );
}

/// Clicks find the object, or part of a boolean shape, that is visible, and selections change the image
#[test]
fn test_picking_and_selection() {
    // Item 0 is an assembly of a lattice (1) and a box with a hole (2, with the parts 3 and 4). It is
    // seen from the front, with the lattice on the left
    let package = package(None, |model| {
        let lattice = add_lattice(model, 2, |_| {});
        let cube = add_mesh(model, cuboid([20.0, -5.0, -5.0], [30.0, 5.0, 5.0]));
        let hole = add_mesh(model, cuboid([22.0, -9.0, -3.0], [28.0, 3.0, 3.0]));
        let zero = translation(0.0, 0.0, 0.0);
        let shape = add_boolean(model, cube, Difference, &[(hole, zero)]);
        model
            .add_components_object(|components| {
                components.add_component(lattice).add_component(shape);
                Ok(())
            })
            .unwrap()
    });
    let scene = Scene::from_package(&package).unwrap();
    let data = SceneData::new(&scene, &[]).unwrap();
    let tree = data.tree();
    let depths: Vec<_> = tree.nodes().iter().map(|node| node.depth).collect();
    assert_eq!(depths, [0, 1, 1, 2, 2]);

    let mut camera = Camera::new(&data);
    camera.set_angles(90.0, 0.0);
    camera.fit(1.0);
    let settings = Settings::default();
    // The scene is 36.5 wide with the lattice from -6.5, in an image of 1.1 times that size
    let pixel = |x: f32, z: f32| {
        let scale = SIZE as f32 / (36.5 * 1.1);
        let center = SIZE as f32 / 2.0;
        [center + (x - 11.75) * scale, center - z * scale].map(|position| position as u32)
    };
    with_renderer(|renderer| {
        pollster::block_on(renderer.set_scene(&data)).unwrap();
        let image = |renderer: &mut Renderer| {
            renderer
                .render_to_pixels([SIZE; 2], &camera, &settings)
                .unwrap()
        };
        let color = |image: &[u8], [x, y]: [u32; 2]| {
            let start = (4 * (y * SIZE + x)) as usize;
            <[u8; 4]>::try_from(&image[start..start + 4]).unwrap()
        };
        let pick = |renderer: &Renderer, pixel| {
            pollster::block_on(renderer.pick([SIZE; 2], &camera, &settings, pixel)).unwrap()
        };

        let (beam, side, hole) = (pixel(-5.0, 0.0), pixel(21.0, 0.0), pixel(25.0, 0.0));
        let nothing = pixel(0.0, 0.0);
        assert_eq!(pick(renderer, beam), Some(1));
        assert_eq!(pick(renderer, side), Some(3));
        // The ground of the hole is a surface of the operand
        assert_eq!(pick(renderer, hole), Some(4));
        assert_eq!(pick(renderer, nothing), None);
        assert_eq!(pick(renderer, [SIZE, 0]), None);

        // All parts that are visible in an area, which is not as wide as a row of the copied image
        let area = |renderer: &Renderer, from: [u32; 2], to: [u32; 2]| {
            let area = renderer.pick_area([SIZE; 2], &camera, &settings, [from, to]);
            pollster::block_on(area).unwrap().map(Vec::from_iter)
        };
        assert_eq!(
            area(renderer, [0, 0], [SIZE, 2 * SIZE]),
            [vec![1, 3, 4], vec![]]
        );
        assert_eq!(
            area(renderer, pixel(21.0, 1.0), pixel(25.0, 0.0)),
            [vec![3, 4], vec![1, 3, 4]]
        );
        assert_eq!(
            area(renderer, pixel(23.0, 1.0), pixel(25.0, 0.0)),
            [vec![4], vec![1, 3, 4]]
        );
        assert_eq!(
            area(renderer, pixel(21.9, 3.1), pixel(28.1, -3.1)),
            [vec![3, 4], vec![1, 3]]
        );
        assert_eq!(
            area(renderer, pixel(25.0, 0.0), pixel(23.0, 1.0)),
            [vec![], vec![1, 3, 4]]
        );

        let before = image(renderer);
        let mut selection = Selection {
            selected: [4].into(),
            ..Default::default()
        };
        renderer.select(tree, &selection);
        let after = image(renderer);
        // Only the outline is drawn, around the hole
        assert_eq!(color(&before, side), color(&after, side));
        assert_eq!(color(&before, hole), color(&after, hole));
        let [r, g, b] = settings.outline_color;
        assert_eq!(color(&after, pixel(21.8, 0.0)), [r, g, b, 255]);

        // The shape is still drawn as a whole, but the lattice is not
        selection.only_selected = true;
        renderer.select(tree, &selection);
        let after = image(renderer);
        assert_eq!(color(&before, side), color(&after, side));
        assert_eq!(color(&after, beam), color(&before, nothing));
        assert_eq!(pick(renderer, beam), None);

        let selection = Selection {
            hidden: [2].into(),
            ..Default::default()
        };
        renderer.select(tree, &selection);
        assert_eq!(pick(renderer, side), None);
        assert_eq!(pick(renderer, beam), Some(1));

        renderer.select(tree, &Selection::default());
        assert!(image(renderer) == before);
    });

    // The boxes belong to the nodes that have something to show
    let nodes: Vec<_> = data.boxes().iter().map(|b| b.node).collect();
    assert!([1, 2, 3, 4].iter().all(|node| nodes.contains(node)) && !nodes.contains(&0));

    // A frame around some of them. The operand reaches further back than the shape
    let in_frame = |mode, touched: &[usize], inside: &[usize], hidden: &[usize], only_inside| {
        // The cube is also visible outside of the frame
        let visible = [touched.iter().copied().collect(), [3].into()];
        let found = tree.in_frame(data.boxes(), mode, &visible, only_inside, |b| {
            (!hidden.contains(&b.node)).then(|| inside.contains(&b.node))
        });
        Vec::from_iter(found)
    };
    for (mode, touched, inside, hidden, expected) in [
        (
            SelectionMode::Object,
            &[][..],
            &[2, 3][..],
            &[][..],
            &[2][..],
        ),
        (SelectionMode::Object, &[1, 4], &[], &[], &[1, 2]),
        (SelectionMode::Part, &[], &[2, 3], &[], &[3]),
        (SelectionMode::Part, &[1], &[3, 4], &[], &[1, 3, 4]),
        (SelectionMode::Item, &[], &[2, 3, 4], &[], &[]),
        (SelectionMode::Item, &[], &[1, 2], &[], &[0]),
        (SelectionMode::Item, &[], &[1], &[2, 3, 4], &[0]),
        (SelectionMode::Item, &[4], &[], &[], &[0]),
    ] {
        let found = in_frame(mode, touched, inside, hidden, false);
        assert_eq!(found, expected, "{mode:?}");
    }
    for (mode, touched, expected) in [
        (SelectionMode::Item, &[1, 3, 4][..], &[][..]),
        (SelectionMode::Object, &[1, 3, 4], &[1]),
        (SelectionMode::Part, &[1, 3, 4], &[1, 4]),
    ] {
        assert_eq!(
            in_frame(mode, touched, &[], &[], true),
            expected,
            "{mode:?}"
        );
    }

    let bounds = data.bounds();
    let [cut, whole] = [0.4, 0.6].map(|position| Section::new(bounds, [1.0, 0.0, 0.0], position));
    let scene_box = data.boxes().iter().find(|b| b.node == 2).unwrap();
    // It starts at 20, and the middle is at 11.75
    assert!(cut.cuts_off(scene_box.min, scene_box.max));
    let whole = Section {
        distance: 8.5,
        ..whole
    };
    assert!(!whole.cuts_off(scene_box.min, scene_box.max));
}

/// Counts the pixels that are clearly different.
fn count_different(a: &[u8], b: &[u8]) -> usize {
    let pairs = a.as_chunks::<4>().0.iter().zip(b.as_chunks::<4>().0);
    pairs
        .filter(|(a, b)| a.iter().zip(*b).any(|(a, b)| a.abs_diff(*b) > 24))
        .count()
}

fn save(name: &str, pixels: &[u8]) {
    if let Ok(folder) = std::env::var("VIEWER_TEST_IMAGES") {
        let image = image::RgbaImage::from_raw(SIZE, SIZE, pixels.to_vec()).unwrap();
        image.save(format!("{folder}/{name}.png")).unwrap();
    }
}

/// The color of a pixel, given by fractions of the image from its top left corner.
fn color_at(pixels: &[u8], x: f32, y: f32) -> [u8; 3] {
    let [x, y] = [x, y].map(|e| (e * SIZE as f32) as usize);
    let start = 4 * (y * SIZE as usize + x);
    pixels[start..start + 3].try_into().unwrap()
}

const SECTIONS: [[f32; 3]; 5] = [
    [1.0, 0.0, 0.0],
    [0.0, -1.0, 0.0],
    [0.0, 0.0, 1.0],
    [0.5, -0.8, 0.4],
    // Cuts off the back
    [-0.5, 0.8, -0.4],
];

/// A hollow ball looks the same as a mesh, a boolean shape and an implicit surface, wherever it is cut, filled
/// or not
#[test]
fn test_section_through_all_kinds() {
    let hollow = |model: &mut ModelBuilder| {
        let (mut vertices, mut triangles) = ball(20.0);
        let (inner, inner_triangles) = ball(12.0);
        let first = vertices.len();
        vertices.extend(inner);
        triangles.extend(
            inner_triangles
                .iter()
                .map(|[a, b, c]| [a, c, b].map(|i| i + first)),
        );
        add_mesh(model, (vertices, triangles))
    };
    let mesh = package(None, hollow);
    let mirrored = package(
        Some(&[-1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0]),
        hollow,
    );
    let boolean = package(None, |model| {
        let outer = add_mesh(model, ball(20.0));
        let inner = add_mesh(model, ball(12.0));
        let zero = translation(0.0, 0.0, 0.0);
        add_boolean(model, outer, Difference, &[(inner, zero)])
    });
    let surface = ShaderSurface::new(
        "fn surface_value(p: vec3f) -> f32 {
            return max(length(p) - 20.0, 12.0 - length(p));
        }",
        [-20.0; 3],
        [20.0; 3],
    )
    .with_max_slope(1.0);
    let data = |package| SceneData::new(&Scene::from_package(package).unwrap(), &[]).unwrap();
    let scenes = [
        ("mesh", data(&mesh)),
        ("mirrored", data(&mirrored)),
        ("boolean", data(&boolean)),
        (
            "implicit",
            SceneData::new(&Scene::new(), &[surface]).unwrap(),
        ),
    ];

    for (i, normal) in SECTIONS.into_iter().enumerate() {
        for (position, is_filled) in [(0.35, true), (0.6, true), (0.35, false), (0.6, false)] {
            let mut first = None;
            for (name, data) in &scenes {
                let settings = Settings {
                    section: Some(Section {
                        is_filled,
                        ..Section::new(data.bounds(), normal, position)
                    }),
                    ..Default::default()
                };
                // From the front, all of them have the same size in the image
                let angles = [90.0, 0.0];
                let Some(pixels) =
                    with_renderer(|renderer| draw(renderer, data, angles, &settings))
                else {
                    return;
                };
                save(
                    &format!("section-{name}-{i}-{position}-{is_filled}"),
                    &pixels,
                );
                let first = first.get_or_insert_with(|| pixels.clone());
                let different = count_different(first, &pixels);
                println!("{name}, {normal:?}, {position}, {is_filled}: {different} pixels differ");
                // The meshes are only nearly round
                assert!(different < 700, "{name}, {normal:?}: {different}");
            }
        }
    }
}

/// The inside of a beam looks the same in all kinds of lattices and as an implicit surface
#[test]
fn test_open_section_of_lattices() {
    let beam = |model: &mut ModelBuilder, clip: Option<ObjectId>| {
        model
            .add_mesh_object(|mesh| {
                mesh.add_vertices(&[[-10.0, 0.0, 0.0], [10.0, 0.0, 0.0]])
                    .add_beam_lattice(|lattice| {
                        lattice
                            .radius(5.0)
                            .cap(CapMode::Sphere)
                            .add_beams(&[(0, 1)]);
                        if let Some(clip) = clip {
                            lattice
                                .clippingmode(ClippingMode::Inside)
                                .clippingmesh(clip);
                        }
                    });
                Ok(())
            })
            .unwrap()
    };
    let around = || cuboid([-30.0; 3], [30.0; 3]);
    let plain = package(None, |model| beam(model, None));
    let clipped = package(None, |model| {
        // Leaves out both ends of the beam
        let clip = add_mesh(model, cuboid([-8.0, -30.0, -30.0], [8.0, 30.0, 30.0]));
        beam(model, Some(clip))
    });
    let boolean = package(None, |model| {
        let base = beam(model, None);
        let box_around = add_mesh(model, around());
        let zero = translation(0.0, 0.0, 0.0);
        add_boolean(model, base, Intersection, &[(box_around, zero)])
    });
    let surface = |clip: &str| {
        let code = format!(
            "fn surface_value(p: vec3f) -> f32 {{
                let beam = length(p - vec3f(clamp(p.x, -10.0, 10.0), 0.0, 0.0)) - 5.0;
                return max(beam, abs(p.x) - {clip});
            }}"
        );
        let surface = ShaderSurface::new(&code, [-15.0, -5.0, -5.0], [15.0, 5.0, 5.0]);
        SceneData::new(&Scene::new(), &[surface.with_max_slope(1.0)]).unwrap()
    };
    let data = |package| SceneData::new(&Scene::from_package(package).unwrap(), &[]).unwrap();
    let scenes = [
        surface("20.0"),
        data(&plain),
        data(&boolean),
        surface("8.0"),
        data(&clipped),
    ];
    for (i, (normal, distance)) in [
        ([0.0, -1.0, 0.0], 1.0),
        ([0.0, 0.0, 1.0], -1.0),
        ([-0.5, -0.8, 0.4], 2.0),
        ([1.0, 0.0, 0.0], 3.0),
    ]
    .into_iter()
    .enumerate()
    {
        let settings = Settings {
            beam_lattice_color: Settings::default().mesh_color,
            section: Some(Section {
                normal,
                distance,
                is_filled: false,
            }),
            ..Default::default()
        };
        with_renderer(|renderer| {
            // All with the camera of the first one
            let mut camera = Camera::new(&scenes[0]);
            camera.set_angles(if i == 3 { 150.0 } else { 90.0 }, 20.0);
            camera.fit(1.0);
            let images = scenes.each_ref().map(|data| {
                pollster::block_on(renderer.set_scene(data)).unwrap();
                renderer
                    .render_to_pixels([SIZE; 2], &camera, &settings)
                    .unwrap()
            });
            for (kind, image) in images.iter().enumerate() {
                save(&format!("open-section-{i}-{kind}"), image);
            }
            let gray = images[0].as_chunks::<4>().0.iter();
            let gray = gray.filter(|[r, g, b, _]| r == g && g == b && *r < 200);
            assert!(gray.count() > 500, "{i}");
            for (kind, expected) in [(1, 0), (2, 0), (4, 3)] {
                let different = count_different(&images[expected], &images[kind]);
                println!("{i}, {kind}: {different} pixels differ");
                assert!(different < 60, "{i}, {kind}: {different}");
            }
        });
    }
}

/// The cut is flat, and nothing is left in front of it
#[test]
fn test_section_of_lattices_and_colors() {
    let package = package(None, |model| {
        let materials = model.add_base_materials(|group| {
            group
                .add_base("green", "#00FF00")
                .add_base("red", "#FF0000");
        });
        let (vertices, triangles) = cuboid([-15.0; 3], [15.0; 3]);
        let cube = model
            .add_mesh_object(|mesh| {
                mesh.pid(materials).pindex(0);
                mesh.add_vertices(&vertices).add_triangles(&triangles);
                Ok(())
            })
            .unwrap();
        // A beam along x and a ball in the holes of the cube
        let hole = add_mesh(model, cuboid([-20.0, -10.0, -10.0], [20.0, 10.0, 10.0]));
        let lattice = model
            .add_mesh_object(|mesh| {
                mesh.pid(materials).pindex(1);
                mesh.add_vertices(&[[-14.0, 0.0, 0.0], [14.0, 0.0, 0.0]])
                    .add_beam_lattice(|lattice| {
                        lattice.radius(5.0).add_beams(&[(0, 1)]);
                    });
                Ok(())
            })
            .unwrap();
        let zero = translation(0.0, 0.0, 0.0);
        let shape = add_boolean(model, cube, Difference, &[(hole, zero)]);
        model
            .add_components_object(|components| {
                components.add_component(shape).add_component(lattice);
                Ok(())
            })
            .unwrap()
    });
    let data = SceneData::new(&Scene::from_package(&package).unwrap(), &[]).unwrap();
    let section = |position| Settings {
        section: Some(Section::new(data.bounds(), [1.0, 0.0, 0.0], position)),
        ..Default::default()
    };
    with_renderer(|renderer| {
        // Seen from the right side, straight at the cut
        let cut = draw(renderer, &data, [180.0, 0.0], &section(0.5));
        save("section-lattice", &cut);
        let [ring, hole, beam] = [0.12, 0.25, 0.5].map(|x| color_at(&cut, x, 0.5));
        assert_eq!(ring, [0, 255, 0]);
        assert_eq!(hole, [245; 3]);
        assert_eq!(beam, [255, 0, 0]);

        // Everything and nothing
        let whole = draw(renderer, &data, [150.0, 20.0], &Settings::default());
        assert!(draw(renderer, &data, [150.0, 20.0], &section(1.0)) == whole);
        let nothing = draw(renderer, &data, [150.0, 20.0], &section(0.0));
        let background = |pixel: &&[u8; 4]| pixel[0] == 245;
        let left =
            SIZE.pow(2) as usize - nothing.as_chunks::<4>().0.iter().filter(background).count();
        // An edge exactly in the plane can still touch a pixel
        assert!(left < 10, "{left}");

        // The base of the shape is what was cut open
        let mut camera = Camera::new(&data);
        camera.set_angles(180.0, 0.0);
        camera.fit(1.0);
        let pixel = [SIZE * 12 / 100, SIZE / 2];
        let settings = section(0.5);
        let picked = renderer.pick([SIZE; 2], &camera, &settings, pixel);
        assert_eq!(pollster::block_on(picked).unwrap(), Some(2));
    });
}

/// Red, half visible, in front of blue
#[test]
fn test_see_through() {
    let package = package(None, |model| {
        let colors = model.add_color_group(|group| {
            group.add_color(Color::from_hex("#FF000080").unwrap());
        });
        let (vertices, triangles) = cuboid([-10.0, -20.0, -10.0], [10.0, -10.0, 10.0]);
        let front = model
            .add_mesh_object(|mesh| {
                mesh.pid(colors).pindex(0);
                mesh.add_vertices(&vertices).add_triangles(&triangles);
                Ok(())
            })
            .unwrap();
        let middle = add_mesh(model, cuboid([-6.0, -5.0, -6.0], [6.0, 5.0, 6.0]));
        let hole = add_mesh(model, cuboid([-2.0, -9.0, -2.0], [2.0, 9.0, 2.0]));
        let zero = translation(0.0, 0.0, 0.0);
        let shape = add_boolean(model, middle, Difference, &[(hole, zero)]);
        model
            .add_components_object(|components| {
                components.add_component(front).add_component(shape);
                Ok(())
            })
            .unwrap()
    });
    let data = SceneData::new(&Scene::from_package(&package).unwrap(), &[]).unwrap();
    let mix = |a: [u8; 3], b: [u8; 3], part: f32| {
        [0, 1, 2].map(|i| (f32::from(a[i]) * part + f32::from(b[i]) * (1.0 - part)).round() as u8)
    };
    let assert_near = |a: [u8; 3], b: [u8; 3]| {
        assert!(
            a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 3),
            "{a:?} {b:?}"
        );
    };
    let red = [255, 0, 0];
    let half = 128.0 / 255.0;
    let background = [245; 3];

    with_renderer(|renderer| {
        let solid = Settings::default();
        let settings = Settings {
            transparency: true,
            ..solid
        };
        let front = [90.0, 0.0];
        let image = draw(renderer, &data, front, &solid);
        assert_eq!(color_at(&image, 0.5, 0.5), red);

        let image = draw(renderer, &data, front, &settings);
        save("see-through", &image);
        assert_near(color_at(&image, 0.15, 0.5), mix(red, background, half));
        // Through the hole
        assert_near(color_at(&image, 0.5, 0.5), mix(red, background, half));
        let image_behind = {
            let mut hidden = Selection::default();
            hidden.hidden.insert(1);
            renderer.select(data.tree(), &hidden);
            let mut camera = Camera::new(&data);
            camera.set_angles(90.0, 0.0);
            camera.fit(1.0);
            renderer
                .render_to_pixels([SIZE; 2], &camera, &settings)
                .unwrap()
        };
        let blue = color_at(&image_behind, 0.35, 0.5);
        assert!(blue[2] > 200 && blue[0] < 150, "{blue:?}");
        assert_near(color_at(&image, 0.35, 0.5), mix(red, blue, half));

        // Both are see-through. The one in front counts more
        let mut camera = Camera::new(&data);
        camera.set_angles(90.0, 0.0);
        camera.fit(1.0);
        let mut selection = Selection {
            see_through: [2].into(),
            ..Default::default()
        };
        renderer.select(data.tree(), &selection);
        let image = renderer
            .render_to_pixels([SIZE; 2], &camera, &settings)
            .unwrap();
        save("see-through-both", &image);
        let color = color_at(&image, 0.35, 0.5);
        let exact = mix(red, mix(blue, background, 0.3), half);
        println!("two layers: {color:?}, exact {exact:?}");
        assert!(color.iter().zip(exact).all(|(a, b)| a.abs_diff(b) < 30));

        // Clicks go through to what is solid, and find see-through objects otherwise
        selection.see_through = [1].into();
        renderer.select(data.tree(), &selection);
        let pick = |renderer: &Renderer, x: f32| {
            let pixel = [(x * SIZE as f32) as u32, SIZE / 2];
            pollster::block_on(renderer.pick([SIZE; 2], &camera, &solid, pixel)).unwrap()
        };
        assert_eq!(pick(renderer, 0.35), Some(3));
        assert_eq!(pick(renderer, 0.15), Some(1));
        assert_eq!(pick(renderer, 0.01), None);
    });
}

/// A red model, a solid support and an open slanted wall next to each other, seen from the inside of the wall
#[test]
fn test_supports_have_one_color() {
    let package = package(None, |model| {
        let colors = model.add_color_group(|group| {
            group.add_color(Color::from_hex("#FF0000").unwrap());
        });
        let mut add = |x: f64, object_type, is_wall: bool| {
            let (vertices, triangles) = if is_wall {
                let end = x + 8.0;
                let corners = [
                    [x, -4.0, -5.0],
                    [end, 4.0, -5.0],
                    [end, 4.0, 5.0],
                    [x, -4.0, 5.0],
                ];
                (corners.to_vec(), vec![[0, 2, 1], [0, 3, 2]])
            } else {
                cuboid([x, -5.0, -5.0], [x + 8.0, 5.0, 5.0])
            };
            model
                .add_mesh_object(|mesh| {
                    mesh.object_type(object_type).pid(colors).pindex(0);
                    mesh.add_vertices(&vertices).add_triangles(&triangles);
                    Ok(())
                })
                .unwrap()
        };
        let objects = [
            add(-15.0, ObjectType::Model, false),
            add(-4.0, ObjectType::SolidSupport, false),
            add(7.0, ObjectType::Support, true),
        ];
        model
            .add_components_object(|components| {
                for object in objects {
                    components.add_component(object);
                }
                Ok(())
            })
            .unwrap()
    });
    let data = SceneData::new(&Scene::from_package(&package).unwrap(), &[]).unwrap();
    assert!(data.tree().has_supports());
    let [red, blue] = [[255, 0, 0], [0, 60, 255]];
    let front = [90.0, 0.0];

    with_renderer(|renderer| {
        let plain = Settings::default();
        let marked = Settings {
            support_color: Some(blue),
            ..plain
        };
        let colors = |image: &[u8]| [0.18, 0.5, 0.82].map(|x| color_at(image, x, 0.5));
        let [model, support, wall] = colors(&draw(renderer, &data, front, &plain));
        assert_eq!([model, support], [red, red]);
        assert!(wall[0] == wall[1] && wall[1] == wall[2], "{wall:?}");

        let image = draw(renderer, &data, front, &marked);
        save("supports", &image);
        let [model, lit_blue, wall] = colors(&image);
        assert_eq!(model, red);
        assert!(lit_blue[0] == 0 && lit_blue[2] == 255, "{lit_blue:?}");
        // It is at an angle to the light, unlike a section would be
        assert!(wall[0] == 0 && (150..240).contains(&wall[2]), "{wall:?}");

        // In front of everything that is left of the wall, which is not filled
        let settings = Settings {
            section: Some(Section {
                normal: [0.0, -1.0, 0.0],
                distance: 4.5,
                is_filled: true,
            }),
            ..marked
        };
        let image = draw(renderer, &data, front, &settings);
        assert_eq!(colors(&image), [red, lit_blue, wall]);
    });
}

/// A box without a top inside of a closed one, next to an open support
#[test]
fn test_open_edges() {
    let package = package(None, |model| {
        let mut add = |size: f64, object_type, is_open: bool| {
            let (vertices, mut triangles) = cuboid([-size; 3], [size; 3]);
            if is_open {
                triangles.retain(|corners| corners.iter().any(|i| vertices[*i][2] < size));
                assert_eq!(triangles.len(), 10);
            }
            model
                .add_mesh_object(|mesh| {
                    mesh.object_type(object_type);
                    mesh.add_vertices(&vertices).add_triangles(&triangles);
                    Ok(())
                })
                .unwrap()
        };
        let objects = [
            add(5.0, ObjectType::Model, true),
            add(10.0, ObjectType::Model, false),
            add(3.0, ObjectType::Support, true),
        ];
        model
            .add_components_object(|components| {
                for object in objects {
                    components.add_component(object);
                }
                Ok(())
            })
            .unwrap()
    });
    let data = SceneData::new(&Scene::from_package(&package).unwrap(), &[]).unwrap();
    assert!(data.tree().has_open_edges());
    let counts: Vec<_> = data.tree().nodes().iter().map(|n| n.open_edges).collect();
    assert_eq!(counts, [0, 4, 0, 0]);

    let yellow = [255, 225, 0];
    with_renderer(|renderer| {
        let settings = Settings {
            open_edge_color: Some(yellow),
            ..Settings::default()
        };
        let top = [90.0, 90.0];
        let count = |image: &[u8]| {
            let pixels = image.as_chunks::<4>().0.iter();
            pixels.filter(|pixel| pixel[..3] == yellow).count()
        };
        let image = draw(renderer, &data, top, &Settings::default());
        assert_eq!(count(&image), 0);

        // They show through the closed box
        let image = draw(renderer, &data, top, &settings);
        save("open-edges-covered", &image);
        let covered = count(&image);

        let mut camera = Camera::new(&data);
        camera.set_angles(top[0], top[1]);
        camera.fit(1.0);
        let mut draw_without = |hidden: &[usize], settings: &Settings| {
            let mut selection = Selection::default();
            selection.hidden.extend(hidden);
            renderer.select(data.tree(), &selection);
            let image = renderer.render_to_pixels([SIZE; 2], &camera, settings);
            image.unwrap()
        };
        let image = draw_without(&[2], &settings);
        save("open-edges", &image);
        let visible = count(&image);
        assert!(visible > 1000, "{visible}");
        assert_eq!(covered, visible);

        assert_eq!(count(&draw_without(&[1, 2], &settings)), 0);
        // Cuts off the open side
        let section = Some(Section {
            normal: [0.0, 0.0, 1.0],
            distance: 0.0,
            is_filled: true,
        });
        let settings = Settings {
            section,
            ..settings
        };
        assert_eq!(count(&draw_without(&[2], &settings)), 0);
    });
}

/// The axes and the grid are at the origin of the file, wherever the model is
#[test]
fn test_axes_and_grid() {
    let package = package(None, |model| {
        add_mesh(model, cuboid([10.0, 0.0, 10.0], [20.0, 10.0, 20.0]))
    });
    let data = SceneData::new(&Scene::from_package(&package).unwrap(), &[]).unwrap();
    assert_eq!(data.bounds().center().to_array(), [15.0, 5.0, 15.0]);
    let camera = |yaw, pitch, zoom, perspective| {
        let mut camera = Camera::new(&data);
        camera.set_perspective(perspective);
        camera.set_angles(yaw, pitch);
        camera.fit(1.0);
        camera.zoom(zoom, Default::default());
        camera
    };
    // The image is 44 units large
    let at =
        |image: &[u8], right: f32, up: f32| color_at(image, 0.5 + right / 44.0, 0.5 - up / 44.0);
    let background = [245; 3];
    let plain = Settings::default();
    let axes = Settings {
        origin_axes: Some(60.0),
        ..plain
    };
    let grid = Settings {
        grid_color: Some([128; 3]),
        ..plain
    };

    with_renderer(|renderer| {
        pollster::block_on(renderer.set_scene(&data)).unwrap();
        let mut draw = |name: &str, camera: &Camera, settings: &Settings| {
            let image = renderer
                .render_to_pixels([SIZE; 2], camera, settings)
                .unwrap();
            save(&format!("guides-{name}"), &image);
            image
        };

        let front = draw("front", &camera(90.0, 0.0, 0.25, false), &axes);
        let [x, z] = [at(&front, -11.0, -15.0), at(&front, -15.0, -11.0)];
        assert!(x[0] > 150 && x[1] < 100 && x[2] < 100, "{x:?}");
        assert!(z[2] > 150 && z[0] < 100, "{z:?}");
        assert_eq!(at(&front, -19.0, -15.0), background);

        let top = draw("top", &camera(90.0, 90.0, 0.25, false), &grid);
        let [x, y] = [at(&top, 10.0, -5.0), at(&top, -15.0, -18.0)];
        assert!(x[0] > x[1] + 50 && x[0] > x[2] + 50, "{x:?}");
        assert!(y[1] > y[0] + 50 && y[1] > y[2] + 50, "{y:?}");
        let line = at(&top, 15.0, -2.0);
        assert!(line[0] < 235 && line[0] == line[2], "{line:?}");
        assert_eq!(at(&top, 18.0, -2.0), background);
        assert_ne!(at(&top, 5.0, -2.0), background);

        // Cells of 15 instead of 10
        let grid = Settings {
            grid_unit: 1.5,
            ..grid
        };
        let top = draw("unit", &camera(90.0, 90.0, 0.25, false), &grid);
        assert_ne!(at(&top, 15.0, -2.0), background);
        assert_eq!(at(&top, 5.0, -2.0), background);

        // The model is above the plane, also where the plane is far outside of the scene
        for perspective in [false, true] {
            for (pitch, zoom) in [(30.0, 0.25), (30.0, 1.0), (3.0, 0.5), (-30.0, 0.5)] {
                let camera = camera(130.0, pitch, zoom, perspective);
                let without = draw("plain", &camera, &plain);
                let with = draw(&format!("{pitch}-{zoom}-{perspective}"), &camera, &grid);
                let pairs = without.as_chunks::<4>().0.iter();
                let (mut on_model, mut around) = (0, 0);
                for (a, b) in pairs.zip(with.as_chunks::<4>().0) {
                    let changed = (a != b) as u32;
                    if a[..3] == background {
                        around += changed;
                    } else {
                        on_model += changed;
                    }
                }
                println!(
                    "{pitch}, {zoom}, {perspective}: {on_model} on the model, {around} around"
                );
                assert!(around > 500);
                assert_eq!(on_model > 0, pitch < 0.0);
            }
        }

        // Inside of a model, the axes are faint
        let centered = self::package(None, |model| add_mesh(model, cuboid([-20.0; 3], [20.0; 3])));
        let data = SceneData::new(&Scene::from_package(&centered).unwrap(), &[]).unwrap();
        let front = |renderer: &mut Renderer, settings| {
            let image = self::draw(renderer, &data, [90.0, 0.0], settings);
            color_at(&image, 0.6, 0.5)
        };
        let [without, with] = [&plain, &axes].map(|settings| front(renderer, settings));
        assert!(
            with[0] > without[0] && with[2] < without[2],
            "{without:?} {with:?}"
        );
        assert!(with[2] > 100, "{with:?}");
    });
}

/// The outline and the floor are where the sizes say, and the model covers the floor
#[test]
fn test_platforms() {
    let package = package(None, |model| {
        add_mesh(model, cuboid([10.0, 10.0, 0.0], [20.0, 20.0, 10.0]))
    });
    let data = SceneData::new(&Scene::from_package(&package).unwrap(), &[]).unwrap();
    let center = data.bounds().center();
    let rounded = PlatformShape::RoundedCuboid {
        width: 100.0,
        depth: 60.0,
        corner_radius: 20.0,
    };
    let shapes = [
        (
            "cuboid",
            PlatformShape::Cuboid {
                width: 100.0,
                depth: 60.0,
            },
        ),
        ("rounded", rounded),
        ("cylinder", PlatformShape::Cylinder { diameter: 100.0 }),
    ];
    let background = [245; 3];
    let line = [200, 0, 0];

    with_renderer(|renderer| {
        pollster::block_on(renderer.set_scene(&data)).unwrap();
        for (name, shape) in shapes {
            for origin in [PlatformOrigin::Corner, PlatformOrigin::Center] {
                let platform = Platform {
                    shape,
                    height: 80.0,
                    origin,
                };
                let settings = Settings {
                    platform: Some(platform),
                    platform_color: line,
                    ..Default::default()
                };
                let (min, max) = platform.bounds();
                let mut camera = Camera::new(&data);
                let mut draw = |yaw, pitch, perspective, settings: &Settings, name: &str| {
                    camera.set_perspective(perspective);
                    camera.set_angles(yaw, pitch);
                    camera.fit_box(min - center, max - center, 1.0);
                    let image = renderer
                        .render_to_pixels([SIZE; 2], &camera, settings)
                        .unwrap();
                    save(&format!("platform-{name}-{origin:?}"), &image);
                    image
                };

                // From the top, 110 units are visible, with the center of the platform in the middle
                let top = draw(90.0, 90.0, false, &settings, &format!("{name}-top"));
                let middle = 0.5 * (min + max);
                let at = |x: f32, y: f32| {
                    let [x, y] = [x - middle.x, y - middle.y];
                    color_at(&top, 0.5 + x / 110.0, 0.5 - y / 110.0)
                };
                let floor = at(middle.x + 25.0, middle.y);
                assert!(floor != background && floor[1] > 150, "{name}: {floor:?}");
                assert_eq!(at(max.x + 2.0, middle.y), background, "{name}");
                assert_eq!(at(middle.x, max.y + 2.0), background, "{name}");
                let corner = at(max.x - 3.0, max.y - 3.0);
                assert_eq!(corner == background, name != "cuboid", "{name}: {corner:?}");
                // The corners of the cuboid are less round than the cylinder
                let corner = at(max.x - 10.0, max.y - 10.0);
                assert_eq!(corner == background, name == "cylinder", "{name}");

                // Half of the outline is in front of the model, but thin
                for perspective in [false, true] {
                    let plain = draw(120.0, 30.0, perspective, &Settings::default(), "plain");
                    let view = format!("{name}-{perspective}");
                    let image = draw(120.0, 30.0, perspective, &settings, &view);
                    let pixels = plain.as_chunks::<4>().0.iter();
                    let (mut on_model, mut lines) = (0, 0);
                    for (a, b) in pixels.zip(image.as_chunks::<4>().0) {
                        lines += (b[..3] == line) as u32;
                        on_model += (a[..3] != background && a != b && b[..3] != line) as u32;
                    }
                    println!("{view}, {origin:?}: {lines} on lines, {on_model} on the model");
                    assert!(lines > 700);
                    assert_eq!(on_model, 0);
                }
            }
        }

        // From the inside, with most of it behind the camera
        let settings = Settings {
            platform: Some(Platform {
                shape: rounded,
                height: 80.0,
                origin: PlatformOrigin::Corner,
            }),
            platform_color: line,
            ..Default::default()
        };
        let mut camera = Camera::new(&data);
        camera.set_perspective(true);
        camera.set_angles(90.0, 5.0);
        camera.fit(1.0);
        let image = renderer
            .render_to_pixels([SIZE; 2], &camera, &settings)
            .unwrap();
        save("platform-inside", &image);
        // The floor in front of the model
        assert!(color_at(&image, 0.5, 0.98) != background);

        let wrong = Settings {
            platform: Some(Platform {
                shape: PlatformShape::Cylinder { diameter: f32::NAN },
                height: 80.0,
                origin: PlatformOrigin::Corner,
            }),
            ..Default::default()
        };
        let [wrong, plain] = [wrong, Settings::default()].map(|settings| {
            renderer
                .render_to_pixels([SIZE; 2], &camera, &settings)
                .unwrap()
        });
        assert!(wrong == plain);
    });
}

/// Normals and edges are right for turned meshes and boolean shapes, and normals for implicit surfaces
#[test]
fn test_directions_on_surfaces() {
    let (sin, cos) = 20.0_f64.to_radians().sin_cos();
    let turn = [
        cos, sin, 0.0, -sin, cos, 0.0, 0.0, 0.0, 1.0, 100.0, 0.0, 0.0,
    ];
    let turned = |[x, y, z]: [f64; 3]| {
        Vec3::new(
            (x * cos - y * sin + 100.0) as f32,
            (x * sin + y * cos) as f32,
            z as f32,
        )
    };
    let cube = || cuboid([-5.0; 3], [5.0; 3]);
    let mesh = package(Some(&turn), |model| add_mesh(model, cube()));
    // The cut is on the other side
    let shape = package(Some(&turn), |model| {
        let base = add_mesh(model, cube());
        let operand = add_mesh(model, cuboid([-1.0; 3], [1.0; 3]));
        let place = translation(-5.0, 5.0, 0.0);
        add_boolean(
            model,
            base,
            BooleanOperation::Difference,
            &[(operand, place)],
        )
    });
    let ball = ShaderSurface::new(
        "fn surface_value(p: vec3f) -> f32 { return length(p - vec3f(100.0, 0.0, 0.0)) - 5.0; }",
        [95.0, -5.0, -5.0],
        [105.0, 5.0, 5.0],
    )
    .with_max_slope(1.0);
    let scenes = [&mesh, &shape].map(|package| Scene::from_package(package).unwrap());
    let [mesh, shape] = scenes.map(|scene| SceneData::new(&scene, &[]).unwrap());
    let ball = SceneData::new(&Scene::new(), &[ball]).unwrap();
    let center = Vec3::new(100.0, 0.0, 0.0);
    let settings = Settings::default();

    with_renderer(|renderer| {
        for (data, is_ball) in [(&mesh, false), (&shape, false), (&ball, true)] {
            pollster::block_on(renderer.set_scene(data)).unwrap();
            for perspective in [false, true] {
                let mut camera = Camera::new(data);
                camera.set_perspective(perspective);
                camera.set_angles(150.0, 30.0);
                camera.fit(1.0);
                let pick = |place: Vec3, offset: [i32; 2], kind| {
                    let pixel = camera.project(place, 1.0).unwrap() * SIZE as f32;
                    let pixel = [pixel.x as i32 + offset[0], pixel.y as i32 + offset[1]];
                    let pixel = pixel.map(|x| x as u32);
                    let picked =
                        renderer.pick_direction([SIZE; 2], &camera, &settings, pixel, kind);
                    pollster::block_on(picked).unwrap()
                };

                let sides = [[5.0, 1.0, 2.0], [1.0, -5.0, 2.0], [1.0, 2.0, 5.0]];
                for (i, side) in sides.into_iter().enumerate() {
                    let place = if is_ball {
                        center + Vec3::from(side.map(|x| x as f32)).normalize() * 5.0
                    } else {
                        turned(side)
                    };
                    let picked = pick(place, [0, 0], DirectionKind::Normal).unwrap();
                    let mut normal = [0.0; 3];
                    normal[i] = side[i].signum();
                    let (normal, tolerance) = if is_ball {
                        ((picked.position - center).normalize(), 2e-3)
                    } else {
                        (turned(normal) - center, 1e-5)
                    };
                    assert!(
                        picked.direction.abs_diff_eq(normal, tolerance),
                        "{picked:?}, {normal}"
                    );
                    assert!(
                        picked.position.abs_diff_eq(place, 0.15),
                        "{picked:?}, {place}"
                    );
                    assert_eq!(picked.edge, None);
                }
                assert_eq!(pick(center, [-126, -126], DirectionKind::Normal), None);

                // The upright edge at the front, from both sides of it
                let ends = [turned([5.0, -5.0, -5.0]), turned([5.0, -5.0, 5.0])];
                for offset in [-4, 4] {
                    let picked = pick(turned([5.0, -5.0, 0.0]), [offset, 0], DirectionKind::Edge);
                    if is_ball {
                        assert_eq!(picked, None);
                        continue;
                    }
                    let picked = picked.unwrap();
                    // Up, as the camera looks down
                    assert!(picked.direction.abs_diff_eq(Vec3::Z, 1e-5), "{picked:?}");
                    let mut edge = picked.edge.unwrap();
                    edge.sort_by(|a, b| a.z.total_cmp(&b.z));
                    for (a, b) in edge.into_iter().zip(ends) {
                        assert!(a.abs_diff_eq(b, 1e-4), "{a}, {b}");
                    }
                }
            }
        }
    });

    // The camera looks against the direction, with the shortest turn
    let mut camera = Camera::new(&mesh);
    camera.set_angles(350.0, 10.0);
    for direction in [
        Vec3::new(-1.0, -0.2, 0.5),
        Vec3::X,
        Vec3::Y,
        Vec3::new(0.1, -3.0, -2.0),
    ] {
        let [yaw, pitch] = camera.angles_toward(direction).unwrap();
        assert!((yaw - 350.0).abs() <= 180.0, "{yaw}");
        let mut turned = camera;
        turned.set_angles(yaw, pitch);
        assert!(turned.toward().abs_diff_eq(direction.normalize(), 1e-5));
    }
    assert_eq!(camera.angles_toward(Vec3::Z), Some([350.0, 90.0]));
    assert_eq!(camera.angles_toward(-Vec3::Z), Some([350.0, -90.0]));
    assert_eq!(camera.angles_toward(Vec3::ZERO), None);

    // Turning around a point changes nothing in the image until the camera turns
    let point = turned([5.0, -4.0, 3.0]);
    for perspective in [false, true] {
        let mut camera = Camera::new(&mesh);
        camera.set_perspective(perspective);
        camera.fit(1.0);
        camera.zoom(3.0, Default::default());
        let points = [point, center, turned([1.0, 2.0, 5.0])];
        let before = points.map(|point| camera.project(point, 1.0).unwrap());
        camera.turn_around(point);
        for (point, before) in points.into_iter().zip(before) {
            let place = camera.project(point, 1.0).unwrap();
            assert!(place.abs_diff_eq(before, 1e-4), "{place}, {before}");
        }

        // Then it stays where it is, also if the camera cannot turn any further
        for (yaw, pitch) in [(35.0, -20.0), (-170.0, 90.0), (5.0, 90.0), (80.0, -140.0)] {
            let angles = camera.angles();
            camera.orbit_around(point, yaw, pitch);
            assert_ne!(camera.angles(), angles);
            let place = camera.project(point, 1.0).unwrap();
            assert!(place.abs_diff_eq(before[0], 1e-4), "{place}, {before:?}");
        }

        // Turning to another side shows everything again, without a jump at the start
        let mut camera = Camera::new(&mesh);
        camera.set_perspective(perspective);
        camera.fit(1.0);
        camera.orbit_around(point, 140.0, 10.0);
        let [yaw, pitch] = camera.angles();
        let mut same = camera;
        same.turn_to_fit(yaw, pitch, 0.0, 1.0);
        for point in points {
            let [a, b] = [camera, same].map(|camera| camera.project(point, 1.0).unwrap());
            assert!(a.abs_diff_eq(b, 1e-4), "{a}, {b}");
        }
        let mut fitted = camera;
        fitted.set_angles(90.0, 0.0);
        fitted.fit(1.0);
        camera.turn_to_fit(90.0, 0.0, 1.0, 1.0);
        for point in points {
            let [a, b] = [camera, fitted].map(|camera| camera.project(point, 1.0).unwrap());
            assert!(a.abs_diff_eq(b, 1e-4), "{a}, {b}");
        }
    }
}

/// Points for measuring are on the surface behind the pixel, or exactly on a corner of a mesh next to it
#[test]
fn test_points_on_surfaces() {
    let package = package(None, |model| {
        add_mesh(model, cuboid([110.0, 10.0, 0.0], [120.0, 20.0, 10.0]))
    });
    let mesh = SceneData::new(&Scene::from_package(&package).unwrap(), &[]).unwrap();
    let surface = ShaderSurface::new(
        "fn surface_value(p: vec3f) -> f32 { return length(p - vec3f(115.0, 15.0, 5.0)) - 5.0; }",
        [110.0, 10.0, 0.0],
        [120.0, 20.0, 10.0],
    )
    .with_max_slope(1.0);
    let ball = SceneData::new(&Scene::new(), &[surface]).unwrap();
    let center = [115.0, 15.0, 5.0];
    let settings = Settings::default();

    with_renderer(|renderer| {
        let pick = |renderer: &Renderer, camera: &Camera, pixel: [u32; 2], snap: f32| {
            let point = renderer.pick_point([SIZE; 2], camera, &settings, pixel, snap);
            pollster::block_on(point).unwrap()
        };
        for (data, is_mesh) in [(&mesh, true), (&ball, false)] {
            pollster::block_on(renderer.set_scene(data)).unwrap();
            for perspective in [false, true] {
                let mut camera = Camera::new(data);
                camera.set_perspective(perspective);
                camera.set_angles(120.0, 30.0);
                camera.fit(1.0);
                for pixel in [[128, 128], [90, 120], [160, 140], [128, 170]] {
                    let point = pick(renderer, &camera, pixel, 0.0).unwrap();
                    assert!(!point.is_corner);
                    let position = renderer.pick_position([SIZE; 2], &camera, &settings, pixel);
                    let position = pollster::block_on(position).unwrap();
                    assert_eq!(position, Some(point.position));
                    let offset = [0, 1, 2].map(|i| point.position[i] - center[i]);
                    let distance = if is_mesh {
                        offset.iter().fold(0.0_f32, |max, x| max.max(x.abs()))
                    } else {
                        offset.iter().map(|x| x * x).sum::<f32>().sqrt()
                    };
                    assert!((distance - 5.0).abs() < 0.01, "{pixel:?}: {point:?}");
                    // The camera shows it at the same pixel
                    let place = camera.project(point.position, 1.0).unwrap() * SIZE as f32;
                    for i in 0..2 {
                        assert!((place[i] - pixel[i] as f32 - 0.5).abs() < 0.05, "{place}");
                    }
                }
                assert_eq!(pick(renderer, &camera, [2, 2], 10.0), None);
                assert_eq!(pick(renderer, &camera, [SIZE, 2], 10.0), None);
                if !is_mesh {
                    continue;
                }

                // The corner of the top that is nearest to the camera
                let corner = [120.0, 10.0, 10.0];
                let place = camera.project(corner.into(), 1.0).unwrap() * SIZE as f32;
                let pixel = [place.x as u32, place.y as u32 + 5];
                let point = pick(renderer, &camera, pixel, 10.0).unwrap();
                assert!(point.is_corner);
                assert_eq!(point.position.to_array(), corner);
                assert!(!pick(renderer, &camera, pixel, 3.0).unwrap().is_corner);
            }
        }

        // The scale is right at the depth of the center
        for perspective in [false, true] {
            let mut camera = Camera::new(&mesh);
            camera.set_perspective(perspective);
            camera.set_angles(90.0, 0.0);
            camera.zoom(3.0, Default::default());
            let [a, b] = [5.0, 7.0].map(|z| camera.project([115.0, 15.0, z].into(), 1.0).unwrap());
            let length = (a.y - b.y) * camera.visible_height();
            assert!((length - 2.0).abs() < 1e-4, "{length}");
        }

        // Nothing is behind the camera
        let mut camera = Camera::new(&mesh);
        camera.set_perspective(true);
        camera.set_angles(90.0, 0.0);
        assert_eq!(camera.project([115.0, -10000.0, 5.0].into(), 1.0), None);
    });
}

/// A displacement image with 16 bits, whose values are far from smooth.
fn height_image() -> image::ImageBuffer<image::Rgb<u16>, Vec<u16>> {
    image::ImageBuffer::from_fn(8, 6, |x, y| {
        let value = (x * 37 + y * 53 + x * y * 11) % 64;
        // Only the green channel counts
        image::Rgb([60000, (value * 1040) as u16, 0])
    })
}

/// A mesh with displaced triangles. All of them use the same image.
#[derive(Clone)]
struct Displaced {
    vertices: Vertices,
    triangles: Triangles,
    /// The coordinates of the corners in `coordinates`, for displaced triangles.
    corners: Vec<Option<[usize; 3]>>,
    directions: Vec<[f64; 3]>,
    /// The place in the image, the direction and the factor.
    coordinates: Vec<([f64; 2], usize, f64)>,
    height: f64,
    offset: f64,
    style: TileStyle,
    filter: Filter,
}

impl Displaced {
    /// A plate whose top is displaced.
    fn plate(uv: [[f64; 2]; 4], direction: [f64; 3]) -> Self {
        let (vertices, triangles) = cuboid([0.0; 3], [10.0, 10.0, 3.0]);
        let mut corners = vec![None; 12];
        corners[2] = Some([0, 1, 3]);
        corners[3] = Some([0, 3, 2]);
        Self {
            vertices,
            triangles,
            corners,
            directions: vec![direction],
            coordinates: uv.map(|uv| (uv, 0, 1.0)).to_vec(),
            height: 3.0,
            offset: 0.0,
            style: TileStyle::Wrap,
            filter: Filter::Linear,
        }
    }

    /// An octahedron that is displaced away from its center.
    fn octahedron() -> Self {
        let vertices: Vertices = [
            [1, 0, 0],
            [0, 1, 0],
            [-1, 0, 0],
            [0, -1, 0],
            [0, 0, 1],
            [0, 0, -1],
        ]
        .map(|v| v.map(|x| f64::from(x) * 5.0))
        .to_vec();
        let triangles: Triangles = (0..4)
            .flat_map(|i| [[i, (i + 1) % 4, 4], [(i + 1) % 4, i, 5]])
            .collect();
        let uv = [
            [0.0, 0.5],
            [0.6, 0.0],
            [1.3, 0.4],
            [0.5, 1.1],
            [0.4, 0.4],
            [2.0, 2.0],
        ];
        Self {
            corners: triangles.iter().map(|t| Some(*t)).collect(),
            triangles,
            directions: vertices.clone(),
            coordinates: (uv.iter().enumerate())
                .map(|(i, uv)| (*uv, i, 1.0 + 0.2 * i as f64))
                .collect(),
            vertices,
            height: 2.0,
            offset: 0.5,
            style: TileStyle::Wrap,
            filter: Filter::Linear,
        }
    }

    fn value(&self, [u, v]: [f64; 2]) -> f64 {
        static IMAGE: OnceLock<image::ImageBuffer<image::Rgb<u16>, Vec<u16>>> = OnceLock::new();
        let image = IMAGE.get_or_init(height_image);
        let size = [image.width(), image.height()].map(i64::from);
        let texel = |x: i64, y: i64| {
            let place = [(x, size[0]), (y, size[1])].map(|(i, size)| match self.style {
                TileStyle::Wrap => i.rem_euclid(size),
                TileStyle::Mirror => {
                    let i = i.rem_euclid(2 * size);
                    i.min(2 * size - 1 - i)
                }
                _ => i.clamp(0, size - 1),
            });
            f64::from(image.get_pixel(place[0] as u32, place[1] as u32).0[1]) / 65535.0
        };
        if self.style == TileStyle::None && [u, v].iter().any(|e| !(0.0..=1.0).contains(e)) {
            return 0.0;
        }
        let [x, y] = [u * size[0] as f64, (1.0 - v) * size[1] as f64];
        let value = if self.filter == Filter::Nearest {
            texel(x.floor() as i64, y.floor() as i64)
        } else {
            let [left, top] = [(x - 0.5).floor(), (y - 0.5).floor()];
            let [a, b] = [x - 0.5 - left, y - 0.5 - top];
            let row = |y: i64| texel(left as i64, y) * (1.0 - a) + texel(left as i64 + 1, y) * a;
            row(top as i64) * (1.0 - b) + row(top as i64 + 1) * b
        };
        value * self.height + self.offset
    }

    /// Returns a point on the displaced surface of a triangle.
    fn point(&self, triangle: usize, weights: [f64; 3]) -> [f64; 3] {
        let corners = self.corners[triangle].unwrap().map(|i| self.coordinates[i]);
        let mix = |value: &dyn Fn(usize) -> f64| (0..3).map(|i| weights[i] * value(i)).sum::<f64>();
        let uv = [0, 1].map(|e| mix(&|i| corners[i].0[e]));
        let unit = |v: [f64; 3]| {
            let length = v.iter().map(|x| x * x).sum::<f64>().sqrt();
            v.map(|x| x / length)
        };
        let direction = corners.map(|(_, direction, _)| unit(self.directions[direction]));
        let direction = unit([0, 1, 2].map(|e| mix(&|i| direction[i][e])));
        let distance = self.value(uv) * mix(&|i| corners[i].2);
        [0, 1, 2].map(|e| {
            let base = mix(&|i| self.vertices[self.triangles[triangle][i]][e]);
            base + direction[e] * distance
        })
    }

    /// Returns a mesh with the same shape.
    fn divided(&self) -> (Vertices, Triangles) {
        const PARTS: usize = 64;
        let (mut vertices, mut triangles) = (self.vertices.clone(), Vec::new());
        let mut add = |corners: [[f64; 3]; 3]| {
            let first = vertices.len();
            vertices.extend(corners);
            triangles.push([first, first + 1, first + 2]);
        };
        let direction_of = |triangle: usize, vertex: usize| {
            let corner = self.triangles[triangle].iter().position(|v| *v == vertex)?;
            Some(self.coordinates[self.corners[triangle]?[corner]].1)
        };
        for (t, triangle) in self.triangles.iter().enumerate() {
            if self.corners[t].is_none() {
                add(triangle.map(|i| self.vertices[i]));
                continue;
            }
            let part = |i: usize| i as f64 / PARTS as f64;
            let at = |i, j| self.point(t, [1.0 - part(i) - part(j), part(i), part(j)]);
            for i in 0..PARTS {
                for j in 0..PARTS - i {
                    add([at(i, j), at(i + 1, j), at(i, j + 1)]);
                    if i + j + 1 < PARTS {
                        add([at(i + 1, j), at(i + 1, j + 1), at(i, j + 1)]);
                    }
                }
            }

            for edge in 0..3 {
                let ends = [edge, (edge + 1) % 3];
                let [start, end] = ends.map(|corner| triangle[corner]);
                let along = |t: usize, part: f64| {
                    let weight = |v| {
                        if v == start {
                            1.0 - part
                        } else if v == end {
                            part
                        } else {
                            0.0
                        }
                    };
                    self.triangles[t].map(weight)
                };
                // The neighbor with the same directions, or else the edge without a displacement
                let neighbor = (0..self.triangles.len()).find(|other| {
                    *other != t
                        && [start, end].iter().all(|v| {
                            direction_of(*other, *v).is_some()
                                && direction_of(*other, *v) == direction_of(t, *v)
                        })
                });
                if neighbor.is_some_and(|other| other < t) {
                    continue;
                }
                let other = |part: f64| match neighbor {
                    Some(other) => self.point(other, along(other, part)),
                    None => [0, 1, 2].map(|e| {
                        self.vertices[start][e] * (1.0 - part) + self.vertices[end][e] * part
                    }),
                };
                for i in 0..PARTS {
                    let [from, to] = [part(i), part(i + 1)];
                    let [a, b] = [from, to].map(|part| self.point(t, along(t, part)));
                    let [c, d] = [from, to].map(other);
                    add([c, d, b]);
                    add([c, b, a]);
                }
            }
        }
        (vertices, triangles)
    }

    fn add_to(&self, model: &mut ModelBuilder) -> ObjectId {
        let image = model
            .add_displacement2d(|image| {
                image
                    .tilestyle_u(self.style)
                    .tilestyle_v(self.style)
                    .filter(self.filter)
                    .path(TEXTURE)?;
                Ok(())
            })
            .unwrap();
        let vectors = model.add_norm_vector_group(|group| {
            for [x, y, z] in &self.directions {
                group.add_norm_vector(*x, *y, *z);
            }
        });
        let displacements = model
            .add_disp2d_group(|group| {
                group
                    .displacement_map_id(image)
                    .norm_vector_group_id(vectors)
                    .height(self.height)
                    .offset(self.offset);
                for ([u, v], direction, factor) in &self.coordinates {
                    group.add_coord(*u, *v, *direction as u32, Some(*factor));
                }
            })
            .unwrap();
        model
            .add_displacement_mesh_object(|mesh| {
                mesh.displacement_id(displacements);
                mesh.add_vertices(&self.vertices);
                for (triangle, corners) in self.triangles.iter().zip(&self.corners) {
                    mesh.add_triangle_advanced(triangle, |builder| {
                        let Some(corners) = corners else {
                            return builder;
                        };
                        let [a, b, c] = corners.map(|i| OptionalResourceIndex::new(i as u32));
                        builder
                            .displacement_index_1(a)
                            .displacement_index_2(b)
                            .displacement_index_3(c)
                    });
                }
                Ok(())
            })
            .unwrap()
    }

    /// Prepares the object, or its divided mesh. Small cubes far away give both the same bounds.
    fn data(&self, transform: Option<&[f64; 12]>, is_divided: bool) -> SceneData {
        self.data_in(transform, is_divided, |_, object| object)
    }

    /// Like [`Self::data`], but shows the object that `add` makes from it.
    fn data_in(
        &self,
        transform: Option<&[f64; 12]>,
        is_divided: bool,
        add: impl Fn(&mut ModelBuilder, ObjectId) -> ObjectId,
    ) -> SceneData {
        let mut model = ModelBuilder::new(Unit::Millimeter, true);
        let object = if is_divided {
            add_mesh(&mut model, self.divided())
        } else {
            self.add_to(&mut model)
        };
        let object = add(&mut model, object);
        let marks = if transform.is_some() {
            [-32.0, 34.0]
        } else {
            [-14.0, 24.0]
        };
        let marks = marks.map(|x| add_mesh(&mut model, cuboid([x; 3], [x + 0.1; 3])));
        model.add_build(None).unwrap();
        model
            .add_build_item_advanced(object, |item| {
                if let Some(transform) = transform {
                    item.transform(&Transform(*transform).to_column_major_matrix());
                }
                Ok(())
            })
            .unwrap();
        for mark in marks {
            model.add_build_item(mark).unwrap();
        }
        let mut bytes = Cursor::new(Vec::new());
        let image = image::DynamicImage::ImageRgb16(height_image());
        image.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
        let mut package = ThreemfPackageBuilder::new();
        package.set_root_model(model.build().unwrap());
        package
            .add_unknown_opc_part(TEXTURE, "image/png", bytes.into_inner())
            .unwrap();
        let package = package.build().unwrap();
        SceneData::new(&Scene::from_package(&package).unwrap(), &[]).unwrap()
    }
}

const WHOLE_IMAGE: [[f64; 2]; 4] = [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0], [1.0, 1.0]];
const UP: [f64; 3] = [0.0, 0.0, 1.0];

/// Displaced triangles look the same as a mesh that is divided into many small triangles.
#[test]
fn test_displacement_has_its_real_shape() {
    let larger = [[-0.7, -0.4], [1.6, -0.2], [-0.5, 1.5], [1.4, 1.9]];
    let plate = Displaced::plate(WHOLE_IMAGE, UP);
    let mut seam = plate.clone();
    // The second triangle has the same directions, but other places in the image
    seam.coordinates.push(([0.3, 0.2], 0, 0.4));
    seam.coordinates.push(([0.9, 0.5], 0, 1.3));
    seam.corners[3] = Some([4, 5, 2]);
    let styled = |style, filter| Displaced {
        style,
        filter,
        ..Displaced::plate(larger, UP)
    };
    let cases = [
        ("plate", plate.clone()),
        ("slanted", Displaced::plate(WHOLE_IMAGE, [0.6, -0.3, 1.0])),
        (
            "inward",
            Displaced {
                height: -2.0,
                offset: -0.5,
                ..plate.clone()
            },
        ),
        (
            "both sides",
            Displaced {
                height: 4.0,
                offset: -2.0,
                ..plate
            },
        ),
        ("seam", seam),
        ("wrap", styled(TileStyle::Wrap, Filter::Auto)),
        ("mirror", styled(TileStyle::Mirror, Filter::Linear)),
        ("clamp", styled(TileStyle::Clamp, Filter::Linear)),
        ("none", styled(TileStyle::None, Filter::Linear)),
        ("nearest", styled(TileStyle::Wrap, Filter::Nearest)),
        ("octahedron", Displaced::octahedron()),
    ];
    let settings = Settings {
        displacement: DisplacementView::Shape,
        back_face_color: [255, 0, 0],
        ..Default::default()
    };

    with_renderer(|renderer| {
        for (name, shape) in &cases {
            for (i, transform) in [None, Some(&DISTORTION)].into_iter().enumerate() {
                let [real, divided] = [false, true].map(|is| shape.data(transform, is));
                for (j, angles) in [[30.0, 40.0], [200.0, 15.0], [100.0, -35.0]]
                    .iter()
                    .enumerate()
                {
                    let [real, divided] =
                        [&real, &divided].map(|data| draw(renderer, data, *angles, &settings));
                    let name = format!("displaced {name} {i} {j}");
                    save(&name, &real);
                    save(&format!("{name} divided"), &divided);
                    let different = count_different(&real, &divided);
                    // The steps of the divided mesh are not as steep
                    let limit = if shape.filter == Filter::Nearest {
                        350
                    } else {
                        200
                    };
                    assert!(
                        different < limit,
                        "{name}: {different} pixels are different"
                    );
                }
            }
        }
    });
}

#[test]
fn test_displacement_with_sections_and_transparency() {
    let settings = Settings {
        displacement: DisplacementView::Shape,
        back_face_color: [255, 0, 0],
        ..Default::default()
    };
    with_renderer(|renderer| {
        let shapes = [
            Displaced::plate(WHOLE_IMAGE, [0.6, -0.3, 1.0]),
            Displaced::octahedron(),
        ];
        for (i, shape) in shapes.iter().enumerate() {
            let [real, divided] = [false, true].map(|is| shape.data(None, is));
            let mut check = |name: &str, settings: &Settings, limit: usize| {
                let [real, divided] =
                    [&real, &divided].map(|data| draw(renderer, data, [30.0, 40.0], settings));
                let name = format!("displaced {name} {i}");
                save(&name, &real);
                save(&format!("{name} divided"), &divided);
                let different = count_different(&real, &divided);
                assert!(
                    different < limit,
                    "{name}: {different} pixels are different"
                );
            };
            for (j, normal) in SECTIONS.into_iter().enumerate() {
                let middle = if i == 0 { [5.0, 5.0, 3.5] } else { [0.5; 3] };
                let position = Section::position_at(real.bounds(), normal, middle).unwrap();
                let section = Section {
                    is_filled: false,
                    ..Section::new(real.bounds(), normal, position)
                };
                let settings = Settings {
                    section: Some(section),
                    ..settings
                };
                check(&format!("section {j}"), &settings, 200);
            }
        }
    });
}

#[test]
fn test_views_of_displacements() {
    let shape = Displaced::plate(WHOLE_IMAGE, UP);
    let data = shape.data(None, false);
    let mut flat = shape.clone();
    flat.corners = vec![None; 12];
    let flat = flat.data(None, false);
    let view = |displacement| Settings {
        displacement,
        ..Default::default()
    };
    // From the side, so that the height of the top is the same in both
    let from = [30.0, 40.0];
    with_renderer(|renderer| {
        let [real, image, off] = [
            DisplacementView::Shape,
            DisplacementView::Image,
            DisplacementView::Off,
        ]
        .map(|displacement| draw(renderer, &data, from, &view(displacement)));
        let flat = draw(renderer, &flat, from, &view(DisplacementView::Shape));
        assert_eq!(count_different(&off, &flat), 0);
        assert!(count_different(&image, &flat) > 500);
        assert!(count_different(&real, &flat) > 500);

        // Filled sections cut the flat shape
        let section = Section::new(data.bounds(), [1.0, 0.0, 0.0], 0.5);
        let [real, image] =
            [DisplacementView::Shape, DisplacementView::Image].map(|displacement| {
                let settings = Settings {
                    section: Some(section),
                    ..view(displacement)
                };
                draw(renderer, &data, from, &settings)
            });
        assert!(real == image);
    });
}

#[test]
fn test_picking_displaced_surfaces() {
    // The image has the same value at all places
    let mut shape = Displaced::plate([[0.5; 2]; 4], UP);
    shape.offset = 0.7;
    let height = 3.0 + shape.value([0.5; 2]);
    let data = shape.data(None, false);
    with_renderer(|renderer| {
        pollster::block_on(renderer.set_scene(&data)).unwrap();
        let mut camera = Camera::new(&data);
        camera.set_angles(90.0, 90.0);
        camera.fit(1.0);
        let place = camera
            .project(Vec3::new(4.0, 6.0, height as f32), 1.0)
            .unwrap();
        let pixel = [place.x, place.y].map(|e| (e * SIZE as f32) as u32);
        let size = [SIZE; 2];
        for (displacement, expected) in [
            (DisplacementView::Shape, height),
            (DisplacementView::Off, 3.0),
        ] {
            let settings = Settings {
                displacement,
                ..Default::default()
            };
            let point = renderer.pick_point(size, &camera, &settings, pixel, 0.0);
            let point = pollster::block_on(point).unwrap().unwrap();
            assert!(
                (f64::from(point.position.z) - expected).abs() < 0.01,
                "{point:?}"
            );
            let kind = DirectionKind::Normal;
            let normal = renderer.pick_direction(size, &camera, &settings, pixel, kind);
            let normal = pollster::block_on(normal).unwrap().unwrap();
            assert!(normal.direction.distance(Vec3::Z) < 0.001, "{normal:?}");
            let node = renderer.pick(size, &camera, &settings, pixel);
            assert_eq!(pollster::block_on(node).unwrap(), Some(0));
        }
    });
}

/// The heights of the only sample have a known limit.
#[test]
fn test_sample_with_displacements() {
    let name = "mgx-core-prod-beamlattice-material-displacement-mesh";
    let file = std::fs::File::open(format!("../threemf2/tests/data/{name}.3mf")).unwrap();
    let package = ThreemfPackage::from_reader(file, true).unwrap();
    let data = SceneData::new(&Scene::from_package(&package).unwrap(), &[]).unwrap();
    assert!(data.has_displacement());
    let settings = Settings {
        displacement: DisplacementView::Shape,
        ..Default::default()
    };
    with_renderer(|renderer| {
        let real = draw(renderer, &data, [30.0, 40.0], &settings);
        let flat = draw(renderer, &data, [30.0, 40.0], &Settings::default());
        save("displaced sample", &real);
        assert!(count_different(&real, &flat) > 100);
    });
}

/// The preview looks like a see-through copy at the other place, for every kind of object
#[test]
fn test_preview() {
    let turned = [
        0.0, 1.0, 0.0, -1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 12.0, 14.0, 9.0,
    ];
    let scene = |has_copy: bool| {
        package(None, |model| {
            // They keep the size of the scene
            let corner = add_mesh(model, cuboid([-1.0; 3], [1.0; 3]));
            let lattice = add_lattice(model, 2, |_| {});
            let cube = add_mesh(model, cuboid([10.0, -5.0, -5.0], [20.0, 5.0, 5.0]));
            let hole = add_mesh(model, cuboid([12.0, -9.0, -3.0], [18.0, 3.0, 3.0]));
            let zero = translation(0.0, 0.0, 0.0);
            let shape = add_boolean(model, cube, Difference, &[(hole, zero)]);
            let add = |components: &mut threemf2::model::builder::ComponentsObjectBuilder| {
                components.add_component(lattice).add_component(shape);
            };
            let parts = model
                .add_components_object(|components| {
                    add(components);
                    Ok(())
                })
                .unwrap();
            model
                .add_components_object(|components| {
                    for end in [-40.0, 40.0] {
                        components.add_component_advanced(corner, |component| {
                            component.transform(&translation(end, end, end));
                            Ok(())
                        })?;
                    }
                    components.add_component(parts);
                    if has_copy {
                        components.add_component_advanced(parts, |component| {
                            component.transform(&Transform(turned).to_column_major_matrix());
                            Ok(())
                        })?;
                    }
                    Ok(())
                })
                .unwrap()
        })
    };
    let (plain, copied) = (scene(false), scene(true));
    let [plain, copied] = [&plain, &copied]
        .map(|package| SceneData::new(&Scene::from_package(package).unwrap(), &[]).unwrap());
    // The corners are nodes 1 and 2, and the copy comes last
    let (original, copy) = (3, 8);
    assert_eq!(copied.tree().inside(copy), 8..13);

    let settings = Settings {
        opacity: 0.6,
        ..Default::default()
    };
    with_renderer(|renderer| {
        for perspective in [false, true] {
            let mut camera = Camera::new(&plain);
            camera.set_perspective(perspective);
            camera.fit(1.0);
            let image = |renderer: &mut Renderer| {
                renderer
                    .render_to_pixels([SIZE; 2], &camera, &settings)
                    .unwrap()
            };
            pollster::block_on(renderer.set_scene(&copied)).unwrap();
            let selection = Selection {
                see_through: [copy].into(),
                ..Default::default()
            };
            renderer.select(copied.tree(), &selection);
            let expected = image(renderer);

            pollster::block_on(renderer.set_scene(&plain)).unwrap();
            let before = image(renderer);
            let moved = glam::DMat4::from_cols_array(&Transform(turned).to_column_major_matrix())
                .transpose();
            let mut previews = |previews: &[(Vec<usize>, glam::DMat4)]| {
                renderer.set_previews(plain.tree(), &Selection::default(), previews);
                image(renderer)
            };
            let preview = previews(&[(vec![original], moved)]);
            // Several at once, which are the beam lattice and the boolean shape in it
            let split = previews(&[(vec![4], moved), (vec![5], moved)]);
            let other = glam::DMat4::from_translation(glam::DVec3::new(0.0, -20.0, 5.0));
            let apart = previews(&[(vec![4], moved), (vec![5], other)]);
            let swapped = previews(&[(vec![5], other), (vec![4], moved)]);
            renderer.clear_previews();
            assert!(image(renderer) == before, "the preview is still there");

            let differs = |one: &[u8], other: &[u8]| {
                let pairs = one.as_chunks::<4>().0.iter().zip(other.as_chunks::<4>().0);
                let is_other = |(a, b): &(&[u8; 4], &[u8; 4])| {
                    a.iter().zip(*b).any(|(a, b)| a.abs_diff(*b) > 6)
                };
                pairs.filter(is_other).count()
            };
            assert_eq!(differs(&preview, &split), 0);
            assert_eq!(differs(&apart, &swapped), 0);
            assert!(differs(&apart, &split) > 500);
            let count = differs(&before, &preview);
            assert!(count > 500, "{count} pixels show the preview");
            let count = differs(&expected, &preview);
            assert!(count < 30, "{count} pixels differ");
        }
    });
}
