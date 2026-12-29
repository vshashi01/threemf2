#![allow(warnings)]
mod thumbnail_generator;
pub use beam_lattice::BeamLatticeSurface;
pub use clipped::Clipped;
pub use implicit::{Bounds, FromFn, ImplicitSurface, from_fn};
pub use rgba::Rgba;
pub use scene::Scene;
pub use thumbnail_generator::{ThumbnailConfig, ThumbnailGenerator};
pub use triangles::MeshDistance;

mod bbox;
mod beam_lattice;
mod boolean;
mod bvh;
mod camera;
mod clipped;
mod displacement;
mod euc;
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
