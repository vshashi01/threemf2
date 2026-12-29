//! Shapes and models for the tests.

use glam::DVec3;
use threemf2::model::domain::beamlattice::{Ball, Balls, Beam, BeamLattice, Beams};
use threemf2::model::domain::build::{Build, Item};
use threemf2::model::domain::mesh::{Mesh, Triangle, Triangles, Vertex, Vertices};
use threemf2::model::domain::model::{Model, ThreemfExtensions};
use threemf2::model::domain::object::{Object, ObjectKind};
use threemf2::model::domain::resources::Resources;
use threemf2::model::domain::transform::Transform;
use threemf2::model::domain::types::{Double, OptionalResourceId, OptionalResourceIndex};

use crate::implicit::Bounds;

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
