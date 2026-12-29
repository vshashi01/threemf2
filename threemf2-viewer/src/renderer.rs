use std::borrow::Cow;
use std::sync::{Arc, Mutex};
use std::task::{Poll, Waker};

use bytemuck::{Pod, Zeroable};
use glam::Vec4;
use wgpu::util::DeviceExt;

use crate::Error;
use crate::camera::{Camera, CameraUniform};
use crate::scene_data::{Draw, SceneData};
use crate::surface::ShaderSurface;
use crate::tree::{ObjectTree, Selection};

const COMMON: &[&str] = &[
    include_str!("shaders/common.wgsl"),
    include_str!("shaders/paint.wgsl"),
];
const SCENE: &[&str] = &[
    include_str!("shaders/mesh.wgsl"),
    include_str!("shaders/trace.wgsl"),
    include_str!("shaders/lattice.wgsl"),
    include_str!("shaders/boolean.wgsl"),
];
const IMPLICIT: &str = include_str!("shaders/implicit.wgsl");
const RESOLVE: &str = include_str!("shaders/resolve.wgsl");

/// The format that the scene is drawn in, before it is shrunk to its final size. The colors are sRGB,
/// also while they are lit and averaged, as in the thumbnails.
const COLOR_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;

const MAX_SMOOTHING: u32 = 4;
const MAX_OUTLINE_WIDTH: f32 = 16.0;

/// Most pixels to draw, to limit the memory for the smoothed image.
const MAX_PIXELS: u64 = 1 << 25;

const BOX_VERTICES: u32 = 36;

/// How to draw a scene. The defaults are those of the thumbnails.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Settings {
    pub background_color: [u8; 3],
    /// Color of everything without a color of its own, except beam lattices.
    pub mesh_color: [u8; 3],
    /// Color of the triangles of meshes that are seen from behind.
    pub back_face_color: [u8; 3],
    pub beam_lattice_color: [u8; 3],
    pub wireframe_color: [u8; 3],
    /// Color of the outline around selected objects. It is also visible through other objects.
    pub outline_color: [u8; 3],
    /// Width of the outline in pixels, at most 16.
    pub outline_width: f32,
    /// Draws the objects with the colors of the model.
    pub model_colors: bool,
    /// Draws the edges of meshes. Other kinds of objects have none.
    pub wireframe: bool,
    /// Draws the surface of everything but beam lattices, which are always drawn.
    pub surface: bool,
    /// Smooths edges and thin parts by drawing the image this many times larger in both directions
    /// and shrinking it, from 1 to 4.
    pub smoothing: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            background_color: [245, 245, 245],
            mesh_color: [100, 149, 237],
            back_face_color: [128, 128, 128],
            beam_lattice_color: [255, 255, 0],
            wireframe_color: [0, 0, 0],
            outline_color: [255, 0, 170],
            outline_width: 3.0,
            model_colors: true,
            wireframe: false,
            surface: true,
            smoothing: 1,
        }
    }
}

impl Settings {
    /// Returns settings that draw all surfaces and no lines, to find out where objects are.
    fn only_surfaces(&self) -> Self {
        Self {
            surface: true,
            wireframe: false,
            ..*self
        }
    }
}

// What to draw, see `shaders/common.wgsl`
const OUTPUT_NODES: u32 = 1;
const OUTPUT_SELECTION: u32 = 2;

/// Everything the shaders need besides the scene.
#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct Globals {
    camera: CameraUniform,
    size: [f32; 2],
    line_width: f32,
    model_colors: u32,
    mesh_color: Vec4,
    back_face_color: Vec4,
    lattice_color: Vec4,
    wireframe_color: Vec4,
    output: u32,
    padding: [u32; 3],
}

impl Globals {
    fn new(camera: &Camera, size: [u32; 2], smoothing: u32, settings: &Settings) -> Self {
        Self {
            camera: camera.uniform(size[0], size[1]),
            size: size.map(|size| size as f32),
            line_width: smoothing as f32,
            model_colors: settings.model_colors as u32,
            mesh_color: color(settings.mesh_color),
            back_face_color: color(settings.back_face_color),
            lattice_color: color(settings.beam_lattice_color),
            wireframe_color: color(settings.wireframe_color),
            output: 0,
            padding: [0; 3],
        }
    }
}

/// Everything that `shaders/resolve.wgsl` needs besides the images.
#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct ResolveSettings {
    outline_color: Vec4,
    outline_width: f32,
    factor: u32,
    padding: [u32; 2],
}

/// Draws scenes on the GPU.
pub struct Renderer {
    device: wgpu::Device,
    queue: wgpu::Queue,
    globals: wgpu::Buffer,
    /// Like `globals`, to draw where the selected objects are.
    selection_globals: wgpu::Buffer,
    layout: wgpu::BindGroupLayout,
    pipelines: Pipelines,
    resolve: Resolve,
    scene: Option<GpuScene>,
    target: Option<Target>,
}

struct Pipelines {
    layout: wgpu::PipelineLayout,
    mesh: wgpu::RenderPipeline,
    wireframe: wgpu::RenderPipeline,
    lattice: wgpu::RenderPipeline,
    cut_lattice: wgpu::RenderPipeline,
    boolean: wgpu::RenderPipeline,
}

/// Shrinks the image to its final size and draws the outline.
struct Resolve {
    pipeline: wgpu::RenderPipeline,
    settings: wgpu::Buffer,
}

struct GpuScene {
    bind_group: wgpu::BindGroup,
    /// The same with the other globals.
    selection_bind_group: wgpu::BindGroup,
    has_selection: bool,
    /// The flags of every node of the tree.
    nodes: wgpu::Buffer,
    meshes: Vec<Draw>,
    lattices: Vec<Draw>,
    cut_lattices: Vec<Draw>,
    booleans: Vec<Draw>,
    surfaces: Vec<(Draw, wgpu::RenderPipeline)>,
}

/// The images that the scene is drawn into.
struct Target {
    size: [u32; 2],
    smoothing: u32,
    color: wgpu::TextureView,
    depth: wgpu::TextureView,
    /// Where the selected objects are, with a depth of its own.
    selection: Option<[wgpu::TextureView; 2]>,
    resolve: wgpu::BindGroup,
}

/// Opens a GPU for a [`Renderer`], with buffers as large as it allows.
pub async fn request_device(adapter: &wgpu::Adapter) -> Result<(wgpu::Device, wgpu::Queue), Error> {
    let available = adapter.limits();
    adapter
        .request_device(&wgpu::DeviceDescriptor {
            label: Some("threemf2-viewer"),
            required_limits: wgpu::Limits {
                max_buffer_size: available.max_buffer_size,
                max_storage_buffer_binding_size: available.max_storage_buffer_binding_size,
                max_texture_dimension_2d: available.max_texture_dimension_2d,
                ..Default::default()
            },
            ..Default::default()
        })
        .await
        .map_err(|error| Error::NoGpu(error.to_string()))
}

impl Renderer {
    /// Creates a renderer for targets with the given format.
    ///
    /// The format should not convert to sRGB (such as `Bgra8Unorm`), as the colors are sRGB already.
    pub fn new(device: wgpu::Device, queue: wgpu::Queue, format: wgpu::TextureFormat) -> Self {
        let uniform = |label| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: size_of::<Globals>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let globals = uniform("globals");
        let selection_globals = uniform("selection globals");
        let buffer_layout = |binding, ty| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
            ty: wgpu::BindingType::Buffer {
                ty,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("scene"),
            entries: &[
                buffer_layout(0, wgpu::BufferBindingType::Uniform),
                buffer_layout(1, wgpu::BufferBindingType::Storage { read_only: true }),
                buffer_layout(2, wgpu::BufferBindingType::Storage { read_only: true }),
            ],
        });
        let pipelines = Pipelines::new(&device, &layout);
        let resolve = Resolve::new(&device, format);
        Self {
            device,
            queue,
            globals,
            selection_globals,
            layout,
            pipelines,
            resolve,
            scene: None,
            target: None,
        }
    }

    pub fn device(&self) -> &wgpu::Device {
        &self.device
    }

    pub fn queue(&self) -> &wgpu::Queue {
        &self.queue
    }

    /// Replaces the scene.
    ///
    /// Fails without changing it if the new one is too large for the GPU, or if the code of one of its
    /// surfaces does not compile.
    pub async fn set_scene(&mut self, data: &SceneData) -> Result<(), Error> {
        let limits = self.device.limits();
        let available = limits
            .max_buffer_size
            .min(limits.max_storage_buffer_binding_size);
        let needed = data.size_in_bytes();
        if needed > available {
            return Err(Error::TooLarge { needed, available });
        }

        let mut surfaces = Vec::with_capacity(data.surfaces.len());
        for (draw, surface) in &data.surfaces {
            let scope = self.device.push_error_scope(wgpu::ErrorFilter::Validation);
            let pipeline = self.pipelines.surface(&self.device, surface);
            if let Some(error) = scope.pop().await {
                return Err(Error::InvalidSurface(error.to_string()));
            }
            surfaces.push((*draw, pipeline));
        }

        let words = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("scene"),
                contents: bytemuck::cast_slice(&data.words),
                usage: wgpu::BufferUsages::STORAGE,
            });
        let nodes = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("nodes"),
                contents: bytemuck::cast_slice(&Selection::default().flags(data.tree())),
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            });
        let bind_group = |globals: &wgpu::Buffer| {
            self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("scene"),
                layout: &self.layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: globals.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: words.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: nodes.as_entire_binding(),
                    },
                ],
            })
        };
        self.scene = Some(GpuScene {
            bind_group: bind_group(&self.globals),
            selection_bind_group: bind_group(&self.selection_globals),
            has_selection: false,
            nodes,
            meshes: data.meshes.clone(),
            lattices: data.lattices.clone(),
            cut_lattices: data.cut_lattices.clone(),
            booleans: data.booleans.clone(),
            surfaces,
        });
        Ok(())
    }

    /// Shows a selection. The tree must be the one of the current scene.
    pub fn select(&mut self, tree: &ObjectTree, selection: &Selection) {
        if let Some(scene) = &mut self.scene {
            scene.has_selection = !selection.selected.is_empty();
            let flags = selection.flags(tree);
            self.queue
                .write_buffer(&scene.nodes, 0, bytemuck::cast_slice(&flags));
        }
    }

    /// Returns the node of the tree that is visible at a pixel of an image of the given size, or `None` for
    /// the background. For a boolean shape, it is the base or operand that the surface comes from.
    pub async fn pick(
        &self,
        size: [u32; 2],
        camera: &Camera,
        settings: &Settings,
        [x, y]: [u32; 2],
    ) -> Result<Option<usize>, Error> {
        let Some(scene) = &self.scene else {
            return Ok(None);
        };
        if x >= size[0] || y >= size[1] {
            return Ok(None);
        }
        // Lines are hard to hit, so what is between them counts
        let settings = settings.only_surfaces();
        let globals = Globals {
            output: OUTPUT_NODES,
            ..Globals::new(camera, size, 1, &settings)
        };
        self.queue
            .write_buffer(&self.globals, 0, bytemuck::bytes_of(&globals));

        let texture = |format, usage| {
            self.device
                .create_texture(&texture_descriptor(size, format, usage))
        };
        let usage = wgpu::TextureUsages::RENDER_ATTACHMENT;
        let color = texture(COLOR_FORMAT, usage | wgpu::TextureUsages::COPY_SRC);
        let depth = texture(DEPTH_FORMAT, usage).create_view(&Default::default());
        let mut encoder = self.device.create_command_encoder(&Default::default());
        let view = color.create_view(&Default::default());
        let mut pass = scene_pass(&mut encoder, &view, &depth, wgpu::Color::TRANSPARENT);
        pass.set_scissor_rect(x, y, 1, 1);
        scene.draw(&mut pass, &scene.bind_group, &self.pipelines, &settings);
        drop(pass);

        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("node"),
            size: 4,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                origin: wgpu::Origin3d { x, y, z: 0 },
                ..color.as_image_copy()
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: Default::default(),
            },
            wgpu::Extent3d::default(),
        );
        self.queue.submit([encoder.finish()]);
        self.wait_for(&buffer).await?;
        let bytes = buffer
            .get_mapped_range(..)
            .map_err(|error| Error::NoGpu(error.to_string()))?;
        let node: u32 = bytemuck::pod_read_unaligned(&bytes);
        Ok((node as usize).checked_sub(1))
    }

    /// Waits until a buffer can be read.
    async fn wait_for(&self, buffer: &wgpu::Buffer) -> Result<(), Error> {
        type State = (Option<Result<(), wgpu::BufferAsyncError>>, Option<Waker>);
        let state = Arc::new(Mutex::new(State::default()));
        let shared = state.clone();
        buffer.map_async(wgpu::MapMode::Read, .., move |result| {
            let mut state = shared.lock().unwrap_or_else(|error| error.into_inner());
            state.0 = Some(result);
            let waker = state.1.take();
            drop(state);
            if let Some(waker) = waker {
                waker.wake();
            }
        });
        // Browsers do this on their own
        #[cfg(not(target_arch = "wasm32"))]
        self.device
            .poll(wgpu::PollType::wait_indefinitely())
            .map_err(|error| Error::NoGpu(error.to_string()))?;
        std::future::poll_fn(|context| {
            let mut state = state.lock().unwrap_or_else(|error| error.into_inner());
            match state.0.take() {
                Some(result) => Poll::Ready(result),
                None => {
                    state.1 = Some(context.waker().clone());
                    Poll::Pending
                }
            }
        })
        .await
        .map_err(|error| Error::NoGpu(error.to_string()))
    }

    /// Draws the scene into a target of the given size.
    pub fn render(
        &mut self,
        view: &wgpu::TextureView,
        [width, height]: [u32; 2],
        camera: &Camera,
        settings: &Settings,
    ) {
        if width == 0 || height == 0 {
            return;
        }
        let smoothing = self.smoothing([width, height], settings);
        let size = [width * smoothing, height * smoothing];
        let outline_width = settings.outline_width.clamp(0.0, MAX_OUTLINE_WIDTH);
        let has_outline =
            outline_width > 0.0 && self.scene.as_ref().is_some_and(|scene| scene.has_selection);
        // The images for the outline are kept, as selections change often
        let fits = |target: &Target| {
            target.size == size
                && target.smoothing == smoothing
                && (target.selection.is_some() || !has_outline)
        };
        if !self.target.as_ref().is_some_and(fits) {
            self.target = Some(self.create_target(size, smoothing, has_outline));
        }
        let Some(target) = &self.target else {
            return;
        };

        let globals = Globals::new(camera, size, smoothing, settings);
        self.queue
            .write_buffer(&self.globals, 0, bytemuck::bytes_of(&globals));
        let resolve = ResolveSettings {
            outline_color: color(settings.outline_color),
            outline_width: if has_outline { outline_width } else { 0.0 },
            factor: smoothing,
            padding: [0; 2],
        };
        self.queue
            .write_buffer(&self.resolve.settings, 0, bytemuck::bytes_of(&resolve));

        let mut encoder = self.device.create_command_encoder(&Default::default());
        let [r, g, b] = settings.background_color.map(|c| f64::from(c) / 255.0);
        let background = wgpu::Color { r, g, b, a: 1.0 };
        let mut pass = scene_pass(&mut encoder, &target.color, &target.depth, background);
        if let Some(scene) = &self.scene {
            scene.draw(&mut pass, &scene.bind_group, &self.pipelines, settings);
        }
        drop(pass);

        if let (true, Some(scene), Some([color, depth])) =
            (has_outline, &self.scene, &target.selection)
        {
            let settings = settings.only_surfaces();
            let globals = Globals {
                output: OUTPUT_SELECTION,
                ..Globals::new(camera, [width, height], 1, &settings)
            };
            self.queue
                .write_buffer(&self.selection_globals, 0, bytemuck::bytes_of(&globals));
            let mut pass = scene_pass(&mut encoder, color, depth, wgpu::Color::TRANSPARENT);
            let bind_group = &scene.selection_bind_group;
            scene.draw(&mut pass, bind_group, &self.pipelines, &settings);
        }

        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("resolve"),
            color_attachments: &[Some(attachment(view, wgpu::Color::BLACK))],
            ..Default::default()
        });
        pass.set_pipeline(&self.resolve.pipeline);
        pass.set_bind_group(0, &target.resolve, &[]);
        pass.draw(0..3, 0..1);
        drop(pass);
        self.queue.submit([encoder.finish()]);
    }

    /// Draws the scene and returns its pixels, 4 bytes (RGBA) each. The renderer must have been created
    /// for `Rgba8Unorm`.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn render_to_pixels(
        &mut self,
        size: [u32; 2],
        camera: &Camera,
        settings: &Settings,
    ) -> Result<Vec<u8>, Error> {
        let [width, height] = size;
        let gpu_error = |error: &dyn std::fmt::Display| Error::NoGpu(error.to_string());
        let texture = self.device.create_texture(&texture_descriptor(
            size,
            wgpu::TextureFormat::Rgba8Unorm,
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        ));
        self.render(
            &texture.create_view(&Default::default()),
            size,
            camera,
            settings,
        );

        let row = (width * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("pixels"),
            size: u64::from(row) * u64::from(height),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = self.device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(row),
                    rows_per_image: None,
                },
            },
            texture.size(),
        );
        self.queue.submit([encoder.finish()]);
        // Reading below reports any problem
        buffer.map_async(wgpu::MapMode::Read, .., |_| {});
        self.device
            .poll(wgpu::PollType::wait_indefinitely())
            .map_err(|error| gpu_error(&error))?;
        let bytes = buffer
            .get_mapped_range(..)
            .map_err(|error| gpu_error(&error))?;
        Ok(bytes
            .chunks_exact(row as usize)
            .flat_map(|row| &row[..width as usize * 4])
            .copied()
            .collect())
    }

    /// Returns how many times larger to draw the image, as far as the GPU allows.
    fn smoothing(&self, [width, height]: [u32; 2], settings: &Settings) -> u32 {
        let limit = self.device.limits().max_texture_dimension_2d;
        let fits = |factor: &u32| {
            let pixels = u64::from(width * factor) * u64::from(height * factor);
            width.max(height) * factor <= limit && pixels <= MAX_PIXELS
        };
        (1..=settings.smoothing.clamp(1, MAX_SMOOTHING))
            .rev()
            .find(fits)
            .unwrap_or(1)
    }

    fn create_target(&self, size: [u32; 2], smoothing: u32, has_outline: bool) -> Target {
        let view = |size, format, usage| {
            self.device
                .create_texture(&texture_descriptor(size, format, usage))
                .create_view(&Default::default())
        };
        let usage = wgpu::TextureUsages::RENDER_ATTACHMENT;
        let color_usage = usage | wgpu::TextureUsages::TEXTURE_BINDING;
        let color = view(size, COLOR_FORMAT, color_usage);
        // Without an outline, there still has to be an image
        let selection_size = if has_outline {
            size.map(|size| size / smoothing)
        } else {
            [1, 1]
        };
        let selection = view(selection_size, COLOR_FORMAT, color_usage);
        let resolve = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("resolve"),
            layout: &self.resolve.pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&color),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: self.resolve.settings.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&selection),
                },
            ],
        });
        Target {
            size,
            smoothing,
            color,
            depth: view(size, DEPTH_FORMAT, usage),
            selection: has_outline.then(|| [selection, view(selection_size, DEPTH_FORMAT, usage)]),
            resolve,
        }
    }
}

impl GpuScene {
    fn draw(
        &self,
        pass: &mut wgpu::RenderPass,
        bind_group: &wgpu::BindGroup,
        pipelines: &Pipelines,
        settings: &Settings,
    ) {
        pass.set_bind_group(0, bind_group, &[]);
        let mut draw_all = |pipeline: &wgpu::RenderPipeline, draws: &[Draw], vertices: u32| {
            // Browsers warn about draws without anything to draw
            let draws = draws
                .iter()
                .filter(|draw| draw.count > 0 && draw.object_count > 0);
            pass.set_pipeline(pipeline);
            for draw in draws {
                let objects = draw.first_object..draw.first_object + draw.object_count;
                pass.draw(
                    draw.first * vertices..(draw.first + draw.count) * vertices,
                    objects,
                );
            }
        };

        if settings.surface {
            draw_all(&pipelines.mesh, &self.meshes, 3);
            draw_all(&pipelines.boolean, &self.booleans, BOX_VERTICES);
        }
        draw_all(&pipelines.lattice, &self.lattices, BOX_VERTICES);
        draw_all(&pipelines.cut_lattice, &self.cut_lattices, BOX_VERTICES);
        if settings.surface {
            for (draw, pipeline) in &self.surfaces {
                draw_all(pipeline, &[*draw], BOX_VERTICES);
            }
        }
        // Last, so that every kind of surface can hide it
        if settings.wireframe {
            draw_all(&pipelines.wireframe, &self.meshes, 18);
        }
    }
}

impl Pipelines {
    fn new(device: &wgpu::Device, bind_group_layout: &wgpu::BindGroupLayout) -> Self {
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("scene"),
            bind_group_layouts: &[Some(bind_group_layout)],
            immediate_size: 0,
        });
        let module = shader(device, "scene", &[COMMON, SCENE].concat());
        let pipeline =
            |vertex, fragment| scene_pipeline(device, &layout, &module, vertex, fragment);
        Self {
            mesh: pipeline("vertex_mesh", "fragment_mesh"),
            wireframe: pipeline("vertex_wireframe", "fragment_wireframe"),
            lattice: pipeline("vertex_lattice", "fragment_uncut_lattice"),
            cut_lattice: pipeline("vertex_lattice", "fragment_cut_lattice"),
            boolean: pipeline("vertex_object_box", "fragment_boolean"),
            layout,
        }
    }

    /// Creates the pipeline for a surface with its own code.
    fn surface(&self, device: &wgpu::Device, surface: &ShaderSurface) -> wgpu::RenderPipeline {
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
        let module = shader(device, "implicit surface", &sources);
        let (vertex, fragment) = ("vertex_object_box", "fragment_implicit");
        scene_pipeline(device, &self.layout, &module, vertex, fragment)
    }
}

impl Resolve {
    fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let module = shader(device, "resolve", &[RESOLVE]);
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("resolve"),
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
                entry_point: Some("fragment_resolve"),
                compilation_options: Default::default(),
                targets: &[Some(format.into())],
            }),
            multiview_mask: None,
            cache: None,
        });
        let settings = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("resolve"),
            size: size_of::<ResolveSettings>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self { pipeline, settings }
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
    vertex: &str,
    fragment: &str,
) -> wgpu::RenderPipeline {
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
            depth_write_enabled: Some(true),
            depth_compare: Some(wgpu::CompareFunction::Less),
            stencil: Default::default(),
            bias: Default::default(),
        }),
        multisample: Default::default(),
        fragment: Some(wgpu::FragmentState {
            module,
            entry_point: Some(fragment),
            compilation_options: Default::default(),
            targets: &[Some(COLOR_FORMAT.into())],
        }),
        multiview_mask: None,
        cache: None,
    })
}

fn scene_pass<'e>(
    encoder: &'e mut wgpu::CommandEncoder,
    color: &wgpu::TextureView,
    depth: &wgpu::TextureView,
    background: wgpu::Color,
) -> wgpu::RenderPass<'e> {
    encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("scene"),
        color_attachments: &[Some(attachment(color, background))],
        depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
            view: depth,
            depth_ops: Some(wgpu::Operations {
                load: wgpu::LoadOp::Clear(1.0),
                store: wgpu::StoreOp::Discard,
            }),
            stencil_ops: None,
        }),
        ..Default::default()
    })
}

fn attachment(
    view: &wgpu::TextureView,
    background: wgpu::Color,
) -> wgpu::RenderPassColorAttachment<'_> {
    wgpu::RenderPassColorAttachment {
        view,
        depth_slice: None,
        resolve_target: None,
        ops: wgpu::Operations {
            load: wgpu::LoadOp::Clear(background),
            store: wgpu::StoreOp::Store,
        },
    }
}

fn texture_descriptor(
    [width, height]: [u32; 2],
    format: wgpu::TextureFormat,
    usage: wgpu::TextureUsages,
) -> wgpu::TextureDescriptor<'static> {
    wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage,
        view_formats: &[],
        texture_binding_view_dimension: None,
    }
}

fn color(color: [u8; 3]) -> Vec4 {
    let [r, g, b] = color.map(|c| f32::from(c) / 255.0);
    Vec4::new(r, g, b, 1.0)
}
