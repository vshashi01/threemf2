//! Packs boolean shapes.

use glam::{DMat4, DVec3};
use threemf2::model::domain::boolean::BooleanOperation;
use threemf2_thumbnail::parts::{Aabb, Base, BooleanSolid, Bvh, MeshPaint, TriangleTree};

use super::measure::{
    SolidShells, base_shells, lattice_bounds, mesh_bounds, outer_bounds, to_aabb,
};
use super::packer::Packer;
use super::record::{Local, Record};
use crate::Error;
use crate::displacement::Shell;

/// Most levels of boolean shapes in each other, see `MAX_LEVELS` in `shaders/boolean.wgsl`.
const MAX_LEVELS: usize = 16;

impl Packer {
    /// Packs a boolean shape as a list of its meshes and lattices, and one of its operations.
    pub(super) fn boolean(
        &mut self,
        solid: &BooleanSolid,
        local: &Local,
        shells: &SolidShells,
        record: &mut Record,
    ) -> Result<(), Error> {
        // From the coordinates of a part to those of the whole shape
        let mut transform = DMat4::from_translation(-local.center);
        let mut chain = Vec::new();
        let mut current = solid;
        let (triangles, paint, lattice, displacement) = loop {
            let base_transform = transform * current.base_transform.as_dmat4();
            chain.push((current, transform));
            transform = base_transform;
            match &current.base {
                Base::Boolean(solid) => current = solid,
                Base::Mesh {
                    triangles,
                    paint,
                    lattice,
                    displacement,
                } => break (triangles, paint, lattice, displacement),
            }
        };
        if chain.len() > MAX_LEVELS {
            return Err(Error::NestedTooDeeply(MAX_LEVELS));
        }

        // The nodes are in the order of the tree: every shape comes before its base, and that before the
        // operands, which start with those of the innermost shape
        let mut node = record.node + chain.len() as u32;

        // Each shape has a box of its own, as its parts reach further than what is left of them
        for (node, (solid, transform)) in (record.node..).zip(&chain) {
            let transform = (record.world_from_local * *transform).as_mat4();
            let bounds = solid.bounding_box(&transform);
            self.add_box(node, to_aabb(&bounds));
        }
        let placed = record.world_from_local * transform;

        let mut parts = Vec::new();
        if let Some(mut part) = self.mesh_part(triangles, paint.as_deref(), transform) {
            if let Some(shells) = base_shells(solid, shells)
                && let Some(displacement) = displacement
            {
                let local = Local::new(triangles.tree().bounds());
                part.displaced = self.displaced_base(displacement, shells, triangles, &local);
                for bounds in shells.iter().map(Shell::bounds) {
                    let bounds = local.bounds(&bounds);
                    part.min = part.min.min(bounds.min);
                    part.max = part.max.max(bounds.max);
                }
            }
            parts.push(part);
            self.add_box(node, mesh_bounds(triangles, &placed));
        }
        if let Some(lattice) = lattice {
            let bounds = Local::new(lattice.beams.tree().bounds());
            let mut part = Record::new(bounds.to(&transform), &bounds.bounds(&bounds.bounds));
            if !part.is_flat() {
                self.lattice(lattice, &bounds).apply(&mut part);
                parts.push(part);
                self.add_box(node, lattice_bounds(lattice, &placed));
            }
        }
        parts.iter_mut().for_each(|part| part.node = node);

        // The innermost operation comes first
        let mut levels = Vec::new();
        for (level, (solid, transform)) in (1..).zip(chain.into_iter().rev()) {
            levels.extend([
                match solid.operation {
                    BooleanOperation::Union => 0,
                    BooleanOperation::Difference => 1,
                    BooleanOperation::Intersection => 2,
                },
                solid.operands.len() as u32,
            ]);
            for operand in &solid.operands {
                let transform = transform * operand.transform.as_dmat4();
                let part = self.mesh_part(&operand.triangles, operand.paint.as_deref(), transform);
                node += 1;
                if let Some(part) = part {
                    parts.push(Record {
                        level,
                        node,
                        ..part
                    });
                    let placed = record.world_from_local * transform;
                    self.add_box(node, mesh_bounds(&operand.triangles, &placed));
                }
            }
        }

        let boxes: Vec<Aabb> = parts.iter().map(outer_bounds).collect();
        let (tree, order) = Bvh::build(&boxes);
        record.data = self.position();
        for index in order {
            let words = parts[index as usize].words();
            self.words.extend(words);
        }
        record.nodes = self.nodes(
            &tree,
            &Local {
                center: DVec3::ZERO,
                bounds: tree.bounds(),
            },
        );
        record.level_count = levels.len() as u32 / 2;
        record.levels = self.position();
        self.words.extend(levels);
        Ok(())
    }

    /// Returns `None` for a mesh that its transform flattens, which contains nothing.
    fn mesh_part(
        &mut self,
        triangles: &TriangleTree,
        paint: Option<&MeshPaint>,
        transform: DMat4,
    ) -> Option<Record> {
        let local = Local::new(triangles.tree().bounds());
        let mut part = Record::new(local.to(&transform), &local.bounds(&local.bounds));
        if part.is_flat() || triangles.triangles().is_empty() {
            return None;
        }
        let key = std::ptr::from_ref(triangles);
        [part.data, part.nodes] = match self.trees.get(&key) {
            Some(positions) => *positions,
            None => {
                let positions = self.tree(triangles, &local);
                self.trees.insert(key, positions);
                positions
            }
        };

        part.paint = self.mesh_paint(paint, triangles, triangles.order().len());
        Some(part)
    }
}
