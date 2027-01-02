//! The plane of the section view.

use glam::{Vec3, Vec4};

use crate::bounds::SceneBounds;
use crate::camera::Camera;

/// A plane that cuts off a part of the scene.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Section {
    /// Points to the side that is cut off.
    pub normal: [f32; 3],
    /// How far the plane is from the center of the scene, along the normal.
    pub distance: f32,
    /// Closes solids with a flat face where they are cut. Without it, their inside is visible in the
    /// [back face color](crate::Settings::back_face_color).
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
    pub(crate) fn uniform(&self, camera: &Camera) -> Vec4 {
        let length = Vec3::from(self.normal).length();
        if !(length.is_normal() && self.distance.is_finite()) {
            return Vec4::ZERO;
        }
        let normal = Vec3::from(self.normal) / length;
        normal.extend(self.distance + camera.precision())
    }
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
}
