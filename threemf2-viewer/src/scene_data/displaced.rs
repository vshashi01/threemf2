//! Packs the displaced triangles of meshes.

use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::sync::Arc;

use threemf2_thumbnail::parts::{Aabb, Bvh, Displacement, TriangleTree};

use super::packer::Packer;
use super::record::{Local, NONE, SHELL_SIZE};
use crate::displacement::{Shell, Wall, height_map_words};

impl Packer {
    /// Packs the shells of a mesh, see `shaders/displacement.wgsl`. Returns the position of three words: the paint
    /// without the images of displacements, a bit for each triangle that tells whether it is displaced, and the
    /// shells. [`Self::displaced_base`] adds two more.
    pub(super) fn displaced(
        &mut self,
        displacement: &Displacement,
        shells: &[Shell],
        tree: &TriangleTree,
        local: &Local,
    ) -> u32 {
        let order = tree.order();
        let paint = self.mesh_paint(displacement.paint.as_deref(), tree, order.len());
        // From the order of the mesh to that of the tree
        let mut places = HashMap::new();
        for (place, triangle) in (0u32..).zip(order) {
            places.insert(*triangle as usize, place);
        }

        let mut flags = vec![0; order.len().div_ceil(32)];
        for shell in shells {
            if let Some(place) = places.get(&shell.triangle) {
                flags[*place as usize / 32] |= 1u32 << (place % 32);
            }
        }
        let flags_position = self.position();
        self.words.extend(flags);

        for shell in shells {
            let map = &shell.source.map;
            let position = self.position();
            if let Entry::Vacant(entry) = self.height_maps.entry(Arc::as_ptr(map)) {
                entry.insert(position);
                self.words.extend(height_map_words(map, position));
            }
        }

        let first = self.position();
        for shell in shells {
            let source = shell.source;
            for corner in shell.corners {
                self.floats(local.point(corner).to_array());
            }
            for corner in &source.corners {
                self.floats(corner.direction.to_array());
            }
            for corner in &source.corners {
                self.floats(corner.uv);
            }
            self.floats(source.corners.map(|corner| corner.factor));
            self.floats([source.height, source.offset]);
            self.words.push(self.height_maps[&Arc::as_ptr(&source.map)]);
            let walls = shell.walls.map(|wall| match wall {
                Wall::None => NONE,
                Wall::Original => 0,
                Wall::Neighbor(other, edge) => {
                    (first + (other * SHELL_SIZE) as u32) << 2 | (edge as u32 + 1)
                }
            });
            self.words.extend(walls);
            self.floats(shell.range);
            self.words
                .push(places.get(&shell.triangle).copied().unwrap_or(0));
            self.words.push(shell.is_straight as u32);
            self.floats([shell.bulge()]);
        }

        let position = self.position();
        self.words.extend([paint, flags_position, first]);
        position
    }

    /// Packs the shells of the base of a boolean shape, with a tree to find them. Its nodes and the numbers of the
    /// shells in its order follow the words of [`Self::displaced`].
    pub(super) fn displaced_base(
        &mut self,
        displacement: &Displacement,
        shells: &[Shell],
        tree: &TriangleTree,
        local: &Local,
    ) -> u32 {
        let key = std::ptr::from_ref(displacement);
        if let Some(position) = self.displaced_bases.get(&key) {
            return *position;
        }
        let boxes: Vec<Aabb> = shells.iter().map(Shell::bounds).collect();
        let (boxes, order) = Bvh::build(&boxes);
        let nodes = self.nodes(&boxes, local);
        let list = self.position();
        self.words.extend(order);
        let position = self.displaced(displacement, shells, tree, local);
        self.words.extend([nodes, list]);
        self.displaced_bases.insert(key, position);
        position
    }
}
