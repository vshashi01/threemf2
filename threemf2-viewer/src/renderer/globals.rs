//! What the shaders need to know besides the scene.

use bytemuck::{Pod, Zeroable};
use glam::Vec4;

use crate::camera::{Camera, CameraUniform};
use crate::settings::Settings;

// What to draw, see `shaders/common.wgsl`
pub(super) const OUTPUT_NODES: u32 = 1;
pub(super) const OUTPUT_SELECTION: u32 = 2;
pub(super) const OUTPUT_DEPTH: u32 = 3;
pub(super) const OUTPUT_CORNER: u32 = 4;
pub(super) const OUTPUT_NORMAL: u32 = 7;
pub(super) const OUTPUT_EDGE: u32 = 10;

// Which surfaces to draw
pub(super) const LAYER_OPAQUE: u32 = 1;
pub(super) const LAYER_SEE_THROUGH: u32 = 2;

/// The positions of the globals for the different passes of an image.
pub(super) const MAIN: usize = 0;
pub(super) const SELECTION: usize = 1;
pub(super) const SECOND_LAYER: usize = 2;
pub(super) const PREVIEW: usize = 3;

/// Everything the shaders need besides the scene.
#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub(super) struct Globals {
    pub(super) camera: CameraUniform,
    pub(super) size: [f32; 2],
    pub(super) line_width: f32,
    pub(super) model_colors: u32,
    pub(super) mesh_color: Vec4,
    pub(super) back_face_color: Vec4,
    pub(super) lattice_color: Vec4,
    pub(super) wireframe_color: Vec4,
    /// All 0 for none.
    pub(super) support_color: Vec4,
    pub(super) open_edge_color: Vec4,
    /// The plane of the section view.
    pub(super) section: Vec4,
    /// Where the origin is, with the length of the axes in pixels in `w`.
    pub(super) origin: Vec4,
    pub(super) grid_color: Vec4,
    pub(super) platform_center: Vec4,
    pub(super) platform_size: Vec4,
    pub(super) platform_color: Vec4,
    pub(super) output: u32,
    pub(super) layer: u32,
    pub(super) opacity: f32,
    pub(super) transparency: u32,
    pub(super) line_colors: u32,
    pub(super) open_section: u32,
    pub(super) sample_offset: [f32; 2],
    pub(super) samples: f32,
    pub(super) grid_unit: f32,
    pub(super) displacement: u32,
    pub(super) padding: u32,
}

impl Globals {
    pub(super) fn new(camera: &Camera, size: [u32; 2], settings: &Settings) -> Self {
        let [platform_center, platform_size] =
            settings.platform.map_or([Vec4::ZERO; 2], |platform| {
                platform.uniform(camera.origin())
            });
        Self {
            camera: camera.uniform(size),
            size: size.map(|size| size as f32),
            line_width: settings.line_width,
            model_colors: settings.model_colors as u32,
            mesh_color: color(settings.mesh_color),
            back_face_color: color(settings.back_face_color),
            lattice_color: color(settings.beam_lattice_color),
            wireframe_color: color(settings.wireframe_color),
            support_color: settings.support_color.map_or(Vec4::ZERO, color),
            open_edge_color: settings.open_edge_color.map_or(Vec4::ZERO, color),
            section: settings
                .section
                .map_or(Vec4::ZERO, |section| section.uniform(camera)),
            origin: camera.origin().extend(settings.origin_axes.unwrap_or(0.0)),
            grid_color: settings.grid_color.map_or(Vec4::ZERO, color),
            platform_center,
            platform_size,
            platform_color: color(settings.platform_color),
            output: 0,
            layer: 0,
            opacity: settings.opacity.clamp(0.05, 0.95),
            transparency: 0,
            line_colors: settings.layers.line_colors as u32,
            open_section: settings.section.is_some_and(|section| !section.is_filled) as u32,
            sample_offset: [0.0; 2],
            samples: 1.0,
            grid_unit: settings.grid_unit,
            displacement: settings.displacement_view() as u32,
            padding: 0,
        }
    }
}

/// Everything that `shaders/resolve.wgsl` needs besides the images.
#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub(super) struct ResolveSettings {
    pub(super) outline_color: Vec4,
    pub(super) outline_width: f32,
    pub(super) padding: [u32; 3],
}

pub(super) fn color(color: [u8; 3]) -> Vec4 {
    let [r, g, b] = color.map(|c| f32::from(c) / 255.0);
    Vec4::new(r, g, b, 1.0)
}
