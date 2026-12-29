#![allow(warnings)]
mod thumbnail_generator;
pub use beam_lattice::BeamLatticeSurface;
pub use implicit::{Bounds, FromFn, ImplicitSurface, from_fn};
pub use rgba::Rgba;
pub use scene::Scene;
pub use thumbnail_generator::{ThumbnailConfig, ThumbnailGenerator};

mod bbox;
mod beam_lattice;
mod bvh;
mod camera;
mod euc;
mod implicit;
mod lighting;
mod march;
mod mesh_pipeline;
mod ray;
mod rgba;
mod scene;
#[cfg(test)]
mod test_util;
