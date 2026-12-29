//! Shapes and models for the tests.

use glam::DVec3;
use threemf2::model::builder::{BeamLatticeBuilder, MeshBuilder, ModelBuilder, ObjectId};
use threemf2::model::domain::boolean::BooleanOperation;
use threemf2::model::domain::mesh::Mesh;
use threemf2::model::domain::model::Model;
use threemf2::model::domain::model::Unit;
use threemf2::model::domain::object::ObjectKind;
use threemf2::model::domain::transform::Transform;

use crate::camera::OrthographicCamera;
use crate::euc::buffer::Buffer2d;
use crate::euc::texture::Texture;
use crate::implicit::Bounds;
use crate::lighting::Lighting;
use crate::ray::View;
use crate::scene::Scene;
use crate::{ThumbnailConfig, ThumbnailGenerator};

/// The corners and triangles of a surface, to build meshes from and to compare them with.
#[derive(Debug, Clone, PartialEq)]
pub struct Polyhedron {
    pub vertices: Vec<[f64; 3]>,
    pub triangles: Vec<[usize; 3]>,
}

impl Polyhedron {
    pub fn new(vertices: &[[f64; 3]], triangles: &[[usize; 3]]) -> Self {
        Self {
            vertices: vertices.to_vec(),
            triangles: triangles.to_vec(),
        }
    }

    pub fn add_to(&self, mesh: &mut MeshBuilder) {
        mesh.add_vertices(&self.vertices)
            .add_triangles(&self.triangles);
    }

    pub fn mesh(&self) -> Mesh {
        build_mesh(|mesh| self.add_to(mesh))
    }
}

/// Starts a model whose objects are placed by [`build_model`] or [`build_placed`].
pub fn root_model() -> ModelBuilder {
    ModelBuilder::new(Unit::Millimeter, true)
}

/// Finishes a model that builds the given objects.
pub fn build_model(mut model: ModelBuilder, items: &[ObjectId]) -> Model {
    model.add_build(None).unwrap();
    for item in items {
        model.add_build_item(*item).unwrap();
    }
    model.build().unwrap()
}

/// Finishes a model that builds one object, placed with a transform.
pub fn build_placed(
    mut model: ModelBuilder,
    object: ObjectId,
    transform: Option<&Transform>,
) -> Model {
    model.add_build(None).unwrap();
    model
        .add_build_item_advanced(object, |item| {
            if let Some(transform) = transform {
                item.transform(&transform.to_column_major_matrix());
            }
            Ok(())
        })
        .unwrap();
    model.build().unwrap()
}

/// Adds a mesh object.
pub fn add_mesh(model: &mut ModelBuilder, build: impl FnOnce(&mut MeshBuilder)) -> ObjectId {
    model
        .add_mesh_object(|object| {
            build(object);
            Ok(())
        })
        .unwrap()
}

/// Builds a mesh on its own, without a model around it.
pub fn build_mesh(build: impl FnOnce(&mut MeshBuilder)) -> Mesh {
    let mut model = ModelBuilder::new(Unit::Millimeter, false);
    add_mesh(&mut model, build);
    match model.build().unwrap().resources.object.remove(0).kind {
        Some(ObjectKind::Mesh(mesh)) => mesh,
        _ => unreachable!(),
    }
}

pub fn cuboid(min: [f64; 3], max: [f64; 3]) -> Polyhedron {
    let vertices: [[f64; 3]; 8] = std::array::from_fn(|corner| {
        std::array::from_fn(|i| if corner >> i & 1 == 0 { min[i] } else { max[i] })
    });
    Polyhedron::new(
        &vertices,
        &[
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
        ],
    )
}

/// A closed sphere of triangles, with its corners on the sphere.
pub fn sphere(center: [f64; 3], radius: f64, rings: usize) -> Polyhedron {
    use std::f64::consts::PI;

    let segments = rings * 2;
    let point = |theta: f64, phi: f64| {
        [
            center[0] + radius * theta.sin() * phi.cos(),
            center[1] + radius * theta.sin() * phi.sin(),
            center[2] + radius * theta.cos(),
        ]
    };

    let mut vertices = vec![point(0.0, 0.0), point(PI, 0.0)];
    for ring in 1..rings {
        for segment in 0..segments {
            vertices.push(point(
                PI * ring as f64 / rings as f64,
                2.0 * PI * segment as f64 / segments as f64,
            ));
        }
    }

    let index = |ring: usize, segment: usize| 2 + (ring - 1) * segments + segment % segments;
    let mut triangles = Vec::new();
    for s in 0..segments {
        triangles.push([0, index(1, s), index(1, s + 1)]);
        triangles.push([1, index(rings - 1, s + 1), index(rings - 1, s)]);
        for r in 1..rings - 1 {
            triangles.push([index(r, s), index(r + 1, s), index(r + 1, s + 1)]);
            triangles.push([index(r, s), index(r + 1, s + 1), index(r, s + 1)]);
        }
    }
    Polyhedron {
        vertices,
        triangles,
    }
}

pub fn translation(x: f64, y: f64, z: f64) -> Transform {
    Transform([1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, x, y, z])
}

/// Mirrors, stretches and skews.
pub fn distortion() -> Transform {
    Transform([
        -2.0, 0.3, 0.0, 0.2, 0.7, 0.1, 0.0, -0.4, 1.3, 3.0, -2.0, 5.0,
    ])
}

/// A mesh without triangles, only with a beam lattice.
pub fn lattice_mesh(vertices: &[[f64; 3]], build: impl FnOnce(&mut BeamLatticeBuilder)) -> Mesh {
    build_mesh(|mesh| {
        mesh.add_vertices(vertices).add_beam_lattice(build);
    })
}

/// The nodes and beams of a cubic grid with `n` nodes in each direction, 10 apart, from the origin.
pub fn grid(n: u32) -> (Vec<[f64; 3]>, Vec<(u32, u32)>) {
    let index = |x, y, z| x + n * (y + n * z);
    let mut vertices = Vec::new();
    let mut beams = Vec::new();
    for z in 0..n {
        for y in 0..n {
            for x in 0..n {
                vertices.push([x, y, z].map(|e| e as f64 * 10.0));
                let start = index(x, y, z);
                if x + 1 < n {
                    beams.push((start, index(x + 1, y, z)));
                }
                if y + 1 < n {
                    beams.push((start, index(x, y + 1, z)));
                }
                if z + 1 < n {
                    beams.push((start, index(x, y, z + 1)));
                }
            }
        }
    }
    (vertices, beams)
}

/// Adds the beam lattice of a [`grid`] to a mesh without vertices.
pub fn add_grid(mesh: &mut MeshBuilder, n: u32, radius: f64) {
    let (vertices, beams) = grid(n);
    mesh.add_vertices(&vertices).add_beam_lattice(|lattice| {
        lattice.radius(radius).add_beams(&beams);
    });
}

/// A mesh without triangles, only with the beam lattice of a [`grid`].
pub fn grid_mesh(n: u32, radius: f64) -> Mesh {
    build_mesh(|mesh| add_grid(mesh, n, radius))
}

/// Repeatable random numbers.
pub struct Random(u64);

impl Random {
    pub fn new() -> Self {
        Self(0x9E37_79B9_7F4A_7C15)
    }

    /// Returns a number from `min` to `max`.
    pub fn next(&mut self, min: f64, max: f64) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        min + (max - min) * (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }

    /// Returns a point in the box, made larger by `margin`.
    pub fn point(&mut self, bounds: &Bounds, margin: f64) -> DVec3 {
        DVec3::from_array(std::array::from_fn(|i| {
            self.next(bounds.min[i] as f64 - margin, bounds.max[i] as f64 + margin)
        }))
    }
}

/// Joins surfaces into one.
pub fn joined(parts: &[Polyhedron]) -> Polyhedron {
    let mut result = Polyhedron::new(&[], &[]);
    for part in parts {
        let offset = result.vertices.len();
        result.vertices.extend(&part.vertices);
        let triangles = part.triangles.iter();
        result
            .triangles
            .extend(triangles.map(|triangle| triangle.map(|corner| corner + offset)));
    }
    result
}

/// Turns the surface inside out, for example to make it a cavity of another one.
pub fn inverted(mut surface: Polyhedron) -> Polyhedron {
    for triangle in &mut surface.triangles {
        triangle.swap(0, 1);
    }
    surface
}

/// Returns true if the surface winds around the point a positive number of times, from the solid
/// angles of all triangles.
pub fn winds_around(surface: &Polyhedron, p: DVec3) -> bool {
    let corner = |i: usize| DVec3::from_array(surface.vertices[i]) - p;
    // A plane between the point and all corners rules most points out quickly
    let (min, max) = (0..surface.vertices.len()).map(corner).fold(
        (DVec3::INFINITY, DVec3::NEG_INFINITY),
        |(min, max), corner| (min.min(corner), max.max(corner)),
    );
    if min.max_element() > 0.0 || max.min_element() < 0.0 {
        return false;
    }

    let angle: f64 = surface
        .triangles
        .iter()
        .map(|triangle| {
            let [a, b, c] = triangle.map(corner);
            let (la, lb, lc) = (a.length(), b.length(), c.length());
            let y = a.dot(b.cross(c));
            let x = la * lb * lc + a.dot(b) * lc + b.dot(c) * la + c.dot(a) * lb;
            2.0 * y.atan2(x)
        })
        .sum();
    angle > std::f64::consts::TAU
}

/// The camera that the generator uses for the scene.
pub fn view(config: &ThumbnailConfig, scene: &Scene) -> View {
    let bbox = ThumbnailGenerator::new(*config)
        .calculate_bounding_box(scene)
        .unwrap();
    let mut camera = OrthographicCamera::looking_at(bbox.center())
        .with_angles(config.yaw_angle, config.pitch_angle)
        .with_zoom_factor(config.zoom_factor)
        .with_aspect_ratio(config.camera_aspect_ratio());
    camera.fit_to_bounds(bbox.delta(), config.padding);
    let lighting = Lighting {
        light_dir: glam::Vec3::X,
        camera_pos: glam::Vec3::ZERO,
    };
    let size = [config.width as usize, config.height as usize];
    View::new(&camera.view_projection_matrix(), lighting, size)
}

/// Compares a rendered depth buffer with an inside test, given in the coordinates of an object
/// placed with `transform`. Returns the number of pixels that show the object.
pub fn check_depth(
    config: &ThumbnailConfig,
    scene: &Scene,
    transform: &glam::Mat4,
    depth: &Buffer2d<f32>,
    contains: impl Fn(DVec3) -> bool,
) -> usize {
    const SAMPLES: usize = 250;
    let view = view(config, scene);
    let local = view.local(transform).unwrap();
    let mut hits = 0;

    for y in (0..config.height as usize).step_by(7) {
        for x in (0..config.width as usize).step_by(7) {
            let ray = view.ray(&local, x, y);
            let hit = depth.read([x, y]) as f64;
            // Nothing is inside ahead of the hit, or anywhere without one
            for i in 0..SAMPLES {
                let sample = i as f64 / SAMPLES as f64;
                if sample > hit - 1e-5 {
                    break;
                }
                assert!(!contains(ray.at(sample)), "{x}, {y}: missed at {sample}");
            }
            if hit < 1.0 {
                assert!(
                    [1e-6, 1e-5, 5e-5].iter().any(|d| contains(ray.at(hit + d))),
                    "{x}, {y}: nothing at {hit}"
                );
                hits += 1;
            }
        }
    }
    hits
}

/// Adds a boolean shape of the object `base` with the operands, each with its transform.
pub fn add_boolean(
    model: &mut ModelBuilder,
    base: ObjectId,
    operation: BooleanOperation,
    operands: &[(ObjectId, Option<Transform>)],
) -> ObjectId {
    model
        .add_booleanshape_object(|shape| {
            shape.base_object(base, operation);
            for (operand, transform) in operands {
                shape.add_boolean_advanced(*operand, |operand| {
                    if let Some(transform) = transform {
                        operand.transform(&transform.to_column_major_matrix());
                    }
                    Ok(())
                })?;
            }
            Ok(())
        })
        .unwrap()
}
