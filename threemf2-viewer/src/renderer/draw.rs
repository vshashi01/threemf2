//! Draws what is on the GPU: scenes, layers and the guides around them.

use glam::DMat4;

use super::Renderer;
use super::globals::{MAIN, PREVIEW, SECOND_LAYER};
use super::pipelines::{ImplicitPipelines, LayerPipelines, Pipelines, SurfaceKind};
use super::target::OwnedBuffer;
use crate::layers::{CopyRanges, LayerKind, LayerView};
use crate::scene_data::Draw;
use crate::settings::{DisplacementView, Settings};

const BOX_VERTICES: u32 = 36;
/// The vertices of an arrow, see `shaders/guides.wgsl`.
const AXIS_VERTICES: u32 = 16 * 12;
/// The vertices of the lines around the build platform: two outlines and four upright edges.
const PLATFORM_VERTICES: u32 = (2 * 4 * 25 + 4) * 6;

/// Nodes that are also drawn at another place, see [`Renderer::set_previews`].
pub(super) struct Preview {
    pub(super) nodes: Vec<usize>,
    pub(super) flags: Vec<u32>,
    /// In the coordinates of the file.
    pub(super) moved: DMat4,
}

pub(super) struct GpuScene {
    /// One for each of the globals.
    pub(super) bind_groups: [wgpu::BindGroup; 4],
    pub(super) has_selection: bool,
    pub(super) has_see_through: bool,
    /// Whether some colors of the model can be seen through.
    pub(super) has_transparency: bool,
    pub(super) _words: OwnedBuffer,
    /// The flags of every node of the tree.
    pub(super) nodes: OwnedBuffer,
    /// The flags for the preview.
    pub(super) preview_nodes: OwnedBuffer,
    pub(super) previews: Vec<Preview>,
    pub(super) meshes: Vec<Draw>,
    pub(super) displaced: Vec<Draw>,
    pub(super) open_edges: Vec<Draw>,
    pub(super) lattices: Vec<Draw>,
    pub(super) cut_lattices: Vec<Draw>,
    pub(super) booleans: Vec<Draw>,
    pub(super) displaced_booleans: Vec<Draw>,
    pub(super) surfaces: Vec<(Draw, ImplicitPipelines)>,
}

/// Slices or toolpaths.
pub(super) struct GpuLayers {
    pub(super) _buffers: [OwnedBuffer; 2],
    pub(super) bind_group: wgpu::BindGroup,
    pub(super) kind: LayerKind,
    pub(super) layer_count: usize,
    pub(super) copies: Vec<CopyRanges>,
}

impl GpuScene {
    /// Returns 1 if there are colors of the model to see through.
    pub(super) fn transparency(&self, settings: &Settings) -> u32 {
        (self.has_transparency && settings.transparency) as u32
    }

    pub(super) fn is_see_through(&self, settings: &Settings) -> bool {
        self.has_see_through || self.transparency(settings) == 1
    }

    /// Draws the scene with one of the globals, which have to be written before.
    pub(super) fn draw<'p>(
        &'p self,
        pass: &mut wgpu::RenderPass,
        globals: usize,
        pipelines: &'p Pipelines,
        settings: &Settings,
    ) {
        let is_second = matches!(globals, SECOND_LAYER | PREVIEW);
        pass.set_bind_group(0, &self.bind_groups[globals], &[]);
        let mut draw_with =
            |pipeline: &dyn Fn() -> &'p wgpu::RenderPipeline, draws: &[Draw], vertices: u32| {
                // Browsers warn about draws without anything to draw
                let mut draws = draws
                    .iter()
                    .filter(|draw| draw.count > 0 && draw.object_count > 0)
                    .peekable();
                if draws.peek().is_none() {
                    return;
                }
                pass.set_pipeline(pipeline());
                for draw in draws {
                    let objects = draw.first_object..draw.first_object + draw.object_count;
                    pass.draw(
                        draw.first * vertices..(draw.first + draw.count) * vertices,
                        objects,
                    );
                }
            };

        if settings.surface {
            draw_with(
                &|| pipelines.surface(SurfaceKind::Mesh, is_second),
                &self.meshes,
                3,
            );
            if settings.displacement_view() == DisplacementView::Shape {
                draw_with(
                    &|| pipelines.surface(SurfaceKind::Displaced, is_second),
                    &self.displaced,
                    BOX_VERTICES,
                );
            }
            if settings.section.is_some_and(|section| section.is_filled) {
                let boxes: Vec<Draw> = self
                    .meshes
                    .iter()
                    .map(|draw| Draw {
                        count: draw.count.min(1),
                        ..*draw
                    })
                    .collect();
                draw_with(
                    &|| pipelines.surface(SurfaceKind::MeshSection, is_second),
                    &boxes,
                    BOX_VERTICES,
                );
            }
            draw_with(
                &|| pipelines.surface(SurfaceKind::Boolean, is_second),
                &self.booleans,
                BOX_VERTICES,
            );
            let kind = match settings.displacement_view() {
                DisplacementView::Shape => SurfaceKind::DisplacedBoolean,
                _ => SurfaceKind::Boolean,
            };
            draw_with(
                &|| pipelines.surface(kind, is_second),
                &self.displaced_booleans,
                BOX_VERTICES,
            );
        }
        draw_with(
            &|| pipelines.surface(SurfaceKind::Lattice, is_second),
            &self.lattices,
            BOX_VERTICES,
        );
        draw_with(
            &|| pipelines.surface(SurfaceKind::CutLattice, is_second),
            &self.cut_lattices,
            BOX_VERTICES,
        );
        if settings.surface {
            for (draw, surface) in &self.surfaces {
                draw_with(
                    &|| pipelines.implicit_surface(surface, is_second),
                    &[*draw],
                    BOX_VERTICES,
                );
            }
        }
        // Last, so that every kind of surface can hide it
        if settings.wireframe && !is_second {
            draw_with(&|| pipelines.wireframe(), &self.meshes, 18);
        }
        if settings.open_edge_color.is_some() && !is_second {
            draw_with(&|| pipelines.open_edges(), &self.open_edges, 6);
        }
    }
}

impl GpuLayers {
    pub(super) fn draw(
        &self,
        pass: &mut wgpu::RenderPass,
        pipelines: &LayerPipelines,
        view: &LayerView,
    ) {
        let Some(highest) = self.layer_count.checked_sub(1) else {
            return;
        };
        let highest = view.last.min(highest);
        if view.first > highest {
            return;
        }
        pass.set_bind_group(0, &self.bind_group, &[]);
        // `is_highest` is part of the instance, see `shaders/layers.wgsl`
        let parts = [(view.first..highest, 0), (highest..highest + 1, 1)];
        let mut draw = |pipeline, part: usize, buffer: usize, vertices: u32| {
            pass.set_pipeline(pipeline);
            let (layers, is_highest) = &parts[part];
            for (copy, ranges) in self.copies.iter().enumerate() {
                let range = ranges.of(layers.clone())[buffer].clone();
                if !range.is_empty() {
                    let instance = 2 * copy as u32 + is_highest;
                    let vertices = range.start * vertices..range.end * vertices;
                    pass.draw(vertices, instance..instance + 1);
                }
            }
        };
        const OUTLINES: usize = 0;
        const FILLS: usize = 1;
        // From the top, which hides most of what is below
        for part in [1, 0] {
            match self.kind {
                LayerKind::Slices => {
                    draw(&pipelines.slice_fills, part, FILLS, 3);
                    draw(&pipelines.slice_sides, part, OUTLINES, 6);
                }
                LayerKind::Toolpaths => draw(&pipelines.toolpaths, part, OUTLINES, 6),
            }
        }
        if self.kind == LayerKind::Slices {
            draw(&pipelines.slice_outlines, 1, OUTLINES, 6);
        }
    }
}

impl Renderer {
    /// Draws the axes, the grid and the build platform.
    pub(super) fn draw_guides(&self, pass: &mut wgpu::RenderPass, settings: &Settings) {
        let scene = self.scene.as_ref().map(|scene| &scene.bind_groups[MAIN]);
        let layers = self.layers.as_ref().map(|layers| &layers.bind_group);
        let Some(bind_group) = scene.or(layers) else {
            return;
        };
        let has_platform = settings
            .platform
            .is_some_and(|platform| platform.is_valid());
        if settings.origin_axes.is_none() && settings.grid_color.is_none() && !has_platform {
            return;
        }
        let pipelines = self.pipelines.guides();
        pass.set_bind_group(0, bind_group, &[]);
        if has_platform {
            pass.set_pipeline(&pipelines.floor);
            pass.draw(0..3, 0..1);
            pass.set_pipeline(&pipelines.platform);
            pass.draw(0..PLATFORM_VERTICES, 0..1);
        }
        if settings.origin_axes.is_some() {
            // The visible parts are drawn over the faint ones
            for pipeline in [&pipelines.covered_axes, &pipelines.axes] {
                pass.set_pipeline(pipeline);
                pass.draw(0..AXIS_VERTICES, 0..3);
            }
        }
        if settings.grid_color.is_some() {
            pass.set_pipeline(&pipelines.grid);
            pass.draw(0..3, 0..1);
        }
    }
}
