//! Prepares displaced triangles for `shaders/displacement.wgsl`, which finds their real shape with rays.
//!
//! Every displaced triangle gets a shell: the space that its surface can reach along the directions of its corners.

use std::collections::HashMap;
use std::sync::Arc;

use glam::Vec3;
use threemf2::model::domain::material::TileStyle;
use threemf2::model::domain::mesh::Mesh;
use threemf2_thumbnail::parts::{Aabb, DisplacedTriangle, Displacement, HeightMap};

/// Directions have to point out of the triangle at least this much, as a part of their length.
const MIN_OUTWARD: f32 = 0.01;

/// What closes the gap at an edge of a displaced triangle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Wall {
    /// The neighbor is displaced in the same way.
    None,
    /// Goes to where the edge was before.
    Original,
    /// Goes to the edge of another shell, given by its number and the corner across from its edge.
    Neighbor(usize, usize),
}

#[derive(Debug)]
pub(crate) struct Shell<'d> {
    /// The number of the triangle in the mesh.
    pub triangle: usize,
    pub corners: [Vec3; 3],
    pub source: &'d DisplacedTriangle,
    /// At the edges across from the corners.
    pub walls: [Wall; 3],
    /// How far the surface can be from the triangle, together with the triangle itself.
    pub range: [f32; 2],
    /// Whether all corners have the same direction.
    pub is_straight: bool,
}

impl Shell<'_> {
    /// Returns the corners of the space that the surface can be in. With different directions, it can reach
    /// further by [`Self::bulge`].
    pub fn reach(&self) -> impl Iterator<Item = Vec3> + '_ {
        self.range.into_iter().flat_map(move |distance| {
            (0..3).map(move |i| self.corners[i] + self.source.corners[i].direction * distance)
        })
    }

    /// Returns a box around the space that the surface can be in, with some room around it.
    pub fn bounds(&self) -> Aabb {
        let mut bounds = Aabb::EMPTY;
        self.reach().for_each(|point| bounds.include(point));
        let margin = self.bulge() + 1e-2 * bounds.min.distance(bounds.max);
        Aabb {
            min: bounds.min - margin,
            max: bounds.max + margin,
        }
    }

    /// Directions between the corners get their full length again, which bends the surface outward.
    pub fn bulge(&self) -> f32 {
        let directions = self.source.corners.map(|corner| corner.direction);
        let middle = directions.iter().sum::<Vec3>().normalize_or_zero();
        let shortest = directions
            .map(|d| d.dot(middle))
            .into_iter()
            .fold(1.0, f32::min);
        self.range[0].abs().max(self.range[1].abs()) * (1.0 - shortest).max(0.0)
    }
}

/// Returns the shells of the triangles that are displaced. The others stay flat, also those whose directions do
/// not point out of the mesh.
pub(crate) fn mesh_shells<'d>(mesh: &Mesh, displacement: &'d Displacement) -> Vec<Shell<'d>> {
    let vertices = &mesh.vertices.vertex;
    let triangles = mesh.triangles.triangle.iter().enumerate();
    let corners = triangles.filter_map(|(i, triangle)| {
        let corner = |index: u32| {
            let v = vertices.get(index as usize)?;
            Some(Vec3::from(
                [&v.x, &v.y, &v.z].map(|value| value.value() as f32),
            ))
        };
        Some((
            i,
            [
                corner(triangle.v1)?,
                corner(triangle.v2)?,
                corner(triangle.v3)?,
            ],
        ))
    });
    shells(corners, displacement)
}

/// Returns the shells like [`mesh_shells`], from the numbers of the triangles in the mesh and their corners.
pub(crate) fn shells(
    triangles: impl Iterator<Item = (usize, [Vec3; 3])>,
    displacement: &Displacement,
) -> Vec<Shell<'_>> {
    let mut limits: HashMap<*const HeightMap, [f32; 2]> = HashMap::new();
    let mut shells: Vec<Shell> = Vec::new();
    for (i, corners) in triangles {
        let Some(Some(source)) = displacement.triangles.get(i) else {
            continue;
        };
        let Some(normal) = (corners[1] - corners[0])
            .cross(corners[2] - corners[0])
            .try_normalize()
        else {
            continue;
        };
        let directions = source.corners.map(|corner| corner.direction);
        if directions.iter().any(|d| d.dot(normal) < MIN_OUTWARD) {
            continue;
        }

        let map = &source.map;
        let values = *limits.entry(Arc::as_ptr(map)).or_insert_with(|| {
            let limit = map.values.iter().fold([u16::MAX, 0], |[low, high], value| {
                [low.min(*value), high.max(*value)]
            });
            limit.map(|value| f32::from(value) / f32::from(u16::MAX))
        });
        let mut range = [0.0f32; 2];
        for value in values {
            for corner in &source.corners {
                let distance = (value * source.height + source.offset) * corner.factor;
                range = [range[0].min(distance), range[1].max(distance)];
            }
        }
        shells.push(Shell {
            triangle: i,
            corners,
            source,
            walls: [Wall::Original; 3],
            range,
            is_straight: directions.iter().all(|d| is_same(*d, directions[0])),
        });
    }
    join(&mut shells);
    shells
}

fn is_same(a: Vec3, b: Vec3) -> bool {
    a.distance_squared(b) < 1e-10
}

/// Finds the neighbors that are displaced along the same directions.
fn join(shells: &mut [Shell]) {
    // Adding 0 turns -0 into 0
    let place = |corner: Vec3| corner.to_array().map(|value| (value + 0.0).to_bits());
    let ends = |edge: usize| [(edge + 1) % 3, (edge + 2) % 3];
    let mut edges: HashMap<_, Vec<(usize, usize)>> = HashMap::new();
    for (i, shell) in shells.iter().enumerate() {
        for edge in 0..3 {
            let mut key = ends(edge).map(|corner| place(shell.corners[corner]));
            key.sort_unstable();
            edges.entry(key).or_default().push((i, edge));
        }
    }

    for sides in edges.values() {
        let &[(first, first_edge), (second, second_edge)] = sides.as_slice() else {
            continue;
        };
        let [a, b] = [&shells[first], &shells[second]];
        let [start, end] = ends(first_edge);
        let [other_end, other_start] = ends(second_edge);
        // Triangles that face opposite sides are not neighbors on a surface
        if place(a.corners[start]) != place(b.corners[other_start]) {
            continue;
        }
        let pairs = [(start, other_start), (end, other_end)]
            .map(|(i, j)| (a.source.corners[i], b.source.corners[j]));
        if !pairs.iter().all(|(a, b)| is_same(a.direction, b.direction)) {
            continue;
        }
        let is_equal = Arc::ptr_eq(&a.source.map, &b.source.map)
            && a.source.height == b.source.height
            && a.source.offset == b.source.offset
            && pairs
                .iter()
                .all(|(a, b)| a.uv == b.uv && a.factor == b.factor);
        // One of the two draws the wall between them
        shells[second].walls[second_edge] = Wall::None;
        shells[first].walls[first_edge] = if is_equal {
            Wall::None
        } else {
            Wall::Neighbor(second, second_edge)
        };
    }
}

/// Returns the words of an image: its size, how it repeats, and its values. The levels after the first have the
/// lowest and highest value of ever larger areas, so that rays can skip them.
pub(crate) fn height_map_words(map: &HeightMap, position: u32) -> Vec<u32> {
    let [mut width, mut height] = map.size;
    let mut levels: Vec<Vec<u32>> = Vec::new();
    let packed = map.values.chunks(2);
    levels.push(
        packed
            .map(|v| u32::from(v[0]) | u32::from(v.get(1).copied().unwrap_or(0)) << 16)
            .collect(),
    );
    let mut areas: Vec<[u16; 2]> = map.values.iter().map(|value| [*value; 2]).collect();
    while width > 1 || height > 1 {
        let (next_width, next_height) = (width.div_ceil(2), height.div_ceil(2));
        let mut next = vec![[u16::MAX, 0]; next_width as usize * next_height as usize];
        for (y, row) in areas.chunks(width as usize).enumerate() {
            for (x, [low, high]) in row.iter().enumerate() {
                let area = &mut next[y / 2 * next_width as usize + x / 2];
                *area = [area[0].min(*low), area[1].max(*high)];
            }
        }
        levels.push(
            next.iter()
                .map(|[low, high]| u32::from(*low) | u32::from(*high) << 16)
                .collect(),
        );
        (areas, width, height) = (next, next_width, next_height);
    }

    let style = |style| match style {
        TileStyle::Wrap => 0,
        TileStyle::Mirror => 1,
        TileStyle::Clamp => 2,
        TileStyle::None => 3,
    };
    let [u, v] = map.tile_styles.map(style);
    let mut words = vec![
        map.size[0],
        map.size[1],
        u,
        v,
        map.is_nearest as u32,
        levels.len() as u32,
    ];
    let mut next = position + words.len() as u32 + levels.len() as u32;
    for level in &levels {
        words.push(next);
        next += level.len() as u32;
    }
    words.extend(levels.into_iter().flatten());
    words
}
