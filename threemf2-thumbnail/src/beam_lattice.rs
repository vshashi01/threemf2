//! Beam lattices as an [`ImplicitSurface`], with the shape given by the Beam Lattice extension.

use std::collections::HashMap;

use glam::{Mat4, Vec2, Vec3};
use threemf2::model::domain::beamlattice::{BallMode, BeamLattice, CapMode};
use threemf2::model::domain::mesh::Mesh;
use threemf2::package::Error;

use crate::bbox::BoundingBox;
use crate::bvh::{Aabb, Bvh};
use crate::implicit::{Bounds, ImplicitSurface};
use crate::materials::{LatticePaint, LatticePalette};
use crate::rgba::Rgba;
use crate::scene::vertex_position;

/// The beams and balls of a beam lattice.
///
/// The value is the true distance to the nearest beam or ball. Inside, it is the depth in the beam
/// or ball that covers the point the most. The clipping of the lattice is not part of it, see
/// [`BeamLattice::clippingmode`].
#[derive(Debug, Clone)]
pub struct BeamLatticeSurface {
    shapes: Vec<Shape>,
    tree: Bvh,
    palette: Option<LatticePalette>,
    /// The color of each shape. Empty without a palette.
    paints: Vec<LatticePaint>,
}

#[derive(Debug, Clone, Copy)]
pub enum Shape {
    Ball {
        center: Vec3,
        radius: f32,
    },
    /// A beam with the same radius and round caps at both ends, by far the most common one.
    Capsule {
        start: Vec3,
        axis: Vec3,
        length: f32,
        radius: f32,
    },
    Beam(Beam),
}

#[derive(Debug, Clone, Copy)]
pub struct Beam {
    pub start: Vec3,
    /// Direction from the start to the end, normalized.
    pub axis: Vec3,
    pub length: f32,
    pub radii: [f32; 2],
    pub caps: [Cap; 2],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cap {
    Butt,
    Sphere,
    Hemisphere,
}

impl From<&CapMode> for Cap {
    fn from(mode: &CapMode) -> Self {
        match mode {
            CapMode::Butt => Self::Butt,
            CapMode::Sphere => Self::Sphere,
            CapMode::Hemisphere => Self::Hemisphere,
        }
    }
}

impl BeamLatticeSurface {
    /// Returns the beams and balls, which are the items of the [`Self::tree`].
    #[doc(hidden)]
    pub fn shapes(&self) -> &[Shape] {
        &self.shapes
    }

    #[doc(hidden)]
    pub fn tree(&self) -> &Bvh {
        &self.tree
    }

    /// Returns the palette and the properties of each of the shapes, if the lattice has colors.
    #[doc(hidden)]
    pub fn paints(&self) -> Option<(&LatticePalette, &[LatticePaint])> {
        Some((self.palette.as_ref()?, &self.paints))
    }

    /// Returns a box around the lattice, placed with `transform`. It is tighter than the box around
    /// the transformed [`bounds`](ImplicitSurface::bounds).
    #[doc(hidden)]
    pub fn bounding_box(&self, transform: &Mat4) -> BoundingBox {
        // How far a ball with a radius of 1 reaches along each axis
        let reach = Vec3::from_array([0, 1, 2].map(|i| transform.row(i).truncate().length()));
        let mut bounds = BoundingBox::default();
        let mut add = |center: Vec3, radius: f32| {
            let center = transform.transform_point3(center);
            bounds.expand_to_include(&(center - reach * radius));
            bounds.expand_to_include(&(center + reach * radius));
        };
        for shape in &self.shapes {
            match shape {
                Shape::Ball { center, radius } => add(*center, *radius),
                Shape::Capsule {
                    start,
                    axis,
                    length,
                    radius,
                } => {
                    add(*start, *radius);
                    add(*start + *axis * *length, *radius);
                }
                Shape::Beam(beam) => (0..2).for_each(|i| add(beam.end(i), beam.radii[i])),
            }
        }
        bounds
    }

    /// Creates the surface for the beam lattice of a mesh.
    ///
    /// Fails if the mesh has no beam lattice, or if the lattice refers to missing vertices or has
    /// radii that are missing, negative or not finite.
    pub fn new(mesh: &Mesh) -> Result<Self, Error> {
        Self::with_palette(mesh, None)
    }

    pub(crate) fn with_palette(
        mesh: &Mesh,
        palette: Option<LatticePalette>,
    ) -> Result<Self, Error> {
        let lattice = mesh
            .beamlattice
            .as_ref()
            .ok_or_else(|| Error::ThumbnailError("The mesh has no beam lattice".to_string()))?;

        let mut shapes = Vec::with_capacity(lattice.beams.beam.len());
        let mut paints = Vec::new();
        // Vertices at the ends of the beams, in the order of the beams
        let mut ends = Vec::new();
        let has_balls = !matches!(lattice.ballmode, None | Some(BallMode::None));

        for beam in &lattice.beams.beam {
            let start = finite(vertex_position(mesh, beam.v1)?)?;
            let end = finite(vertex_position(mesh, beam.v2)?)?;
            let r1 = beam.r1.as_ref().unwrap_or(&lattice.radius).value();
            let r2 = beam.r2.as_ref().map_or(r1, |r| r.value());
            let radii = [radius(r1)?, radius(r2)?];

            let length = distance(mesh, beam.v1, beam.v2);
            if length < lattice.minlength.value() || start == end {
                continue;
            }

            let cap = |cap: &Option<CapMode>| {
                cap.as_ref()
                    .or(lattice.cap.as_ref())
                    .map_or(Cap::Sphere, Cap::from)
            };
            shapes.push(Shape::beam(
                start,
                end,
                radii,
                [cap(&beam.cap1), cap(&beam.cap2)],
            ));
            paints.extend(palette.as_ref().map(|palette| palette.beam(beam)));
            if has_balls {
                ends.extend([beam.v1, beam.v2]);
            }
        }

        if has_balls {
            add_balls(
                mesh,
                lattice,
                ends,
                palette.as_ref(),
                &mut shapes,
                &mut paints,
            )?;
        }

        let boxes: Vec<Aabb> = shapes.iter().map(Shape::bounds).collect();
        let (tree, order) = Bvh::build(&boxes);
        let shapes = order.iter().map(|&i| shapes[i as usize]).collect();
        let paints = order
            .iter()
            .filter_map(|&i| paints.get(i as usize).copied())
            .collect();

        Ok(Self {
            shapes,
            tree,
            palette,
            paints,
        })
    }

    fn nearest(&self, p: Vec3) -> Option<(usize, f32)> {
        self.tree.nearest(p, |i| self.shapes[i].distance(p))
    }
}

impl ImplicitSurface for BeamLatticeSurface {
    fn value(&self, p: [f32; 3]) -> f32 {
        self.nearest(p.into())
            .map_or(f32::INFINITY, |(_, distance)| distance)
    }

    fn bounds(&self) -> Bounds {
        let Aabb { min, max } = self.tree.bounds();
        Bounds::new(min.to_array(), max.to_array())
    }

    fn gradient(&self, p: [f32; 3]) -> Option<[f32; 3]> {
        let p = p.into();
        let (nearest, _) = self.nearest(p)?;
        Some(self.shapes[nearest].normal(p).to_array())
    }

    fn max_slope(&self) -> Option<f32> {
        Some(1.0)
    }

    fn color(&self, p: [f32; 3]) -> Option<Rgba> {
        let palette = self.palette.as_ref()?;
        let p = p.into();
        let (nearest, _) = self.nearest(p)?;
        palette.color(self.paints[nearest], self.shapes[nearest].position(p))
    }
}

/// Adds the balls. Only the ends of beams have one, however many beams meet there.
fn add_balls(
    mesh: &Mesh,
    lattice: &BeamLattice,
    mut ends: Vec<u32>,
    palette: Option<&LatticePalette>,
    shapes: &mut Vec<Shape>,
    paints: &mut Vec<LatticePaint>,
) -> Result<(), Error> {
    ends.sort_unstable();
    ends.dedup();

    let default = lattice.ballradius.as_ref().map(|r| r.value());
    let missing = || Error::ThumbnailError("A ball of the beam lattice has no radius".to_string());

    let mut listed = HashMap::new();
    for ball in lattice.balls.iter().flat_map(|balls| &balls.ball) {
        vertex_position(mesh, ball.vindex)?;
        let r = ball.r.as_ref().map(|r| r.value()).or(default);
        listed.insert(ball.vindex, (radius(r.ok_or_else(missing)?)?, ball));
    }

    for vertex in ends {
        let (radius, ball) = match (listed.get(&vertex), &lattice.ballmode) {
            (Some(&(radius, ball)), _) => (radius, Some(ball)),
            (None, Some(BallMode::All)) => (radius(default.ok_or_else(missing)?)?, None),
            (None, _) => continue,
        };
        shapes.push(Shape::Ball {
            center: vertex_position(mesh, vertex)?,
            radius,
        });
        paints.extend(palette.map(|palette| palette.ball(ball)));
    }

    Ok(())
}

fn finite(position: Vec3) -> Result<Vec3, Error> {
    if !position.is_finite() {
        return Err(Error::ThumbnailError(format!(
            "A vertex of the beam lattice is not finite: {position}"
        )));
    }
    Ok(position)
}

fn radius(value: f64) -> Result<f32, Error> {
    let radius = value as f32;
    if !(radius.is_finite() && radius >= 0.0) {
        return Err(Error::ThumbnailError(format!(
            "The beam lattice has an invalid radius: {value}"
        )));
    }
    Ok(radius)
}

/// Returns the distance of two vertices as exactly as the mesh stores them.
fn distance(mesh: &Mesh, a: u32, b: u32) -> f64 {
    let [a, b] = [a, b].map(|i| {
        let v = &mesh.vertices.vertex[i as usize];
        glam::DVec3::new(v.x.value(), v.y.value(), v.z.value())
    });
    a.distance(b)
}

impl Shape {
    fn beam(start: Vec3, end: Vec3, radii: [f32; 2], caps: [Cap; 2]) -> Self {
        let length = start.distance(end);
        let axis = (end - start) / length;

        if radii[0] == radii[1] && !caps.contains(&Cap::Butt) {
            return Self::Capsule {
                start,
                axis,
                length,
                radius: radii[0],
            };
        }

        Self::Beam(Beam {
            start,
            axis,
            length,
            radii,
            caps,
        })
    }

    fn bounds(&self) -> Aabb {
        let around = |center: Vec3, extent: Vec3| Aabb {
            min: center - extent,
            max: center + extent,
        };
        match *self {
            Self::Ball { center, radius } => around(center, Vec3::splat(radius)),
            Self::Capsule {
                start,
                axis,
                length,
                radius,
            } => around(start, Vec3::splat(radius))
                .union(&around(start + axis * length, Vec3::splat(radius))),
            Self::Beam(beam) => {
                let [a, b] = [0, 1].map(|end| {
                    let radius = beam.radii[end];
                    let extent = match beam.caps[end] {
                        // The flat end is a disk
                        Cap::Butt => (Vec3::ONE - beam.axis * beam.axis)
                            .max(Vec3::ZERO)
                            .map(f32::sqrt),
                        Cap::Sphere | Cap::Hemisphere => Vec3::ONE,
                    };
                    around(beam.end(end), extent * radius)
                });
                a.union(&b)
            }
        }
    }

    fn distance(&self, p: Vec3) -> f32 {
        match *self {
            Self::Ball { center, radius } => p.distance(center) - radius,
            Self::Capsule {
                start,
                axis,
                length,
                radius,
            } => {
                let offset = p - start;
                offset.distance(axis * offset.dot(axis).clamp(0.0, length)) - radius
            }
            Self::Beam(beam) => beam.nearest_part(p).1,
        }
    }

    /// Returns where the nearest point on the axis of a beam is, from 0 at its start to 1 at its
    /// end.
    fn position(&self, p: Vec3) -> f32 {
        match *self {
            Self::Ball { .. } => 0.0,
            Self::Capsule {
                start,
                axis,
                length,
                ..
            }
            | Self::Beam(Beam {
                start,
                axis,
                length,
                ..
            }) => ((p - start).dot(axis) / length).clamp(0.0, 1.0),
        }
    }

    /// Returns the outward normal of the surface at a point on it.
    fn normal(&self, p: Vec3) -> Vec3 {
        match *self {
            Self::Ball { center, .. } => p - center,
            Self::Capsule {
                start,
                axis,
                length,
                ..
            } => {
                let offset = p - start;
                offset - axis * offset.dot(axis).clamp(0.0, length)
            }
            Self::Beam(beam) => beam.normal(p),
        }
    }
}

/// The parts of a beam that are joined to its whole shape.
#[derive(Debug, Clone, Copy)]
enum Part {
    /// The cone section between the ends.
    Frustum,
    /// The round cap of one end.
    Cap(usize),
}

impl Beam {
    fn end(&self, end: usize) -> Vec3 {
        self.start + self.axis * (self.length * end as f32)
    }

    /// Returns the position of a point along the axis, and the vector to it from the axis.
    fn project(&self, p: Vec3) -> (f32, Vec3) {
        let offset = p - self.start;
        let along = offset.dot(self.axis);
        (along, offset - self.axis * along)
    }

    /// Returns the outward normal of the slanted side, along and away from the axis.
    fn side_normal(&self) -> Vec2 {
        Vec2::new(self.radii[0] - self.radii[1], self.length).normalize()
    }

    /// Returns the distances to the planes of both ends and to the cone of the side. All are
    /// negative inside the cone section.
    fn frustum_planes(&self, q: Vec2) -> [f32; 3] {
        let side = self.side_normal().dot(q - Vec2::new(0.0, self.radii[0]));
        [-q.x, q.x - self.length, side]
    }

    /// Distance to the cone section, for a point given along and away from the axis.
    fn frustum_distance(&self, q: Vec2) -> f32 {
        let [start, end, side] = self.frustum_planes(q);
        let inside = start.max(end).max(side);
        if inside <= 0.0 {
            return inside;
        }

        let [r1, r2] = self.radii;
        let to_start = Vec2::new(q.x, (q.y - r1).max(0.0)).length_squared();
        let to_end = Vec2::new(q.x - self.length, (q.y - r2).max(0.0)).length_squared();
        let slope = Vec2::new(self.length, r2 - r1);
        let offset = q - Vec2::new(0.0, r1);
        let nearest = (offset.dot(slope) / slope.length_squared()).clamp(0.0, 1.0);
        let to_side = offset.distance_squared(slope * nearest);
        to_start.min(to_end).min(to_side).sqrt()
    }

    /// Distance to the round cap of an end, infinite if the end is flat.
    fn cap_distance(&self, end: usize, q: Vec2) -> f32 {
        let radius = self.radii[end];
        // How far the point is beyond the end
        let beyond = if end == 0 { -q.x } else { q.x - self.length };
        let to_sphere = Vec2::new(beyond, q.y).length() - radius;
        match self.caps[end] {
            Cap::Butt => f32::INFINITY,
            Cap::Sphere => to_sphere,
            Cap::Hemisphere if beyond >= 0.0 => to_sphere.max(-beyond),
            // Behind the flat side of the half sphere
            Cap::Hemisphere => Vec2::new(beyond, (q.y - radius).max(0.0)).length(),
        }
    }

    fn nearest_part(&self, p: Vec3) -> (Part, f32) {
        let (along, away) = self.project(p);
        let q = Vec2::new(along, away.length());

        let mut nearest = (Part::Frustum, self.frustum_distance(q));
        for end in 0..2 {
            let distance = self.cap_distance(end, q);
            if distance < nearest.1 {
                nearest = (Part::Cap(end), distance);
            }
        }
        nearest
    }

    fn normal(&self, p: Vec3) -> Vec3 {
        if let (Part::Cap(end), _) = self.nearest_part(p) {
            return p - self.end(end);
        }

        let (along, away) = self.project(p);
        let [start, end, side] = self.frustum_planes(Vec2::new(along, away.length()));
        if start > end && start > side {
            -self.axis
        } else if end > side {
            self.axis
        } else {
            let normal = self.side_normal();
            self.axis * normal.x + away.normalize_or_zero() * normal.y
        }
    }
}

#[cfg(test)]
mod tests {
    use glam::DVec3;
    use pretty_assertions::assert_eq;
    use threemf2::model::builder::{BeamBuilder, BeamLatticeBuilder};

    use super::*;
    use crate::test_util::{Polyhedron, Random, grid_mesh, lattice_mesh};

    /// A sphere or a beam in the words of the specification, to compare with.
    enum Expected {
        Ball(DVec3, f64),
        Beam([DVec3; 2], [f64; 2], [CapMode; 2]),
    }

    impl Expected {
        fn contains(&self, p: DVec3) -> bool {
            match self {
                Self::Ball(center, radius) => p.distance(*center) < *radius,
                Self::Beam([a, b], radii, caps) => {
                    let t = (p - a).dot(b - a) / a.distance_squared(*b);
                    let away = p.distance(a.lerp(*b, t));
                    let radius = radii[0] + (radii[1] - radii[0]) * t;
                    let in_frustum = (0.0..=1.0).contains(&t) && away < radius;
                    let in_cap = |end: usize| {
                        let center = [a, b][end];
                        let in_sphere = p.distance(*center) < radii[end];
                        let outer = if end == 0 { t <= 0.0 } else { t >= 1.0 };
                        match caps[end] {
                            CapMode::Butt => false,
                            CapMode::Sphere => in_sphere,
                            CapMode::Hemisphere => in_sphere && outer,
                        }
                    };
                    in_frustum || in_cap(0) || in_cap(1)
                }
            }
        }
    }

    /// Checks that the value is the true distance to the expected shape.
    fn check(mesh: &Mesh, expected: &[Expected]) {
        let surface = BeamLatticeSurface::new(mesh).unwrap();
        let bounds = surface.bounds();
        let contains = |p: DVec3| expected.iter().any(|e| e.contains(p));
        let value = |p: DVec3| surface.value(p.as_vec3().to_array()) as f64;
        let mut random = Random::new();
        let mut counts = [0; 2];

        for _ in 0..6000 {
            let p = random.point(&bounds, 1.0);
            let distance = value(p);
            if distance.abs() < 1e-4 {
                continue;
            }
            assert_eq!(distance < 0.0, contains(p), "{p}: {distance}");
            counts[(distance < 0.0) as usize] += 1;

            // No other side of the surface is nearer than the distance
            let direction = random.point(&Bounds::new([-1.0; 3], [1.0; 3]), 0.0);
            let nearby = p + direction.normalize_or_zero() * (distance.abs() - 1e-4);
            assert_eq!(contains(nearby), contains(p), "{p}: {distance}");

            // Outside, the surface is really that near, in the direction of the gradient
            if distance > 0.0 {
                let h = 1e-2;
                let gradient = DVec3::from_array(
                    DVec3::AXES.map(|axis| value(p + axis * h) - value(p - axis * h)),
                ) / (2.0 * h);
                if (gradient.length() - 1.0).abs() < 1e-3 {
                    let on_surface = p - gradient.normalize() * distance;
                    // The estimated direction is up to 0.05 off
                    let tolerance = 0.06 * distance + 1e-3;
                    assert!(value(on_surface).abs() < tolerance, "{p}: {distance}");
                }
            }
        }
        assert!(counts[0] > 300 && counts[1] > 60, "{counts:?}");
    }

    const A: [f64; 3] = [1.0, 2.0, 3.0];
    const B: [f64; 3] = [5.0, -1.0, 6.0];
    const C: [f64; 3] = [-3.0, 0.0, 8.0];

    fn points() -> [DVec3; 3] {
        [A, B, C].map(DVec3::from_array)
    }

    /// Sets both radii of a beam.
    fn radii(r1: f64, r2: f64) -> impl Fn(BeamBuilder) -> BeamBuilder {
        move |beam| beam.radius_1(r1).radius_2(r2)
    }

    #[test]
    fn test_every_pair_of_caps() {
        let [a, b, _] = points();
        let caps = [CapMode::Butt, CapMode::Sphere, CapMode::Hemisphere];
        for cap1 in &caps {
            for cap2 in &caps {
                // The last one is so wide that one cap covers the other end
                for (r1, r2) in [(1.0, 1.0), (0.5, 1.5), (1.5, 0.0), (0.4, 7.0)] {
                    let tapered = |lattice: &mut BeamLatticeBuilder| {
                        lattice.radius(9.0).add_beam_advanced(0, 1, |beam| {
                            radii(r1, r2)(beam).cap_1(cap1.clone()).cap_2(cap2.clone())
                        });
                    };
                    check(
                        &lattice_mesh(&[A, B], tapered),
                        &[Expected::Beam(
                            [a, b],
                            [r1, r2],
                            [cap1.clone(), cap2.clone()],
                        )],
                    );
                }
            }
        }
    }

    #[test]
    fn test_radius_and_cap_fallbacks() {
        let [a, b, c] = points();
        let sphere = || [CapMode::Sphere, CapMode::Sphere];

        // r2 falls back to r1, r1 to the radius of the lattice, and the cap to a sphere
        let mesh = lattice_mesh(&[A, B, C], |lattice| {
            lattice
                .radius(1.0)
                .add_beam_advanced(0, 1, |beam| beam.radius_1(0.5))
                .add_beam_advanced(1, 2, |beam| beam.radius_2(0.25))
                .add_beam(2, 0);
        });
        check(
            &mesh,
            &[
                Expected::Beam([a, b], [0.5, 0.5], sphere()),
                Expected::Beam([b, c], [1.0, 0.25], sphere()),
                Expected::Beam([c, a], [1.0, 1.0], sphere()),
            ],
        );

        // Each cap falls back to the cap of the lattice
        let mesh = lattice_mesh(&[A, B], |lattice| {
            lattice
                .cap(CapMode::Butt)
                .add_beam_advanced(0, 1, |beam| radii(1.5, 0.5)(beam).cap_2(CapMode::Sphere));
        });
        check(
            &mesh,
            &[Expected::Beam(
                [a, b],
                [1.5, 0.5],
                [CapMode::Butt, CapMode::Sphere],
            )],
        );
    }

    #[test]
    fn test_ball_modes() {
        let [a, b, c] = points();
        let beams = || {
            [(a, b), (b, c)].map(|(start, end)| {
                Expected::Beam([start, end], [0.5; 2], [CapMode::Sphere, CapMode::Sphere])
            })
        };
        let mesh = |mode: Option<BallMode>| {
            // The last vertex is not the end of a beam and never gets a ball
            lattice_mesh(&[A, B, C, [9.0, 9.0, 9.0]], |lattice| {
                lattice
                    .radius(0.5)
                    .add_beams(&[(0, 1), (1, 2)])
                    .ballradius(1.0)
                    .add_ball_advanced(1, |ball| ball.radius(2.0))
                    .add_ball(2)
                    .add_ball_advanced(3, |ball| ball.radius(3.0));
                if let Some(mode) = mode {
                    lattice.ballmode(mode);
                }
            })
        };

        for mode in [None, Some(BallMode::None)] {
            check(&mesh(mode), &beams());
        }

        let mut expected = Vec::from(beams());
        expected.extend([Expected::Ball(b, 2.0), Expected::Ball(c, 1.0)]);
        check(&mesh(Some(BallMode::Mixed)), &expected);

        expected.push(Expected::Ball(a, 1.0));
        check(&mesh(Some(BallMode::All)), &expected);
    }

    #[test]
    fn test_short_beams_are_left_out() {
        let mesh = lattice_mesh(&[[0.0; 3], [2.9, 0.0, 0.0], [2.9, 3.0, 0.0]], |lattice| {
            lattice
                .radius(0.5)
                .minlength(3.0)
                .add_beams(&[(0, 1), (1, 2), (2, 2)]);
        });
        check(
            &mesh,
            &[Expected::Beam(
                [DVec3::new(2.9, 0.0, 0.0), DVec3::new(2.9, 3.0, 0.0)],
                [0.5; 2],
                [CapMode::Sphere, CapMode::Sphere],
            )],
        );
    }

    /// The tree finds the same distance as looking at every beam.
    #[test]
    fn test_tree_finds_the_nearest_beam() {
        let surface = BeamLatticeSurface::new(&grid_mesh(6, 1.5)).unwrap();
        assert_eq!(surface.shapes.len(), 540);
        let mut random = Random::new();
        for _ in 0..5000 {
            let p = random.point(&surface.bounds(), 20.0).as_vec3();
            let expected = surface
                .shapes
                .iter()
                .map(|shape| shape.distance(p))
                .fold(f32::INFINITY, f32::min);
            assert_eq!(surface.value(p.to_array()), expected);
        }
    }

    /// The normal is the direction in which the distance grows.
    #[test]
    fn test_gradient() {
        let mesh = lattice_mesh(&[A, B], |lattice| {
            lattice.add_beam_advanced(0, 1, |beam| {
                radii(1.5, 0.5)(beam)
                    .cap_1(CapMode::Butt)
                    .cap_2(CapMode::Hemisphere)
            });
        });
        let surface = BeamLatticeSurface::new(&mesh).unwrap();
        let mut random = Random::new();
        let mut checked = 0;
        while checked < 1000 {
            let p = random.point(&surface.bounds(), 0.5).as_vec3();
            let value = |p: Vec3| surface.value(p.to_array());
            let h = 1e-2;
            let gradient = Vec3::from_array(
                Vec3::AXES.map(|axis| (value(p + axis * h) - value(p - axis * h)) / (2.0 * h)),
            );
            // Near an edge, the direction changes too quickly to compare
            if value(p) <= 0.0 || (gradient.length() - 1.0).abs() > 1e-3 {
                continue;
            }
            let on_surface = p - gradient * value(p);
            let normal = Vec3::from(surface.gradient(on_surface.to_array()).unwrap()).normalize();
            let away_from_edge = value(on_surface + normal * 0.1) > 0.099
                && value(on_surface - normal * 0.1) < -0.09
                && value(p) > 0.05;
            if away_from_edge && value(on_surface + gradient * 0.1) > 0.0999 {
                let edge = surface.shapes[0]
                    .normal(on_surface - gradient * 0.02)
                    .normalize();
                if edge.dot(normal) > 0.999 {
                    assert!(normal.dot(gradient) > 0.99, "{p}: {normal} and {gradient}");
                    checked += 1;
                }
            }
        }
    }

    #[test]
    fn test_invalid_lattices_are_errors() {
        let error = |mesh: &Mesh| match BeamLatticeSurface::new(mesh) {
            Err(Error::ThumbnailError(message)) => message,
            other => panic!("{other:?}"),
        };

        assert!(error(&Polyhedron::new(&[A], &[]).mesh()).contains("no beam lattice"));

        let build = |configure: fn(&mut BeamLatticeBuilder)| {
            error(&lattice_mesh(&[A, B], |lattice| {
                configure(lattice.radius(1.0));
            }))
        };
        let missing_vertex = build(|lattice| {
            lattice.add_beam(0, 2);
        });
        assert!(missing_vertex.contains("out of range"));
        let negative = build(|lattice| {
            lattice.add_beam_advanced(0, 1, |beam| beam.radius_1(-1.0));
        });
        assert!(negative.contains("invalid radius"));
        let undefined = build(|lattice| {
            lattice.radius(f64::NAN).add_beam(0, 1);
        });
        assert!(undefined.contains("invalid radius"));
        let no_radius = build(|lattice| {
            lattice.ballmode(BallMode::All).add_beam(0, 1);
        });
        assert!(no_radius.contains("no radius"));
        let missing_center = build(|lattice| {
            lattice
                .ballmode(BallMode::All)
                .add_beam(0, 1)
                .add_ball_advanced(7, |ball| ball.radius(1.0));
        });
        assert!(missing_center.contains("out of range"));
    }
}
