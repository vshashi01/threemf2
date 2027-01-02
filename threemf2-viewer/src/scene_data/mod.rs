//! Packing a scene into one buffer of 32 bit words that the shaders read.
//!
//! Every object has a record of `OBJECT_SIZE` words, which refers to its data by its position in
//! the buffer. Position 0 stands for data that is left out. The layout has to match
//! `shaders/common.wgsl`.

mod boolean;
mod displaced;
mod lattice;
mod measure;
mod packer;
mod paint;
mod record;

use std::collections::HashMap;

use glam::{DMat4, Mat4};
use threemf2_thumbnail::parts::Aabb;
use threemf2_thumbnail::{Rgba, Scene};

use crate::Error;
use crate::bounds::{SceneBounds, SceneBox};
use crate::cache::SceneCache;
use crate::displacement::{Shell, mesh_shells};
use crate::surface::ShaderSurface;
use crate::transfer::transfer_struct;
use crate::tree::ObjectTree;
use lattice::group_lattices;
use measure::{base_shells, lattice_bounds, measure, mesh_bounds, solid_bounds, solid_shells};
use packer::Packer;
use record::{LATTICE_COLOR, Local, OBJECT_SIZE};

/// Steps across the longest side of a surface without a known slope, as in the thumbnails.
const IMPLICIT_STEPS: f32 = 256.0;
const MAX_STEPS: f32 = 8192.0;

/// A scene, ready to be drawn by a [`Renderer`](crate::Renderer).
#[derive(Debug)]
pub struct SceneData {
    pub(crate) words: Vec<u32>,
    pub(crate) meshes: Vec<Draw>,
    /// The displaced triangles of the meshes.
    pub(crate) displaced: Vec<Draw>,
    /// The open edges of the meshes.
    pub(crate) open_edges: Vec<Draw>,
    /// Beams and balls that are drawn whole.
    pub(crate) lattices: Vec<Draw>,
    /// Beams and balls that a clipping mesh cuts.
    pub(crate) cut_lattices: Vec<Draw>,
    pub(crate) booleans: Vec<Draw>,
    /// Boolean shapes with a displaced base.
    pub(crate) displaced_booleans: Vec<Draw>,
    pub(crate) surfaces: Vec<(Draw, ShaderSurface)>,
    /// Whether some colors of the model can be seen through.
    pub(crate) has_transparency: bool,
    bounds: SceneBounds,
    tree: ObjectTree,
    boxes: Vec<SceneBox>,
    problems: Vec<String>,
}

// The words are transferred on their own, and files have no surfaces
transfer_struct!(SceneData {
    meshes,
    displaced,
    open_edges,
    lattices,
    cut_lattices,
    booleans,
    displaced_booleans,
    has_transparency,
    bounds,
    tree,
    boxes,
} + { words, surfaces, problems });
transfer_struct!(Draw {
    first_object,
    object_count,
    first,
    count,
});
/// Objects that share their data.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Draw {
    /// Position of the record of the first object, divided by [`OBJECT_SIZE`].
    pub first_object: u32,
    pub object_count: u32,
    /// The triangles or boxes to draw.
    pub first: u32,
    pub count: u32,
}

impl SceneData {
    /// Prepares a scene, together with surfaces that run on the GPU.
    pub fn new(scene: &Scene, surfaces: &[ShaderSurface]) -> Result<Self, Error> {
        Self::with_cache(scene, surfaces, &SceneCache::default())
    }

    pub(crate) fn with_cache(
        scene: &Scene,
        surfaces: &[ShaderSurface],
        cache: &SceneCache,
    ) -> Result<Self, Error> {
        if !scene.implicits().is_empty() {
            return Err(Error::RustSurface);
        }

        let meshes = scene.meshes();
        // Copies of a mesh are displaced in the same way
        let shells: Vec<Vec<Shell>> = meshes
            .iter()
            .map(|(mesh, entries)| {
                let displacement = entries.first().and_then(|e| e.displacement.as_deref());
                displacement.map_or(Vec::new(), |displacement| mesh_shells(mesh, displacement))
            })
            .collect();
        let solid_shells = solid_shells(scene);
        let prepared = meshes.iter().map(|(mesh, _)| cache.mesh(mesh));
        let prepared = prepared.collect::<Result<Vec<_>, _>>()?;
        let trees = Vec::from_iter(prepared.iter().map(|mesh| &*mesh.triangles));
        let bounds = measure(scene, surfaces, &trees, &shells, &solid_shells)?;
        let mut packer = Packer {
            words: Vec::new(),
            world: DMat4::from_translation(-bounds.center().as_dvec3()),
            palettes: HashMap::new(),
            images: HashMap::new(),
            height_maps: HashMap::new(),
            displaced_bases: HashMap::new(),
            trees: HashMap::new(),
            mesh_paints: HashMap::new(),
            boxes: Vec::new(),
            has_transparency: false,
            problems: Vec::new(),
        };

        // The records come first, so that they can be found by the number of the object
        let mesh_objects: usize = meshes.iter().map(|(_, entries)| entries.len()).sum();
        let lattices = group_lattices(scene);
        let lattice_objects = scene.lattices().len();
        let objects = 1 + mesh_objects + lattice_objects + scene.booleans().len() + surfaces.len();
        packer.words.resize(objects * OBJECT_SIZE, 0);
        let mut next_object = 1;
        let mut draw = |object_count: usize, count: usize| {
            let draw = Draw {
                first_object: next_object,
                object_count: object_count as u32,
                first: 0,
                count: count as u32,
            };
            next_object += object_count as u32;
            draw
        };

        let mut data = Self {
            words: Vec::new(),
            meshes: Vec::new(),
            displaced: Vec::new(),
            open_edges: Vec::new(),
            lattices: Vec::new(),
            cut_lattices: Vec::new(),
            booleans: Vec::new(),
            displaced_booleans: Vec::new(),
            surfaces: Vec::new(),
            has_transparency: false,
            bounds,
            tree: ObjectTree::new(scene.nodes()),
            boxes: Vec::new(),
            problems: Vec::new(),
        };

        for (((_, entries), prepared), shells) in meshes.iter().zip(&prepared).zip(&shells) {
            // The section view needs the tree to find the inside
            let tree = &*prepared.triangles;
            let count = tree.order().len();
            let draw = draw(entries.len(), count);
            let local = Local::new(tree.tree().bounds());
            let [triangles, nodes] = packer.tree(tree, &local);
            // Nothing is wrong with open edges of walls
            let mut edges: &[_] = &[];
            if entries.iter().any(|entry| !data.tree.is_open(entry.node)) {
                edges = prepared.open_edges();
            }
            let edge_position = packer.edges(edges, &local);
            if !edges.is_empty() {
                data.open_edges.push(Draw {
                    count: edges.len() as u32,
                    ..draw
                });
            }
            let mut displaced = 0;
            if let Some(displacement) = entries.first().and_then(|e| e.displacement.as_deref())
                && !shells.is_empty()
            {
                displaced = packer.displaced(displacement, shells, tree, &local);
                data.displaced.push(Draw {
                    count: shells.len() as u32,
                    ..draw
                });
            }
            for (object, entry) in (draw.first_object..).zip(entries) {
                if !data.tree.is_open(entry.node) {
                    data.tree.set_open_edges(entry.node, edges.len());
                }
                let paint = packer.mesh_paint(entry.paint.as_deref(), tree, count);
                let mut record = packer.record(&entry.transform, &local, entry.color);
                record.data = triangles;
                record.nodes = nodes;
                record.paint = paint;
                record.edges = edge_position;
                record.displaced = displaced;
                record.node = entry.node as u32;
                let transform = packer.world * entry.transform.as_dmat4();
                packer.add_box(record.node, mesh_bounds(tree, &transform));
                packer.write(object, &record);
            }
            data.meshes.push(draw);
        }

        for (lattice, entries) in &lattices {
            let draw = draw(entries.len(), 0);
            let local = Local::new(lattice.beams.tree().bounds());
            let packed = packer.lattice(lattice, &local);
            for (object, entry) in (draw.first_object..).zip(entries) {
                let mut record = packer.record(&entry.transform, &local, entry.color);
                record.flags |= LATTICE_COLOR;
                packed.apply(&mut record);
                record.node = entry.node as u32;
                let transform = packer.world * entry.transform.as_dmat4();
                packer.add_box(record.node, lattice_bounds(lattice, &transform));
                packer.write(object, &record);
            }
            // The uncut shapes come first in the list
            let [uncut, cut] = packed.listed;
            data.lattices.push(Draw {
                count: uncut,
                ..draw
            });
            data.cut_lattices.push(Draw {
                first: uncut,
                count: cut,
                ..draw
            });
        }

        for entry in scene.booleans() {
            let draw = draw(1, 1);
            let bounds = solid_bounds(&entry.solid, &Mat4::IDENTITY, &solid_shells);
            if !bounds.min.cmple(bounds.max).all() {
                continue;
            }
            let local = Local::new(bounds);
            let mut record = packer.record(&entry.transform, &local, None);
            if record.is_flat() {
                continue;
            }
            record.node = entry.node as u32;
            packer.boolean(&entry.solid, &local, &solid_shells, &mut record)?;
            packer.write(draw.first_object, &record);
            if base_shells(&entry.solid, &solid_shells).is_some() {
                data.displaced_booleans.push(draw);
            } else {
                data.booleans.push(draw);
            }
        }

        for surface in surfaces {
            let draw = draw(1, 1);
            let bounds = Aabb {
                min: surface.min.into(),
                max: surface.max.into(),
            };
            let size = (bounds.max - bounds.min).max_element();
            let local = Local::new(bounds);
            let color = surface.color.map(|[r, g, b]| Rgba([r, g, b, 255]));
            let mut record = packer.record(&surface.transform, &local, color);
            if record.is_flat() {
                continue;
            }
            record.center = local.center.as_vec3();
            record.size = size;
            record.step = surface
                .min_feature_size
                .filter(|feature| *feature > 0.0)
                .map_or(size / IMPLICIT_STEPS, |feature| {
                    (size / IMPLICIT_STEPS).min(feature * 0.5)
                })
                .max(size / MAX_STEPS);
            record.step_per_value = surface
                .max_slope
                .filter(|slope| slope.is_finite() && *slope > 0.0)
                .map_or(0.0, f32::recip);
            packer.write(draw.first_object, &record);
            data.surfaces.push((draw, surface.clone()));
        }

        data.words = packer.words;
        data.has_transparency = packer.has_transparency;
        data.boxes = packer.boxes;
        data.problems = packer.problems;
        Ok(data)
    }

    pub fn bounds(&self) -> &SceneBounds {
        &self.bounds
    }

    /// Returns what is drawn without its colors because an image cannot be read, as texts for the user.
    pub fn problems(&self) -> &[String] {
        &self.problems
    }

    /// Returns true if there are displaced triangles, see
    /// [`Settings::displacement`](crate::Settings::displacement).
    pub fn has_displacement(&self) -> bool {
        !(self.displaced.is_empty() && self.displaced_booleans.is_empty())
    }

    /// Returns the objects in the scene.
    pub fn tree(&self) -> &ObjectTree {
        &self.tree
    }

    /// Returns boxes around what the nodes of the tree have themselves, without those inside of them. See
    /// [`ObjectTree::bounds`].
    pub fn boxes(&self) -> &[SceneBox] {
        &self.boxes
    }

    /// Returns how much memory the scene needs on the GPU.
    pub fn size_in_bytes(&self) -> u64 {
        self.words.len() as u64 * 4
    }
}
