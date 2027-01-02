//! Draws scenes with WebGPU.
//!
//! This module holds what is on the GPU and puts an image together from its passes. The modules in it each do one part
//! of that.

mod draw;
mod globals;
mod pick;
mod pipelines;
mod target;

use std::cell::OnceCell;
use std::pin::Pin;

use glam::DMat4;

use crate::Error;
use crate::camera::Camera;
use crate::layers::LayerData;
use crate::scene_data::SceneData;
use crate::settings::Settings;
use crate::tree::{ObjectTree, Selection};
use draw::{GpuLayers, GpuScene, Preview};
use globals::{
    Globals, LAYER_OPAQUE, LAYER_SEE_THROUGH, MAIN, OUTPUT_SELECTION, PREVIEW, ResolveSettings,
    SECOND_LAYER, SELECTION, color,
};
pub use pick::{DirectionKind, SurfaceDirection, SurfacePoint};
use pipelines::{LayerPipelines, Pipelines, Resolve, see_through_pipeline};
#[cfg(not(target_arch = "wasm32"))]
use target::texture_descriptor;
use target::{OwnedBuffer, Target, attachment, depth_attachment, scene_pass};

const MAX_OUTLINE_WIDTH: f32 = 16.0;

/// How visible the previews are, see [`Renderer::set_previews`].
const PREVIEW_OPACITY: f32 = 0.6;

/// Draws scenes on the GPU.
pub struct Renderer {
    device: wgpu::Device,
    queue: wgpu::Queue,
    /// For [`MAIN`], [`SELECTION`], [`SECOND_LAYER`] and [`PREVIEW`].
    globals: [wgpu::Buffer; 4],
    layout: wgpu::BindGroupLayout,
    pipelines: Pipelines,
    see_through: wgpu::RenderPipeline,
    resolve: Resolve,
    scene: Option<GpuScene>,
    /// Drawn instead of a scene.
    layers: Option<GpuLayers>,
    /// Only created for the first layers.
    layer_pipelines: OnceCell<LayerPipelines>,
    target: Option<Target>,
    /// Tells whether the memory was enough for the target, until someone asks.
    target_error: Option<MemoryCheck>,
}

#[cfg(not(target_arch = "wasm32"))]
type MemoryCheck = Pin<Box<dyn Future<Output = Option<wgpu::Error>> + Send>>;
#[cfg(target_arch = "wasm32")]
type MemoryCheck = Pin<Box<dyn Future<Output = Option<wgpu::Error>>>>;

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
        let globals = [
            "globals",
            "selection globals",
            "see-through globals",
            "preview globals",
        ]
        .map(uniform);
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
        let see_through = see_through_pipeline(&device);
        let resolve = Resolve::new(&device, format);
        Self {
            device,
            queue,
            globals,
            layout,
            pipelines,
            see_through,
            resolve,
            scene: None,
            layers: None,
            layer_pipelines: OnceCell::new(),
            target: None,
            target_error: None,
        }
    }

    pub fn device(&self) -> &wgpu::Device {
        &self.device
    }

    pub fn queue(&self) -> &wgpu::Queue {
        &self.queue
    }

    /// Replaces the scene, or the layers.
    ///
    /// Fails without changing it if the new one is larger than the GPU allows, or if the code of one of its
    /// surfaces does not compile. If the memory of the GPU is full, nothing is shown anymore.
    pub async fn set_scene(&mut self, data: &SceneData) -> Result<(), Error> {
        self.check_size(data.size_in_bytes())?;

        let mut surfaces = Vec::with_capacity(data.surfaces.len());
        for (draw, surface) in &data.surfaces {
            let scope = self.device.push_error_scope(wgpu::ErrorFilter::Validation);
            let pipelines = self.pipelines.implicit(surface);
            if let Some(error) = scope.pop().await {
                return Err(Error::InvalidSurface(error.to_string()));
            }
            surfaces.push((*draw, pipelines));
        }

        self.clear();
        let nodes = Selection::default().flags(data.tree());
        let [words, nodes, preview_nodes] =
            self.words_buffers([&data.words, &nodes, &nodes]).await?;
        let bind_groups = std::array::from_fn(|i| {
            let nodes = if i == PREVIEW { &preview_nodes } else { &nodes };
            self.bind_group(&self.globals[i], &words, nodes)
        });
        self.scene = Some(GpuScene {
            bind_groups,
            has_selection: false,
            has_see_through: false,
            has_transparency: data.has_transparency,
            _words: words,
            nodes,
            preview_nodes,
            previews: Vec::new(),
            meshes: data.meshes.clone(),
            displaced: data.displaced.clone(),
            open_edges: data.open_edges.clone(),
            lattices: data.lattices.clone(),
            cut_lattices: data.cut_lattices.clone(),
            booleans: data.booleans.clone(),
            displaced_booleans: data.displaced_booleans.clone(),
            surfaces,
        });
        Ok(())
    }

    /// Shows slices or toolpaths instead of a scene. [`Settings::layers`] has the layers to draw.
    ///
    /// Fails like [`Self::set_scene`].
    pub async fn set_layers(&mut self, data: &LayerData) -> Result<(), Error> {
        self.check_size(data.size_in_bytes())?;
        self.clear();
        let [words, nodes] = self.words_buffers([&data.words, &[0]]).await?;
        self.layers = Some(GpuLayers {
            bind_group: self.bind_group(&self.globals[MAIN], &words, &nodes),
            _buffers: [words, nodes],
            kind: data.kind(),
            layer_count: data.heights().len(),
            copies: data.ranges(),
        });
        Ok(())
    }

    /// Removes the scene or layers, and frees their memory.
    pub fn clear(&mut self) {
        self.scene = None;
        self.layers = None;
        self.target = None;
    }

    /// Tells whether the memory was enough for the images drawn since the last call. If not, they are not what
    /// they should be, and drawing in a smaller size can help.
    pub fn check_memory(&mut self) -> impl Future<Output = bool> + 'static {
        let error = self.target_error.take();
        async move {
            match error {
                Some(error) => error.await.is_none(),
                None => true,
            }
        }
    }

    fn check_size(&self, needed: u64) -> Result<(), Error> {
        let limits = self.device.limits();
        let available = limits
            .max_buffer_size
            .min(limits.max_storage_buffer_binding_size);
        if needed > available {
            return Err(Error::TooLarge { needed, available });
        }
        Ok(())
    }

    async fn words_buffers<const N: usize>(
        &self,
        contents: [&[u32]; N],
    ) -> Result<[OwnedBuffer; N], Error> {
        let scope = self.device.push_error_scope(wgpu::ErrorFilter::OutOfMemory);
        let buffers = contents.map(|words| {
            OwnedBuffer(self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("scene"),
                size: size_of_val(words) as u64,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }))
        });
        if scope.pop().await.is_some() {
            let needed = contents.map(|words| size_of_val(words) as u64).iter().sum();
            return Err(Error::OutOfMemory(needed));
        }
        for (buffer, words) in buffers.iter().zip(contents) {
            self.queue
                .write_buffer(buffer, 0, bytemuck::cast_slice(words));
        }
        Ok(buffers)
    }

    fn bind_group(
        &self,
        globals: &wgpu::Buffer,
        words: &wgpu::Buffer,
        nodes: &wgpu::Buffer,
    ) -> wgpu::BindGroup {
        self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("scene"),
            layout: &self.layout,
            entries: &[(0, globals), (1, words), (2, nodes)].map(|(binding, buffer)| {
                wgpu::BindGroupEntry {
                    binding,
                    resource: buffer.as_entire_binding(),
                }
            }),
        })
    }

    /// Shows a selection. The tree must be the one of the current scene.
    pub fn select(&mut self, tree: &ObjectTree, selection: &Selection) {
        if let Some(scene) = &mut self.scene {
            scene.has_selection = !selection.selected.is_empty();
            scene.has_see_through = !selection.see_through.is_empty();
            let flags = selection.flags(tree);
            self.queue
                .write_buffer(&scene.nodes, 0, bytemuck::cast_slice(&flags));
        }
    }

    /// Also draws nodes, with everything inside of them, as see-through at other places. The matrices go there from where
    /// they are, in the coordinates of the file, and must not stretch them. The section view does not cut them. The parts
    /// of a boolean shape in the build are not drawn on their own, so they have no preview.
    ///
    /// The whole scene is drawn again for every matrix, so nodes that move in the same way belong together.
    pub fn set_previews(
        &mut self,
        tree: &ObjectTree,
        selection: &Selection,
        previews: &[(Vec<usize>, DMat4)],
    ) {
        let Some(scene) = &mut self.scene else {
            return;
        };
        scene.previews.truncate(previews.len());
        for (i, (nodes, moved)) in previews.iter().enumerate() {
            match scene.previews.get_mut(i) {
                Some(preview) if preview.nodes == *nodes => preview.moved = *moved,
                _ => {
                    let preview = Preview {
                        nodes: nodes.clone(),
                        flags: selection.preview_flags(tree, nodes),
                        moved: *moved,
                    };
                    scene
                        .previews
                        .splice(i..(i + 1).min(scene.previews.len()), [preview]);
                }
            }
        }
    }

    /// Removes the previews. This comes first if the selection or what is hidden changes.
    pub fn clear_previews(&mut self) {
        if let Some(scene) = &mut self.scene {
            scene.previews.clear();
        }
    }

    /// Draws the scene into a target of the given size.
    pub fn render(
        &mut self,
        view: &wgpu::TextureView,
        size: [u32; 2],
        camera: &Camera,
        settings: &Settings,
    ) {
        for pass in 0..settings.passes() {
            self.render_pass(view, size, camera, settings, pass);
        }
    }

    /// Draws one of the [`Settings::passes`] of an image, and shows the average of those so far.
    ///
    /// This allows to show an image before it is smooth, and to stop when something changes. Everything
    /// then has to start again with pass 0. Otherwise, only the pass may change between the calls.
    pub fn render_pass(
        &mut self,
        view: &wgpu::TextureView,
        size: [u32; 2],
        camera: &Camera,
        settings: &Settings,
        pass: u32,
    ) {
        if size.contains(&0) {
            return;
        }
        let scene = self.scene.as_ref();
        let has_see_through = scene.is_some_and(|scene| scene.is_see_through(settings));
        let origin = DMat4::from_translation(camera.origin().as_dvec3());
        // In the coordinates of the scene
        let previews: Vec<_> = scene
            .iter()
            .flat_map(|scene| &scene.previews)
            .map(|preview| (origin * preview.moved * origin.inverse(), &preview.flags))
            .collect();
        let room = previews
            .iter()
            .map(|(moved, _)| moved.w_axis.truncate().length())
            .fold(0.0, f64::max);
        let camera = &camera.with_room(room as f32);
        let is_see_through = has_see_through || !previews.is_empty();
        let outline_width = settings.outline_width.clamp(0.0, MAX_OUTLINE_WIDTH);
        let has_outline = outline_width > 0.0 && scene.is_some_and(|scene| scene.has_selection);
        // The images that are not always needed are kept, as selections change often
        let fits = |target: &Target| {
            target.size == size
                && (target.selection.is_some() || !has_outline)
                && (target.layers.is_some() || !is_see_through)
        };
        let is_first = pass == 0 || !self.target.as_ref().is_some_and(fits);
        if !self.target.as_ref().is_some_and(fits) {
            // Frees the memory of the last one first
            self.target = None;
            let scope = self.device.push_error_scope(wgpu::ErrorFilter::OutOfMemory);
            self.target = Some(self.create_target(size, has_outline, is_see_through));
            self.target_error = Some(Box::pin(scope.pop()));
        }
        let Some(target) = &self.target else {
            return;
        };

        let write_globals = |index: usize, globals: Globals| {
            self.queue
                .write_buffer(&self.globals[index], 0, bytemuck::bytes_of(&globals));
        };
        let transparency = self
            .scene
            .as_ref()
            .map_or(0, |scene| scene.transparency(settings));
        let sample_offset = settings.sample_offset(pass);
        let globals = Globals {
            camera: camera.uniform(size).at_sample(sample_offset, size),
            layer: if is_see_through { LAYER_OPAQUE } else { 0 },
            transparency,
            sample_offset,
            samples: settings.samples() as f32,
            ..Globals::new(camera, size, settings)
        };
        write_globals(MAIN, globals);
        let resolve = ResolveSettings {
            outline_color: color(settings.outline_color),
            outline_width: if has_outline { outline_width } else { 0.0 },
            padding: [0; 3],
        };
        self.queue
            .write_buffer(&self.resolve.settings, 0, bytemuck::bytes_of(&resolve));

        let mut encoder = self.device.create_command_encoder(&Default::default());
        let [r, g, b] = settings.background_color.map(|c| f64::from(c) / 255.0);
        let background = wgpu::Color { r, g, b, a: 1.0 };
        let mut pass = scene_pass(&mut encoder, &target.color, &target.depth, background);
        if let Some(scene) = &self.scene {
            scene.draw(&mut pass, MAIN, &self.pipelines, settings);
        }
        if let Some(layers) = &self.layers {
            let pipelines = self
                .layer_pipelines
                .get_or_init(|| LayerPipelines::new(&self.device, &self.pipelines.layout));
            layers.draw(&mut pass, pipelines, &settings.layers);
        }
        self.draw_guides(&mut pass, settings);
        drop(pass);

        if let (true, Some(scene), Some((layers, bind_group))) =
            (is_see_through, &self.scene, &target.layers)
        {
            write_globals(
                SECOND_LAYER,
                Globals {
                    layer: LAYER_SEE_THROUGH,
                    ..globals
                },
            );
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("see-through"),
                color_attachments: &[
                    Some(attachment(&layers[0], wgpu::Color::TRANSPARENT)),
                    Some(attachment(&layers[1], wgpu::Color::WHITE)),
                ],
                depth_stencil_attachment: Some(depth_attachment(&target.depth, wgpu::LoadOp::Load)),
                ..Default::default()
            });
            if has_see_through {
                scene.draw(&mut pass, SECOND_LAYER, &self.pipelines, settings);
            }
            drop(pass);

            for (i, (moved, flags)) in previews.iter().enumerate() {
                // They use the same buffers one after the other
                if i > 0 {
                    self.queue.submit([encoder.finish()]);
                    encoder = self.device.create_command_encoder(&Default::default());
                }
                self.queue
                    .write_buffer(&scene.preview_nodes, 0, bytemuck::cast_slice(flags));
                let settings = Settings {
                    section: None,
                    ..settings.only_surfaces()
                };
                write_globals(
                    PREVIEW,
                    Globals {
                        camera: globals.camera.with_moved_scene(moved),
                        layer: LAYER_SEE_THROUGH,
                        opacity: PREVIEW_OPACITY,
                        sample_offset,
                        samples: globals.samples,
                        ..Globals::new(camera, size, &settings)
                    },
                );
                let goes_on = |view| {
                    let mut attachment = attachment(view, wgpu::Color::TRANSPARENT);
                    attachment.ops.load = wgpu::LoadOp::Load;
                    Some(attachment)
                };
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("preview"),
                    color_attachments: &[goes_on(&layers[0]), goes_on(&layers[1])],
                    depth_stencil_attachment: Some(depth_attachment(
                        &target.depth,
                        wgpu::LoadOp::Load,
                    )),
                    ..Default::default()
                });
                scene.draw(&mut pass, PREVIEW, &self.pipelines, &settings);
            }

            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("see-through"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                    ..attachment(&target.color, background)
                })],
                ..Default::default()
            });
            pass.set_pipeline(&self.see_through);
            pass.set_bind_group(0, bind_group, &[]);
            pass.draw(0..3, 0..1);
        }

        if let (true, Some(scene), Some([color, depth])) =
            (has_outline && is_first, &self.scene, &target.selection)
        {
            let settings = settings.only_surfaces();
            let globals = Globals {
                output: OUTPUT_SELECTION,
                transparency,
                ..Globals::new(camera, size, &settings)
            };
            write_globals(SELECTION, globals);
            let mut pass = scene_pass(&mut encoder, color, depth, wgpu::Color::TRANSPARENT);
            scene.draw(&mut pass, SELECTION, &self.pipelines, &settings);
        }

        let mut sum = attachment(&target.sum, wgpu::Color::TRANSPARENT);
        if !is_first {
            sum.ops.load = wgpu::LoadOp::Load;
        }
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("sum"),
            color_attachments: &[Some(sum)],
            ..Default::default()
        });
        pass.set_pipeline(&self.resolve.sum);
        pass.set_bind_group(0, &target.add, &[]);
        pass.draw(0..3, 0..1);
        drop(pass);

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
}
