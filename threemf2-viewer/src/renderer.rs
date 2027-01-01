use std::borrow::Cow;
use std::cell::OnceCell;
use std::collections::BTreeSet;
use std::ops::Deref;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Poll, Waker};

use bytemuck::{Pod, Zeroable};
use glam::{DMat4, Vec3, Vec4};

use crate::Error;
use crate::camera::{Camera, CameraUniform};
use crate::layers::{CopyRanges, LayerData, LayerKind, LayerView};
use crate::platform::Platform;
use crate::scene_data::{Draw, SceneBounds, SceneData};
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
const FLAT_SOLID: &str = include_str!("shaders/flat_solid.wgsl");
const DISPLACED_SOLID: &str = include_str!("shaders/displaced_solid.wgsl");
const DISPLACEMENT: &str = include_str!("shaders/displacement.wgsl");
const IMPLICIT: &str = include_str!("shaders/implicit.wgsl");
const IMPLICIT_ENTRIES: [&str; 2] = ["vertex_object_box", "fragment_implicit"];
const LAYERS: &str = include_str!("shaders/layers.wgsl");
const GUIDES: &str = include_str!("shaders/guides.wgsl");
const SEE_THROUGH: &str = include_str!("shaders/see_through.wgsl");
const RESOLVE: &str = include_str!("shaders/resolve.wgsl");

/// The format that a pass over the scene is drawn in. The colors are sRGB,
/// also while they are lit and averaged, as in the thumbnails.
const COLOR_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
/// The sum of the passes, as light instead of sRGB values. The alpha counts them.
const SUM_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
/// The weighted colors of the see-through surfaces, and how much light they let through.
const LAYER_FORMATS: [wgpu::TextureFormat; 2] = [
    wgpu::TextureFormat::Rgba16Float,
    wgpu::TextureFormat::R8Unorm,
];
const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;

const MAX_SMOOTHING: u32 = 4;
/// Shares no divisor with the number of samples, so that every sample gets its turn.
const SAMPLE_STEP: u32 = 7;
const MAX_OUTLINE_WIDTH: f32 = 16.0;

const BOX_VERTICES: u32 = 36;
/// The vertices of an arrow, see `shaders/guides.wgsl`.
const AXIS_VERTICES: u32 = 16 * 12;
/// The vertices of the lines around the build platform: two outlines and four upright edges.
const PLATFORM_VERTICES: u32 = (2 * 4 * 25 + 4) * 6;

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
    /// Width of thin lines, such as the wireframe and the grid, in pixels. Open edges and others are wider by the
    /// same factor. Larger images need wider lines to look the same.
    pub line_width: f32,
    /// Color of the outline around selected objects. It is also visible through other objects.
    pub outline_color: [u8; 3],
    /// Width of the outline in pixels, at most 16.
    pub outline_width: f32,
    /// Color of everything that is a support, instead of its own colors. `None` draws supports like all other
    /// objects, as thumbnails do.
    pub support_color: Option<[u8; 3]>,
    /// Color of the edges of meshes that do not join exactly two triangles, which a manifold mesh does not have.
    /// They show through whatever is in front of them. `None` does not draw them, as in thumbnails.
    pub open_edge_color: Option<[u8; 3]>,
    /// Draws arrows along the axes at the origin of the file, with this length in pixels: X in red, Y in green
    /// and Z in blue. They are faint where something is in front of them.
    pub origin_axes: Option<f32>,
    /// Draws an endless grid on the XY plane through the origin in this color. Its cells are 1, 10, 100 and so on
    /// times [`grid_unit`](Self::grid_unit) wide, depending on the zoom.
    pub grid_color: Option<[u8; 3]>,
    /// The size of the unit of the grid, in the unit of the file.
    pub grid_unit: f32,
    /// Draws the edges and the floor of a build platform, unless it has [wrong sizes](Platform::is_valid).
    pub platform: Option<Platform>,
    pub platform_color: [u8; 3],
    /// How to draw displacement meshes.
    pub displacement: DisplacementView,
    /// Draws the objects with the colors of the model.
    pub model_colors: bool,
    /// Draws the edges of meshes. Other kinds of objects have none.
    pub wireframe: bool,
    /// Draws the surface of everything but beam lattices, which are always drawn.
    pub surface: bool,
    /// Draws colors of the model that are not opaque as see-through. Thumbnails do not.
    pub transparency: bool,
    /// How visible the objects in [`Selection::see_through`] are, from 0.05 to 0.95.
    pub opacity: f32,
    /// Which layers of slices or toolpaths to draw.
    pub layers: LayerView,
    /// Cuts the scene open. Slices and toolpaths are not cut.
    pub section: Option<Section>,
    /// Smooths edges and thin parts with this many samples in both directions of a pixel, from 1 to 4.
    /// Each takes a pass over the scene, see [`Settings::passes`].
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
            line_width: 1.0,
            outline_color: [255, 0, 170],
            outline_width: 3.0,
            support_color: None,
            open_edge_color: None,
            origin_axes: None,
            grid_color: None,
            grid_unit: 1.0,
            platform: None,
            platform_color: [70, 130, 180],
            displacement: DisplacementView::Image,
            model_colors: true,
            wireframe: false,
            surface: true,
            transparency: false,
            opacity: 0.3,
            layers: LayerView::default(),
            section: None,
            smoothing: 1,
        }
    }
}

/// How to draw the displaced triangles of displacement meshes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DisplacementView {
    /// Where the displacement puts them, in the colors of the mesh. While a [filled](Section::is_filled) section
    /// cuts the scene, they are drawn like [`Image`](Self::Image).
    Shape,
    /// Flat, with the image of the displacement on them, as in thumbnails.
    Image,
    /// Flat, in the colors of the mesh.
    Off,
}

impl Settings {
    /// Returns how displaced triangles are really drawn.
    fn displacement_view(&self) -> DisplacementView {
        let is_filled = self.section.is_some_and(|section| section.is_filled);
        if is_filled && self.displacement == DisplacementView::Shape {
            return DisplacementView::Image;
        }
        self.displacement
    }

    /// Returns how many passes an image takes, see [`Renderer::render_pass`].
    pub fn passes(&self) -> u32 {
        self.samples().pow(2)
    }

    fn samples(&self) -> u32 {
        self.smoothing.clamp(1, MAX_SMOOTHING)
    }

    /// Returns where a pass looks in a pixel, from its center.
    fn sample_offset(&self, pass: u32) -> [f32; 2] {
        let samples = self.samples();
        // Starts near the center and jumps around it, as the image is also shown before the last pass
        let index = (self.passes() / 2 + pass * SAMPLE_STEP) % self.passes();
        [index % samples, index / samples].map(|i| (i as f32 + 0.5) / samples as f32 - 0.5)
    }

    /// Returns settings that draw all surfaces and no lines, to find out where objects are.
    fn only_surfaces(&self) -> Self {
        Self {
            surface: true,
            wireframe: false,
            open_edge_color: None,
            ..*self
        }
    }
}

/// A plane that cuts off a part of the scene.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Section {
    /// Points to the side that is cut off.
    pub normal: [f32; 3],
    /// How far the plane is from the center of the scene, along the normal.
    pub distance: f32,
    /// Closes solids with a flat face where they are cut. Without it, their inside is visible in the
    /// [back face color](Settings::back_face_color).
    pub is_filled: bool,
}

impl Section {
    /// Creates a section through a scene. `position` goes from 0, where everything is cut off, to 1, where
    /// everything is left. Solids are filled.
    pub fn new(bounds: &SceneBounds, normal: [f32; 3], position: f32) -> Self {
        let direction = Vec3::from(normal).normalize_or_zero();
        let reach = direction.abs().dot(bounds.half_size());
        Self {
            normal: direction.to_array(),
            distance: (2.0 * position - 1.0) * reach,
            is_filled: true,
        }
    }

    /// Returns the `position` for [`new`](Self::new) that puts the plane through a point in the coordinates of the
    /// file, from 0 to 1. Returns `None` if the normal has no length.
    pub fn position_at(bounds: &SceneBounds, normal: [f32; 3], point: [f32; 3]) -> Option<f32> {
        let direction = Vec3::from(normal).try_normalize()?;
        let reach = direction.abs().dot(bounds.half_size());
        let distance = direction.dot(Vec3::from(point) - bounds.center());
        let position = (distance / reach + 1.0) / 2.0;
        position.is_finite().then(|| position.clamp(0.0, 1.0))
    }

    /// Returns whether a box is completely cut off, given by its corners relative to the center of the scene.
    pub fn cuts_off(&self, min: Vec3, max: Vec3) -> bool {
        let normal = Vec3::from(self.normal);
        let nearest = normal.dot(0.5 * (min + max)) - normal.abs().dot(0.5 * (max - min));
        nearest > self.distance
    }

    /// Returns the plane for the shaders. Surfaces in the plane are not cut off, also with rounding.
    fn uniform(&self, camera: &Camera) -> Vec4 {
        let length = Vec3::from(self.normal).length();
        if !(length.is_normal() && self.distance.is_finite()) {
            return Vec4::ZERO;
        }
        let normal = Vec3::from(self.normal) / length;
        normal.extend(self.distance + camera.precision())
    }
}

// What to draw, see `shaders/common.wgsl`
const OUTPUT_NODES: u32 = 1;
const OUTPUT_SELECTION: u32 = 2;
const OUTPUT_DEPTH: u32 = 3;
const OUTPUT_CORNER: u32 = 4;
const OUTPUT_NORMAL: u32 = 7;
const OUTPUT_EDGE: u32 = 10;

// Which surfaces to draw
const LAYER_OPAQUE: u32 = 1;
const LAYER_SEE_THROUGH: u32 = 2;

/// The positions of the globals for the different passes of an image.
const MAIN: usize = 0;
const SELECTION: usize = 1;
const SECOND_LAYER: usize = 2;
const PREVIEW: usize = 3;

/// Nodes that are also drawn at another place, see [`Renderer::set_previews`].
struct Preview {
    nodes: Vec<usize>,
    flags: Vec<u32>,
    /// In the coordinates of the file.
    moved: DMat4,
}

/// How visible the previews are, see [`Renderer::set_previews`].
const PREVIEW_OPACITY: f32 = 0.6;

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
    /// All 0 for none.
    support_color: Vec4,
    open_edge_color: Vec4,
    /// The plane of the section view.
    section: Vec4,
    /// Where the origin is, with the length of the axes in pixels in `w`.
    origin: Vec4,
    grid_color: Vec4,
    platform_center: Vec4,
    platform_size: Vec4,
    platform_color: Vec4,
    output: u32,
    layer: u32,
    opacity: f32,
    transparency: u32,
    line_colors: u32,
    open_section: u32,
    sample_offset: [f32; 2],
    samples: f32,
    grid_unit: f32,
    displacement: u32,
    padding: u32,
}

impl Globals {
    fn new(camera: &Camera, size: [u32; 2], settings: &Settings) -> Self {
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
struct ResolveSettings {
    outline_color: Vec4,
    outline_width: f32,
    padding: [u32; 3],
}

/// A point on the surface of something, see [`Renderer::pick_point`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SurfacePoint {
    /// In the coordinates of the file.
    pub position: Vec3,
    /// Whether it is exactly a corner of a mesh.
    pub is_corner: bool,
}

/// Which direction to find with [`Renderer::pick_direction`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DirectionKind {
    /// The normal of the surface. That of an implicit surface is its gradient.
    Normal,
    /// The nearest edge of the triangle.
    Edge,
}

/// A direction on the surface of something, see [`Renderer::pick_direction`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SurfaceDirection {
    /// The point on the surface, in the coordinates of the file.
    pub position: Vec3,
    /// Points to the side that the camera is on, with a length of 1.
    pub direction: Vec3,
    /// The ends of the edge, if it is one.
    pub edge: Option<[Vec3; 2]>,
}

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

/// The pipelines for scenes. Each is only created when something is drawn with it for the first time, as
/// browsers can take seconds for one.
struct Pipelines {
    device: wgpu::Device,
    layout: wgpu::PipelineLayout,
    module: wgpu::ShaderModule,
    wireframe: OnceCell<wgpu::RenderPipeline>,
    open_edges: OnceCell<wgpu::RenderPipeline>,
    guides: OnceCell<GuidePipelines>,
    /// For every [`SurfaceKind`], for solid and see-through surfaces.
    surfaces: [[OnceCell<wgpu::RenderPipeline>; 2]; 7],
    /// Only for displaced triangles.
    displacement: OnceCell<wgpu::ShaderModule>,
    /// Only for boolean shapes with displaced triangles.
    displaced_solid: OnceCell<wgpu::ShaderModule>,
}

/// The pipelines for the axes, the grid and the build platform.
struct GuidePipelines {
    axes: wgpu::RenderPipeline,
    covered_axes: wgpu::RenderPipeline,
    grid: wgpu::RenderPipeline,
    platform: wgpu::RenderPipeline,
    floor: wgpu::RenderPipeline,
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
enum SurfaceKind {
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
struct ImplicitPipelines {
    module: wgpu::ShaderModule,
    solid: wgpu::RenderPipeline,
    see_through: OnceCell<wgpu::RenderPipeline>,
}

/// Adds up the passes, and shows their average with the outline.
struct Resolve {
    sum: wgpu::RenderPipeline,
    pipeline: wgpu::RenderPipeline,
    settings: wgpu::Buffer,
}

struct GpuScene {
    /// One for each of the globals.
    bind_groups: [wgpu::BindGroup; 4],
    has_selection: bool,
    has_see_through: bool,
    /// Whether some colors of the model can be seen through.
    has_transparency: bool,
    _words: OwnedBuffer,
    /// The flags of every node of the tree.
    nodes: OwnedBuffer,
    /// The flags for the preview.
    preview_nodes: OwnedBuffer,
    previews: Vec<Preview>,
    meshes: Vec<Draw>,
    displaced: Vec<Draw>,
    open_edges: Vec<Draw>,
    lattices: Vec<Draw>,
    cut_lattices: Vec<Draw>,
    booleans: Vec<Draw>,
    displaced_booleans: Vec<Draw>,
    surfaces: Vec<(Draw, ImplicitPipelines)>,
}

/// Slices or toolpaths.
struct GpuLayers {
    _buffers: [OwnedBuffer; 2],
    bind_group: wgpu::BindGroup,
    kind: LayerKind,
    layer_count: usize,
    copies: Vec<CopyRanges>,
}

struct LayerPipelines {
    slice_sides: wgpu::RenderPipeline,
    slice_fills: wgpu::RenderPipeline,
    slice_outlines: wgpu::RenderPipeline,
    toolpaths: wgpu::RenderPipeline,
}

/// A view of a texture that is freed with it.
///
/// Browsers otherwise keep the memory until they collect garbage. They don't know how much memory of the
/// GPU that would free, so it can run out first.
struct OwnedView(wgpu::TextureView);

impl Deref for OwnedView {
    type Target = wgpu::TextureView;

    fn deref(&self) -> &wgpu::TextureView {
        &self.0
    }
}

impl Drop for OwnedView {
    fn drop(&mut self) {
        // What was submitted before still finishes
        self.0.texture().destroy();
    }
}

/// A buffer whose memory is freed with it, see [`OwnedView`].
struct OwnedBuffer(wgpu::Buffer);

impl Deref for OwnedBuffer {
    type Target = wgpu::Buffer;

    fn deref(&self) -> &wgpu::Buffer {
        &self.0
    }
}

impl Drop for OwnedBuffer {
    fn drop(&mut self) {
        self.0.destroy();
    }
}

/// The images that the scene is drawn into.
struct Target {
    size: [u32; 2],
    color: OwnedView,
    add: wgpu::BindGroup,
    sum: OwnedView,
    depth: OwnedView,
    /// Where the selected objects are, with a depth of its own.
    selection: Option<[OwnedView; 2]>,
    /// What the see-through surfaces are added up in.
    layers: Option<([OwnedView; 2], wgpu::BindGroup)>,
    /// Stands in for the selection without an outline.
    _no_selection: Option<OwnedView>,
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

    /// Returns the node of the tree that is visible at a pixel of an image of the given size, or `None` for
    /// the background. For a boolean shape, it is the base or operand that the surface comes from.
    ///
    /// What is visible through a see-through surface comes first.
    pub async fn pick(
        &self,
        size: [u32; 2],
        camera: &Camera,
        settings: &Settings,
        [x, y]: [u32; 2],
    ) -> Result<Option<usize>, Error> {
        let values = self
            .pick_values(size, camera, settings, [x, y], 1.0, [OUTPUT_NODES])
            .await?;
        Ok(values.map(|[node]| node as usize - 1))
    }

    /// Returns the nodes of the tree that are visible somewhere in a part of an image, from its left top pixel to
    /// before its right bottom pixel, and those that are visible outside of it. They are those of [`Self::pick`], and
    /// include what is visible through see-through surfaces.
    pub async fn pick_area(
        &self,
        size: [u32; 2],
        camera: &Camera,
        settings: &Settings,
        [start, end]: [[u32; 2]; 2],
    ) -> Result<[BTreeSet<usize>; 2], Error> {
        let mut nodes = [BTreeSet::new(), BTreeSet::new()];
        let Some(scene) = &self.scene else {
            return Ok(nodes);
        };
        let [width, height] = size;
        let settings = settings.only_surfaces();
        let layers: &[u32] = if scene.is_see_through(&settings) {
            &[LAYER_OPAQUE, LAYER_SEE_THROUGH]
        } else {
            &[0]
        };

        let usage = wgpu::TextureUsages::RENDER_ATTACHMENT;
        let color_usage = usage | wgpu::TextureUsages::COPY_SRC;
        let color = self.owned_view(size, COLOR_FORMAT, color_usage);
        let depth = self.owned_view(size, DEPTH_FORMAT, usage);
        let row = (4 * width).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        for layer in layers {
            let buffer = OwnedBuffer(self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("picked area"),
                size: u64::from(row) * u64::from(height),
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            }));
            let globals = Globals {
                output: OUTPUT_NODES,
                line_width: 1.0,
                layer: *layer,
                transparency: scene.transparency(&settings),
                ..Globals::new(camera, size, &settings)
            };
            self.queue
                .write_buffer(&self.globals[MAIN], 0, bytemuck::bytes_of(&globals));
            let mut encoder = self.device.create_command_encoder(&Default::default());
            let mut pass = scene_pass(&mut encoder, &color, &depth, wgpu::Color::TRANSPARENT);
            scene.draw(&mut pass, MAIN, &self.pipelines, &settings);
            drop(pass);
            encoder.copy_texture_to_buffer(
                color.texture().as_image_copy(),
                wgpu::TexelCopyBufferInfo {
                    buffer: &buffer,
                    layout: wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(row),
                        rows_per_image: None,
                    },
                },
                wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
            );
            self.queue.submit([encoder.finish()]);
            self.wait_for(&buffer).await?;
            let bytes = buffer
                .get_mapped_range(..)
                .map_err(|error| Error::NoGpu(error.to_string()))?;
            let values: Vec<u32> = bytemuck::pod_collect_to_vec(&bytes);
            // Neighbors mostly show the same
            let mut last = (0, false);
            for (y, row) in (0..).zip(values.chunks(row as usize / 4)) {
                let is_row = (start[1]..end[1]).contains(&y);
                for (x, value) in (0..width).zip(row) {
                    let now = (*value, is_row && (start[0]..end[0]).contains(&x));
                    if now != last && *value != 0 {
                        nodes[usize::from(!now.1)].insert(*value as usize - 1);
                    }
                    last = now;
                }
            }
        }
        Ok(nodes)
    }

    /// Returns the point of the surface that is visible at a pixel, or `None` for the background. What is visible
    /// through a see-through surface comes first.
    ///
    /// If the triangle there has a corner at most `snap` pixels away, that corner is returned.
    pub async fn pick_point(
        &self,
        size: [u32; 2],
        camera: &Camera,
        settings: &Settings,
        pixel: [u32; 2],
        snap: f32,
    ) -> Result<Option<SurfacePoint>, Error> {
        let outputs = [
            OUTPUT_DEPTH,
            OUTPUT_CORNER,
            OUTPUT_CORNER + 1,
            OUTPUT_CORNER + 2,
        ];
        let values = self
            .pick_values(size, camera, settings, pixel, snap, outputs)
            .await?;
        Ok(values.map(|values| {
            let [depth, x, y, z] = values.map(f32::from_bits);
            let corner = Vec3::new(x, y, z);
            // It has no numbers if there is none
            let is_corner = corner.is_finite();
            SurfacePoint {
                position: if is_corner {
                    corner - camera.origin()
                } else {
                    camera.point_at(size, pixel, depth)
                },
                is_corner,
            }
        }))
    }

    /// Returns where the surface is that is visible at a pixel, or `None` for the background. This is faster than
    /// [`Self::pick_point`], which also looks for corners.
    pub async fn pick_position(
        &self,
        size: [u32; 2],
        camera: &Camera,
        settings: &Settings,
        pixel: [u32; 2],
    ) -> Result<Option<Vec3>, Error> {
        let values = self
            .pick_values(size, camera, settings, pixel, 1.0, [OUTPUT_DEPTH])
            .await?;
        Ok(values.map(|[depth]| camera.point_at(size, pixel, f32::from_bits(depth))))
    }

    /// Returns a direction at the surface that is visible at a pixel, or `None` for the background. Only meshes and
    /// boolean shapes of them have edges.
    pub async fn pick_direction(
        &self,
        size: [u32; 2],
        camera: &Camera,
        settings: &Settings,
        pixel: [u32; 2],
        kind: DirectionKind,
    ) -> Result<Option<SurfaceDirection>, Error> {
        let vector =
            |values: &[u32]| Vec3::from_array(std::array::from_fn(|i| f32::from_bits(values[i])));
        let (depth, direction, edge) = match kind {
            DirectionKind::Normal => {
                let [x, y, z] = [0, 1, 2].map(|i| OUTPUT_NORMAL + i);
                let values = self
                    .pick_values(size, camera, settings, pixel, 1.0, [OUTPUT_DEPTH, x, y, z])
                    .await?;
                let Some(values) = values else {
                    return Ok(None);
                };
                (values[0], vector(&values[1..]), None)
            }
            DirectionKind::Edge => {
                let outputs = std::array::from_fn::<_, 7, _>(|i| match i {
                    0 => OUTPUT_DEPTH,
                    _ => OUTPUT_EDGE + i as u32 - 1,
                });
                let values = self
                    .pick_values(size, camera, settings, pixel, 1.0, outputs)
                    .await?;
                let Some(values) = values else {
                    return Ok(None);
                };
                let ends = [&values[1..4], &values[4..]].map(vector);
                let edge = ends.map(|end| end - camera.origin());
                (values[0], ends[1] - ends[0], Some(edge))
            }
        };
        // It has no numbers if there is no edge. The normals of small triangles are very short
        let Some(direction) = direction.as_dvec3().try_normalize() else {
            return Ok(None);
        };
        let direction = direction.as_vec3();
        let is_away = edge.is_some() && direction.dot(camera.toward()) < 0.0;
        Ok(Some(SurfaceDirection {
            position: camera.point_at(size, pixel, f32::from_bits(depth)),
            direction: if is_away { -direction } else { direction },
            edge,
        }))
    }

    /// Draws a pixel once for each output and returns the values there, or `None` for the background, where the
    /// first one is 0. `line_width` means what the outputs use it for.
    async fn pick_values<const N: usize>(
        &self,
        size: [u32; 2],
        camera: &Camera,
        settings: &Settings,
        [x, y]: [u32; 2],
        line_width: f32,
        outputs: [u32; N],
    ) -> Result<Option<[u32; N]>, Error> {
        let Some(scene) = &self.scene else {
            return Ok(None);
        };
        if x >= size[0] || y >= size[1] {
            return Ok(None);
        }
        // Lines are hard to hit, so what is between them counts
        let settings = settings.only_surfaces();
        let layers: &[u32] = if scene.is_see_through(&settings) {
            &[LAYER_OPAQUE, LAYER_SEE_THROUGH]
        } else {
            &[0]
        };

        let owned_view = |format, usage| self.owned_view(size, format, usage);
        let usage = wgpu::TextureUsages::RENDER_ATTACHMENT;
        let color = owned_view(COLOR_FORMAT, usage | wgpu::TextureUsages::COPY_SRC);
        let depth = owned_view(DEPTH_FORMAT, usage);
        for layer in layers {
            let buffer = OwnedBuffer(self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("picked"),
                size: size_of::<[u32; N]>() as u64,
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            }));
            for (i, output) in outputs.into_iter().enumerate() {
                let globals = Globals {
                    output,
                    line_width,
                    layer: *layer,
                    transparency: scene.transparency(&settings),
                    ..Globals::new(camera, size, &settings)
                };
                self.queue
                    .write_buffer(&self.globals[MAIN], 0, bytemuck::bytes_of(&globals));
                let mut encoder = self.device.create_command_encoder(&Default::default());
                let mut pass = scene_pass(&mut encoder, &color, &depth, wgpu::Color::TRANSPARENT);
                pass.set_scissor_rect(x, y, 1, 1);
                scene.draw(&mut pass, MAIN, &self.pipelines, &settings);
                drop(pass);
                encoder.copy_texture_to_buffer(
                    wgpu::TexelCopyTextureInfo {
                        origin: wgpu::Origin3d { x, y, z: 0 },
                        ..color.texture().as_image_copy()
                    },
                    wgpu::TexelCopyBufferInfo {
                        buffer: &buffer,
                        layout: wgpu::TexelCopyBufferLayout {
                            offset: 4 * i as u64,
                            ..Default::default()
                        },
                    },
                    wgpu::Extent3d::default(),
                );
                // The globals change for the next output
                self.queue.submit([encoder.finish()]);
            }
            self.wait_for(&buffer).await?;
            let bytes = buffer
                .get_mapped_range(..)
                .map_err(|error| Error::NoGpu(error.to_string()))?;
            let values: Vec<u32> = bytemuck::pod_collect_to_vec(&bytes);
            let values = std::array::from_fn(|i| values[i]);
            if values[0] != 0 {
                return Ok(Some(values));
            }
        }
        Ok(None)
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

    /// Draws the axes, the grid and the build platform.
    fn draw_guides(&self, pass: &mut wgpu::RenderPass, settings: &Settings) {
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

    fn owned_view(
        &self,
        size: [u32; 2],
        format: wgpu::TextureFormat,
        usage: wgpu::TextureUsages,
    ) -> OwnedView {
        let descriptor = texture_descriptor(size, format, usage);
        let texture = self.device.create_texture(&descriptor);
        OwnedView(texture.create_view(&Default::default()))
    }

    fn create_target(&self, size: [u32; 2], has_outline: bool, is_see_through: bool) -> Target {
        let view = |size, format, usage| self.owned_view(size, format, usage);
        let usage = wgpu::TextureUsages::RENDER_ATTACHMENT;
        let color_usage = usage | wgpu::TextureUsages::TEXTURE_BINDING;
        let color = view(size, COLOR_FORMAT, color_usage);
        let sum = view(size, SUM_FORMAT, color_usage);
        let add = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("sum"),
            layout: &self.resolve.sum.get_bind_group_layout(0),
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&color),
            }],
        });
        // Without an outline, there still has to be an image
        let selection_size = if has_outline { size } else { [1, 1] };
        let selection = view(selection_size, COLOR_FORMAT, color_usage);
        let resolve = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("resolve"),
            layout: &self.resolve.pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&sum),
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
        let layers = is_see_through.then(|| {
            let views = LAYER_FORMATS.map(|format| view(size, format, color_usage));
            let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("see-through"),
                layout: &self.see_through.get_bind_group_layout(0),
                entries: &[0, 1].map(|i| wgpu::BindGroupEntry {
                    binding: i as u32,
                    resource: wgpu::BindingResource::TextureView(&views[i]),
                }),
            });
            (views, bind_group)
        });
        let (selection, no_selection) = if has_outline {
            let depth = view(selection_size, DEPTH_FORMAT, usage);
            (Some([selection, depth]), None)
        } else {
            (None, Some(selection))
        };
        Target {
            size,
            layers,
            color,
            add,
            sum,
            depth: view(size, DEPTH_FORMAT, usage),
            selection,
            _no_selection: no_selection,
            resolve,
        }
    }
}

impl GpuScene {
    /// Returns 1 if there are colors of the model to see through.
    fn transparency(&self, settings: &Settings) -> u32 {
        (self.has_transparency && settings.transparency) as u32
    }

    fn is_see_through(&self, settings: &Settings) -> bool {
        self.has_see_through || self.transparency(settings) == 1
    }

    /// Draws the scene with one of the globals, which have to be written before.
    fn draw<'p>(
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
    fn draw(&self, pass: &mut wgpu::RenderPass, pipelines: &LayerPipelines, view: &LayerView) {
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

impl LayerPipelines {
    fn new(device: &wgpu::Device, layout: &wgpu::PipelineLayout) -> Self {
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
    fn new(device: &wgpu::Device, bind_group_layout: &wgpu::BindGroupLayout) -> Self {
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

    fn wireframe(&self) -> &wgpu::RenderPipeline {
        let entries = ["vertex_wireframe", "fragment_wireframe"];
        self.wireframe
            .get_or_init(|| self.create(&self.module, entries, false))
    }

    fn open_edges(&self) -> &wgpu::RenderPipeline {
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

    fn guides(&self) -> &GuidePipelines {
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

    fn surface(&self, kind: SurfaceKind, is_see_through: bool) -> &wgpu::RenderPipeline {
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

    fn implicit_surface<'p>(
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
    fn implicit(&self, surface: &ShaderSurface) -> ImplicitPipelines {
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
fn see_through_pipeline(device: &wgpu::Device) -> wgpu::RenderPipeline {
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
    fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let module = shader(device, "resolve", &[RESOLVE]);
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

fn scene_pass<'e>(
    encoder: &'e mut wgpu::CommandEncoder,
    color: &wgpu::TextureView,
    depth: &wgpu::TextureView,
    background: wgpu::Color,
) -> wgpu::RenderPass<'e> {
    encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("scene"),
        color_attachments: &[Some(attachment(color, background))],
        depth_stencil_attachment: Some(depth_attachment(depth, wgpu::LoadOp::Clear(1.0))),
        ..Default::default()
    })
}

fn depth_attachment(
    view: &wgpu::TextureView,
    load: wgpu::LoadOp<f32>,
) -> wgpu::RenderPassDepthStencilAttachment<'_> {
    wgpu::RenderPassDepthStencilAttachment {
        view,
        depth_ops: Some(wgpu::Operations {
            load,
            store: wgpu::StoreOp::Store,
        }),
        stencil_ops: None,
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    /// The section goes through the point it was placed at, also in a scene that is not at the origin
    #[test]
    fn test_section_position_at() {
        let bounds =
            SceneBounds::around_box(Vec3::new(5.0, -3.0, 10.0), Vec3::new(20.0, 10.0, 5.0));
        let point = Vec3::new(12.0, -7.0, 8.0);
        for normal in [[1.0, 0.0, 0.0], [0.0, -2.0, 0.0], [1.0, 2.0, -3.0]] {
            let position = Section::position_at(&bounds, normal, point.to_array()).unwrap();
            let section = Section::new(&bounds, normal, position);
            let distance = Vec3::from(section.normal).dot(point - bounds.center());
            assert!((section.distance - distance).abs() < 1e-4, "{normal:?}");
        }

        let outside = Section::position_at(&bounds, [1.0, 0.0, 0.0], [100.0, 0.0, 0.0]);
        assert_eq!(outside, Some(1.0));
        assert_eq!(Section::position_at(&bounds, [0.0; 3], [0.0; 3]), None);
    }

    /// Every pass looks at another place, and together they cover the pixel evenly
    #[test]
    fn test_samples_of_passes() {
        for smoothing in 1..=MAX_SMOOTHING {
            let settings = Settings {
                smoothing,
                ..Default::default()
            };
            let mut offsets: Vec<_> = (0..settings.passes())
                .map(|pass| settings.sample_offset(pass))
                .collect();
            let sum = offsets
                .iter()
                .fold([0.0; 2], |sum, [x, y]| [sum[0] + x, sum[1] + y]);
            assert!(sum.iter().all(|sum| sum.abs() < 1e-5), "{sum:?}");
            offsets.sort_by(|a, b| a.partial_cmp(b).unwrap());
            offsets.dedup();
            assert_eq!(offsets.len(), smoothing.pow(2) as usize);
        }
    }
}
