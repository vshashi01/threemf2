//! Writes the words, and remembers what is in them already.

use std::collections::HashMap;

use glam::{DMat4, DVec3, Mat4, Vec3};
use threemf2::model::domain::mesh::Vertex;
use threemf2_thumbnail::Rgba;
use threemf2_thumbnail::parts::{
    Aabb, Bvh, Displacement, HeightMap, MeshPaint, Palette, TriangleTree,
};

use super::record::{HAS_COLOR, Local, OBJECT_SIZE, Record};
use crate::bounds::SceneBox;

pub(super) struct Packer {
    pub(super) words: Vec<u32>,
    /// Moves the center of the scene to the origin.
    pub(super) world: DMat4,
    /// Position of the palettes that are packed already, by their address.
    pub(super) palettes: HashMap<*const Palette, u32>,
    /// Position of the images that are packed already, by a hash of their size and content.
    pub(super) images: HashMap<u64, u32>,
    /// Position of the images of displacements that are packed already.
    pub(super) height_maps: HashMap<*const HeightMap, u32>,
    /// Position of what [`Self::displaced`] packed for the bases of boolean shapes.
    pub(super) displaced_bases: HashMap<*const Displacement, u32>,
    /// Position of the triangles and nodes of the parts of boolean shapes that are packed already.
    pub(super) trees: HashMap<*const TriangleTree, [u32; 2]>,
    /// Position of the properties of triangles that are packed already. The order of the triangles depends
    /// on the tree.
    pub(super) mesh_paints: HashMap<(*const MeshPaint, *const TriangleTree), u32>,
    pub(super) boxes: Vec<SceneBox>,
    pub(super) has_transparency: bool,
    pub(super) problems: Vec<String>,
}

impl Packer {
    pub(super) fn position(&self) -> u32 {
        self.words.len() as u32
    }

    pub(super) fn floats(&mut self, values: impl IntoIterator<Item = f32>) {
        self.words.extend(values.into_iter().map(f32::to_bits));
    }

    pub(super) fn write(&mut self, object: u32, record: &Record) {
        let start = object as usize * OBJECT_SIZE;
        self.words[start..start + OBJECT_SIZE].copy_from_slice(&record.words());
    }

    pub(super) fn add_box(&mut self, node: u32, bounds: Aabb) {
        // Meshes that only have a beam lattice are empty
        if node > 0 && bounds.min.cmple(bounds.max).all() {
            self.boxes.push(SceneBox {
                node: node as usize - 1,
                min: bounds.min,
                max: bounds.max,
            });
        }
    }

    pub(super) fn record(
        &mut self,
        transform: &Mat4,
        local: &Local,
        color: Option<Rgba>,
    ) -> Record {
        let transform = local.to(&(self.world * transform.as_dmat4()));
        let mut record = Record::new(transform, &local.bounds(&local.bounds));
        if let Some(color) = color {
            record.color = u32::from_le_bytes(color.0);
            self.has_transparency |= color.0[3] < 255;
            record.flags |= HAS_COLOR;
        }
        record
    }

    pub(super) fn triangles(&mut self, corners: &[[Vec3; 3]], local: &Local) -> u32 {
        let position = self.position();
        self.words.reserve(corners.len() * 9);
        for corner in corners.iter().flatten() {
            self.floats(local.point(*corner).to_array());
        }
        position
    }

    pub(super) fn edges(&mut self, edges: &[[Vertex; 2]], local: &Local) -> u32 {
        let position = self.position();
        for end in edges.iter().flatten() {
            let end = DVec3::new(end.x.value(), end.y.value(), end.z.value());
            self.floats((end - local.center).as_vec3().to_array());
        }
        position
    }

    pub(super) fn nodes(&mut self, tree: &Bvh, local: &Local) -> u32 {
        let position = self.position();
        self.words.reserve(tree.nodes().len() * 8);
        for node in tree.nodes() {
            let bounds = local.bounds(&node.bounds);
            self.floats(bounds.min.to_array());
            self.words.push(node.first);
            self.floats(bounds.max.to_array());
            self.words.push(node.count);
        }
        position
    }

    /// Packs the triangles of a tree and its nodes.
    pub(super) fn tree(&mut self, tree: &TriangleTree, local: &Local) -> [u32; 2] {
        let triangles = self.triangles(tree.triangles(), local);
        [triangles, self.nodes(tree.tree(), local)]
    }
}
