#![allow(warnings)]
mod thumbnail_generator;
pub use rgba::Rgba;
pub use scene::Scene;
pub use thumbnail_generator::{ThumbnailConfig, ThumbnailGenerator};

mod bbox;
mod beam_lattice_pipeline;
mod camera;
mod euc;
mod lighting;
mod mesh_pipeline;
mod rgba;
mod scene;
