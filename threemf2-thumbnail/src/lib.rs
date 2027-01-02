#![allow(warnings)]
mod thumbnail_generator;
pub use beam_lattice::BeamLatticeSurface;
pub use clipped::Clipped;
pub use implicit::{Bounds, FromFn, ImplicitSurface, from_fn};
pub use rgba::Rgba;
pub use scene::Scene;
pub use thumbnail_generator::{ThumbnailConfig, ThumbnailGenerator};
pub use triangles::MeshDistance;

/// The parts of a [`Scene`], for renderers other than the one of this crate.
///
/// Only meant for `threemf2-viewer`: this can change at any time.
#[cfg(feature = "scene-parts")]
pub mod parts {
    pub use crate::bbox::BoundingBox;
    pub use crate::beam_lattice::{Beam, Cap, Shape};
    pub use crate::boolean::{Base, BooleanSolid, Operand};
    pub use crate::bvh::{Aabb, Bvh, Node};
    pub use crate::height_map::{DisplacedCorner, DisplacedTriangle, Displacement, HeightMap};
    pub use crate::materials::{ColorKind, Group, MeshPaint, Paint, Palette};
    pub use crate::scene::{
        BooleanEntry, ImplicitEntry, Lattice, LatticeClip, MeshEntry, NodeRole, SceneMesh,
        SceneNode, TreeSource,
    };
    pub use crate::scene::{is_root_part, to_mat4, vertex_position};
    pub use crate::texture::Texture;
    pub use crate::triangles::TriangleTree;
}

mod bbox;
mod beam_lattice;
mod boolean;
mod bvh;
mod camera;
mod clipped;
mod displacement;
mod euc;
#[cfg(feature = "scene-parts")]
mod height_map;
mod implicit;
mod lighting;
mod march;
mod materials;
mod mesh_list;
mod mesh_pipeline;
mod ray;
mod rgba;
mod scene;
mod smoothing;
#[cfg(test)]
mod test_util;
mod texture;
mod triangles;
