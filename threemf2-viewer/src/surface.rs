use glam::Mat4;

/// A solid described by a function that runs on the GPU, the counterpart of
/// [`ImplicitSurface`](threemf2_thumbnail::ImplicitSurface).
///
/// The viewer finds the surface by stepping along the ray of every pixel, like the thumbnails do, and
/// never turns it into a mesh. As the GPU cannot run Rust code, the function is written in WGSL:
///
/// ```wgsl
/// // Negative inside, positive outside. Use a large positive number where it is undefined, not NaN
/// fn surface_value(p: vec3f) -> f32 { return length(p) - 1.0; }
/// ```
///
/// The code can have more functions and constants. Their names must differ from those of the
/// shaders of this crate, so it is best to start them with `surface_` too.
#[derive(Debug, Clone, PartialEq)]
pub struct ShaderSurface {
    pub(crate) wgsl: String,
    pub(crate) min: [f32; 3],
    pub(crate) max: [f32; 3],
    pub(crate) max_slope: Option<f32>,
    pub(crate) min_feature_size: Option<f32>,
    pub(crate) has_gradient: bool,
    pub(crate) has_color: bool,
    pub(crate) color: Option<[u8; 3]>,
    pub(crate) transform: Mat4,
}

impl ShaderSurface {
    /// Creates a surface from the WGSL code of its function and the box to search, in the
    /// coordinates of the surface. The solid ends at the box, with flat faces.
    pub fn new(wgsl: impl Into<String>, min: [f32; 3], max: [f32; 3]) -> Self {
        Self {
            wgsl: wgsl.into(),
            min,
            max,
            max_slope: None,
            min_feature_size: None,
            has_gradient: false,
            has_color: false,
            color: None,
            transform: Mat4::IDENTITY,
        }
    }

    /// Sets the most the value can change per unit of distance, which is 1 for a true distance.
    ///
    /// The steps are then as long as the value allows, instead of fixed ones. A number that is too
    /// small makes the viewer miss parts of the surface.
    pub fn with_max_slope(mut self, slope: f32) -> Self {
        self.max_slope = Some(slope);
        self
    }

    /// Sets the smallest detail worth finding. Shortens the fixed steps, up to a limit.
    pub fn with_min_feature_size(mut self, size: f32) -> Self {
        self.min_feature_size = Some(size);
        self
    }

    /// Uses the function `surface_gradient(p: vec3f) -> vec3f` of the code. Without it, the gradient is
    /// estimated from the values.
    pub fn with_gradient(mut self) -> Self {
        self.has_gradient = true;
        self
    }

    /// Uses the function `surface_color(p: vec3f) -> vec3f` of the code, which returns sRGB from
    /// 0 to 1.
    pub fn with_color_function(mut self) -> Self {
        self.has_color = true;
        self
    }

    /// Draws the whole surface in one color, which takes precedence over a color function.
    pub fn with_color(mut self, r: u8, g: u8, b: u8) -> Self {
        self.color = Some([r, g, b]);
        self
    }

    /// Places the surface in the scene.
    pub fn with_transform(mut self, transform: Mat4) -> Self {
        self.transform = transform;
        self
    }
}
