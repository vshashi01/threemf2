use glam::{Mat4, Vec3};

use crate::bbox::BoundingBox;

/// Distance of the camera from the point it looks at.
const CAMERA_DISTANCE: f32 = 10.0;

/// How far to the right the light is, as a fraction of its distance.
const LIGHT_OFFSET: f32 = 0.025;

#[derive(Debug, Clone, Copy)]
pub struct OrthographicCamera {
    target: Vec3,
    yaw: f32,
    pitch: f32,
    aspect_ratio: f32,
    view_width: f32,
    view_height: f32,
    near: f32,
    far: f32,
    up: Vec3,
    zoom_factor: f32,
}

impl OrthographicCamera {
    pub fn new() -> Self {
        Self {
            target: Vec3::ZERO,
            yaw: 0.0,
            pitch: 0.0,
            aspect_ratio: 1.0,
            view_width: 2.0,
            view_height: 2.0,
            near: -1000.0,
            far: 1000.0,
            up: Vec3::Z,
            zoom_factor: 1.0, //the limit should be (0.1, 2.0)
        }
    }

    /// Turns the camera around the Z axis, and lifts it by the pitch to look down.
    pub fn with_angles(mut self, yaw_deg: f32, pitch_deg: f32) -> Self {
        self.yaw = yaw_deg.to_radians();
        self.pitch = pitch_deg.clamp(-89.99, 89.99).to_radians();
        self
    }

    pub fn with_aspect_ratio(mut self, aspect: f32) -> Self {
        self.aspect_ratio = aspect;
        self
    }

    pub fn with_zoom_factor(mut self, factor: f32) -> Self {
        self.zoom_factor = factor;
        self
    }

    /// Returns the matrix that turns the world so that x points to the right of the image, y to its
    /// top and z to the camera.
    pub fn rotation(&self) -> Mat4 {
        glam::camera::rh::view::look_at_mat4(Vec3::ZERO, self.view_direction(), self.up)
    }

    /// Centers the image on a box and shows all of it, with the padding on every side as a fraction of
    /// the size. The box is turned like [`Self::rotation`].
    pub fn fit(&mut self, bounds: &BoundingBox, padding: f32) {
        let size = bounds.delta();
        self.target = self
            .rotation()
            .transpose()
            .transform_point3(bounds.center());

        let padded = size * ((1.0 + 2.0 * padding) / self.zoom_factor);
        self.view_height = padded.y.max(padded.x / self.aspect_ratio);
        if self.view_height <= 0.0 {
            // A line seen from its end, or a point
            self.view_height = size.z.max(1.0);
        }
        self.view_width = self.view_height * self.aspect_ratio;

        let depth = size.length() + 1.0;
        // The planes are measured from the camera, the bounds from its target
        self.far = CAMERA_DISTANCE + depth;
        self.near = CAMERA_DISTANCE - depth;
    }

    /// Returns the matrix from world to clip space, where y points down like the rows of the image.
    pub fn view_projection_matrix(&self) -> Mat4 {
        let pos = self.position();
        let view = glam::camera::rh::view::look_at_mat4(pos, self.target, self.up);
        let proj = glam::camera::rh::proj::directx::orthographic(
            -self.view_width * 0.5,
            self.view_width * 0.5,
            self.view_height * 0.5,
            -self.view_height * 0.5,
            self.near,
            self.far,
        );
        proj * view
    }

    fn position(&self) -> Vec3 {
        self.target - self.view_direction() * CAMERA_DISTANCE
    }

    /// Returns the direction in which the camera looks.
    pub fn view_direction(&self) -> Vec3 {
        Vec3::new(
            self.yaw.cos() * self.pitch.cos(),
            self.yaw.sin() * self.pitch.cos(),
            -self.pitch.sin(),
        )
        .normalize()
    }

    /// Returns the direction of the light, which comes from behind the camera and slightly from
    /// the right.
    pub fn light_direction(&self) -> Vec3 {
        let forward = self.view_direction();
        let right = forward.cross(self.up).normalize();
        (forward - right * LIGHT_OFFSET).normalize()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_camera_basic() {
        let camera = OrthographicCamera::new()
            .with_angles(45.0, 30.0)
            .with_aspect_ratio(1.0);
        let mvp = camera.view_projection_matrix();
        assert!(mvp.is_finite());
    }
}
