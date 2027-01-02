//! The solid inside a closed mesh: where rays enter and leave it, and how far away it is.

use std::ops::Range;
use std::sync::Arc;

use glam::{DMat3, DMat4, DVec2, DVec3, Vec3};
use threemf2::model::domain::mesh::Mesh;
use threemf2::package::Error;

use crate::bbox::BoundingBox;
use crate::bvh::{Aabb, Bvh, Node};
use crate::implicit::{Bounds, ImplicitSurface};
use crate::materials::MeshPaint;
use crate::ray::Ray;
use crate::rgba::Rgba;
use crate::scene::vertex_position;

/// A direction that is unlikely to run along the triangles of a mesh.
const WINDING_DIRECTION: DVec3 = DVec3::new(0.531_7, 0.342_9, 0.774_3);

/// The triangles of a mesh, sorted into a tree.
///
/// What is inside follows the positive fill rule of the 3MF core specification: the points that
/// the mesh winds around a positive number of times.
#[derive(Debug, Clone)]
pub struct TriangleTree {
    triangles: Vec<[Vec3; 3]>,
    /// The position of each triangle in the mesh.
    order: Vec<u32>,
    tree: Bvh,
}

/// A place where a ray goes through a triangle.
#[derive(Debug, Clone, Copy)]
pub struct Crossing {
    pub depth: f64,
    /// How the winding number changes: 1 where the ray goes in, -1 where it comes out.
    pub winding: i32,
    pub triangle: usize,
}

impl TriangleTree {
    pub fn new(mesh: &Mesh) -> Result<Self, Error> {
        let mut triangles = Vec::with_capacity(mesh.triangles.triangle.len());
        for triangle in &mesh.triangles.triangle {
            let corners = [
                vertex_position(mesh, triangle.v1)?,
                vertex_position(mesh, triangle.v2)?,
                vertex_position(mesh, triangle.v3)?,
            ];
            if !corners.iter().all(|corner| corner.is_finite()) {
                return Err(Error::ThumbnailError(
                    "A vertex of the mesh is not finite".to_string(),
                ));
            }
            triangles.push(corners);
        }

        let boxes: Vec<Aabb> = triangles
            .iter()
            .map(|corners| {
                let mut bounds = Aabb::EMPTY;
                corners.iter().for_each(|corner| bounds.include(*corner));
                bounds
            })
            .collect();
        let (tree, order) = Bvh::build(&boxes);
        let triangles = order.iter().map(|&i| triangles[i as usize]).collect();

        Ok(Self {
            triangles,
            order,
            tree,
        })
    }

    pub fn bounds(&self) -> Bounds {
        let Aabb { min, max } = self.tree.bounds();
        Bounds::new(min.to_array(), max.to_array())
    }

    pub fn triangles(&self) -> &[[Vec3; 3]] {
        &self.triangles
    }

    /// Returns the tree, whose items are the [`Self::triangles`].
    pub fn tree(&self) -> &Bvh {
        &self.tree
    }

    /// Returns the position in the mesh of each of the [`Self::triangles`].
    pub fn order(&self) -> &[u32] {
        &self.order
    }

    /// Returns the box around the transformed triangles, without looking at all of them.
    pub fn bounding_box(&self, transform: &DMat4) -> BoundingBox {
        let nodes = self.tree.nodes();
        let (mut min, mut max) = (DVec3::INFINITY, DVec3::NEG_INFINITY);
        if self.triangles.is_empty() {
            return BoundingBox::default();
        }

        let matrix = DMat3::from_mat4(*transform);
        let size = matrix.abs();
        let reach = |node: &Node| {
            let (min, max) = (node.bounds.min.as_dvec3(), node.bounds.max.as_dvec3());
            let center = transform.transform_point3((min + max) * 0.5);
            let half = size * ((max - min) * 0.5);
            (center - half, center + half)
        };
        let include = |node: &Node, min: &mut DVec3, max: &mut DVec3| {
            let first = node.first as usize;
            for corner in self.triangles[first..first + node.count as usize].as_flattened() {
                let corner = transform.transform_point3(corner.as_dvec3());
                *min = min.min(corner);
                *max = max.max(corner);
            }
        };

        // Triangles that are far out in every direction, so that most others can be left out below
        for axis in 0..3 {
            for sign in [-1.0, 1.0] {
                let mut node = &nodes[0];
                while node.count == 0 {
                    let [a, b] = [0, 1].map(|i| &nodes[node.first as usize + i]);
                    let far = |node: &Node| {
                        let (min, max) = reach(node);
                        if sign < 0.0 { -min[axis] } else { max[axis] }
                    };
                    node = if far(a) > far(b) { a } else { b };
                }
                include(node, &mut min, &mut max);
            }
        }

        // Less than the precision of the result
        let (low, high) = reach(&nodes[0]);
        let margin = low.abs().max(high.abs()) * 1e-9;
        let mut open = vec![0];
        while let Some(index) = open.pop() {
            let node = &nodes[index];
            let (low, high) = reach(node);
            if !(low.cmplt(min - margin).any() || high.cmpgt(max + margin).any()) {
                continue;
            }
            if node.count == 0 {
                open.extend([node.first as usize, node.first as usize + 1]);
            } else {
                include(node, &mut min, &mut max);
            }
        }
        BoundingBox {
            min: min.as_vec3(),
            max: max.as_vec3(),
        }
    }

    /// Returns the outward normal of a triangle, not normalized.
    pub fn normal(&self, triangle: usize) -> DVec3 {
        let [a, b, c] = self.triangles[triangle].map(|corner| corner.as_dvec3());
        (b - a).cross(c - a)
    }

    /// Returns the color of the mesh at a point on a triangle. `pixel_area` is the area of the
    /// triangle on the screen, infinite if unknown.
    pub fn color(
        &self,
        paint: &MeshPaint,
        triangle: usize,
        point: DVec3,
        pixel_area: f32,
    ) -> Option<Rgba> {
        let weights = corner_weights(point, &self.triangles[triangle]);
        paint.color(self.order[triangle] as usize, weights, pixel_area)
    }

    /// Adds the places where the ray goes through the mesh before `end`, in no order.
    ///
    /// A ray through an edge or a corner that triangles share goes through exactly one of the
    /// triangles on each side, so in a closed mesh every way in has a way out.
    pub fn crossings(&self, ray: &Ray, end: f64, crossings: &mut Vec<Crossing>) {
        // Shear space so that the ray becomes the z axis, with the depth as z
        let direction = ray.direction.to_array();
        let z = ray.direction.abs().max_position();
        let (x, y) = ((z + 1) % 3, (z + 2) % 3);
        let to_depth = direction[z].recip();
        let shear = DVec2::new(direction[x], direction[y]);
        let transform = |corner: Vec3| {
            let offset = (corner.as_dvec3() - ray.origin).to_array();
            let depth = offset[z] * to_depth;
            (DVec2::new(offset[x], offset[y]) - shear * depth, depth)
        };

        self.tree.along_ray(ray, end, |items: Range<usize>| {
            for triangle in items {
                let [a, b, c] = self.triangles[triangle].map(transform);
                let weights = [(b.0, c.0), (c.0, a.0), (a.0, b.0)].map(|(p, q)| p.perp_dot(q));
                let sides = [
                    side(weights[0], b.0, c.0),
                    side(weights[1], c.0, a.0),
                    side(weights[2], a.0, b.0),
                ];
                if sides[0] == 0 || sides[0] != sides[1] || sides[1] != sides[2] {
                    continue;
                }

                let area = weights[0] + weights[1] + weights[2];
                let depth = if area == 0.0 {
                    a.1
                } else {
                    (weights[0] * a.1 + weights[1] * b.1 + weights[2] * c.1) / area
                };
                if depth < end {
                    let forward = if to_depth > 0.0 { 1 } else { -1 };
                    crossings.push(Crossing {
                        depth,
                        winding: -sides[0] * forward,
                        triangle,
                    });
                }
            }
        });
    }

    /// Returns true if the point is inside the solid.
    fn contains(&self, point: Vec3) -> bool {
        let bounds = self.tree.bounds();
        if point.cmplt(bounds.min).any() || point.cmpgt(bounds.max).any() {
            return false;
        }

        let ray = Ray {
            origin: point.as_dvec3(),
            direction: WINDING_DIRECTION,
        };
        let mut crossings = Vec::new();
        self.crossings(&ray, f64::INFINITY, &mut crossings);
        // Every way out that has no way in ahead of the point means that the point is inside
        let ahead = crossings.iter().filter(|crossing| crossing.depth > 0.0);
        ahead.map(|crossing| -crossing.winding).sum::<i32>() > 0
    }

    fn nearest(&self, point: Vec3) -> Option<(usize, f32)> {
        self.tree
            .nearest(point, |i| distance_to_triangle(point, &self.triangles[i]))
    }
}

/// Returns on which side of the edge from `p` to `q` the origin is: 1 for the left, -1 for the
/// right. Swapping the ends always gives the opposite result.
///
/// An origin on the line counts as moved by a tiny distance along x and a much tinier one along y,
/// the same for every edge.
fn side(cross: f64, p: DVec2, q: DVec2) -> i32 {
    let sign = |value: f64| {
        if value > 0.0 {
            1
        } else if value < 0.0 {
            -1
        } else {
            0
        }
    };
    match (sign(cross), sign(p.y - q.y)) {
        (0, 0) => sign(q.x - p.x),
        (0, along) => along,
        (cross, _) => cross,
    }
}

/// Returns how much each corner of a triangle counts at a point on it.
fn corner_weights(p: DVec3, triangle: &[Vec3; 3]) -> [f32; 3] {
    let [a, b, c] = triangle.map(|corner| corner.as_dvec3());
    let normal = (b - a).cross(c - a);
    let area = normal.length_squared();
    if area == 0.0 {
        return [1.0, 0.0, 0.0];
    }

    // Rounding can put the point slightly outside
    let weight = |p: DVec3, q: DVec3, r: DVec3| (q - p).cross(r - p).dot(normal).max(0.0) / area;
    let weights = [weight(p, b, c), weight(p, c, a), weight(p, a, b)];
    let sum: f64 = weights.iter().sum();
    weights.map(|weight| (weight / sum) as f32)
}

/// Returns the distance from a point to a triangle (Ericson, Real-Time Collision Detection).
fn distance_to_triangle(p: Vec3, &[a, b, c]: &[Vec3; 3]) -> f32 {
    let (ab, ac, ap) = (b - a, c - a, p - a);
    let (d1, d2) = (ab.dot(ap), ac.dot(ap));
    if d1 <= 0.0 && d2 <= 0.0 {
        return ap.length();
    }

    let bp = p - b;
    let (d3, d4) = (ab.dot(bp), ac.dot(bp));
    if d3 >= 0.0 && d4 <= d3 {
        return bp.length();
    }

    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        return (ap - ab * (d1 / (d1 - d3))).length();
    }

    let cp = p - c;
    let (d5, d6) = (ab.dot(cp), ac.dot(cp));
    if d6 >= 0.0 && d5 <= d6 {
        return cp.length();
    }

    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        return (ap - ac * (d2 / (d2 - d6))).length();
    }

    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && d4 - d3 >= 0.0 && d5 - d6 >= 0.0 {
        let along = (d4 - d3) / ((d4 - d3) + (d5 - d6));
        return (bp - (c - b) * along).length();
    }

    let normal = ab.cross(ac);
    (ap.dot(normal) / normal.length()).abs()
}

/// The distance to a mesh, negative inside it.
///
/// What is inside follows the positive fill rule. The mesh should be closed: for a mesh with holes,
/// inside is not well defined.
#[derive(Debug, Clone)]
pub struct MeshDistance {
    tree: Arc<TriangleTree>,
    paint: Option<Arc<MeshPaint>>,
}

impl MeshDistance {
    /// Creates the surface for the triangles of a mesh.
    ///
    /// Fails if they refer to missing vertices or a vertex is not finite.
    pub fn new(mesh: &Mesh) -> Result<Self, Error> {
        Ok(Self::from_tree(Arc::new(TriangleTree::new(mesh)?), None))
    }

    pub fn tree(&self) -> &TriangleTree {
        &self.tree
    }

    pub fn paint(&self) -> Option<&MeshPaint> {
        self.paint.as_deref()
    }

    pub(crate) fn from_tree(tree: Arc<TriangleTree>, paint: Option<Arc<MeshPaint>>) -> Self {
        Self { tree, paint }
    }
}

impl ImplicitSurface for MeshDistance {
    fn value(&self, p: [f32; 3]) -> f32 {
        let p = p.into();
        match self.tree.nearest(p) {
            Some((_, distance)) if self.tree.contains(p) => -distance,
            Some((_, distance)) => distance,
            None => f32::INFINITY,
        }
    }

    fn bounds(&self) -> Bounds {
        self.tree.bounds()
    }

    fn gradient(&self, p: [f32; 3]) -> Option<[f32; 3]> {
        let (nearest, _) = self.tree.nearest(p.into())?;
        let normal = self.tree.normal(nearest).try_normalize()?;
        Some(normal.as_vec3().to_array())
    }

    fn color(&self, p: [f32; 3]) -> Option<Rgba> {
        let paint = self.paint.as_ref()?;
        let p = Vec3::from(p);
        let (nearest, _) = self.tree.nearest(p)?;
        self.tree.color(paint, nearest, p.as_dvec3(), f32::INFINITY)
    }

    fn max_slope(&self) -> Option<f32> {
        Some(1.0)
    }
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;
    use crate::test_util::{Polyhedron, Random, cuboid, inverted, joined, sphere, winds_around};

    fn surfaces() -> Vec<Polyhedron> {
        let shell = |min: f64, max: f64| cuboid([min; 3], [max; 3]);
        vec![
            shell(-1.0, 1.0),
            sphere([0.5, 0.0, -0.5], 3.0, 9),
            // A cavity
            joined(&[shell(-3.0, 3.0), inverted(sphere([0.0; 3], 2.0, 6))]),
            // Shells that overlap, and one inside another
            joined(&[shell(-3.0, 1.0), shell(-1.0, 3.0), shell(-0.5, 0.5)]),
            // Inside out, which encloses nothing according to the fill rule
            inverted(shell(-1.0, 1.0)),
        ]
    }

    #[test]
    fn test_bounding_box_is_around_all_triangles() {
        let mut random = Random::new();
        let unit = Bounds::new([-1.0; 3], [1.0; 3]);
        for polyhedron in surfaces() {
            let tree = TriangleTree::new(&polyhedron.mesh()).unwrap();
            for i in 0..200 {
                let [x, y, z, offset] = std::array::from_fn(|_| random.point(&unit, 0.0));
                // Also mirrored and skewed ones, and those that leave the sides along the axes
                let matrix = match i {
                    0 => DMat3::IDENTITY,
                    1 => DMat3::from_rotation_z(std::f64::consts::FRAC_PI_2),
                    _ => DMat3::from_cols(x, y, z),
                };
                let transform = DMat4::from_translation(offset * 50.0) * DMat4::from_mat3(matrix);
                let mut expected = BoundingBox::default();
                for corner in tree.triangles().iter().flatten() {
                    let corner = transform.transform_point3(corner.as_dvec3());
                    expected.expand_to_include(&corner.as_vec3());
                }
                let actual = tree.bounding_box(&transform);
                assert!(
                    actual.min.abs_diff_eq(expected.min, 1e-5),
                    "{actual:?} {expected:?}"
                );
                assert!(
                    actual.max.abs_diff_eq(expected.max, 1e-5),
                    "{actual:?} {expected:?}"
                );
            }
        }
        let empty = TriangleTree::new(&joined(&[]).mesh()).unwrap();
        assert!(empty.bounding_box(&DMat4::IDENTITY).is_empty());
    }

    #[test]
    fn test_distance_to_meshes() {
        let mut random = Random::new();
        for polyhedron in surfaces() {
            let surface = MeshDistance::new(&polyhedron.mesh()).unwrap();
            for _ in 0..3000 {
                let p = random.point(&surface.bounds(), 1.0).as_vec3();
                let value = surface.value(p.to_array());
                let nearest = surface
                    .tree
                    .triangles()
                    .iter()
                    .map(|triangle| distance_to_triangle(p, triangle))
                    .fold(f32::INFINITY, f32::min);
                assert_eq!(value.abs(), nearest);
                if nearest > 1e-4 {
                    assert_eq!(value < 0.0, winds_around(&polyhedron, p.as_dvec3()), "{p}");
                }
            }
        }
    }

    #[test]
    fn test_distance_to_triangle() {
        let mut random = Random::new();
        let unit = Bounds::new([-1.0; 3], [1.0; 3]);
        for _ in 0..300 {
            let triangle: [Vec3; 3] = std::array::from_fn(|_| random.point(&unit, 0.0).as_vec3());
            let p = random.point(&unit, 1.0).as_vec3();
            let mut expected = f32::INFINITY;
            for i in 0..=100 {
                for j in 0..=100 - i {
                    let (u, v) = (i as f32 / 100.0, j as f32 / 100.0);
                    let point = triangle[0] * (1.0 - u - v) + triangle[1] * u + triangle[2] * v;
                    expected = expected.min(p.distance(point));
                }
            }
            let actual = distance_to_triangle(p, &triangle);
            assert!(actual <= expected + 1e-5 && actual > expected - 0.03);
        }
    }

    /// Rays exactly through corners and along edges and faces still go in as often as they come
    /// out.
    #[test]
    fn test_crossings_through_corners_and_edges() {
        let coordinates = [-1.0, -0.5, 0.0, 0.5, 1.0];
        let directions = [
            DVec3::X,
            DVec3::NEG_Y,
            DVec3::Z,
            DVec3::new(1.0, 1.0, 0.0),
            DVec3::new(-1.0, 1.0, 1.0),
            DVec3::new(0.0, -1.0, 2.0),
        ];
        for surface in surfaces() {
            let tree = TriangleTree::new(&surface.mesh()).unwrap();
            for direction in directions {
                for x in coordinates {
                    for y in coordinates {
                        for z in coordinates {
                            let ray = Ray {
                                origin: DVec3::new(x, y, z) - direction * 20.0,
                                direction,
                            };
                            let mut crossings = Vec::new();
                            tree.crossings(&ray, f64::INFINITY, &mut crossings);
                            let sum: i32 = crossings.iter().map(|c| c.winding).sum();
                            assert_eq!(sum, 0, "{ray:?}: {crossings:?}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn test_crossings_have_depth_and_direction() {
        let tree = TriangleTree::new(&cuboid([-1.0; 3], [1.0; 3]).mesh()).unwrap();
        for direction in DVec3::AXES.into_iter().flat_map(|axis| [axis, -axis]) {
            let ray = Ray {
                origin: direction * -5.0 + DVec3::new(0.1, 0.2, 0.3) * (1.0 - direction.abs()),
                direction: direction * 2.0,
            };
            let mut crossings = Vec::new();
            tree.crossings(&ray, f64::INFINITY, &mut crossings);
            crossings.sort_by(|a, b| a.depth.total_cmp(&b.depth));
            let rounded = |c: &Crossing| ((c.depth * 1e9).round() / 1e9, c.winding);
            let found: Vec<_> = crossings.iter().map(rounded).collect();
            assert_eq!(found, [(2.0, 1), (3.0, -1)]);
            assert!(tree.normal(crossings[0].triangle).dot(direction) < 0.0);

            crossings.clear();
            tree.crossings(&ray, 2.5, &mut crossings);
            assert_eq!(crossings.len(), 1);
        }
    }

    #[test]
    fn test_empty_and_invalid_meshes() {
        let build = |vertices: &[[f64; 3]], triangles: &[[usize; 3]]| {
            MeshDistance::new(&Polyhedron::new(vertices, triangles).mesh())
        };
        let empty = build(&[], &[]).unwrap();
        assert!(empty.bounds().is_empty());
        assert_eq!(empty.value([0.0; 3]), f32::INFINITY);

        assert!(build(&[[0.0; 3]], &[[0, 0, 1]]).is_err());
        assert!(build(&[[f64::NAN; 3]], &[[0, 0, 0]]).is_err());
    }
}
