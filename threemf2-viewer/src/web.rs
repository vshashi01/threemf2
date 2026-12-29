//! The viewer as a JavaScript class, see `web/main.js` for a page that uses it.

use std::io::Cursor;

use glam::Vec2;
use threemf2::package::ThreemfPackage;
use threemf2_thumbnail::Scene;
use wasm_bindgen::prelude::*;
use web_sys::HtmlCanvasElement;

use crate::{
    Camera, Error, ObjectInfo, Renderer, SceneData, Settings, ShaderSurface, list_objects,
    request_device,
};

/// Shows 3MF files in a canvas. Nothing is drawn until `render` is called.
#[wasm_bindgen]
pub struct Viewer {
    canvas: HtmlCanvasElement,
    surface: wgpu::Surface<'static>,
    configuration: wgpu::SurfaceConfiguration,
    renderer: Renderer,
    camera: Option<Camera>,
    /// The file that is shown, unless it is a surface.
    package: Option<ThreemfPackage>,
    objects: Vec<ObjectInfo>,
    perspective: bool,
    settings: Settings,
}

impl From<Error> for JsValue {
    fn from(error: Error) -> Self {
        JsError::new(&error.to_string()).into()
    }
}

#[wasm_bindgen(start)]
fn start() {
    std::panic::set_hook(Box::new(|info| {
        web_sys::console::error_1(&info.to_string().into());
    }));
}

#[wasm_bindgen]
impl Viewer {
    /// Creates a viewer for a canvas. Fails if the browser has no WebGPU.
    pub async fn create(canvas: HtmlCanvasElement) -> Result<Viewer, JsValue> {
        let no_gpu = |error: &dyn std::fmt::Display| Error::NoGpu(error.to_string());
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let surface = instance
            .create_surface(wgpu::SurfaceTarget::Canvas(canvas.clone()))
            .map_err(|error| no_gpu(&error))?;
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: Some(&surface),
                ..Default::default()
            })
            .await
            .map_err(|error| no_gpu(&error))?;
        let (device, queue) = request_device(&adapter).await?;

        let (width, height) = (canvas.width().max(1), canvas.height().max(1));
        let mut configuration = surface
            .get_default_config(&adapter, width, height)
            .ok_or_else(|| no_gpu(&"the canvas cannot be used"))?;
        configuration.format = configuration.format.remove_srgb_suffix();
        surface.configure(&device, &configuration);

        Ok(Self {
            canvas,
            surface,
            renderer: Renderer::new(device, queue, configuration.format),
            configuration,
            camera: None,
            package: None,
            objects: Vec::new(),
            perspective: false,
            settings: Settings::default(),
        })
    }

    /// Loads a 3MF file and shows its build, see `showBuild`.
    ///
    /// If only the build cannot be shown, this fails but `objects` and `showObject` still work.
    pub async fn load(&mut self, file: Vec<u8>) -> Result<(), JsValue> {
        self.package = None;
        self.objects.clear();
        self.camera = None;
        let package =
            ThreemfPackage::from_reader(Cursor::new(file), true).map_err(Error::Package)?;
        self.objects = list_objects(&package);
        self.package = Some(package);
        self.show_build().await
    }

    /// Shows the final result: everything in the build, placed, clipped and with boolean operations done.
    #[wasm_bindgen(js_name = showBuild)]
    pub async fn show_build(&mut self) -> Result<(), JsValue> {
        let package = self.package.as_ref().ok_or(Error::Empty)?;
        let scene = Scene::from_package(package).map_err(Error::Package)?;
        let data = SceneData::new(&scene, &[])?;
        drop(scene);
        self.show(&data).await
    }

    /// Returns a description of every object in the file, also of those that are not in the build.
    pub fn objects(&self) -> Vec<String> {
        self.objects.iter().map(ToString::to_string).collect()
    }

    /// Shows the data of an object as it is stored: in its own coordinates, without clipping and with all
    /// parts of boolean shapes. `index` is its position in `objects`.
    #[wasm_bindgen(js_name = showObject)]
    pub async fn show_object(&mut self, index: usize) -> Result<(), JsValue> {
        let package = self.package.as_ref().ok_or(Error::Empty)?;
        let object = self.objects.get(index).ok_or(Error::Empty)?;
        let scene = object.scene(package)?;
        let data = SceneData::new(&scene, &[])?;
        drop(scene);
        self.show(&data).await
    }

    /// Shows an implicit surface given by WGSL code with a function
    /// `surface_value(p: vec3f) -> f32`, which is negative inside the solid.
    ///
    /// `min` and `max` are the corners of the box to search. `maxSlope` is the most the value can change
    /// per unit of distance, if known.
    #[wasm_bindgen(js_name = loadSurface)]
    pub async fn load_surface(
        &mut self,
        wgsl: String,
        min: Vec<f32>,
        max: Vec<f32>,
        max_slope: Option<f32>,
    ) -> Result<(), JsValue> {
        let corner = |corner: Vec<f32>| <[f32; 3]>::try_from(corner);
        let (Ok(min), Ok(max)) = (corner(min), corner(max)) else {
            return Err(Error::InvalidBounds.into());
        };
        let mut surface = ShaderSurface::new(wgsl, min, max);
        if let Some(slope) = max_slope {
            surface = surface.with_max_slope(slope);
        }
        let data = SceneData::new(&Scene::new(), &[surface])?;
        self.package = None;
        self.objects.clear();
        self.camera = None;
        self.show(&data).await
    }

    /// Draws the scene in the size of the canvas.
    pub fn render(&mut self) {
        let Some(camera) = &self.camera else {
            return;
        };
        let size = [self.canvas.width(), self.canvas.height()];
        if size.contains(&0) {
            return;
        }
        let configured = [self.configuration.width, self.configuration.height];
        if size != configured {
            [self.configuration.width, self.configuration.height] = size;
            self.configure();
        }

        use wgpu::CurrentSurfaceTexture::{Lost, Outdated, Suboptimal, Success};
        let texture = match self.surface.get_current_texture() {
            Success(texture) | Suboptimal(texture) => texture,
            Outdated | Lost => {
                self.configure();
                return;
            }
            _ => return,
        };
        let view = texture.texture.create_view(&Default::default());
        self.renderer.render(&view, size, camera, &self.settings);
        self.renderer.queue().present(texture);
    }

    /// Returns a promise for when the GPU is done with everything drawn so far.
    pub fn finished(&self) -> js_sys::Promise {
        js_sys::Promise::new(&mut |resolve, _| {
            self.renderer.queue().on_submitted_work_done(move || {
                // There is nothing to do if the page is gone
                let _ = resolve.call0(&JsValue::UNDEFINED);
            });
        })
    }

    /// Turns the camera around the scene, by angles in degrees.
    pub fn orbit(&mut self, yaw: f32, pitch: f32) {
        if let Some(camera) = &mut self.camera {
            camera.orbit(yaw, pitch);
        }
    }

    /// Moves the scene in the image, by fractions of the height of the canvas.
    pub fn pan(&mut self, right: f32, up: f32) {
        if let Some(camera) = &mut self.camera {
            camera.pan(right, up);
        }
    }

    /// Makes everything larger by a factor. The given point stays where it is: (0, 0) is the middle of
    /// the canvas, and 1 its height.
    pub fn zoom(&mut self, factor: f32, x: f32, y: f32) {
        if let Some(camera) = &mut self.camera {
            camera.zoom(factor, Vec2::new(x, y));
        }
    }

    /// Shows the whole scene from the given angles in degrees. A yaw of 90 is the front view, and a
    /// positive pitch looks down.
    #[wasm_bindgen(js_name = setView)]
    pub fn set_view(&mut self, yaw: f32, pitch: f32) {
        let aspect_ratio = self.aspect_ratio();
        if let Some(camera) = &mut self.camera {
            camera.set_angles(yaw, pitch);
            camera.fit(aspect_ratio);
        }
    }

    /// Shows the whole scene from the current angles.
    pub fn fit(&mut self) {
        let aspect_ratio = self.aspect_ratio();
        if let Some(camera) = &mut self.camera {
            camera.fit(aspect_ratio);
        }
    }

    #[wasm_bindgen(js_name = setPerspective)]
    pub fn set_perspective(&mut self, enable: bool) {
        self.perspective = enable;
        if let Some(camera) = &mut self.camera {
            camera.set_perspective(enable);
        }
    }

    #[wasm_bindgen(js_name = setWireframe)]
    pub fn set_wireframe(&mut self, enable: bool) {
        self.settings.wireframe = enable;
    }

    #[wasm_bindgen(js_name = setSurface)]
    pub fn set_surface(&mut self, enable: bool) {
        self.settings.surface = enable;
    }

    #[wasm_bindgen(js_name = setModelColors)]
    pub fn set_model_colors(&mut self, enable: bool) {
        self.settings.model_colors = enable;
    }

    /// Sets how much edges are smoothed, from 1 for not at all to 4.
    #[wasm_bindgen(js_name = setSmoothing)]
    pub fn set_smoothing(&mut self, smoothing: u32) {
        self.settings.smoothing = smoothing;
    }

    #[wasm_bindgen(js_name = setBackground)]
    pub fn set_background(&mut self, r: u8, g: u8, b: u8) {
        self.settings.background_color = [r, g, b];
    }
}

impl Viewer {
    /// Shows a scene from the angles of the last one, if there is one.
    async fn show(&mut self, data: &SceneData) -> Result<(), JsValue> {
        self.renderer.set_scene(data).await?;
        let mut camera = Camera::new(data);
        if let Some(last) = &self.camera {
            let [yaw, pitch] = last.angles();
            camera.set_angles(yaw, pitch);
        }
        camera.set_perspective(self.perspective);
        camera.fit(self.aspect_ratio());
        self.camera = Some(camera);
        Ok(())
    }

    fn configure(&self) {
        self.surface
            .configure(self.renderer.device(), &self.configuration);
    }

    fn aspect_ratio(&self) -> f32 {
        self.canvas.width().max(1) as f32 / self.canvas.height().max(1) as f32
    }
}
