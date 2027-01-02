use threemf2::model::domain::mesh::Mesh;
use threemf2::model::domain::model::Model;
use threemf2::package::domain::thumbnail_handle::{ImageFormat, ThumbnailHandle};
use threemf2::package::{Error, ThreemfPackage};

use crate::bbox::BoundingBox;
use crate::boolean::BooleanTracer;
use crate::camera::OrthographicCamera;
use crate::euc::buffer::Buffer2d;
use crate::euc::pipeline::Pipeline;
use crate::implicit::Bounds;
use crate::lighting::Lighting;
use crate::march::{MAX_STEPS, Marcher};
use crate::mesh_list::MeshList;
use crate::mesh_pipeline::{ColoredMesh, TrianglePaint, VertexIn, WireframeMesh};
use crate::ray::{Hit, View};
use crate::rgba::Rgba;
use crate::scene::{ImplicitEntry, Scene, vertex_position};
use crate::smoothing::shrink;

use image::ImageEncoder;
use image::codecs::png::PngEncoder;

const DEFAULT_WIDTH: u32 = 256;
const DEFAULT_HEIGHT: u32 = 256;
const DEFAULT_PADDING: f32 = 0.05;
const DEFAULT_YAW: f32 = 120.0;
const DEFAULT_PITCH: f32 = 30.0;
const DEFAULT_IMPLICIT_STEPS: u32 = 256;
const MAX_SMOOTHING: u32 = 4;

/// Configuration for thumbnail generation
#[derive(Debug, Clone, Copy)]
pub struct ThumbnailConfig {
    /// Width of the thumbnail in pixels
    pub width: u32,
    /// Height of the thumbnail in pixels
    pub height: u32,
    /// Space on each side of the model as a fraction of its size in the image (0.0 to 0.5)
    pub padding: f32,
    /// Zoom factor (0.1 to 2.0). At 1 the model fills the image up to the padding. More than that
    /// can cut it off
    pub zoom_factor: f32,
    /// Background color as RGBA
    pub background_color: Rgba,
    /// Color of everything without a color of its own, except beam lattices
    pub mesh_color: Rgba,
    /// Color of the triangles of meshes that are seen from behind, whatever color their front has. They
    /// show where a mesh is open or inside out. Boolean shapes, beam lattices and implicit surfaces are
    /// solid and have no back faces
    pub back_face_color: Rgba,
    /// Wireframe color as Rgba
    pub wireframe_color: Rgba,
    /// Color of beam lattices without a color of their own
    pub beam_lattice_color: Rgba,
    /// Draws the objects of the model with their own colors: base and composite materials, color
    /// groups, textures and multi-properties. Textures need the whole package, see
    /// [`ThumbnailGenerator::generate_from_package`]
    pub enable_model_colors: bool,
    /// Direction in which the camera looks, in degrees around the Z axis: 0 looks along +X and 90
    /// along +Y, which is the front view
    pub yaw_angle: f32,
    /// Angle of the camera above the XY plane in degrees. It looks down on the model if positive, and
    /// up from below if negative
    pub pitch_angle: f32,
    /// Aspect ratio of the camera, width by height. `None` uses the one of the image. Any other
    /// ratio stretches the model
    pub aspect_ratio: Option<f32>,
    /// Draws the wireframe of the mesh. Boolean shapes, beam lattices and
    /// implicit surfaces have none and ignore it
    pub enable_wireframe: bool,
    /// Draws the surface of meshes, boolean shapes and implicit surfaces. Beam lattices are always
    /// drawn
    pub enable_surface: bool,
    /// Steps across the longest side of an implicit surface. More steps find thinner details but
    /// take longer. Surfaces that know how fast their value changes do not use it.
    pub implicit_steps: u32,
    /// Smooths edges and thin parts by drawing the image this many times larger in both directions
    /// and shrinking it, up to 4. 1 turns it off. The time grows with the square: 2 takes up to 4
    /// times as long.
    pub smoothing: u32,
}

impl Default for ThumbnailConfig {
    fn default() -> Self {
        Self {
            width: DEFAULT_WIDTH,
            height: DEFAULT_HEIGHT,
            padding: DEFAULT_PADDING,
            zoom_factor: 1.0,
            background_color: Rgba([245, 245, 245, 255]), // Light gray
            mesh_color: Rgba([100, 149, 237, 255]),       // Cornflower blue
            back_face_color: Rgba([128, 128, 128, 255]),  // Gray
            wireframe_color: Rgba([0, 0, 0, 255]),        //black
            beam_lattice_color: Rgba([255, 255, 0, 255]), //yellow
            enable_model_colors: true,
            yaw_angle: DEFAULT_YAW,
            pitch_angle: DEFAULT_PITCH,
            aspect_ratio: None,
            enable_wireframe: false,
            enable_surface: true,
            implicit_steps: DEFAULT_IMPLICIT_STEPS,
            smoothing: 1,
        }
    }
}

impl ThumbnailConfig {
    /// Creates a new thumbnail configuration with default settings
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets the thumbnail dimensions
    pub fn with_dimensions(mut self, width: u32, height: u32) -> Self {
        self.width = width;
        self.height = height;
        self
    }

    /// Sets the padding around the model
    pub fn with_padding(mut self, padding: f32) -> Self {
        self.padding = padding.clamp(0.0, 0.5);
        self
    }

    /// Sets the zoom factor, see [`Self::zoom_factor`]
    pub fn with_zoom(mut self, zoom: f32) -> Self {
        self.zoom_factor = zoom.clamp(0.1, 2.0);
        self
    }

    /// Sets the background color
    pub fn with_background_color(mut self, r: u8, g: u8, b: u8, a: u8) -> Self {
        self.background_color = Rgba([r, g, b, a]);
        self
    }

    /// Sets the mesh color
    pub fn with_mesh_color(mut self, r: u8, g: u8, b: u8, a: u8) -> Self {
        self.mesh_color = Rgba([r, g, b, a]);
        self
    }

    /// Sets the color of the triangles of meshes that are seen from behind, see
    /// [`Self::back_face_color`]
    pub fn with_back_face_color(mut self, r: u8, g: u8, b: u8, a: u8) -> Self {
        self.back_face_color = Rgba([r, g, b, a]);
        self
    }

    /// Sets the wireframe color
    pub fn with_wireframe_color(mut self, r: u8, g: u8, b: u8, a: u8) -> Self {
        self.wireframe_color = Rgba([r, g, b, a]);
        self
    }

    /// Sets the beam lattice color
    pub fn with_beam_lattice_color(mut self, r: u8, g: u8, b: u8, a: u8) -> Self {
        self.beam_lattice_color = Rgba([r, g, b, a]);
        self
    }

    /// Enable or disable the colors of the model. Without them, everything has the colors of this
    /// configuration
    pub fn with_model_colors(mut self, enable: bool) -> Self {
        self.enable_model_colors = enable;
        self
    }

    /// Sets the camera angles, see [`Self::yaw_angle`] and [`Self::pitch_angle`]
    pub fn with_camera_angles(mut self, yaw_deg: f32, pitch_deg: f32) -> Self {
        self.yaw_angle = yaw_deg;
        self.pitch_angle = pitch_deg;
        self
    }

    /// Sets the aspect ratio of the camera, for images whose pixels are not square. Without it, the
    /// camera has the aspect ratio of the image
    pub fn with_aspect_ratio(mut self, ratio: f32) -> Self {
        self.aspect_ratio = Some(ratio);
        self
    }

    pub(crate) fn camera_aspect_ratio(&self) -> f32 {
        self.aspect_ratio
            .filter(|ratio| ratio.is_finite() && *ratio > 0.0)
            .unwrap_or(self.width.max(1) as f32 / self.height.max(1) as f32)
    }

    /// Enable or disable the wireframe rendering for supported entities
    pub fn with_wireframe(mut self, enable: bool) -> Self {
        self.enable_wireframe = enable;
        self
    }

    /// Enable or disable Filled rendering for supported entities
    pub fn with_surface(mut self, enable: bool) -> Self {
        self.enable_surface = enable;
        self
    }

    /// Sets the number of steps across the longest side of an implicit surface (1 to 8192)
    pub fn with_implicit_steps(mut self, steps: u32) -> Self {
        self.implicit_steps = steps.clamp(1, MAX_STEPS);
        self
    }

    /// Sets how much edges and thin parts are smoothed, from 1 for not at all to 4, see
    /// [`Self::smoothing`]
    pub fn with_smoothing(mut self, smoothing: u32) -> Self {
        self.smoothing = smoothing.clamp(1, MAX_SMOOTHING);
        self
    }

    /// Returns how many times larger the image is drawn.
    fn smoothing_factor(&self) -> usize {
        self.smoothing.clamp(1, MAX_SMOOTHING) as usize
    }
}

/// A generator for creating thumbnails from 3MF models
#[derive(Debug)]
pub struct ThumbnailGenerator {
    config: ThumbnailConfig,
}

impl ThumbnailGenerator {
    /// Creates a new thumbnail generator with the given configuration
    pub fn new(config: ThumbnailConfig) -> Self {
        Self { config }
    }

    /// Generates a thumbnail from a 3MF package, with the objects of all its model parts
    ///
    /// The package has to be read with its sub models. This is a shortcut for
    /// [`Scene::from_package`] followed by [`Self::render`].
    ///
    /// # Returns
    /// A `ThumbnailHandle` containing the PNG-encoded thumbnail image
    pub fn generate_from_package(
        &self,
        package: &ThreemfPackage,
    ) -> Result<ThumbnailHandle, Error> {
        self.render(&Scene::from_package(package)?)
    }

    /// Generates a thumbnail from a 3MF model
    ///
    /// Fails if the model refers to objects in other model parts, see
    /// [`Self::generate_from_package`]. This is a shortcut for [`Scene::from_model`] followed by
    /// [`Self::render`].
    ///
    /// # Arguments
    /// * `model` - The 3MF model to render
    ///
    /// # Returns
    /// A `ThumbnailHandle` containing the PNG-encoded thumbnail image
    pub fn generate(&self, model: &Model) -> Result<ThumbnailHandle, Error> {
        self.render(&Scene::from_model(model)?)
    }

    /// Renders a scene
    ///
    /// # Returns
    /// A `ThumbnailHandle` containing the PNG-encoded thumbnail image
    pub fn render(&self, scene: &Scene) -> Result<ThumbnailHandle, Error> {
        let (color_buffer, _) = self.render_buffers(scene)?;
        let data = match self.config.smoothing_factor() {
            1 => self.encode_png(color_buffer.raw())?,
            factor => {
                let width = self.config.width as usize * factor;
                self.encode_png(&shrink(color_buffer.raw(), width, factor))?
            }
        };

        Ok(ThumbnailHandle {
            data,
            format: ImageFormat::Png,
        })
    }

    /// Renders a scene into a color and a depth buffer. They are larger than the image if it is
    /// smoothed.
    pub(crate) fn render_buffers(
        &self,
        scene: &Scene,
    ) -> Result<(Buffer2d<Rgba>, Buffer2d<f32>), Error> {
        self.render_buffers_with_threads(scene, None)
    }

    /// Like [`Self::render_buffers`], but draws meshes with the given number of threads. `None` uses as
    /// many as are worth it.
    fn render_buffers_with_threads(
        &self,
        scene: &Scene,
        threads: Option<usize>,
    ) -> Result<(Buffer2d<Rgba>, Buffer2d<f32>), Error> {
        if scene.is_empty() {
            return Err(Error::ThumbnailError(
                "Model contains no renderable geometry".to_string(),
            ));
        }

        let smoothing = self.config.smoothing_factor();
        let width = self.config.width as usize * smoothing;
        let height = self.config.height as usize * smoothing;
        let mut color_buffer = Buffer2d::fill([width, height], self.config.background_color);
        let mut depth_buffer = Buffer2d::fill([width, height], 1.0);

        let Some(camera) = self.camera(scene)? else {
            // Nothing is left to look at, for example only meshes without vertices
            return Ok((color_buffer, depth_buffer));
        };

        let camera_matrix = camera.view_projection_matrix();

        let lighting = Lighting {
            light_dir: camera.light_direction(),
            view_dir: camera.view_direction(),
        };
        let view = View::new(&camera_matrix, lighting, [width, height]);
        let model_colors = self.config.enable_model_colors;

        // Meshes come first: their threads need buffers without anything in them
        let mesh_list = MeshList::new(scene);
        let threads = threads.unwrap_or_else(|| mesh_list.thread_count(width * height));
        if self.config.enable_surface {
            mesh_list.draw_surfaces(
                threads,
                &mut color_buffer,
                &mut depth_buffer,
                |entry, vertices, color_buffer, depth_buffer| {
                    let area = view.screen_rect(&entry.transform, &vertex_bounds(vertices));
                    if area.is_empty() {
                        return;
                    }
                    let paint = entry.paint.as_deref().filter(|_| model_colors);
                    let color = entry.color.or_else(|| paint?.default_color());
                    ColoredMesh {
                        mesh_color: color.unwrap_or(self.config.mesh_color),
                        back_face_color: self.config.back_face_color,
                        area,
                        paint: paint.filter(|paint| !paint.is_uniform()).map(|paint| {
                            TrianglePaint {
                                paint,
                                first_triangle: vertices[0].triangle,
                                pixel_areas: pixel_areas(&view, &entry.transform, vertices),
                            }
                        }),
                        model: entry.transform,
                        view_proj: camera_matrix,
                        normal_matrix: glam::Mat3::from_mat4(entry.transform.inverse().transpose()),
                        lighting,
                    }
                    .render(vertices, color_buffer, depth_buffer);
                },
            )?;
        }

        for entry in scene.booleans.iter().filter(|_| self.config.enable_surface) {
            let bounds = entry.solid.bounding_box(&entry.transform);
            let bounds = Bounds::new(bounds.min.to_array(), bounds.max.to_array());
            let tracer = BooleanTracer::new(
                &entry.solid,
                &entry.transform,
                &view,
                self.config.implicit_steps,
            );
            view.draw(
                view.screen_rect(&glam::Mat4::IDENTITY, &bounds),
                self.config.mesh_color,
                &mut color_buffer,
                &mut depth_buffer,
                |x, y, end| {
                    let hit = tracer.first_hit(&view, x, y, end)?;
                    let color = hit.color.filter(|_| model_colors);
                    Some(Hit { color, ..hit })
                },
            );
        }

        // The slowest kinds come last, as they can skip what is already hidden
        let mut draw_implicit = |entry: &ImplicitEntry, default_color: Rgba, own_colors: bool| {
            let own_colors = own_colors && entry.color.is_none();
            let Some(marcher) = Marcher::new(&entry.surface, self.config.implicit_steps) else {
                return;
            };
            let Some(local) = view.local(&entry.transform) else {
                return;
            };
            view.draw(
                view.screen_rect(&entry.transform, &entry.surface.bounds()),
                entry.color.unwrap_or(default_color),
                &mut color_buffer,
                &mut depth_buffer,
                |x, y, end| {
                    let ray = view.ray(&local, x, y);
                    let mut hit = marcher.first_hit(&ray, end)?;
                    if own_colors {
                        hit.color = marcher.color(&ray, hit.depth);
                    }
                    Some(local.hit_to_world(hit))
                },
            );
        };
        for entry in &scene.lattices {
            draw_implicit(entry, self.config.beam_lattice_color, model_colors);
        }
        if self.config.enable_surface {
            for entry in &scene.implicits {
                draw_implicit(entry, self.config.mesh_color, true);
            }
        }

        // The wireframe comes last, so that every kind of surface can hide it
        if self.config.enable_wireframe {
            let pixel = glam::Vec2::new(2.0 / width as f32, 2.0 / height as f32);
            mesh_list.draw_wireframes(
                threads,
                self.config.wireframe_color,
                &mut color_buffer,
                &depth_buffer,
                |entry, vertices, marks, depth| {
                    for offset in line_offsets(smoothing) {
                        WireframeMesh {
                            view_proj: camera_matrix,
                            model: entry.transform,
                            depth_bias: wireframe_depth_bias(&camera_matrix, self.config.width),
                            offset: offset * pixel,
                        }
                        .render(vertices, marks, depth);
                    }
                },
            )?;
        }

        Ok((color_buffer, depth_buffer))
    }

    /// Returns the camera that shows the whole scene, or `None` if there is nothing to see.
    pub(crate) fn camera(&self, scene: &Scene) -> Result<Option<OrthographicCamera>, Error> {
        let mut camera = OrthographicCamera::new()
            .with_angles(self.config.yaw_angle, self.config.pitch_angle)
            .with_zoom_factor(self.config.zoom_factor)
            .with_aspect_ratio(self.config.camera_aspect_ratio());
        // Along the axes of the camera, the box is as large as the scene in the image
        let bounds = self.calculate_bounding_box(scene, &camera.rotation())?;
        if bounds.is_empty() {
            return Ok(None);
        }
        camera.fit(&bounds, self.config.padding);
        Ok(Some(camera))
    }

    /// Calculates the bounding box of everything in the scene, after applying `transform`
    pub(crate) fn calculate_bounding_box(
        &self,
        scene: &Scene,
        transform: &glam::Mat4,
    ) -> Result<BoundingBox, Error> {
        let mut total_bbox = BoundingBox::default();

        for (mesh, entries) in scene.mesh_copies() {
            let positions = used_positions(mesh)?;
            for entry in entries {
                let transform = *transform * entry.transform;
                for position in &positions {
                    total_bbox.expand_to_include(&transform.transform_point3(*position));
                }
            }
        }

        total_bbox.unite(&bounding_box_without_meshes(scene, transform)?);
        Ok(total_bbox)
    }

    /// Encodes the pixel buffer as a PNG image
    fn encode_png(&self, pixels: &[Rgba]) -> Result<Vec<u8>, Error> {
        let mut output = Vec::new();
        let encoder = PngEncoder::new(&mut output);

        // Flatten the pixel array
        let flattened: Vec<u8> = pixels.iter().flat_map(|p| p.0.iter().copied()).collect();

        encoder
            .write_image(
                &flattened,
                self.config.width,
                self.config.height,
                image::ExtendedColorType::Rgba8,
            )
            .map_err(|e| Error::ThumbnailError(format!("PNG encoding failed: {}", e)))?;

        Ok(output)
    }
}

/// Returns how much nearer the wireframe is drawn. A line is up to a pixel away from the edge it
/// stands for, where a sloped surface already has another depth.
fn wireframe_depth_bias(view_projection: &glam::Mat4, width: u32) -> f32 {
    let clip_x_per_length = view_projection.row(0).truncate().length();
    let depth_per_length = view_projection.row(2).truncate().length();
    let pixel_size = 2.0 / (width.max(1) as f32 * clip_x_per_length);
    2.0 * pixel_size * depth_per_length
}

/// Returns where to draw the wireframe, in pixels of the larger image, so that its lines are still
/// a pixel wide after shrinking it.
fn line_offsets(smoothing: usize) -> impl Iterator<Item = glam::Vec2> {
    let center = (smoothing / 2) as f32;
    (0..smoothing).flat_map(move |i| {
        let offset = i as f32 - center;
        let across = glam::Vec2::new(offset, 0.0);
        let along = (offset != 0.0).then_some(glam::Vec2::new(0.0, offset));
        std::iter::once(across).chain(along)
    })
}

/// Returns the position of every vertex that belongs to a triangle. The others are not visible.
fn used_positions(mesh: &Mesh) -> Result<Vec<glam::Vec3>, Error> {
    let mut used = vec![false; mesh.vertices.vertex.len()];
    for triangle in &mesh.triangles.triangle {
        for index in [triangle.v1, triangle.v2, triangle.v3] {
            match used.get_mut(index as usize) {
                Some(used) => *used = true,
                None => return vertex_position(mesh, index).map(|_| Vec::new()),
            }
        }
    }
    (0..)
        .zip(used)
        .filter(|(_, used)| *used)
        .map(|(index, _)| vertex_position(mesh, index))
        .collect()
}

/// Returns the smallest box around the vertices.
fn vertex_bounds(vertices: &[VertexIn]) -> Bounds {
    let mut bounds = BoundingBox::default();
    for vertex in vertices {
        bounds.expand_to_include(&vertex.pos);
    }
    Bounds::new(bounds.min.to_array(), bounds.max.to_array())
}

/// Returns the area of every triangle on the screen, in pixels.
fn pixel_areas(view: &View, transform: &glam::Mat4, vertices: &[VertexIn]) -> Vec<f32> {
    let local = view.local(transform);
    let area = |triangle: &[VertexIn]| {
        let [a, b, c] = [0, 1, 2].map(|i| triangle[i].pos.as_dvec3());
        let normal = (b - a).cross(c - a);
        local
            .as_ref()
            .map_or(f32::INFINITY, |local| view.pixel_area(local, normal))
    };
    vertices.chunks_exact(3).map(area).collect()
}

impl Default for ThumbnailGenerator {
    fn default() -> Self {
        Self::new(ThumbnailConfig::default())
    }
}

/// Returns a box around everything in the scene but its meshes, after applying `transform`.
pub(crate) fn bounding_box_without_meshes(
    scene: &Scene,
    transform: &glam::Mat4,
) -> Result<BoundingBox, Error> {
    let mut total_bbox = BoundingBox::default();

    for entry in &scene.booleans {
        total_bbox.unite(&entry.solid.bounding_box(&(*transform * entry.transform)));
    }

    for entry in scene.lattices.iter().chain(&scene.implicits) {
        let bounds = entry.surface.bounds();
        if bounds.is_empty() {
            continue;
        }
        if !bounds.is_finite() {
            return Err(Error::ThumbnailError(format!(
                "The bounds of an implicit surface are not finite: {bounds:?}"
            )));
        }
        let transform = *transform * entry.transform;
        let mut bbox = BoundingBox::default();
        bbox.expand_to_include_bounds(&bounds, &transform);
        if let Some(lattice) = &entry.lattice {
            bbox.intersect(&lattice.beams.bounding_box(&transform));
        }
        if !bbox.is_empty() {
            total_bbox.unite(&bbox);
        }
    }

    Ok(total_bbox)
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;

    use crate::implicit::from_fn;
    use crate::test_util::{
        Polyhedron, add_boolean, add_grid, add_mesh, build_model, cuboid, root_model, sphere,
    };
    use threemf2::model::domain::boolean::BooleanOperation;

    use std::cmp::Ordering;
    use std::fs::File;
    use std::path::PathBuf;

    #[test]
    fn test_thumbnail_config_default() {
        let config = ThumbnailConfig::default();
        assert_eq!(config.width, DEFAULT_WIDTH);
        assert_eq!(config.height, DEFAULT_HEIGHT);
        assert_eq!(config.padding, DEFAULT_PADDING);
    }

    #[test]
    fn test_thumbnail_config_builder() {
        let config = ThumbnailConfig::new()
            .with_dimensions(512, 512)
            .with_padding(0.2)
            .with_background_color(255, 0, 0, 255);

        assert_eq!(config.width, 512);
        assert_eq!(config.height, 512);
        assert_eq!(config.padding, 0.2);
        assert_eq!(config.background_color, Rgba([255, 0, 0, 255]));
    }

    #[test]
    fn test_collect_meshes() {
        let path = PathBuf::from("../threemf2/tests/data/mesh-composedpart.3mf");
        let reader = File::open(path).unwrap();

        let package = ThreemfPackage::from_reader(reader, false).unwrap();
        let scene = Scene::from_model(&package.root).unwrap();

        // 2 torus and 1 pyramid
        assert_eq!(scene.meshes.len(), 3);
    }

    #[test]
    fn test_calculate_bounding_box() {
        let path = PathBuf::from("../threemf2/tests/data/mesh-composedpart.3mf");
        let reader = File::open(path).unwrap();

        let package = ThreemfPackage::from_reader(reader, false).unwrap();
        let generator = ThumbnailGenerator::default();
        let scene = Scene::from_model(&package.root).unwrap();
        let bbox = generator
            .calculate_bounding_box(&scene, &glam::Mat4::IDENTITY)
            .unwrap();

        let (center, size) = (bbox.center(), bbox.delta());

        assert_eq!(glam::Vec3::new(125.000046, 133.29489, 36.7928), center);
        assert_eq!(glam::Vec3::new(88.251495, 69.66521, 53.5856), size);
    }

    #[test]
    fn test_generate_thumbnail_surface_only() {
        let path = PathBuf::from("../threemf2/tests/data/mesh-composedpart.3mf");
        let reader = File::open(path).unwrap();

        let package = ThreemfPackage::from_reader(reader, false).unwrap();
        let config = ThumbnailConfig::default()
            .with_model_colors(false)
            .with_wireframe(false)
            .with_surface(true)
            .with_camera_angles(45.0, 30.0);
        let generator = ThumbnailGenerator::new(config);
        let thumbnail = generator.generate(&package.root).unwrap();

        // Decode the generated PNG thumbnail to raw RGB data
        let generated_image =
            image::load_from_memory_with_format(&thumbnail.data, image::ImageFormat::Png)
                .expect("Failed to decode generated PNG");

        // generated_image
        //     .save("tests/data/golden_files/components-object_new.png")
        //     .unwrap();
        let generated_image = nv_flip::FlipImageRgb8::with_data(
            generator.config.width,
            generator.config.height,
            &generated_image.to_rgb8(),
        );

        let ref_image = image::open("tests/data/golden_files/components-object.png").unwrap();
        let ref_image = nv_flip::FlipImageRgb8::with_data(
            generator.config.width,
            generator.config.height,
            &ref_image.to_rgb8(),
        );

        let flip_result = nv_flip::flip(ref_image, generated_image, 0.01);
        let pool = nv_flip::FlipPool::from_image(&flip_result);
        if let Some(Ordering::Greater) = pool.mean().partial_cmp(&0.01) {
            println!("Mean error {}", pool.mean());
            panic!("Something is wrong with Surface only thumbnail")
        }
    }

    #[test]
    fn test_generate_thumbnail_surface_only_zoomed() {
        let path = PathBuf::from("../threemf2/tests/data/mesh-composedpart.3mf");
        let reader = File::open(path).unwrap();

        let package = ThreemfPackage::from_reader(reader, false).unwrap();
        let config = ThumbnailConfig::default()
            .with_model_colors(false)
            .with_zoom(2.0)
            .with_wireframe(false)
            .with_surface(true)
            .with_camera_angles(45.0, 30.0);
        let generator = ThumbnailGenerator::new(config);
        let thumbnail = generator.generate(&package.root).unwrap();

        // Decode the generated PNG thumbnail to raw RGB data
        let generated_image =
            image::load_from_memory_with_format(&thumbnail.data, image::ImageFormat::Png)
                .expect("Failed to decode generated PNG");

        // generated_image
        //     .save("tests/data/golden_files/components-object-zoomed_new.png")
        //     .unwrap();
        let generated_image = nv_flip::FlipImageRgb8::with_data(
            generator.config.width,
            generator.config.height,
            &generated_image.to_rgb8(),
        );

        let ref_image =
            image::open("tests/data/golden_files/components-object-zoomed.png").unwrap();
        let ref_image = nv_flip::FlipImageRgb8::with_data(
            generator.config.width,
            generator.config.height,
            &ref_image.to_rgb8(),
        );

        let flip_result = nv_flip::flip(ref_image, generated_image, 0.01);
        let pool = nv_flip::FlipPool::from_image(&flip_result);
        if let Some(Ordering::Greater) = pool.mean().partial_cmp(&0.01) {
            println!("Mean error {}", pool.mean());
            panic!("Something is wrong with Surface only thumbnail")
        }
    }

    #[test]
    fn test_generate_thumbnail_surface_only_with_many_items() {
        let path = PathBuf::from("tests/data/2995 Items of Box.3mf");
        let reader = File::open(path).unwrap();

        let package = ThreemfPackage::from_reader(reader, false).unwrap();
        let config = ThumbnailConfig::default()
            .with_model_colors(false)
            .with_wireframe(false)
            .with_surface(true)
            .with_camera_angles(-135.0, 30.0);
        let generator = ThumbnailGenerator::new(config);
        let thumbnail = generator.generate(&package.root).unwrap();

        // Decode the generated PNG thumbnail to raw RGB data
        let generated_image =
            image::load_from_memory_with_format(&thumbnail.data, image::ImageFormat::Png)
                .expect("Failed to decode generated PNG");

        // generated_image
        //     .save("tests/data/golden_files/2995-box-items-new.png")
        //     .unwrap();
        let generated_image = nv_flip::FlipImageRgb8::with_data(
            generator.config.width,
            generator.config.height,
            &generated_image.to_rgb8(),
        );

        let ref_image = image::open("tests/data/golden_files/2995-box-items.png").unwrap();
        let ref_image = nv_flip::FlipImageRgb8::with_data(
            generator.config.width,
            generator.config.height,
            &ref_image.to_rgb8(),
        );

        let flip_result = nv_flip::flip(ref_image, generated_image, 0.01);
        let pool = nv_flip::FlipPool::from_image(&flip_result);
        if let Some(Ordering::Greater) = pool.mean().partial_cmp(&0.01) {
            println!("Mean error {}", pool.mean());
            panic!("Something is wrong with 2995-box-items thumbnail")
        }
    }

    #[test]
    fn test_generate_thumbnail_wireframe_only() {
        let path = PathBuf::from("../threemf2/tests/data/mesh-composedpart.3mf");
        let reader = File::open(path).unwrap();

        let package = ThreemfPackage::from_reader(reader, false).unwrap();
        let config = ThumbnailConfig::default()
            .with_wireframe(true)
            .with_surface(false)
            .with_camera_angles(45.0, 30.0);
        let generator = ThumbnailGenerator::new(config);
        let thumbnail = generator.generate(&package.root).unwrap();

        // Decode the generated PNG thumbnail to raw RGB data
        let generated_image =
            image::load_from_memory_with_format(&thumbnail.data, image::ImageFormat::Png)
                .expect("Failed to decode generated PNG");

        // generated_image
        //     .save("tests/data/golden_files/components-object_new_wireframe_only.png")
        //     .unwrap();
        let generated_image = nv_flip::FlipImageRgb8::with_data(
            generator.config.width,
            generator.config.height,
            &generated_image.to_rgb8(),
        );

        let ref_image =
            image::open("tests/data/golden_files/components-object_wireframe_only.png").unwrap();
        let ref_image = nv_flip::FlipImageRgb8::with_data(
            generator.config.width,
            generator.config.height,
            &ref_image.to_rgb8(),
        );

        let flip_result = nv_flip::flip(ref_image, generated_image, 0.01);
        let pool = nv_flip::FlipPool::from_image(&flip_result);
        if let Some(Ordering::Greater) = pool.mean().partial_cmp(&0.01) {
            println!("Mean error {}", pool.mean());
            panic!("Something is wrong with Wireframe thumbnail")
        }
    }

    #[test]
    fn test_generate_thumbnail_with_beam_lattice_mesh() {
        let path = PathBuf::from("../threemf2/tests/data/mesh-composedpart-beamlattice.3mf");
        let reader = File::open(path).unwrap();

        let package = ThreemfPackage::from_reader(reader, false).unwrap();
        let config = ThumbnailConfig::default()
            .with_model_colors(false)
            .with_wireframe(false)
            .with_surface(true)
            .with_camera_angles(45.0, 30.0);
        let generator = ThumbnailGenerator::new(config);
        let thumbnail = generator.generate(&package.root).unwrap();

        // Decode the generated PNG thumbnail to raw RGB data
        let generated_image =
            image::load_from_memory_with_format(&thumbnail.data, image::ImageFormat::Png)
                .expect("Failed to decode generated PNG");

        // generated_image
        //     .save("tests/data/golden_files/mesh-beam-lattice_new.png")
        //     .unwrap();
        let generated_image = nv_flip::FlipImageRgb8::with_data(
            generator.config.width,
            generator.config.height,
            &generated_image.to_rgb8(),
        );

        let ref_image = image::open("tests/data/golden_files/mesh-beam-lattice.png").unwrap();
        let ref_image = nv_flip::FlipImageRgb8::with_data(
            generator.config.width,
            generator.config.height,
            &ref_image.to_rgb8(),
        );

        let flip_result = nv_flip::flip(ref_image, generated_image, 0.01);
        let pool = nv_flip::FlipPool::from_image(&flip_result);
        if let Some(Ordering::Greater) = pool.mean().partial_cmp(&0.01) {
            println!("Mean error {}", pool.mean());
            panic!("Something is wrong with Surface only thumbnail")
        }
    }

    /// Compares an image with a reference image.
    fn assert_matches(scene: &Scene, config: ThumbnailConfig, reference: &str) {
        let thumbnail = ThumbnailGenerator::new(config).render(scene).unwrap();
        let image =
            image::load_from_memory_with_format(&thumbnail.data, image::ImageFormat::Png).unwrap();
        let path = PathBuf::from("tests/data/golden_files").join(reference);

        // image.save(&path).unwrap();
        let [image, reference] = [image, image::open(path).unwrap()].map(|image| {
            nv_flip::FlipImageRgb8::with_data(config.width, config.height, &image.to_rgb8())
        });
        let flip_result = nv_flip::flip(reference, image, 0.01);
        let mean = nv_flip::FlipPool::from_image(&flip_result).mean();
        assert!(mean <= 0.01, "Mean error {mean}");
    }

    /// A cube and a sphere intersected, with a cylinder cut out three times
    #[test]
    fn test_generate_thumbnail_with_boolean_shape() {
        let path = PathBuf::from("../threemf2/tests/data/mesh-booleans-operations-material.3mf");
        let package = ThreemfPackage::from_reader(File::open(path).unwrap(), false).unwrap();
        let scene = Scene::from_model(&package.root).unwrap();
        assert_eq!(scene.booleans.len(), 1);

        let config = ThumbnailConfig::default().with_camera_angles(-135.0, 30.0);
        assert_matches(&scene, config.with_model_colors(false), "boolean-shape.png");
        let config = config.with_background_color(245, 245, 245, 255);
        assert_matches(&scene, config, "boolean-shape-colors.png");
        assert_matches(&scene, config.with_smoothing(3), "boolean-shape-smooth.png");
    }

    /// A mesh, a beam lattice, a boolean shape and a gyroid that pass through each other
    #[test]
    fn test_generate_thumbnail_with_every_kind_of_object() {
        let mut model = root_model();
        let mut add = |surface: Polyhedron| add_mesh(&mut model, |mesh| surface.add_to(mesh));
        let block = add(cuboid([-8.0, 2.0, 0.0], [12.0, 28.0, 20.0]));
        let ball = add(sphere([-8.0, 2.0, 20.0], 13.0, 24));
        let plate = add(cuboid([-12.0, -12.0, 8.0], [32.0, 32.0, 10.0]));
        let operands = [(ball, None)];
        let shape = add_boolean(&mut model, block, BooleanOperation::Difference, &operands);
        let lattice = add_mesh(&mut model, |mesh| add_grid(mesh, 3, 1.5));
        let model = build_model(model, &[shape, lattice, plate]);

        let scale = std::f32::consts::TAU / 12.0;
        let bounds = Bounds::new([5.0, -10.0, -2.0], [30.0, 12.0, 24.0]);
        let gyroid = from_fn(bounds, move |p| {
            let [x, y, z] = p.map(|e| e * scale);
            (x.sin() * y.cos() + y.sin() * z.cos() + z.sin() * x.cos()).abs() - 0.4
        });
        let scene = Scene::from_model(&model).unwrap().with_colored_implicit(
            gyroid,
            None,
            Rgba([60, 200, 90, 255]),
        );

        let config = ThumbnailConfig::default()
            .with_camera_angles(35.0, 30.0)
            .with_background_color(240, 240, 240, 255);
        assert_matches(&scene, config, "every-kind-of-object.png");
    }

    /// Lines are as strong as without smoothing, and nothing else changes
    #[test]
    fn test_smoothing_keeps_size_and_wireframe() {
        let mesh = cuboid([0.0; 3], [10.0; 3]).mesh();
        let scene = Scene::new().with_mesh(&mesh, None);
        let darkness = |smoothing| {
            let config = ThumbnailConfig::default()
                .with_dimensions(120, 80)
                .with_camera_angles(20.0, 30.0)
                .with_background_color(255, 255, 255, 255)
                .with_surface(false)
                .with_wireframe(true)
                .with_smoothing(smoothing);
            let thumbnail = ThumbnailGenerator::new(config).render(&scene).unwrap();
            let image = image::load_from_memory(&thumbnail.data).unwrap().to_rgba8();
            assert_eq!(image.dimensions(), (120, 80));
            let dark = |c: u8| 1.0 - crate::materials::srgb_to_linear(c as f32 / 255.0);
            image.pixels().map(|pixel| dark(pixel.0[0])).sum::<f32>()
        };
        let plain = darkness(1);
        for smoothing in [2, 3, 4] {
            let ratio = darkness(smoothing) / plain;
            assert!((0.9..1.5).contains(&ratio), "{smoothing}: {ratio}");
        }
        assert_eq!(ThumbnailConfig::new().with_smoothing(0).smoothing, 1);
        assert_eq!(ThumbnailConfig::new().with_smoothing(9).smoothing, 4);
    }

    #[test]
    fn test_empty_model_error() {
        let model = build_model(root_model(), &[]);

        let generator = ThumbnailGenerator::default();
        let result = generator.generate(&model);

        assert!(result.is_err());
        assert!(matches!(result, Err(Error::ThumbnailError(_))));
    }
}

#[cfg(test)]
mod implicit_tests {
    use glam::{DVec3, Vec3};
    use pretty_assertions::assert_eq;
    use threemf2::model::domain::transform::Transform;

    use super::*;
    use crate::euc::texture::Texture;
    use crate::implicit::{Bounds, ImplicitSurface, from_fn};
    use crate::test_util::{
        Polyhedron, cuboid, distortion, inverted, joined, sphere, translation, view,
    };
    use crate::test_util::{add_grid, add_mesh, build_model, root_model};

    const BLUE: Rgba = Rgba([0, 0, 255, 255]);
    const GREEN: Rgba = Rgba([0, 255, 0, 255]);

    struct Sphere {
        radius: f32,
        slope: Option<f32>,
    }

    impl ImplicitSurface for Sphere {
        fn value(&self, p: [f32; 3]) -> f32 {
            Vec3::from(p).length() - self.radius
        }

        fn bounds(&self) -> Bounds {
            Bounds::new([-self.radius; 3], [self.radius; 3])
        }

        fn max_slope(&self) -> Option<f32> {
            self.slope
        }
    }

    fn generator() -> ThumbnailGenerator {
        ThumbnailGenerator::new(ThumbnailConfig::default().with_camera_angles(-135.0, 30.0))
    }

    fn drawn(depth: &Buffer2d<f32>) -> usize {
        depth.raw().iter().filter(|d| **d < 1.0).count()
    }

    /// Compares a sphere, placed with a transform, with its exact outline and depth.
    fn check_sphere(sphere: Sphere, transform: Option<&Transform>) {
        let generator = generator();
        let scene = Scene::new().with_implicit(&sphere, transform);
        let (_, depth) = generator.render_buffers(&scene).unwrap();
        let view = view(&generator.config, &scene);
        let local = view.local(&scene.implicits[0].transform).unwrap();

        let mut hits = 0;
        for y in 0..256 {
            for x in 0..256 {
                let ray = view.ray(&local, x, y);
                let (a, b) = (
                    ray.direction.length_squared(),
                    ray.origin.dot(ray.direction),
                );
                let radius = sphere.radius as f64;
                let c = ray.origin.length_squared() - radius * radius;
                let discriminant = b * b - a * c;
                // How deep the ray goes into the sphere, to leave out rays that only touch it
                let inside = radius - (ray.origin - ray.direction * (b / a)).length();
                let actual = depth.read([x, y]) as f64;
                if inside > radius * 1e-3 {
                    let expected = (-b - discriminant.sqrt()) / a;
                    assert!(
                        (actual - expected).abs() < 1e-5,
                        "{x}, {y}: {actual} instead of {expected}"
                    );
                    hits += 1;
                } else if inside < -radius * 1e-3 {
                    assert_eq!(actual, 1.0, "{x}, {y}");
                }
            }
        }
        assert!(hits > 5000);
    }

    #[test]
    fn test_sphere_with_fixed_steps() {
        check_sphere(
            Sphere {
                radius: 20.0,
                slope: None,
            },
            None,
        );
    }

    #[test]
    fn test_sphere_with_known_slope() {
        check_sphere(
            Sphere {
                radius: 20.0,
                slope: Some(1.0),
            },
            None,
        );
    }

    #[test]
    fn test_small_sphere() {
        check_sphere(
            Sphere {
                radius: 0.01,
                slope: Some(1.0),
            },
            None,
        );
    }

    /// Spheres stay round and fully visible in images of any shape
    #[test]
    fn test_sphere_is_round_in_wide_and_tall_images() {
        for (width, height) in [(200, 200), (400, 200), (200, 400), (600, 200)] {
            let config = ThumbnailConfig::default()
                .with_dimensions(width, height)
                .with_camera_angles(0.0, 0.0);
            let sphere = Sphere {
                radius: 3.0,
                slope: Some(1.0),
            };
            let scene = Scene::new().with_implicit(sphere, None);
            let (_, depth) = ThumbnailGenerator::new(config)
                .render_buffers(&scene)
                .unwrap();

            let (mut columns, mut rows) = (Vec::new(), Vec::new());
            for y in 0..height as usize {
                for x in 0..width as usize {
                    if depth.read([x, y]) < 1.0 {
                        columns.push(x);
                        rows.push(y);
                    }
                }
            }
            let extent =
                |values: &[usize]| values.iter().max().unwrap() - values.iter().min().unwrap() + 1;
            // The box is seen from the front, where the sphere is as large. The padding takes the rest
            for size in [extent(&columns), extent(&rows)] {
                assert!((181..=184).contains(&size), "{width}x{height}: {size}");
            }
        }
    }

    #[test]
    fn test_distorted_sphere() {
        for slope in [None, Some(1.0)] {
            check_sphere(
                Sphere {
                    radius: 20.0,
                    slope,
                },
                Some(&distortion()),
            );
        }
    }

    /// A small mesh used to be cut away by the planes of the camera.
    #[test]
    fn test_small_mesh_is_drawn() {
        let cube = cuboid([-0.5; 3], [0.5; 3]).mesh();
        let scene = Scene::new().with_mesh(&cube, None);
        let (_, depth) = generator().render_buffers(&scene).unwrap();
        assert!(drawn(&depth) > 10_000);
    }

    /// Only the pixels around a mesh are prepared to draw it, which must not change them: a ball
    /// looks the same as when it is one mesh with parts that are far away, also at the border of
    /// the image.
    #[test]
    fn test_area_of_a_mesh_does_not_change_its_pixels() {
        let far = joined(&[-10.0, 9.0].map(|x| cuboid([x; 3], [x + 1.0; 3])));
        for x in [-6.3, -5.0, 0.0, 2.17, 4.9] {
            let ball = sphere([x, 0.3 * x, 0.1 * x], 1.0, 16);
            let whole = joined(&[ball.clone(), far.clone()]).mesh();
            let [ball, far] = [ball.mesh(), far.mesh()];
            let [apart, whole] = [
                Scene::new().with_mesh(&ball, None).with_mesh(&far, None),
                Scene::new().with_mesh(&whole, None),
            ]
            .map(|scene| {
                let config = ThumbnailConfig::default()
                    .with_dimensions(203, 151)
                    .with_zoom(1.3)
                    .with_camera_angles(20.0, -60.0);
                let (color, depth) = ThumbnailGenerator::new(config)
                    .render_buffers(&scene)
                    .unwrap();
                assert!(drawn(&depth) > 100, "{x}");
                (color.raw().to_vec(), depth.raw().to_vec())
            });
            // Not with assert_eq, which would print every pixel
            assert!(apart == whole, "{x}");
        }
    }

    /// The images are the same for any number of threads, also where different meshes have the same
    /// depth, and with colors that differ between the triangles.
    #[test]
    fn test_threads_do_not_change_the_image() {
        let file =
            std::fs::File::open("../threemf2/tests/data/mesh_vertexcolor-material.3mf").unwrap();
        let package = ThreemfPackage::from_reader(file, true).unwrap();
        let cube = cuboid([-1.0; 3], [1.0; 3]).mesh();
        let ball = sphere([0.0; 3], 1.2, 16).mesh();
        let same_cube = cube.clone();
        let half_space = from_fn(Bounds::new([-1.0; 3], [2.0; 3]), |p| p[2] - 0.9);
        let shift = translation(0.5, 0.5, 0.0);
        let overlapping = Scene::new()
            .with_colored_mesh(&cube, None, Rgba([255, 0, 0, 255]))
            .with_colored_mesh(&cube, Some(&shift), Rgba([0, 255, 0, 255]))
            .with_mesh(&ball, Some(&shift))
            .with_colored_mesh(&same_cube, None, Rgba([0, 0, 255, 255]))
            .with_implicit(&half_space, None)
            .with_colored_mesh(&ball, Some(&shift), Rgba([255, 255, 255, 255]));
        for scene in [&overlapping, &Scene::from_package(&package).unwrap()] {
            for smoothing in [1, 3] {
                let config = ThumbnailConfig::default()
                    .with_dimensions(100, 70)
                    .with_camera_angles(30.0, 40.0)
                    .with_wireframe(true)
                    .with_wireframe_color(1, 2, 3, 255)
                    .with_smoothing(smoothing);
                let generator = ThumbnailGenerator::new(config);
                let render = |threads| {
                    let (color, depth) = generator
                        .render_buffers_with_threads(scene, Some(threads))
                        .unwrap();
                    (color.raw().to_vec(), depth.raw().to_vec())
                };
                let expected = render(1);
                assert!(drawn(&generator.render_buffers(scene).unwrap().1) > 0);
                for threads in [2, 3, 7, 16] {
                    // Not with assert_eq, which would print every pixel
                    assert!(render(threads) == expected, "{threads} threads");
                }
            }
        }
    }

    /// Every pixel on an edge or corner of a closed mesh belongs to one of its front faces, also
    /// where the rounding errors of the triangles add up.
    #[test]
    fn test_closed_meshes_have_no_gaps() {
        let cube = cuboid([-1.0; 3], [1.0; 3]).mesh();
        let ball = sphere([0.0; 3], 1.0, 16).mesh();
        let mut found = Vec::new();
        for (name, mesh) in [("cube", &cube), ("ball", &ball)] {
            for transform in [None, Some(distortion())] {
                let scene = Scene::new().with_mesh(mesh, transform.as_ref());
                for (width, smoothing) in [(64, 1), (128, 1)] {
                    for yaw in (0..360).step_by(45) {
                        for pitch in [-45, -30, 0, 45, 60] {
                            let config = ThumbnailConfig::default()
                                .with_dimensions(width, width)
                                .with_smoothing(smoothing)
                                .with_camera_angles(yaw as f32, pitch as f32)
                                .with_background_color(0, 0, 255, 255)
                                .with_mesh_color(255, 0, 0, 255)
                                .with_back_face_color(0, 255, 0, 255);
                            let (color, _) = ThumbnailGenerator::new(config)
                                .render_buffers(&scene)
                                .unwrap();
                            let gaps = color.raw().iter().filter(|c| c.0[1] > 0).count();
                            if gaps > 0 {
                                found.push((name, width, smoothing, yaw, pitch, gaps));
                            }
                        }
                    }
                }
            }
        }
        assert!(found.is_empty(), "{} views: {found:?}", found.len());
    }

    /// Seen from the front, the right side of a mesh is on the right and its top is at the top.
    #[test]
    fn test_images_are_not_mirrored() {
        let plate = cuboid([0.0, 0.0, 0.0], [10.0, 1.0, 10.0]).mesh();
        let bump = cuboid([7.0, -1.0, 8.0], [9.0, 0.0, 9.0]).mesh();
        let config = ThumbnailConfig::default()
            .with_camera_angles(90.0, 0.0)
            .with_background_color(0, 0, 255, 255);
        let scene = Scene::new()
            .with_colored_mesh(&plate, None, Rgba([255, 0, 0, 255]))
            .with_colored_mesh(&bump, None, Rgba([0, 255, 0, 255]));
        let (color, _) = ThumbnailGenerator::new(config)
            .render_buffers(&scene)
            .unwrap();

        let width = config.width as usize;
        let center = |channel: usize| {
            let pixels = color.raw().iter().enumerate();
            let (count, x, y) = pixels
                .filter(|(_, pixel)| pixel.0[channel] > 100 && pixel.0[2] < 100)
                .fold((0, 0, 0), |(count, x, y), (i, _)| {
                    (count + 1, x + i % width, y + i / width)
                });
            assert!(count > 0, "channel {channel} is not visible");
            (x / count, y / count)
        };
        let (plate, bump) = (center(0), center(1));
        assert!(bump.0 > plate.0 + 20, "{bump:?} is not right of {plate:?}");
        assert!(bump.1 + 20 < plate.1, "{bump:?} is not above {plate:?}");
    }

    /// The model fills the image up to the padding, in the middle and without being cut off.
    #[test]
    fn test_model_fills_the_image() {
        let ball = sphere([40.0, -20.0, 5.0], 10.0, 32).mesh();
        let cube = cuboid([0.0; 3], [10.0; 3]).mesh();
        let plate = cuboid([0.0; 3], [50.0, 50.0, 1.0]).mesh();
        let rod = cuboid([-30.0, 0.0, 0.0], [30.0, 1.0, 1.0]).mesh();
        let mut model = root_model();
        let lattice = add_mesh(&mut model, |mesh| add_grid(mesh, 3, 1.5));
        let lattice = build_model(model, &[lattice]);

        let mesh = |mesh| Scene::new().with_mesh(mesh, None);
        let scenes = [
            ("ball", mesh(&ball)),
            ("cube", mesh(&cube)),
            ("plate", mesh(&plate)),
            ("rod", mesh(&rod)),
            ("lattice", Scene::from_model(&lattice).unwrap()),
        ];
        for (name, scene) in &scenes {
            for (width, height) in [(200, 200), (300, 100), (100, 300)] {
                for (yaw, pitch) in [(120.0, 30.0), (90.0, 0.0), (45.0, -60.0), (10.0, 90.0)] {
                    let config = ThumbnailConfig::default()
                        .with_dimensions(width, height)
                        .with_camera_angles(yaw, pitch)
                        .with_padding(0.1);
                    let (_, depth) = ThumbnailGenerator::new(config)
                        .render_buffers(scene)
                        .unwrap();
                    let covered = |x: u32, y: u32| depth.raw()[(y * width + x) as usize] < 1.0;
                    let ends = |length: u32, covered: &dyn Fn(u32) -> bool| {
                        let first = (0..length).find(|i| covered(*i)).unwrap();
                        let last = (0..length).rfind(|i| covered(*i)).unwrap();
                        (first as f32, (length - 1 - last) as f32, length as f32)
                    };
                    let sides = [
                        ends(width, &|x| (0..height).any(|y| covered(x, y))),
                        ends(height, &|y| (0..width).any(|x| covered(x, y))),
                    ];

                    let view = format!("{name}, {width}x{height}, {yaw}, {pitch}: {sides:?}");
                    for (before, after, _) in sides {
                        assert!((before - after).abs() <= 3.0, "not centered: {view}");
                    }
                    // The space on each side, of the direction that is filled more
                    let space = sides
                        .map(|(before, after, length)| (before + after) / 2.0 / length)
                        .into_iter()
                        .fold(1.0, f32::min);
                    let expected = 0.1 / 1.2;
                    assert!((space - expected).abs() < 0.016, "{space} space: {view}");
                }
            }
        }
    }

    /// The highlights do not depend on the size of the model.
    #[test]
    fn test_light_is_the_same_for_every_size() {
        let render = |radius: f64| {
            let mesh = sphere([0.0; 3], radius, 24).mesh();
            let config = ThumbnailConfig::default().with_camera_angles(35.0, -30.0);
            let scene = Scene::new().with_mesh(&mesh, None);
            let (color, _) = ThumbnailGenerator::new(config)
                .render_buffers(&scene)
                .unwrap();
            color.raw().to_vec()
        };
        let expected = render(1.0);
        for radius in [0.125, 128.0, 1024.0] {
            let image = render(radius);
            let different = image
                .iter()
                .zip(&expected)
                .filter(|(a, b)| (0..3).any(|i| a.0[i].abs_diff(b.0[i]) > 2))
                .count();
            // The outline may round to another pixel
            assert!(different < 10, "radius {radius}: {different} pixels");
        }
    }

    /// Triangles without an area draw nothing, whatever corners they have in common.
    #[test]
    fn test_triangles_without_an_area_are_not_drawn() {
        let mut surface = cuboid([0.0; 3], [10.0; 3]);
        let render = |surface: &Polyhedron| {
            let mesh = surface.mesh();
            let config = ThumbnailConfig::default().with_camera_angles(35.0, -30.0);
            let scene = Scene::new().with_mesh(&mesh, None);
            let (color, _) = ThumbnailGenerator::new(config)
                .render_buffers(&scene)
                .unwrap();
            color.raw().to_vec()
        };
        let expected = render(&surface);

        // The middle of the box's diagonal and of a diagonal of its top, between their ends
        let first = surface.vertices.len();
        surface.vertices.extend([[5.0; 3], [5.0, 5.0, 10.0]]);
        let corner = |p: [f64; 3]| surface.vertices.iter().position(|v| *v == p).unwrap();
        let [low, high] = [corner([0.0, 0.0, 10.0]), corner([10.0; 3])];
        let bottom = corner([0.0; 3]);
        surface.triangles.extend([
            [low, first + 1, high],
            [high, first + 1, low],
            [low, high, high],
            [bottom, first, high],
            [low, low, low],
        ]);
        assert!(render(&surface) == expected);
    }

    /// An open box shows its inside in the color of back faces, lit like its outside.
    #[test]
    fn test_back_face_color() {
        let mut open = cuboid([-1.0; 3], [1.0; 3]);
        // Without the top, which is made of the third and fourth triangle
        open.triangles.drain(2..4);
        let inside_out = inverted(open.clone());
        let colors = |surface: &Polyhedron, transform: Option<&Transform>| {
            let mesh = surface.mesh();
            let config = ThumbnailConfig::default()
                .with_camera_angles(35.0, 90.0)
                .with_background_color(0, 0, 255, 255)
                .with_back_face_color(0, 255, 0, 255);
            let scene = Scene::new().with_colored_mesh(&mesh, transform, Rgba([255, 0, 0, 255]));
            let (color, _) = ThumbnailGenerator::new(config)
                .render_buffers(&scene)
                .unwrap();
            let count = |channel: usize| color.raw().iter().filter(|c| c.0[channel] > 60).count();
            (count(0), count(1))
        };
        let (front, back) = colors(&open, None);
        let (front_inside_out, back_inside_out) = colors(&inside_out, None);
        // Only the inside of the bottom is seen from above, except for a few pixels of the rim
        assert!(front < 20 && back > 20_000, "{front}, {back}");
        assert!(back_inside_out < 20 && front_inside_out > 20_000);

        // Mirroring does not turn a mesh inside out
        let mirror = Transform([-1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0]);
        let closed = cuboid([-1.0; 3], [1.0; 3]);
        assert_eq!(colors(&closed, Some(&mirror)).1, 0);
        assert_eq!(colors(&inverted(closed), Some(&mirror)).0, 0);
    }

    /// The same box as a mesh and as an implicit surface: the same pixels, depth and color.
    #[test]
    fn test_box_matches_mesh() {
        // At rounder angles, the edges run exactly through the sample points
        let generator =
            ThumbnailGenerator::new(ThumbnailConfig::default().with_camera_angles(-131.0, 27.0));
        let cube = cuboid([-10.0; 3], [10.0; 3]).mesh();
        let bounds = Bounds::new([-11.0; 3], [11.0; 3]);
        let implicit =
            from_fn(bounds, |p| Vec3::from(p).abs().max_element() - 10.0).with_max_slope(1.0);
        // An empty surface makes the camera the same for both
        let empty = from_fn(bounds, |_| 1.0);

        for transform in [None, Some(&distortion())] {
            let of_mesh = Scene::new()
                .with_mesh(&cube, transform)
                .with_implicit(&empty, transform);
            let of_implicit = Scene::new().with_implicit(&implicit, transform);
            let (mesh_color, mesh_depth) = generator.render_buffers(&of_mesh).unwrap();
            let (color, depth) = generator.render_buffers(&of_implicit).unwrap();

            let mut outline = 0;
            let mut other_color = 0;
            for i in 0..depth.raw().len() {
                let (a, b) = (mesh_depth.raw()[i], depth.raw()[i]);
                if (a < 1.0) != (b < 1.0) {
                    outline += 1;
                    continue;
                }
                assert!((a - b).abs() < 1e-5, "{a} and {b}");
                let (a, b) = (mesh_color.raw()[i].0, color.raw()[i].0);
                if (0..4).any(|c| a[c].abs_diff(b[c]) > 3) {
                    other_color += 1;
                }
            }
            assert!(outline < 10, "{outline} pixels of the outline differ");
            // The rasterizer blends the colors along edges
            assert!(other_color < 700, "{other_color} colors differ");
        }
    }

    /// A mesh and an implicit surface that pass through each other: at every pixel, the nearer one
    /// of the two is drawn.
    #[test]
    fn test_mesh_and_implicit_hide_each_other() {
        let plate = cuboid([-20.0, -20.0, -1.0], [20.0, 20.0, 1.0]).mesh();
        let sphere = Sphere {
            radius: 12.0,
            slope: Some(1.0),
        };
        let bounds = Bounds::new([-20.0; 3], [20.0; 3]);
        let empty = from_fn(bounds, |_| 1.0);
        let base = || Scene::new().with_implicit(&empty, None);

        let (_, plate_depth) = generator()
            .render_buffers(&base().with_mesh(&plate, None))
            .unwrap();
        let (_, sphere_depth) = generator()
            .render_buffers(&base().with_implicit(&sphere, None))
            .unwrap();
        let mesh_first = base()
            .with_colored_mesh(&plate, None, BLUE)
            .with_colored_implicit(&sphere, None, GREEN);
        let implicit_first = base()
            .with_colored_implicit(&sphere, None, GREEN)
            .with_colored_mesh(&plate, None, BLUE);

        for scene in [mesh_first, implicit_first] {
            let (color, depth) = generator().render_buffers(&scene).unwrap();
            let mut counts = [0; 2];
            for i in 0..depth.raw().len() {
                let (plate, sphere) = (plate_depth.raw()[i], sphere_depth.raw()[i]);
                assert_eq!(depth.raw()[i], plate.min(sphere));
                let Rgba([_, green, blue, _]) = color.raw()[i];
                if sphere < plate {
                    assert_eq!(blue, 0);
                    counts[0] += 1;
                } else if plate < 1.0 {
                    assert_eq!(green, 0);
                    counts[1] += 1;
                }
            }
            assert!(counts[0] > 1000 && counts[1] > 1000, "{counts:?}");
        }
    }

    /// Edges behind a surface stay hidden, edges in front of it are drawn.
    #[test]
    fn test_wireframe_is_hidden_behind_surfaces() {
        let generator = ThumbnailGenerator::new(
            ThumbnailConfig::default()
                .with_camera_angles(0.0, 0.0)
                .with_wireframe(true)
                .with_wireframe_color(255, 255, 255, 255),
        );
        let sphere = Sphere {
            radius: 10.0,
            slope: Some(1.0),
        };
        // A narrow triangle, seen from its side at x = -20 (in front) or x = 20 (behind)
        let triangle = Polyhedron::new(
            &[[0.0, -1.0, -5.0], [0.0, 1.0, -5.0], [0.0, 0.0, 5.0]],
            &[[0, 1, 2]],
        )
        .mesh();
        let white = |x: f64| {
            let scene = Scene::new()
                .with_implicit(&sphere, None)
                .with_mesh(&triangle, Some(&translation(x, 0.0, 0.0)));
            let (color, _) = generator.render_buffers(&scene).unwrap();
            let white = Rgba([255; 4]);
            color.raw().iter().filter(|c| **c == white).count()
        };

        assert!(white(-20.0) > 50);
        assert_eq!(white(20.0), 0);
    }

    /// The front of the box is a flat face where it cuts through the solid.
    #[test]
    fn test_surface_is_capped_at_its_box() {
        let solid = from_fn(Bounds::new([-10.0; 3], [10.0; 3]), |_| -1.0);
        let cube = cuboid([-10.0; 3], [10.0; 3]).mesh();
        let (color, depth) = generator()
            .render_buffers(&Scene::new().with_implicit(&solid, None))
            .unwrap();
        let (mesh_color, mesh_depth) = generator()
            .render_buffers(&Scene::new().with_mesh(&cube, None))
            .unwrap();

        let mut different = 0;
        for i in 0..depth.raw().len() {
            let (a, b) = (mesh_color.raw()[i].0, color.raw()[i].0);
            if (depth.raw()[i] - mesh_depth.raw()[i]).abs() > 1e-5
                || (0..4).any(|c| a[c].abs_diff(b[c]) > 3)
            {
                different += 1;
            }
        }
        assert!(different < 700, "{different} pixels differ");
    }

    #[test]
    fn test_empty_and_undefined_surfaces_draw_nothing() {
        let bounds = Bounds::new([-10.0; 3], [10.0; 3]);
        let functions: [fn([f32; 3]) -> f32; 3] = [|_| 1.0, |_| f32::NAN, |_| 0.0];
        for function in functions {
            let surface = from_fn(bounds, function);
            let (color, depth) = generator()
                .render_buffers(&Scene::new().with_implicit(&surface, None))
                .unwrap();
            assert_eq!(drawn(&depth), 0);
            let background = ThumbnailConfig::default().background_color;
            assert!(color.raw().iter().all(|c| *c == background));
        }

        // A box without any points leaves nothing to look at
        let empty = from_fn(Bounds::new([1.0; 3], [-1.0; 3]), |_| -1.0);
        let (_, depth) = generator()
            .render_buffers(&Scene::new().with_implicit(&empty, None))
            .unwrap();
        assert_eq!(drawn(&depth), 0);
    }

    /// Only half of the sphere is defined.
    #[test]
    fn test_partly_undefined_surface() {
        let half = from_fn(Bounds::new([-10.0; 3], [10.0; 3]), |p| {
            if p[2] > 0.0 {
                f32::NAN
            } else {
                Vec3::from(p).length() - 9.0
            }
        });
        let generator = generator();
        let scene = Scene::new().with_implicit(&half, None);
        let (_, depth) = generator.render_buffers(&scene).unwrap();
        let view = view(&generator.config, &scene);
        let local = view.local(&glam::Mat4::IDENTITY).unwrap();

        assert!(drawn(&depth) > 1000);
        for y in 0..256 {
            for x in 0..256 {
                let depth = depth.read([x, y]) as f64;
                if depth < 1.0 {
                    let point: DVec3 = view.ray(&local, x, y).at(depth);
                    assert!(point.z < 1e-3 && point.length() < 9.001, "{point}");
                }
            }
        }
    }

    #[test]
    fn test_min_feature_size_finds_thin_walls() {
        let wall = from_fn(Bounds::new([-10.0; 3], [10.0; 3]), |p| {
            (p[0] - 0.123).abs() - 0.02
        });
        let count = |wall: &dyn ImplicitSurface| {
            let scene = Scene::new().with_implicit(wall, None);
            drawn(&generator().render_buffers(&scene).unwrap().1)
        };
        let (coarse, fine) = (count(&wall), count(&wall.with_min_feature_size(0.04)));
        assert!(fine > 5000 && coarse < fine * 9 / 10, "{coarse}, {fine}");
    }

    #[test]
    fn test_infinite_bounds_are_an_error() {
        let surface = from_fn(Bounds::new([f32::NEG_INFINITY; 3], [1.0; 3]), |_| -1.0);
        let result = generator().render(&Scene::new().with_implicit(&surface, None));
        assert!(matches!(result, Err(Error::ThumbnailError(_))));
    }

    #[test]
    fn test_flattened_surface_draws_nothing() {
        let sphere = Sphere {
            radius: 10.0,
            slope: None,
        };
        let flat = Transform([1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
        let scene = Scene::new().with_implicit(&sphere, Some(&flat));
        assert_eq!(drawn(&generator().render_buffers(&scene).unwrap().1), 0);
    }
}

#[cfg(test)]
mod lattice_tests {
    use pretty_assertions::assert_eq;
    use threemf2::model::domain::beamlattice::{BallMode, CapMode};

    use super::*;
    use crate::BeamLatticeSurface;
    use crate::implicit::ImplicitSurface;
    use crate::test_util::{
        Polyhedron, add_grid, add_mesh, build_model, build_placed, distortion, grid_mesh,
        root_model,
    };
    use threemf2::model::builder::MeshBuilder;

    fn generator() -> ThumbnailGenerator {
        ThumbnailGenerator::new(ThumbnailConfig::default().with_camera_angles(-125.0, 25.0))
    }

    fn drawn(depth: &Buffer2d<f32>) -> usize {
        depth.raw().iter().filter(|d| **d < 1.0).count()
    }

    /// A model that builds one mesh.
    fn single_mesh(build: impl FnOnce(&mut MeshBuilder)) -> Model {
        let mut model = root_model();
        let object = add_mesh(&mut model, build);
        build_model(model, &[object])
    }

    /// Lattices need no triangles, and stretching stretches the beams with them.
    #[test]
    fn test_lattice_of_a_model_with_a_distorting_transform() {
        let mut model = root_model();
        let lattice = add_mesh(&mut model, |mesh| add_grid(mesh, 3, 1.5));
        let model = build_placed(model, lattice, Some(&distortion()));

        let scene = Scene::from_model(&model).unwrap();
        assert_eq!(scene.lattices.len(), 1);
        let (_, depth) = generator().render_buffers(&scene).unwrap();
        assert!(drawn(&depth) > 5000);

        // Without the known slope, fixed steps have to find the same surface
        struct Slow(BeamLatticeSurface);
        impl ImplicitSurface for Slow {
            fn value(&self, p: [f32; 3]) -> f32 {
                self.0.value(p)
            }
            fn bounds(&self) -> crate::Bounds {
                self.0.bounds()
            }
        }
        let slow = Slow(BeamLatticeSurface::new(&grid_mesh(3, 1.5)).unwrap());
        let mut slow_scene = Scene::new().with_implicit(&slow, Some(&distortion()));
        // For the same camera
        slow_scene.implicits[0].lattice = scene.lattices[0].lattice.clone();
        let (_, slow_depth) = generator().render_buffers(&slow_scene).unwrap();
        let different = depth
            .raw()
            .iter()
            .zip(slow_depth.raw())
            .filter(|(a, b)| (*a - *b).abs() > 1e-4)
            .count();
        assert!(different < drawn(&depth) / 100, "{different} differ");
    }

    #[test]
    fn test_lattice_is_shared_and_colored() {
        let mut model = root_model();
        let lattice = add_mesh(&mut model, |mesh| add_grid(mesh, 2, 1.0));
        let model = build_model(model, &[lattice, lattice]);
        let scene = Scene::from_model(&model).unwrap();
        let [a, b] = &scene.lattices[..] else {
            panic!("two lattices expected");
        };
        assert!(std::sync::Arc::ptr_eq(&a.surface, &b.surface));

        // The default color of lattices is yellow
        let (color, depth) = generator().render_buffers(&scene).unwrap();
        for (color, depth) in color.raw().iter().zip(depth.raw()) {
            if *depth < 1.0 {
                assert_eq!((color.0[0], color.0[2]), (color.0[1], 0));
            }
        }
    }

    /// The camera fits the thickness of the beams, not only their ends.
    #[test]
    fn test_thick_beam_is_not_cropped() {
        let model = single_mesh(|mesh| {
            mesh.add_vertices(&[[0.0; 3], [1.0, 0.0, 0.0]])
                .add_beam_lattice(|lattice| {
                    lattice
                        .radius(8.0)
                        .cap(CapMode::Butt)
                        .ballmode(BallMode::All)
                        .ballradius(9.0)
                        .add_beam(0, 1);
                });
        });
        let scene = Scene::from_model(&model).unwrap();
        let (_, depth) = generator().render_buffers(&scene).unwrap();
        let depth = depth.raw();
        for i in 0..256 {
            for border in [i, 255 * 256 + i, 256 * i, 256 * i + 255] {
                assert_eq!(depth[border], 1.0);
            }
        }
        assert!(depth.iter().filter(|d| **d < 1.0).count() > 10_000);
    }

    #[test]
    fn test_lattice_without_beams_draws_nothing() {
        let model = single_mesh(|mesh| {
            mesh.add_vertices(&[[0.0; 3], [1.0, 0.0, 0.0]])
                .add_beam_lattice(|lattice| {
                    lattice.radius(1.0).minlength(100.0).add_beam(0, 1);
                });
        });
        let scene = Scene::from_model(&model).unwrap();
        assert_eq!(drawn(&generator().render_buffers(&scene).unwrap().1), 0);
    }

    #[test]
    fn test_invalid_vertices_are_errors() {
        let lattice_model = single_mesh(|mesh| {
            mesh.add_vertex(&[0.0; 3]).add_beam_lattice(|lattice| {
                lattice.radius(1.0).add_beam(0, 1);
            });
        });
        let result = generator().generate(&lattice_model);
        assert!(matches!(result, Err(Error::ThumbnailError(_))));

        let mesh_model =
            single_mesh(|mesh| Polyhedron::new(&[[0.0; 3]], &[[0, 0, 1]]).add_to(mesh));
        let result = generator().generate(&mesh_model);
        assert!(matches!(result, Err(Error::ThumbnailError(_))));
    }
}
