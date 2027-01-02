//! The shaders and how the GPU runs them.

use std::borrow::Cow;
use std::cell::OnceCell;

use super::globals::ResolveSettings;
use super::target::{COLOR_FORMAT, DEPTH_FORMAT, LAYER_FORMATS, SUM_FORMAT};
use crate::surface::ShaderSurface;

const SRGB: &str = include_str!("../shaders/srgb.wgsl");
const COMMON: &[&str] = &[
    include_str!("../shaders/common.wgsl"),
    SRGB,
    include_str!("../shaders/paint.wgsl"),
];
const SCENE: &[&str] = &[
    include_str!("../shaders/mesh.wgsl"),
    include_str!("../shaders/trace.wgsl"),
    include_str!("../shaders/lattice.wgsl"),
    include_str!("../shaders/boolean.wgsl"),
];
const FLAT_SOLID: &str = include_str!("../shaders/flat_solid.wgsl");
const DISPLACED_SOLID: &str = include_str!("../shaders/displaced_solid.wgsl");
const DISPLACEMENT: &str = include_str!("../shaders/displacement.wgsl");
const IMPLICIT: &str = include_str!("../shaders/implicit.wgsl");
const IMPLICIT_ENTRIES: [&str; 2] = ["vertex_object_box", "fragment_implicit"];
const LAYERS: &str = include_str!("../shaders/layers.wgsl");
const GUIDES: &str = include_str!("../shaders/guides.wgsl");
const SEE_THROUGH: &str = include_str!("../shaders/see_through.wgsl");
const RESOLVE: &str = include_str!("../shaders/resolve.wgsl");

/// The pipelines for scenes. Each is only created when something is drawn with it for the first time, as
/// browsers can take seconds for one.
pub(super) struct Pipelines {
    pub(super) device: wgpu::Device,
    pub(super) layout: wgpu::PipelineLayout,
    pub(super) module: wgpu::ShaderModule,
    pub(super) wireframe: OnceCell<wgpu::RenderPipeline>,
    pub(super) open_edges: OnceCell<wgpu::RenderPipeline>,
    pub(super) guides: OnceCell<GuidePipelines>,
    /// For every [`SurfaceKind`], for solid and see-through surfaces.
    pub(super) surfaces: [[OnceCell<wgpu::RenderPipeline>; 2]; 7],
    /// Only for displaced triangles.
    pub(super) displacement: OnceCell<wgpu::ShaderModule>,
    /// Only for boolean shapes with displaced triangles.
    pub(super) displaced_solid: OnceCell<wgpu::ShaderModule>,
}

/// The pipelines for the axes, the grid and the build platform.
pub(super) struct GuidePipelines {
    pub(super) axes: wgpu::RenderPipeline,
    pub(super) covered_axes: wgpu::RenderPipeline,
    pub(super) grid: wgpu::RenderPipeline,
    pub(super) platform: wgpu::RenderPipeline,
    pub(super) floor: wgpu::RenderPipeline,
}

/// How a pipeline changes the image.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Blending {
    /// Covers what is behind it.
    Solid,
    /// Mixes its color with the image, and leaves the depth as it is.
    Mixed,
    /// Is added up, see `shaders/see_through.wgsl`.
    SeeThrough,
}

#[derive(Debug, Clone, Copy)]
pub(super) enum SurfaceKind {
    Mesh,
    MeshSection,
    Lattice,
    CutLattice,
    Boolean,
    Displaced,
    /// A boolean shape with displaced triangles.
    DisplacedBoolean,
}

/// The pipelines for a surface with its own code.
pub(super) struct ImplicitPipelines {
    pub(super) module: wgpu::ShaderModule,
    pub(super) solid: wgpu::RenderPipeline,
    pub(super) see_through: OnceCell<wgpu::RenderPipeline>,
}

/// Adds up the passes, and shows their average with the outline.
pub(super) struct Resolve {
    pub(super) sum: wgpu::RenderPipeline,
    pub(super) pipeline: wgpu::RenderPipeline,
    pub(super) settings: wgpu::Buffer,
}

pub(super) struct LayerPipelines {
    pub(super) slice_sides: wgpu::RenderPipeline,
    pub(super) slice_fills: wgpu::RenderPipeline,
    pub(super) slice_outlines: wgpu::RenderPipeline,
    pub(super) toolpaths: wgpu::RenderPipeline,
}

impl LayerPipelines {
    pub(super) fn new(device: &wgpu::Device, layout: &wgpu::PipelineLayout) -> Self {
        let module = shader(device, "layers", &[COMMON[0], LAYERS]);
        let pipeline = |vertex, fragment| {
            scene_pipeline(
                device,
                layout,
                &module,
                [vertex, fragment],
                Blending::Solid,
                wgpu::CompareFunction::Less,
            )
        };
        Self {
            slice_sides: pipeline("vertex_slice_side", "fragment_slice"),
            slice_fills: pipeline("vertex_slice_fill", "fragment_slice"),
            slice_outlines: pipeline("vertex_slice_outline", "fragment_line"),
            toolpaths: pipeline("vertex_toolpath", "fragment_line"),
        }
    }
}

impl Pipelines {
    pub(super) fn new(device: &wgpu::Device, bind_group_layout: &wgpu::BindGroupLayout) -> Self {
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("scene"),
            bind_group_layouts: &[Some(bind_group_layout)],
            immediate_size: 0,
        });
        let module = shader(device, "scene", &[COMMON, SCENE, &[FLAT_SOLID]].concat());
        Self {
            wireframe: OnceCell::new(),
            open_edges: Default::default(),
            guides: OnceCell::new(),
            surfaces: Default::default(),
            displacement: OnceCell::new(),
            displaced_solid: OnceCell::new(),
            device: device.clone(),
            layout,
            module,
        }
    }

    fn create(
        &self,
        module: &wgpu::ShaderModule,
        entries: [&str; 2],
        is_see_through: bool,
    ) -> wgpu::RenderPipeline {
        scene_pipeline(
            &self.device,
            &self.layout,
            module,
            entries,
            if is_see_through {
                Blending::SeeThrough
            } else {
                Blending::Solid
            },
            wgpu::CompareFunction::Less,
        )
    }

    pub(super) fn wireframe(&self) -> &wgpu::RenderPipeline {
        let entries = ["vertex_wireframe", "fragment_wireframe"];
        self.wireframe
            .get_or_init(|| self.create(&self.module, entries, false))
    }

    pub(super) fn open_edges(&self) -> &wgpu::RenderPipeline {
        let entries = ["vertex_open_edge", "fragment_open_edge"];
        self.open_edges.get_or_init(|| {
            scene_pipeline(
                &self.device,
                &self.layout,
                &self.module,
                entries,
                Blending::Solid,
                // They also show behind something else
                wgpu::CompareFunction::Always,
            )
        })
    }

    pub(super) fn guides(&self) -> &GuidePipelines {
        self.guides.get_or_init(|| {
            use wgpu::CompareFunction::{Always, Less};
            let module = shader(&self.device, "guides", &[COMMON[0], GUIDES]);
            let pipeline = |entries, blending, depth| {
                scene_pipeline(
                    &self.device,
                    &self.layout,
                    &module,
                    entries,
                    blending,
                    depth,
                )
            };
            GuidePipelines {
                axes: pipeline(["vertex_axis", "fragment_axis"], Blending::Solid, Less),
                covered_axes: pipeline(
                    ["vertex_axis", "fragment_covered_axis"],
                    Blending::Mixed,
                    Always,
                ),
                grid: pipeline(["vertex_grid", "fragment_grid"], Blending::Mixed, Less),
                platform: pipeline(
                    ["vertex_platform", "fragment_platform"],
                    Blending::Solid,
                    Less,
                ),
                floor: pipeline(["vertex_grid", "fragment_floor"], Blending::Mixed, Less),
            }
        })
    }

    pub(super) fn surface(&self, kind: SurfaceKind, is_see_through: bool) -> &wgpu::RenderPipeline {
        let entries = match kind {
            SurfaceKind::Mesh => ["vertex_mesh", "fragment_mesh"],
            SurfaceKind::MeshSection => ["vertex_mesh_section", "fragment_mesh_section"],
            SurfaceKind::Lattice => ["vertex_lattice", "fragment_uncut_lattice"],
            SurfaceKind::CutLattice => ["vertex_lattice", "fragment_cut_lattice"],
            SurfaceKind::Boolean | SurfaceKind::DisplacedBoolean => {
                ["vertex_object_box", "fragment_boolean"]
            }
            SurfaceKind::Displaced => ["vertex_shell", "fragment_shell"],
        };
        let module = || match kind {
            SurfaceKind::Displaced => self.displacement.get_or_init(|| {
                let sources = [COMMON, &[DISPLACEMENT]].concat();
                shader(&self.device, "displacement", &sources)
            }),
            SurfaceKind::DisplacedBoolean => self.displaced_solid.get_or_init(|| {
                let sources = [COMMON, SCENE, &[DISPLACEMENT, DISPLACED_SOLID]].concat();
                shader(&self.device, "displaced solid", &sources)
            }),
            _ => &self.module,
        };
        self.surfaces[kind as usize][is_see_through as usize]
            .get_or_init(|| self.create(module(), entries, is_see_through))
    }

    pub(super) fn implicit_surface<'p>(
        &self,
        surface: &'p ImplicitPipelines,
        is_see_through: bool,
    ) -> &'p wgpu::RenderPipeline {
        if !is_see_through {
            return &surface.solid;
        }
        surface
            .see_through
            .get_or_init(|| self.create(&surface.module, IMPLICIT_ENTRIES, true))
    }

    /// Creates the pipeline for a surface with its own code, which can be invalid.
    pub(super) fn implicit(&self, surface: &ShaderSurface) -> ImplicitPipelines {
        let gradient = if surface.has_gradient {
            "let gradient = surface_gradient(p);
            if dot(gradient, gradient) > 0.0 { return gradient; }"
        } else {
            ""
        };
        let color = if surface.has_color {
            "vec4f(surface_color(p), 1.0)"
        } else {
            "NO_COLOR"
        };
        let glue = format!(
            "fn value_at(p: vec3f) -> f32 {{ return surface_value(p); }}
            fn gradient_at(p: vec3f, size: f32) -> vec3f {{
                {gradient}
                return estimate_gradient(p, size);
            }}
            fn color_at(p: vec3f) -> vec4f {{ return {color}; }}"
        );
        let sources = [COMMON, &[surface.wgsl.as_str(), &glue, IMPLICIT]].concat();
        let module = shader(&self.device, "implicit surface", &sources);
        ImplicitPipelines {
            solid: self.create(&module, IMPLICIT_ENTRIES, false),
            see_through: OnceCell::new(),
            module,
        }
    }
}

/// Creates the pipeline that puts the see-through surfaces over the image.
pub(super) fn see_through_pipeline(device: &wgpu::Device) -> wgpu::RenderPipeline {
    let module = shader(device, "see-through", &[SEE_THROUGH]);
    let blend = wgpu::BlendState {
        color: wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::SrcAlpha,
            dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
            operation: wgpu::BlendOperation::Add,
        },
        alpha: wgpu::BlendComponent::OVER,
    };
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("see-through"),
        layout: None,
        vertex: wgpu::VertexState {
            module: &module,
            entry_point: Some("vertex_see_through"),
            compilation_options: Default::default(),
            buffers: &[],
        },
        primitive: Default::default(),
        depth_stencil: None,
        multisample: Default::default(),
        fragment: Some(wgpu::FragmentState {
            module: &module,
            entry_point: Some("fragment_see_through"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format: COLOR_FORMAT,
                blend: Some(blend),
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        multiview_mask: None,
        cache: None,
    })
}

impl Resolve {
    pub(super) fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let module = shader(device, "resolve", &[SRGB, RESOLVE]);
        let pipeline = |label, entry_point, target: wgpu::ColorTargetState| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: None,
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some("vertex_resolve"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some(entry_point),
                    compilation_options: Default::default(),
                    targets: &[Some(target)],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let added = wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::One,
            dst_factor: wgpu::BlendFactor::One,
            operation: wgpu::BlendOperation::Add,
        };
        let sum_target = wgpu::ColorTargetState {
            format: SUM_FORMAT,
            blend: Some(wgpu::BlendState {
                color: added,
                alpha: added,
            }),
            write_mask: wgpu::ColorWrites::ALL,
        };
        let sum = pipeline("sum", "fragment_sum", sum_target);
        let pipeline = pipeline("resolve", "fragment_resolve", format.into());
        let settings = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("resolve"),
            size: size_of::<ResolveSettings>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self {
            sum,
            pipeline,
            settings,
        }
    }
}

fn shader(device: &wgpu::Device, label: &str, sources: &[&str]) -> wgpu::ShaderModule {
    device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some(label),
        source: wgpu::ShaderSource::Wgsl(Cow::Owned(sources.join("\n"))),
    })
}

fn scene_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    module: &wgpu::ShaderModule,
    [vertex, fragment]: [&str; 2],
    blending: Blending,
    depth_compare: wgpu::CompareFunction,
) -> wgpu::RenderPipeline {
    // See `shaders/see_through.wgsl`
    let blended = |format, [src_factor, dst_factor]: [wgpu::BlendFactor; 2]| {
        let component = wgpu::BlendComponent {
            src_factor,
            dst_factor,
            operation: wgpu::BlendOperation::Add,
        };
        Some(wgpu::ColorTargetState {
            format,
            blend: Some(wgpu::BlendState {
                color: component,
                alpha: component,
            }),
            write_mask: wgpu::ColorWrites::ALL,
        })
    };
    use wgpu::BlendFactor::{One, OneMinusSrc, Zero};
    let targets: &[_] = match blending {
        Blending::Solid => &[Some(COLOR_FORMAT.into())],
        Blending::Mixed => &[Some(wgpu::ColorTargetState {
            format: COLOR_FORMAT,
            blend: Some(wgpu::BlendState::ALPHA_BLENDING),
            write_mask: wgpu::ColorWrites::ALL,
        })],
        Blending::SeeThrough => &[
            blended(LAYER_FORMATS[0], [One, One]),
            blended(LAYER_FORMATS[1], [Zero, OneMinusSrc]),
        ],
    };
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(fragment),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module,
            entry_point: Some(vertex),
            compilation_options: Default::default(),
            buffers: &[],
        },
        primitive: Default::default(),
        depth_stencil: Some(wgpu::DepthStencilState {
            format: DEPTH_FORMAT,
            depth_write_enabled: Some(
                blending == Blending::Solid && depth_compare != wgpu::CompareFunction::Always,
            ),
            depth_compare: Some(depth_compare),
            stencil: Default::default(),
            bias: Default::default(),
        }),
        multisample: Default::default(),
        fragment: Some(wgpu::FragmentState {
            module,
            entry_point: Some(fragment),
            compilation_options: Default::default(),
            targets,
        }),
        multiview_mask: None,
        cache: None,
    })
}
