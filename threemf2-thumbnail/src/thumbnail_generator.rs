use threemf2::model::domain::mesh::Mesh;
use threemf2::model::domain::model::Model;
use threemf2::package::Error;
use threemf2::package::domain::thumbnail_handle::{ImageFormat, ThumbnailHandle};

use crate::bbox::BoundingBox;
use crate::beam_lattice_pipeline::{BeamVertexIn, ColoredBeamLattice};
use crate::camera::OrthographicCamera;
use crate::euc::buffer::Buffer2d;
use crate::euc::pipeline::Pipeline;
use crate::lighting::Lighting;
use crate::mesh_pipeline::{ColoredMesh, VertexIn, WireframeMesh};
use crate::rgba::Rgba;
use crate::scene::{Scene, vertex_position};

use image::ImageEncoder;
use image::codecs::png::PngEncoder;

const DEFAULT_WIDTH: u32 = 256;
const DEFAULT_HEIGHT: u32 = 256;
const DEFAULT_PADDING: f32 = 0.001; // 1% padding

/// Configuration for thumbnail generation
#[derive(Debug, Clone, Copy)]
pub struct ThumbnailConfig {
    /// Width of the thumbnail in pixels
    pub width: u32,
    /// Height of the thumbnail in pixels
    pub height: u32,
    /// Padding around the model as a fraction of the model size (0.0 to 0.1)
    pub padding: f32,
    /// Zoom factor to modify the size of the model in the thumbnaul (0.1 to 2.0)
    pub zoom_factor: f32,
    /// Background color as RGBA
    pub background_color: Rgba,
    /// Mesh color as Rgba
    pub mesh_color: Rgba,
    /// Wireframe color as Rgba
    pub wireframe_color: Rgba,
    /// Beam Lattice color as Rgba
    pub beam_lattice_color: Rgba,
    /// Camera yaw angle in degrees (about the Z axis)
    pub yaw_angle: f32,
    /// Camera patch angle in degrees (about the XY plane)
    pub pitch_angle: f32,
    /// Aspect ratio of the camera
    pub aspect_ratio: f32,
    /// Draws the wireframe of the mesh
    pub enable_wireframe: bool,
    /// Draws the surface of the mesh
    pub enable_surface: bool,
}

impl Default for ThumbnailConfig {
    fn default() -> Self {
        Self {
            width: DEFAULT_WIDTH,
            height: DEFAULT_HEIGHT,
            padding: DEFAULT_PADDING,
            zoom_factor: 1.0,
            background_color: Rgba([255, 0, 0, 255]), // Red
            mesh_color: Rgba([100, 149, 237, 255]),   // Cornflower blue
            wireframe_color: Rgba([0, 0, 0, 255]),    //black
            beam_lattice_color: Rgba([255, 255, 0, 255]), //yellow
            yaw_angle: 0.0,
            pitch_angle: 0.0,
            aspect_ratio: 1.0,
            enable_wireframe: false,
            enable_surface: true,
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

    /// Sets the camera angles
    pub fn with_camera_angles(mut self, yaw_deg: f32, pitch_deg: f32) -> Self {
        self.yaw_angle = yaw_deg;
        self.pitch_angle = pitch_deg;
        self
    }

    /// Sets the aspect ratio of the thumbnail
    pub fn with_aspect_ratio(mut self, ratio: f32) -> Self {
        self.aspect_ratio = ratio;
        self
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

    /// Generates a thumbnail from a 3MF model
    ///
    /// This is a shortcut for [`Scene::from_model`] followed by [`Self::render`].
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

        Ok(ThumbnailHandle {
            data: self.encode_png(color_buffer.raw())?,
            format: ImageFormat::Png,
        })
    }

    /// Renders a scene into a color and a depth buffer.
    fn render_buffers(&self, scene: &Scene) -> Result<(Buffer2d<Rgba>, Buffer2d<f32>), Error> {
        if scene.is_empty() {
            return Err(Error::ThumbnailError(
                "Model contains no renderable geometry".to_string(),
            ));
        }

        let width = self.config.width as usize;
        let height = self.config.height as usize;
        let mut color_buffer = Buffer2d::fill([width, height], self.config.background_color);
        let mut depth_buffer = Buffer2d::fill([width, height], 1.0);

        let bounding_box = self.calculate_bounding_box(scene);
        if bounding_box.is_empty() {
            // Nothing is left to look at, for example only meshes without vertices
            return Ok((color_buffer, depth_buffer));
        }

        // Setup camera with auto-fit
        let mut camera = OrthographicCamera::looking_at(bounding_box.center())
            .with_angles(self.config.yaw_angle, self.config.pitch_angle)
            .with_zoom_factor(self.config.zoom_factor)
            .with_aspect_ratio(self.config.aspect_ratio);
        camera.fit_to_bounds(bounding_box.delta(), self.config.padding);
        let camera_matrix = camera.view_projection_matrix();

        let light_data = camera.get_directional_light_data(&bounding_box, 10.0, 0.5);
        let lighting = Lighting {
            light_dir: light_data.light_dir,
            camera_pos: camera.position(),
        };

        for entry in &scene.meshes {
            let mesh = entry.mesh;
            let triangle_vertices = triangle_vertices(mesh)?;

            if self.config.enable_surface {
                ColoredMesh {
                    mesh_color: entry.color.unwrap_or(self.config.mesh_color),
                    model: entry.transform,
                    view_proj: camera_matrix,
                    normal_matrix: glam::Mat3::from_mat4(entry.transform.inverse().transpose()),
                    light_view_proj: light_data.light_view_proj,
                    lighting,
                }
                .render(&triangle_vertices, &mut color_buffer, &mut depth_buffer);
            }

            if self.config.enable_wireframe {
                WireframeMesh {
                    wireframe_color: self.config.wireframe_color,
                    view_proj: camera_matrix,
                    model: entry.transform,
                }
                .render(&triangle_vertices, &mut color_buffer, &mut depth_buffer);
            }

            if let Some(bl) = &mesh.beamlattice {
                let mut bl_vertices = Vec::with_capacity(bl.beams.beam.len() * 2);
                for beam in &bl.beams.beam {
                    for index in [beam.v1, beam.v2] {
                        let pos = vertex_position(mesh, index)?;
                        bl_vertices.push(BeamVertexIn { pos });
                    }
                }

                ColoredBeamLattice {
                    transform: entry.transform,
                    view_proj: camera_matrix,
                    color: self.config.beam_lattice_color,
                }
                .render(&bl_vertices, &mut color_buffer, &mut depth_buffer);
            }
        }

        Ok((color_buffer, depth_buffer))
    }

    /// Calculates the bounding box of everything in the scene
    fn calculate_bounding_box(&self, scene: &Scene) -> BoundingBox {
        let mut total_bbox = BoundingBox::default();

        for entry in &scene.meshes {
            for vertex in &entry.mesh.vertices.vertex {
                let pos = glam::Vec3::new(
                    vertex.x.value() as f32,
                    vertex.y.value() as f32,
                    vertex.z.value() as f32,
                );
                total_bbox.expand_to_include(&entry.transform.transform_point3(pos));
            }
        }

        total_bbox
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

/// Returns the corners of all triangles of the mesh, with the normals of the triangles.
fn triangle_vertices(mesh: &Mesh) -> Result<Vec<VertexIn>, Error> {
    let mut vertices = Vec::with_capacity(mesh.triangles.triangle.len() * 3);

    for triangle in &mesh.triangles.triangle {
        let p0 = vertex_position(mesh, triangle.v1)?;
        let p1 = vertex_position(mesh, triangle.v2)?;
        let p2 = vertex_position(mesh, triangle.v3)?;

        //all threemf Mesh is expected to have CCW winding order (Right hand rule)
        let normal = (p1 - p0).cross(p2 - p0).normalize();

        vertices.extend([p0, p1, p2].map(|pos| VertexIn { pos, normal }));
    }

    Ok(vertices)
}

impl Default for ThumbnailGenerator {
    fn default() -> Self {
        Self::new(ThumbnailConfig::default())
    }
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;
    use threemf2::model::domain::model::ThreemfExtensions;

    use super::*;
    use threemf2::model::domain::build::Build;
    use threemf2::model::domain::resources::Resources;
    use threemf2::model::domain::types::UuidResource;
    use threemf2::package::ThreemfPackage;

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
        let bbox = generator.calculate_bounding_box(&scene);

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
            .with_zoom(2.0)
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
            .with_camera_angles(-135.0, 30.0);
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

    #[test]
    fn test_empty_model_error() {
        let model = Model {
            lang: None,
            unit: None,
            metadata: vec![],
            resources: Resources {
                object: vec![],
                basematerials: vec![],
                slicestack: vec![],
                colorgroup: vec![],
                compositematerials: vec![],
                texture2dgroup: vec![],
                multiproperties: vec![],
                texture2d: vec![],
                disp2dgroup: vec![],
                toolpathresource: Default::default(),
                normvectorgroup: vec![],
                displacement2d: vec![],
                any_extensions: Default::default(),
            },
            build: Build {
                uuid: None,
                toolpathid: Default::default(),
                item: vec![],
                any_extensions: Default::default(),
            },
            requiredextensions: ThreemfExtensions::default(),
            recommendedextensions: ThreemfExtensions::default(),
            any_extensions: Default::default(),
        };

        let generator = ThumbnailGenerator::default();
        let result = generator.generate(&model);

        assert!(result.is_err());
        assert!(matches!(result, Err(Error::ThumbnailError(_))));
    }
}
