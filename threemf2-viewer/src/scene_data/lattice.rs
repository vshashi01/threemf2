//! Packs beam lattices.

use std::collections::HashMap;
use std::sync::Arc;

use glam::Vec3;
use threemf2_thumbnail::parts::{Cap, ImplicitEntry, Lattice, Shape};
use threemf2_thumbnail::{BeamLatticeSurface, ImplicitSurface, Scene};

use super::packer::Packer;
use super::record::{BALL, KEEP_INSIDE, Local, REMOVED, Record, UNCUT};

/// A lattice with everything that places it in the scene.
pub(super) type LatticeCopies<'s> = (&'s Lattice, Vec<&'s ImplicitEntry<'s>>);

/// Returns every lattice with the places it is drawn at.
pub(super) fn group_lattices<'s>(scene: &'s Scene) -> Vec<LatticeCopies<'s>> {
    let mut positions = HashMap::new();
    let mut groups: Vec<LatticeCopies> = Vec::new();
    for entry in scene.lattices() {
        let Some(lattice) = &entry.lattice else {
            continue;
        };
        // Lattices that are cut differently have different surfaces
        let key = Arc::as_ptr(&entry.surface).cast::<()>();
        let position = *positions.entry(key).or_insert(groups.len());
        match groups.get_mut(position) {
            Some((_, entries)) => entries.push(entry),
            None => groups.push((lattice, vec![entry])),
        }
    }
    groups
}

/// Where the data of a lattice is.
pub(super) struct PackedLattice {
    pub(super) data: u32,
    pub(super) nodes: u32,
    pub(super) paint: u32,
    pub(super) clip: [u32; 3],
    pub(super) flags: u32,
    /// Position of the list of the shapes to draw.
    pub(super) list: u32,
    /// How many shapes in the list are whole, and how many are cut.
    pub(super) listed: [u32; 2],
}

impl PackedLattice {
    pub(super) fn apply(&self, record: &mut Record) {
        record.data = self.data;
        record.nodes = self.nodes;
        record.paint = self.paint;
        record.clip = self.clip;
        record.list = self.list;
        record.flags |= self.flags;
        record.is_lattice = 1;
    }
}

impl Packer {
    pub(super) fn lattice(&mut self, lattice: &Lattice, local: &Local) -> PackedLattice {
        let beams: &BeamLatticeSurface = &lattice.beams;
        let data = self.position();
        let [mut uncut_shapes, mut cut_shapes] = [Vec::new(), Vec::new()];
        for (index, shape) in (0u32..).zip(beams.shapes()) {
            let round = 1;
            let (start, axis, length, radii, kind) = match *shape {
                Shape::Ball { center, radius } => (center, Vec3::Z, 0.0, [radius; 2], BALL),
                Shape::Capsule {
                    start,
                    axis,
                    length,
                    radius,
                } => (start, axis, length, [radius; 2], round | round << 2),
                Shape::Beam(beam) => {
                    let cap = |cap| match cap {
                        Cap::Butt => 0,
                        Cap::Sphere => round,
                        Cap::Hemisphere => 2,
                    };
                    let kind = cap(beam.caps[0]) | cap(beam.caps[1]) << 2;
                    (beam.start, beam.axis, beam.length, beam.radii, kind)
                }
            };
            let cut = match &lattice.clip {
                None => UNCUT,
                Some(clip) => {
                    // Far enough from the clipping mesh, all of the shape is on the same side of it
                    let middle = start + axis * (0.5 * length);
                    let distance = clip.mesh.value(middle.to_array());
                    let reach = 0.5 * length + radii[0].max(radii[1]);
                    if distance.abs() <= reach * 1.001 {
                        0
                    } else if (distance < 0.0) == clip.keep_inside {
                        UNCUT
                    } else {
                        REMOVED
                    }
                }
            };
            match cut {
                UNCUT => uncut_shapes.push(index),
                REMOVED => {}
                _ => cut_shapes.push(index),
            }
            self.floats(local.point(start).to_array());
            self.floats([radii[0]]);
            self.floats(axis.to_array());
            self.floats([length, radii[1]]);
            self.words.extend([kind | cut, 0, 0]);
        }
        let nodes = self.nodes(beams.tree(), local);

        let paint = beams.paints().map_or(0, |(palette, paints)| {
            let palette = self.palette(palette.palette());
            self.paints(palette, paints.iter().map(|paint| paint.0).collect())
        });

        let list = self.position();
        let listed = [&uncut_shapes, &cut_shapes].map(|shapes| shapes.len() as u32);
        self.words.extend(uncut_shapes);
        self.words.extend(cut_shapes);

        let mut packed = PackedLattice {
            data,
            nodes,
            paint,
            clip: [0; 3],
            flags: 0,
            list,
            listed,
        };
        if let Some(clip) = &lattice.clip {
            let tree = clip.mesh.tree();
            let [triangles, nodes] = self.tree(tree, local);
            let paint = self.mesh_paint(clip.mesh.paint(), tree, tree.order().len());
            packed.clip = [triangles, nodes, paint];
            packed.flags = if clip.keep_inside { KEEP_INSIDE } else { 0 };
        }
        packed
    }
}
