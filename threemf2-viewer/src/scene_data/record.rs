//! The record of an object or part, and the coordinates it uses.

use glam::{DAffine3, DMat3, DMat4, DVec3, Vec3};
use threemf2_thumbnail::parts::Aabb;

pub(super) const OBJECT_SIZE: usize = 52;

/// Words of a displaced triangle, see `shaders/displacement.wgsl`.
pub(super) const SHELL_SIZE: usize = 38;

/// Position of the list of shapes in the record of an object.
pub(super) const LIST: usize = 48;
/// Position of the number of the node.
pub(super) const NODE: usize = 49;
/// Position of the open edges of a mesh.
pub(super) const EDGES: usize = 50;
/// Position of the displaced triangles of a mesh.
pub(super) const DISPLACED: usize = 51;

/// Stands for an index that is left out.
pub(super) const NONE: u32 = u32::MAX;

pub(super) const HAS_COLOR: u32 = 1;
pub(super) const MIRRORED: u32 = 2;
pub(super) const KEEP_INSIDE: u32 = 4;
pub(super) const LATTICE_COLOR: u32 = 8;

// How the clipping mesh cuts a beam or ball, as part of its kind
pub(super) const BALL: u32 = 16;
pub(super) const UNCUT: u32 = 32;
pub(super) const REMOVED: u32 = 64;

/// The coordinates that the shaders use for an object. They start at its center, as the
/// single precision of the GPU is best there.
#[derive(Debug, Clone, Copy)]
pub(super) struct Local {
    pub(super) center: DVec3,
    pub(super) bounds: Aabb,
}

impl Local {
    pub(super) fn new(bounds: Aabb) -> Self {
        let center = 0.5 * (bounds.min.as_dvec3() + bounds.max.as_dvec3());
        Self {
            center: if center.is_finite() {
                center
            } else {
                DVec3::ZERO
            },
            bounds,
        }
    }

    pub(super) fn point(&self, point: Vec3) -> Vec3 {
        (point.as_dvec3() - self.center).as_vec3()
    }

    /// Moves a box, and makes it slightly larger to cover the rounding.
    pub(super) fn bounds(&self, bounds: &Aabb) -> Aabb {
        let min = (bounds.min.as_dvec3() - self.center).as_vec3();
        let max = (bounds.max.as_dvec3() - self.center).as_vec3();
        let margin = min.abs().max(max.abs()).max_element() * 1e-6;
        Aabb {
            min: min - margin,
            max: max + margin,
        }
    }

    /// Returns the transform from these coordinates.
    pub(super) fn to(self, transform: &DMat4) -> DMat4 {
        *transform * DMat4::from_translation(self.center)
    }
}

/// The record of an object, see `Object` in `shaders/common.wgsl`.
#[derive(Debug, Clone, Default)]
pub(super) struct Record {
    pub(super) world_from_local: DMat4,
    pub(super) local_from_world: DMat4,
    pub(super) min: Vec3,
    pub(super) max: Vec3,
    pub(super) color: u32,
    pub(super) flags: u32,
    pub(super) data: u32,
    pub(super) nodes: u32,
    pub(super) paint: u32,
    pub(super) clip: [u32; 3],
    pub(super) level: u32,
    pub(super) is_lattice: u32,
    /// The operations of a boolean shape.
    pub(super) levels: u32,
    pub(super) level_count: u32,
    pub(super) center: Vec3,
    pub(super) step: f32,
    pub(super) step_per_value: f32,
    pub(super) size: f32,
    /// The shapes of a lattice to draw.
    pub(super) list: u32,
    /// The number of its node in the tree, starting at 1, or 0 for none.
    pub(super) node: u32,
    pub(super) edges: u32,
    /// Its displaced triangles, see [`Packer::displaced`].
    pub(super) displaced: u32,
}

impl Record {
    pub(super) fn new(world_from_local: DMat4, bounds: &Aabb) -> Self {
        let mirrored = DMat3::from_mat4(world_from_local).determinant() < 0.0;
        Self {
            world_from_local,
            local_from_world: world_from_local.inverse(),
            min: bounds.min,
            max: bounds.max,
            flags: if mirrored { MIRRORED } else { 0 },
            ..Default::default()
        }
    }

    /// Returns true if the transform flattens the object, which leaves nothing solid to draw.
    pub(super) fn is_flat(&self) -> bool {
        !self.local_from_world.is_finite()
    }

    pub(super) fn words(&self) -> [u32; OBJECT_SIZE] {
        let rows = |matrix: DMat4| -> [f32; 12] {
            let matrix = DAffine3::from_mat4(matrix);
            std::array::from_fn(|i| {
                let row = i / 4;
                match i % 4 {
                    3 => matrix.translation[row] as f32,
                    column => matrix.matrix3.col(column)[row] as f32,
                }
            })
        };
        let inverse = if self.is_flat() {
            DMat4::ZERO
        } else {
            self.local_from_world
        };

        let mut words = [0; OBJECT_SIZE];
        let floats = rows(self.world_from_local)
            .into_iter()
            .chain(rows(inverse))
            .chain(self.min.to_array())
            .chain(self.max.to_array())
            .map(f32::to_bits);
        let rest = [
            self.color,
            self.flags,
            self.data,
            self.nodes,
            self.paint,
            self.clip[0],
            self.clip[1],
            self.clip[2],
            self.level,
            self.is_lattice,
            self.levels,
            self.level_count,
            self.center.x.to_bits(),
            self.center.y.to_bits(),
            self.center.z.to_bits(),
            self.step.to_bits(),
            self.step_per_value.to_bits(),
            self.size.to_bits(),
        ];
        words[LIST] = self.list;
        words[NODE] = self.node;
        words[EDGES] = self.edges;
        words[DISPLACED] = self.displaced;
        for (word, value) in words.iter_mut().zip(floats.chain(rest)) {
            *word = value;
        }
        words
    }
}
