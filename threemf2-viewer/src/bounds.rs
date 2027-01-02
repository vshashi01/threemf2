//! How large a scene is, seen from any side.

use glam::{Mat3, Mat4, Vec3};
use threemf2_thumbnail::parts::Aabb;

use crate::Error;
use crate::transfer::transfer_struct;

/// The angles that a scene is seen from at first.
pub(crate) const DEFAULT_VIEW: [f32; 2] = [120.0, 30.0];

/// The views that [`Camera::fit`](crate::Camera::fit) shows in exactly the right size: the default one, front, back, left,
/// right, top and bottom.
const EXACT_VIEWS: [[f32; 2]; 7] = [
    DEFAULT_VIEW,
    [90.0, 0.0],
    [270.0, 0.0],
    [0.0, 0.0],
    [180.0, 0.0],
    [90.0, 90.0],
    [90.0, -90.0],
];

/// The size of a scene, relative to its center.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SceneBounds {
    center: Vec3,
    half_size: Vec3,
    /// The box along the axes of the camera for each of the [`EXACT_VIEWS`].
    views: [(Vec3, Vec3); EXACT_VIEWS.len()],
}

impl SceneBounds {
    /// Returns the bounds of a box, given by its center and half of its size.
    pub(crate) fn around_box(center: Vec3, half_size: Vec3) -> Self {
        let views = EXACT_VIEWS.map(|[yaw, pitch]| {
            let reach =
                Vec3::from_array(view_axes(yaw, pitch).map(|axis| axis.abs().dot(half_size)));
            (-reach, reach)
        });
        Self {
            center,
            half_size,
            views,
        }
    }

    /// Measures a scene. `along` returns the box around everything after a transform.
    pub(crate) fn measure(along: impl Fn(&Mat4) -> Result<Aabb, Error>) -> Result<Self, Error> {
        let bounds = along(&Mat4::IDENTITY)?;
        if !bounds.min.cmple(bounds.max).all() {
            return Err(Error::Empty);
        }
        let center = 0.5 * (bounds.min + bounds.max);

        let mut views = [(Vec3::ZERO, Vec3::ZERO); EXACT_VIEWS.len()];
        for (view, [yaw, pitch]) in views.iter_mut().zip(EXACT_VIEWS) {
            let [x, y, z] = view_axes(yaw, pitch);
            let turn = Mat4::from_mat3(Mat3::from_cols(x, y, z).transpose());
            let bounds = along(&(turn * Mat4::from_translation(-center)))?;
            *view = (bounds.min, bounds.max);
        }
        Ok(Self {
            center,
            half_size: 0.5 * (bounds.max - bounds.min),
            views,
        })
    }

    /// Returns where the center of the scene is in the coordinates of the file.
    pub fn center(&self) -> Vec3 {
        self.center
    }

    /// Returns half of the size of the scene along the axes.
    pub fn half_size(&self) -> Vec3 {
        self.half_size
    }

    /// Returns the radius of a ball around the scene.
    pub(crate) fn radius(&self) -> f32 {
        self.half_size.length().max(f32::MIN_POSITIVE * 1e6)
    }

    /// Returns the smallest and largest corner of a box around the scene along the axes of a camera.
    pub(crate) fn along(&self, yaw: f32, pitch: f32, axes: [Vec3; 3]) -> (Vec3, Vec3) {
        if let Some(i) = EXACT_VIEWS.iter().position(|view| *view == [yaw, pitch]) {
            return self.views[i];
        }
        let reach = Vec3::from_array(axes.map(|axis| axis.abs().dot(self.half_size)));
        (-reach, reach)
    }
}

transfer_struct!(SceneBounds {
    center,
    half_size,
    views,
});

/// The exact box around something in a scene, relative to the center of the scene.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SceneBox {
    /// The node of the tree that it belongs to.
    pub node: usize,
    pub min: Vec3,
    pub max: Vec3,
}
transfer_struct!(SceneBox { node, min, max });

/// Returns the directions to the right of the image, to its top and to the camera.
pub(crate) fn view_axes(yaw: f32, pitch: f32) -> [Vec3; 3] {
    let (yaw_sin, yaw_cos) = yaw.to_radians().sin_cos();
    let (pitch_sin, pitch_cos) = pitch.to_radians().sin_cos();
    let right = Vec3::new(yaw_sin, -yaw_cos, 0.0);
    let back = Vec3::new(-yaw_cos * pitch_cos, -yaw_sin * pitch_cos, pitch_sin);
    [right, back.cross(right), back]
}
