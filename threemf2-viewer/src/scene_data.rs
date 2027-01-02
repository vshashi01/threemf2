//! Packing a scene into one buffer of 32 bit words that the shaders read.
//!
//! Every object has a record of [`OBJECT_SIZE`] words, which refers to its data by its position in
//! the buffer. Position 0 stands for data that is left out. The layout has to match
//! `shaders/common.wgsl`.

use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;

use glam::{DAffine3, DMat3, DMat4, DVec3, Mat4, Vec3};
use threemf2::model::domain::boolean::BooleanOperation;
use threemf2::model::domain::material::{BlendMethod, Filter, TileStyle};
use threemf2::model::domain::mesh::Vertex;
use threemf2_thumbnail::parts::{
    Aabb, Base, BooleanSolid, BoundingBox, Bvh, Cap, ColorKind, Displacement, Group, HeightMap,
    Lattice, MeshPaint, Paint, Palette, Shape, Texture, TriangleTree,
};
use threemf2_thumbnail::{BeamLatticeSurface, ImplicitSurface, Rgba, Scene};

use crate::Error;
use crate::cache::SceneCache;
use crate::camera::{Camera, axes};
use crate::displacement::{Shell, Wall, height_map_words, mesh_shells, shells};
use crate::surface::ShaderSurface;
use crate::transfer::transfer_struct;
use crate::tree::ObjectTree;

const OBJECT_SIZE: usize = 52;

/// Words of a displaced triangle, see `shaders/displacement.wgsl`.
const SHELL_SIZE: usize = 38;

/// Position of the list of shapes in the record of an object.
const LIST: usize = 48;
/// Position of the number of the node.
const NODE: usize = 49;
/// Position of the open edges of a mesh.
const EDGES: usize = 50;
/// Position of the displaced triangles of a mesh.
const DISPLACED: usize = 51;

/// Most levels of boolean shapes in each other, see `MAX_LEVELS` in `shaders/boolean.wgsl`.
const MAX_LEVELS: usize = 16;

/// Steps across the longest side of a surface without a known slope, as in the thumbnails.
const IMPLICIT_STEPS: f32 = 256.0;
const MAX_STEPS: f32 = 8192.0;

/// Stands for an index that is left out.
const NONE: u32 = u32::MAX;

const HAS_COLOR: u32 = 1;
const MIRRORED: u32 = 2;
const KEEP_INSIDE: u32 = 4;
const LATTICE_COLOR: u32 = 8;

// How the clipping mesh cuts a beam or ball, as part of its kind
const BALL: u32 = 16;
const UNCUT: u32 = 32;
const REMOVED: u32 = 64;

/// The views that [`Camera::fit`] shows in exactly the right size: the default one, front, back, left,
/// right, top and bottom.
const EXACT_VIEWS: [[f32; 2]; 7] = [
    [Camera::DEFAULT_YAW, Camera::DEFAULT_PITCH],
    [90.0, 0.0],
    [270.0, 0.0],
    [0.0, 0.0],
    [180.0, 0.0],
    [90.0, 90.0],
    [90.0, -90.0],
];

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
transfer_struct!(SceneBox { node, min, max });
transfer_struct!(Draw {
    first_object,
    object_count,
    first,
    count,
});
transfer_struct!(SceneBounds {
    center,
    half_size,
    views,
});

/// The exact box around something in a scene, relative to the center of the scene.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SceneBox {
    /// The node of the tree that it belongs to.
    pub node: usize,
    pub min: Vec3,
    pub max: Vec3,
}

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

/// The size of a scene, relative to its center.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SceneBounds {
    center: Vec3,
    half_size: Vec3,
    /// The box along the axes of the camera for each of the [`EXACT_VIEWS`].
    views: [(Vec3, Vec3); EXACT_VIEWS.len()],
}

impl SceneBounds {
    /// Returns the bounds of a box, given by its center and half of its size.
    pub(crate) fn around_box(center: Vec3, half_size: Vec3) -> Self {
        let views = EXACT_VIEWS.map(|[yaw, pitch]| {
            let reach = Vec3::from_array(axes(yaw, pitch).map(|axis| axis.abs().dot(half_size)));
            (-reach, reach)
        });
        Self {
            center,
            half_size,
            views,
        }
    }

    /// Returns where the center of the scene is in the coordinates of the file.
    pub fn center(&self) -> Vec3 {
        self.center
    }

    /// Returns half of the size of the scene along the axes.
    pub fn half_size(&self) -> Vec3 {
        self.half_size
    }

    /// Returns the radius of a ball around the scene.
    pub(crate) fn radius(&self) -> f32 {
        self.half_size.length().max(f32::MIN_POSITIVE * 1e6)
    }

    /// Returns the smallest and largest corner of a box around the scene along the axes of a camera.
    pub(crate) fn along(&self, yaw: f32, pitch: f32, axes: [Vec3; 3]) -> (Vec3, Vec3) {
        if let Some(i) = EXACT_VIEWS.iter().position(|view| *view == [yaw, pitch]) {
            return self.views[i];
        }
        let reach = Vec3::from_array(axes.map(|axis| axis.abs().dot(self.half_size)));
        (-reach, reach)
    }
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
        let (center, bounds) = measure(scene, surfaces, &shells, &solid_shells)?;
        let mut packer = Packer {
            words: Vec::new(),
            world: DMat4::from_translation(-center.as_dvec3()),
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

        for ((mesh, entries), shells) in meshes.iter().zip(&shells) {
            // The section view needs the tree to find the inside
            let prepared = cache.mesh(mesh)?;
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

/// The displaced triangles of the bases of boolean shapes, by their displacement.
type SolidShells<'s> = HashMap<*const Displacement, Vec<Shell<'s>>>;

/// Returns the shells of all bases that have any.
fn solid_shells<'s>(scene: &'s Scene) -> SolidShells<'s> {
    let mut result = HashMap::new();
    for entry in scene.booleans() {
        if let Some((triangles, displacement)) = displaced_base(&entry.solid)
            && let Entry::Vacant(place) = result.entry(std::ptr::from_ref(displacement))
        {
            let order = triangles.order().iter().map(|i| *i as usize);
            let corners = triangles.triangles().iter().copied();
            place.insert(shells(order.zip(corners), displacement));
        }
    }
    result.retain(|_, shells: &mut Vec<_>| !shells.is_empty());
    result
}

/// Returns the mesh at the start of a boolean shape if it has a displacement.
fn displaced_base(solid: &BooleanSolid) -> Option<(&TriangleTree, &Displacement)> {
    match &solid.base {
        Base::Boolean(solid) => displaced_base(solid),
        Base::Mesh {
            triangles,
            displacement,
            ..
        } => Some((triangles, displacement.as_deref()?)),
    }
}

fn base_shells<'s, 'a>(
    solid: &BooleanSolid,
    shells: &'a SolidShells<'s>,
) -> Option<&'a [Shell<'s>]> {
    let (_, displacement) = displaced_base(solid)?;
    shells
        .get(&std::ptr::from_ref(displacement))
        .map(Vec::as_slice)
}

/// Returns a box that contains a boolean shape, with the space that its surface can be displaced to.
fn solid_bounds(solid: &BooleanSolid, transform: &Mat4, shells: &SolidShells) -> Aabb {
    let Some(displaced) = base_shells(solid, shells) else {
        return to_aabb(&solid.bounding_box(transform));
    };
    let base_transform = *transform * solid.base_transform;
    let unite = |a: Aabb, b: Aabb| a.union(&b);
    let mut bounds = match &solid.base {
        Base::Boolean(solid) => solid_bounds(solid, &base_transform, shells),
        Base::Mesh {
            triangles, lattice, ..
        } => {
            let transform = base_transform.as_dmat4();
            let mut bounds = mesh_bounds(triangles, &transform);
            if let Some(lattice) = lattice {
                bounds = unite(bounds, lattice_bounds(lattice, &transform));
            }
            let reach = displaced.iter().map(Shell::bounds);
            let reach = reach.fold(Aabb::EMPTY, unite);
            unite(bounds, outer_bounds(&Record::new(transform, &reach)))
        }
    };
    for operand in &solid.operands {
        let transform = (*transform * operand.transform).as_dmat4();
        let operand = mesh_bounds(&operand.triangles, &transform);
        bounds = match solid.operation {
            BooleanOperation::Union => unite(bounds, operand),
            BooleanOperation::Difference => bounds,
            BooleanOperation::Intersection => Aabb {
                min: bounds.min.max(operand.min),
                max: bounds.max.min(operand.max),
            },
        };
    }
    if bounds.min.cmple(bounds.max).all() {
        bounds
    } else {
        Aabb::EMPTY
    }
}

/// Returns the center and the size of a scene.
fn measure(
    scene: &Scene,
    surfaces: &[ShaderSurface],
    shells: &[Vec<Shell>],
    solid_shells: &SolidShells,
) -> Result<(Vec3, SceneBounds), Error> {
    let displaced: Vec<(_, Vec<Vec3>)> = scene
        .meshes()
        .into_iter()
        .zip(shells)
        .filter(|(_, shells)| !shells.is_empty())
        .map(|((_, entries), shells)| (entries, shells.iter().flat_map(Shell::reach).collect()))
        .collect();
    let along = |transform: &Mat4| -> Result<Aabb, Error> {
        let bounds = scene.bounding_box(transform)?;
        let mut bounds = Aabb {
            min: bounds.min,
            max: bounds.max,
        };
        for (entries, points) in &displaced {
            for entry in entries {
                let transform = *transform * entry.transform;
                for point in points {
                    bounds.include(transform.transform_point3(*point));
                }
            }
        }
        for entry in scene.booleans() {
            if base_shells(&entry.solid, solid_shells).is_some() {
                let solid =
                    solid_bounds(&entry.solid, &(*transform * entry.transform), solid_shells);
                bounds.min = bounds.min.min(solid.min);
                bounds.max = bounds.max.max(solid.max);
            }
        }
        for surface in surfaces {
            let (min, max) = (Vec3::from(surface.min), Vec3::from(surface.max));
            if !(min.cmple(max).all() && min.is_finite() && max.is_finite()) {
                return Err(Error::InvalidBounds);
            }
            let transform = *transform * surface.transform;
            for corner in 0..8 {
                let far = glam::BVec3::new(corner & 1 != 0, corner & 2 != 0, corner & 4 != 0);
                bounds.include(transform.transform_point3(Vec3::select(far, max, min)));
            }
        }
        Ok(bounds)
    };

    let bounds = along(&Mat4::IDENTITY)?;
    if !bounds.min.cmple(bounds.max).all() {
        return Err(Error::Empty);
    }
    let center = 0.5 * (bounds.min + bounds.max);

    let mut views = [(Vec3::ZERO, Vec3::ZERO); EXACT_VIEWS.len()];
    for (view, [yaw, pitch]) in views.iter_mut().zip(EXACT_VIEWS) {
        let [x, y, z] = axes(yaw, pitch);
        let turn = Mat4::from_mat3(glam::Mat3::from_cols(x, y, z).transpose());
        let bounds = along(&(turn * Mat4::from_translation(-center)))?;
        *view = (bounds.min, bounds.max);
    }
    let half_size = 0.5 * (bounds.max - bounds.min);
    let bounds = SceneBounds {
        center,
        half_size,
        views,
    };
    Ok((center, bounds))
}

/// A lattice with everything that places it in the scene.
type LatticeCopies<'s> = (
    &'s Lattice,
    Vec<&'s threemf2_thumbnail::parts::ImplicitEntry<'s>>,
);

/// Returns every lattice with the places it is drawn at.
fn group_lattices<'s>(scene: &'s Scene) -> Vec<LatticeCopies<'s>> {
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

/// The coordinates that the shaders use for an object. They start at its center, as the
/// single precision of the GPU is best there.
#[derive(Debug, Clone, Copy)]
struct Local {
    center: DVec3,
    bounds: Aabb,
}

impl Local {
    fn new(bounds: Aabb) -> Self {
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

    fn point(&self, point: Vec3) -> Vec3 {
        (point.as_dvec3() - self.center).as_vec3()
    }

    /// Moves a box, and makes it slightly larger to cover the rounding.
    fn bounds(&self, bounds: &Aabb) -> Aabb {
        let min = (bounds.min.as_dvec3() - self.center).as_vec3();
        let max = (bounds.max.as_dvec3() - self.center).as_vec3();
        let margin = min.abs().max(max.abs()).max_element() * 1e-6;
        Aabb {
            min: min - margin,
            max: max + margin,
        }
    }

    /// Returns the transform from these coordinates.
    fn to(self, transform: &DMat4) -> DMat4 {
        *transform * DMat4::from_translation(self.center)
    }
}

/// The record of an object, see `Object` in `shaders/common.wgsl`.
#[derive(Debug, Clone, Default)]
struct Record {
    world_from_local: DMat4,
    local_from_world: DMat4,
    min: Vec3,
    max: Vec3,
    color: u32,
    flags: u32,
    data: u32,
    nodes: u32,
    paint: u32,
    clip: [u32; 3],
    level: u32,
    is_lattice: u32,
    /// The operations of a boolean shape.
    levels: u32,
    level_count: u32,
    center: Vec3,
    step: f32,
    step_per_value: f32,
    size: f32,
    /// The shapes of a lattice to draw.
    list: u32,
    /// The number of its node in the tree, starting at 1, or 0 for none.
    node: u32,
    edges: u32,
    /// Its displaced triangles, see [`Packer::displaced`].
    displaced: u32,
}

impl Record {
    fn new(world_from_local: DMat4, bounds: &Aabb) -> Self {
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
    fn is_flat(&self) -> bool {
        !self.local_from_world.is_finite()
    }

    fn words(&self) -> [u32; OBJECT_SIZE] {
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

/// Where the data of a lattice is.
struct PackedLattice {
    data: u32,
    nodes: u32,
    paint: u32,
    clip: [u32; 3],
    flags: u32,
    /// Position of the list of the shapes to draw.
    list: u32,
    /// How many shapes in the list are whole, and how many are cut.
    listed: [u32; 2],
}

impl PackedLattice {
    fn apply(&self, record: &mut Record) {
        record.data = self.data;
        record.nodes = self.nodes;
        record.paint = self.paint;
        record.clip = self.clip;
        record.list = self.list;
        record.flags |= self.flags;
        record.is_lattice = 1;
    }
}

struct Packer {
    words: Vec<u32>,
    /// Moves the center of the scene to the origin.
    world: DMat4,
    /// Position of the palettes that are packed already, by their address.
    palettes: HashMap<*const Palette, u32>,
    /// Position of the images that are packed already, by a hash of their size and content.
    images: HashMap<u64, u32>,
    /// Position of the images of displacements that are packed already.
    height_maps: HashMap<*const HeightMap, u32>,
    /// Position of what [`Self::displaced`] packed for the bases of boolean shapes.
    displaced_bases: HashMap<*const Displacement, u32>,
    /// Position of the triangles and nodes of the parts of boolean shapes that are packed already.
    trees: HashMap<*const TriangleTree, [u32; 2]>,
    /// Position of the properties of triangles that are packed already. The order of the triangles depends
    /// on the tree.
    mesh_paints: HashMap<(*const MeshPaint, *const TriangleTree), u32>,
    boxes: Vec<SceneBox>,
    has_transparency: bool,
    problems: Vec<String>,
}

impl Packer {
    fn position(&self) -> u32 {
        self.words.len() as u32
    }

    fn floats(&mut self, values: impl IntoIterator<Item = f32>) {
        self.words.extend(values.into_iter().map(f32::to_bits));
    }

    fn write(&mut self, object: u32, record: &Record) {
        let start = object as usize * OBJECT_SIZE;
        self.words[start..start + OBJECT_SIZE].copy_from_slice(&record.words());
    }

    fn add_box(&mut self, node: u32, bounds: Aabb) {
        // Meshes that only have a beam lattice are empty
        if node > 0 && bounds.min.cmple(bounds.max).all() {
            self.boxes.push(SceneBox {
                node: node as usize - 1,
                min: bounds.min,
                max: bounds.max,
            });
        }
    }

    fn record(&mut self, transform: &Mat4, local: &Local, color: Option<Rgba>) -> Record {
        let transform = local.to(&(self.world * transform.as_dmat4()));
        let mut record = Record::new(transform, &local.bounds(&local.bounds));
        if let Some(color) = color {
            record.color = u32::from_le_bytes(color.0);
            self.has_transparency |= color.0[3] < 255;
            record.flags |= HAS_COLOR;
        }
        record
    }

    fn triangles(&mut self, corners: &[[Vec3; 3]], local: &Local) -> u32 {
        let position = self.position();
        self.words.reserve(corners.len() * 9);
        for corner in corners.iter().flatten() {
            self.floats(local.point(*corner).to_array());
        }
        position
    }

    fn edges(&mut self, edges: &[[Vertex; 2]], local: &Local) -> u32 {
        let position = self.position();
        for end in edges.iter().flatten() {
            let end = DVec3::new(end.x.value(), end.y.value(), end.z.value());
            self.floats((end - local.center).as_vec3().to_array());
        }
        position
    }

    fn nodes(&mut self, tree: &Bvh, local: &Local) -> u32 {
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
    fn tree(&mut self, tree: &TriangleTree, local: &Local) -> [u32; 2] {
        let triangles = self.triangles(tree.triangles(), local);
        [triangles, self.nodes(tree.tree(), local)]
    }

    /// Packs the shells of a mesh, see `shaders/displacement.wgsl`. Returns the position of three words: the paint
    /// without the images of displacements, a bit for each triangle that tells whether it is displaced, and the
    /// shells. [`Self::displaced_base`] adds two more.
    fn displaced(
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
    fn displaced_base(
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

    /// Packs the properties of the triangles of a mesh, in the order of the tree.
    fn mesh_paint(&mut self, paint: Option<&MeshPaint>, tree: &TriangleTree, count: usize) -> u32 {
        let Some(paint) = paint else {
            return 0;
        };
        let key = (std::ptr::from_ref(paint), std::ptr::from_ref(tree));
        if let Some(position) = self.mesh_paints.get(&key) {
            return *position;
        }

        let palette = self.palette(paint.palette());
        let items = if paint.is_uniform() {
            // Also without any triangles, as for meshes that only have a lattice
            vec![paint.triangle(0)]
        } else {
            let order = tree.order()[..count].iter();
            order.map(|i| paint.triangle(*i as usize)).collect()
        };
        let position = self.paints(palette, items);
        self.mesh_paints.insert(key, position);
        position
    }

    /// Packs the properties of triangles, beams or balls. A single one applies to all of them.
    fn paints(&mut self, palette: u32, mut items: Vec<Paint>) -> u32 {
        if items.iter().all(|item| *item == items[0]) {
            items.truncate(1);
        }
        let position = self.position();
        self.words.extend([palette, (items.len() > 1) as u32]);
        self.words.reserve(items.len() * 4);
        for paint in items {
            self.words.push(paint.group.unwrap_or(NONE));
            self.words.extend(paint.indices);
        }
        position
    }

    fn lattice(&mut self, lattice: &Lattice, local: &Local) -> PackedLattice {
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

    /// Packs a boolean shape as a list of its meshes and lattices, and one of its operations.
    fn boolean(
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

    fn palette(&mut self, palette: &Arc<Palette>) -> u32 {
        const GROUP_SIZE: usize = 6;
        let key = Arc::as_ptr(palette);
        if let Some(position) = self.palettes.get(&key) {
            return *position;
        }

        let position = self.position();
        let groups = palette.groups();
        self.words
            .resize(self.words.len() + groups.len() * GROUP_SIZE, 0);
        for (i, group) in groups.iter().enumerate() {
            let record = match group {
                Group::Colors { colors, kind } => {
                    let data = self.position();
                    for color in colors {
                        self.has_transparency |= color.is_some_and(|c| c.to_array()[3] < 1.0);
                        // A negative alpha stands for a missing color
                        self.floats(color.map_or([0.0, 0.0, 0.0, -1.0], |c| c.to_array()));
                    }
                    let kind = match kind {
                        ColorKind::BaseMaterials => 0,
                        ColorKind::CompositeMaterials => 1,
                        ColorKind::Colors => 2,
                    };
                    [kind, colors.len() as u32, data, 0, 0, 0]
                }
                Group::Texture {
                    texture,
                    coordinates,
                } => {
                    let data = self.position();
                    self.floats(coordinates.iter().flatten().copied());
                    [
                        3,
                        coordinates.len() as u32,
                        data,
                        self.texture(texture),
                        0,
                        0,
                    ]
                }
                Group::Multi {
                    layers,
                    blend_methods,
                    indices,
                } => {
                    let data = self.position();
                    for entry in indices {
                        let index = |i| entry.get(i).copied().unwrap_or(0);
                        self.words.extend((0..layers.len()).map(index));
                    }
                    let layer_data = self.position();
                    for (i, layer) in layers.iter().enumerate() {
                        let method = i.checked_sub(1).and_then(|i| blend_methods.get(i));
                        let multiply = matches!(method, Some(BlendMethod::Multiply)) as u32;
                        self.words.extend([layer.unwrap_or(NONE), multiply]);
                    }
                    let (count, layers) = (indices.len() as u32, layers.len() as u32);
                    [4, count, data, 0, layers, layer_data]
                }
            };
            let start = position as usize + i * GROUP_SIZE;
            self.words[start..start + GROUP_SIZE].copy_from_slice(&record);
        }
        self.palettes.insert(key, position);
        position
    }

    /// Packs a texture, whose images can be shared with others.
    fn texture(&mut self, texture: &Texture) -> u32 {
        let levels = texture.levels();
        if levels.is_empty() {
            let problem = format!("The image {} cannot be read", texture.name());
            if !self.problems.contains(&problem) {
                self.problems.push(problem);
            }
        }
        let mut images = Vec::new();
        self.has_transparency |= levels
            .first()
            .is_some_and(|image| image.pixels().any(|texel| texel.0[3] < 255));
        for image in levels {
            let mut hasher = DefaultHasher::new();
            image.dimensions().hash(&mut hasher);
            image.as_raw().hash(&mut hasher);
            let key = hasher.finish();
            let position = match self.images.get(&key) {
                Some(position) => *position,
                None => {
                    let position = self.position();
                    let texels = image.as_raw().as_chunks::<4>().0.iter();
                    self.words
                        .extend(texels.map(|t| u32::from_le_bytes([t[0], t[1], t[2], t[3]])));
                    self.images.insert(key, position);
                    position
                }
            };
            images.extend([image.width(), image.height(), position]);
        }

        let position = self.position();
        let style = |style| match style {
            TileStyle::Wrap => 0,
            TileStyle::Mirror => 1,
            TileStyle::Clamp => 2,
            TileStyle::None => 3,
        };
        let [u, v] = texture.tile_styles().map(style);
        let nearest = (texture.filter() == Filter::Nearest) as u32;
        self.words.extend([levels.len() as u32, u, v, nearest]);
        self.words.extend(images);
        position
    }
}

/// Returns a box around an object or part, in the coordinates that it is placed in.
/// Returns the exact box around a mesh.
fn mesh_bounds(mesh: &TriangleTree, transform: &DMat4) -> Aabb {
    let bounds = mesh.tree().bounds();
    if !(bounds.min.is_finite() && bounds.max.is_finite()) {
        return Aabb::EMPTY;
    }
    // A box stays exact unless it is turned or skewed
    let columns = [transform.x_axis, transform.y_axis, transform.z_axis];
    let is_along_axes = |column: &glam::DVec4| {
        let values = column.truncate().to_array();
        values.iter().filter(|value| **value != 0.0).count() <= 1
    };
    if columns.iter().all(is_along_axes) {
        return outer_bounds(&Record::new(*transform, &bounds));
    }
    let mut placed = Aabb::EMPTY;
    for corner in mesh.triangles().iter().flatten() {
        placed.include(transform.transform_point3(corner.as_dvec3()).as_vec3());
    }
    placed
}

/// Returns a box around a beam lattice. It is exact unless the lattice is cut or has flat ends.
fn lattice_bounds(lattice: &Lattice, transform: &DMat4) -> Aabb {
    let transform = transform.as_mat4();
    let mut bounds = BoundingBox::default();
    bounds.expand_to_include_bounds(&lattice.surface.bounds(), &transform);
    bounds.intersect(&lattice.beams.bounding_box(&transform));
    to_aabb(&bounds)
}

fn to_aabb(bounds: &BoundingBox) -> Aabb {
    Aabb {
        min: bounds.min,
        max: bounds.max,
    }
}

fn outer_bounds(part: &Record) -> Aabb {
    let mut bounds = Aabb::EMPTY;
    for corner in 0..8 {
        let far = glam::BVec3::new(corner & 1 != 0, corner & 2 != 0, corner & 4 != 0);
        let corner = Vec3::select(far, part.max, part.min).as_dvec3();
        bounds.include(part.world_from_local.transform_point3(corner).as_vec3());
    }
    bounds
}
