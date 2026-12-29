//! Shapes and models for the tests.

use glam::DVec3;
use threemf2::model::domain::beamlattice::{Ball, Balls, Beam, BeamLattice, Beams};
use threemf2::model::domain::boolean::{Boolean, BooleanOperation, BooleanShape};
use threemf2::model::domain::build::{Build, Item};
use threemf2::model::domain::mesh::{Mesh, Triangle, Triangles, Vertex, Vertices};
use threemf2::model::domain::model::{Model, ThreemfExtensions};
use threemf2::model::domain::object::{Object, ObjectKind};
use threemf2::model::domain::resources::Resources;
use threemf2::model::domain::transform::Transform;
use threemf2::model::domain::types::{Double, OptionalResourceId, OptionalResourceIndex};

use crate::camera::OrthographicCamera;
use crate::euc::buffer::Buffer2d;
use crate::euc::texture::Texture;
use crate::implicit::Bounds;
use crate::lighting::Lighting;
use crate::ray::View;
use crate::scene::Scene;
use crate::{ThumbnailConfig, ThumbnailGenerator};

pub fn mesh(vertices: &[[f64; 3]], triangles: &[[u32; 3]]) -> Mesh {
    Mesh {
        vertices: Vertices {
            vertex: vertices
                .iter()
                .map(|&[x, y, z]| Vertex::new(x, y, z))
                .collect(),
            any_extensions: Default::default(),
            vertex_any_extensions: Default::default(),
        },
        triangles: Triangles {
            triangle: triangles
                .iter()
                .map(|&[v1, v2, v3]| Triangle {
                    v1,
                    v2,
                    v3,
                    p1: OptionalResourceIndex::none(),
                    p2: OptionalResourceIndex::none(),
                    p3: OptionalResourceIndex::none(),
                    pid: OptionalResourceId::none(),
                })
                .collect(),
            any_extensions: Default::default(),
            triangle_any_extensions: Default::default(),
        },
        trianglesets: None,
        beamlattice: None,
        any_extensions: Default::default(),
    }
}

pub fn box_mesh(min: [f64; 3], max: [f64; 3]) -> Mesh {
    let vertices: [[f64; 3]; 8] = std::array::from_fn(|corner| {
        std::array::from_fn(|i| if corner >> i & 1 == 0 { min[i] } else { max[i] })
    });
    mesh(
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
pub fn sphere_mesh(center: [f64; 3], radius: f64, rings: u32) -> Mesh {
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

    let index = |ring: u32, segment: u32| 2 + (ring - 1) * segments + segment % segments;
    let mut triangles = Vec::new();
    for s in 0..segments {
        triangles.push([0, index(1, s), index(1, s + 1)]);
        triangles.push([1, index(rings - 1, s + 1), index(rings - 1, s)]);
        for r in 1..rings - 1 {
            triangles.push([index(r, s), index(r + 1, s), index(r + 1, s + 1)]);
            triangles.push([index(r, s), index(r + 1, s + 1), index(r, s + 1)]);
        }
    }
    mesh(&vertices, &triangles)
}

pub fn object(id: u32, kind: ObjectKind) -> Object {
    Object {
        id,
        kind: Some(kind),
        name: None,
        pid: OptionalResourceId::none(),
        pindex: OptionalResourceIndex::none(),
        thumbnail: None,
        partnumber: None,
        uuid: None,
        objecttype: None,
        meshresolution: None,
        slicestackid: OptionalResourceId::none(),
        slicepath: None,
        any_extensions: Default::default(),
        metadatagroup: Default::default(),
    }
}

/// A model that builds the objects with the given ids.
pub fn model(objects: Vec<Object>, build: &[u32]) -> Model {
    Model {
        lang: None,
        unit: None,
        metadata: vec![],
        resources: Resources {
            object: objects,
            basematerials: vec![],
            slicestack: vec![],
            colorgroup: vec![],
            compositematerials: vec![],
            texture2dgroup: vec![],
            multiproperties: vec![],
            texture2d: vec![],
            disp2dgroup: vec![],
            toolpathresource: Default::default(),
            normvectorgroup: vec![],
            displacement2d: vec![],
            any_extensions: Default::default(),
        },
        build: Build {
            uuid: None,
            toolpathid: Default::default(),
            item: build
                .iter()
                .map(|&objectid| Item {
                    objectid,
                    ..Default::default()
                })
                .collect(),
            any_extensions: Default::default(),
        },
        requiredextensions: ThreemfExtensions::default(),
        recommendedextensions: ThreemfExtensions::default(),
        any_extensions: Default::default(),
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

pub fn beam(v1: u32, v2: u32) -> Beam {
    Beam {
        v1,
        v2,
        r1: None,
        r2: None,
        p1: OptionalResourceIndex::none(),
        p2: OptionalResourceIndex::none(),
        pid: OptionalResourceId::none(),
        cap1: None,
        cap2: None,
    }
}

pub fn ball(vindex: u32, r: Option<f64>) -> Ball {
    Ball {
        vindex,
        r: r.map(Double::new),
        p: OptionalResourceIndex::none(),
        pid: OptionalResourceId::none(),
    }
}

pub fn lattice(radius: f64, beams: Vec<Beam>) -> BeamLattice {
    BeamLattice {
        minlength: Double::new(0.001),
        radius: Double::new(radius),
        ballmode: None,
        ballradius: None,
        clippingmode: None,
        clippingmesh: OptionalResourceId::none(),
        representationmesh: OptionalResourceId::none(),
        pid: OptionalResourceId::none(),
        pindex: OptionalResourceIndex::none(),
        cap: None,
        beams: Beams {
            beam: beams,
            any_extensions: Default::default(),
            beam_any_extensions: Default::default(),
        },
        balls: None,
        beamsets: None,
        any_extensions: Default::default(),
    }
}

pub fn balls(balls: Vec<Ball>) -> Option<Balls> {
    Some(Balls {
        ball: balls,
        any_extensions: Default::default(),
        ball_any_extensions: Default::default(),
    })
}

/// A mesh without triangles, only with a beam lattice.
pub fn lattice_mesh(vertices: &[[f64; 3]], lattice: BeamLattice) -> Mesh {
    Mesh {
        beamlattice: Some(lattice),
        ..mesh(vertices, &[])
    }
}

/// A cubic grid of beams between `n` nodes in each direction, 10 apart, from the origin.
pub fn grid(n: u32, radius: f64) -> Mesh {
    let index = |x, y, z| x + n * (y + n * z);
    let mut vertices = Vec::new();
    let mut beams = Vec::new();
    for z in 0..n {
        for y in 0..n {
            for x in 0..n {
                vertices.push([x, y, z].map(|e| e as f64 * 10.0));
                let start = index(x, y, z);
                if x + 1 < n {
                    beams.push(beam(start, index(x + 1, y, z)));
                }
                if y + 1 < n {
                    beams.push(beam(start, index(x, y + 1, z)));
                }
                if z + 1 < n {
                    beams.push(beam(start, index(x, y, z + 1)));
                }
            }
        }
    }
    lattice_mesh(&vertices, lattice(radius, beams))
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

/// Joins meshes into one.
pub fn joined(meshes: &[Mesh]) -> Mesh {
    let mut result = mesh(&[], &[]);
    for mesh in meshes {
        let offset = result.vertices.vertex.len() as u32;
        result.vertices.vertex.extend(mesh.vertices.vertex.clone());
        for triangle in &mesh.triangles.triangle {
            result.triangles.triangle.push(Triangle {
                v1: triangle.v1 + offset,
                v2: triangle.v2 + offset,
                v3: triangle.v3 + offset,
                ..triangle.clone()
            });
        }
    }
    result
}

/// Turns the mesh inside out, for example to make it a cavity of another one.
pub fn inverted(mut mesh: Mesh) -> Mesh {
    for triangle in &mut mesh.triangles.triangle {
        std::mem::swap(&mut triangle.v1, &mut triangle.v2);
    }
    mesh
}

/// Returns true if the mesh winds around the point a positive number of times, from the solid
/// angles of all triangles.
pub fn winds_around(mesh: &Mesh, p: DVec3) -> bool {
    let corner = |i: u32| {
        let v = &mesh.vertices.vertex[i as usize];
        DVec3::new(v.x.value(), v.y.value(), v.z.value()) - p
    };
    // A plane between the point and all corners rules most points out quickly
    let count = mesh.vertices.vertex.len() as u32;
    let (min, max) = (0..count).map(corner).fold(
        (DVec3::INFINITY, DVec3::NEG_INFINITY),
        |(min, max), corner| (min.min(corner), max.max(corner)),
    );
    if min.max_element() > 0.0 || max.min_element() < 0.0 {
        return false;
    }

    let angle: f64 = mesh
        .triangles
        .triangle
        .iter()
        .map(|t| {
            let (a, b, c) = (corner(t.v1), corner(t.v2), corner(t.v3));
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

/// A boolean shape of the object `base` with the operands, each with its transform.
pub fn boolean_shape(
    base: u32,
    operation: BooleanOperation,
    operands: &[(u32, Option<Transform>)],
) -> BooleanShape {
    BooleanShape {
        objectid: base,
        operation,
        transform: None,
        path: None,
        booleans: operands
            .iter()
            .map(|(objectid, transform)| Boolean {
                objectid: *objectid,
                transform: transform.clone(),
                path: None,
                any_extensions: Default::default(),
            })
            .collect(),
        any_extensions: Default::default(),
    }
}
