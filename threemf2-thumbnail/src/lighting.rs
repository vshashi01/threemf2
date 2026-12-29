use glam::Vec3;

use crate::rgba::Rgba;

/// The light and the viewer, shared by everything that draws a lit surface, so that all kinds of
/// surfaces look the same.
#[derive(Debug, Clone, Copy)]
pub struct Lighting {
    /// Direction of the light in world space.
    pub light_dir: Vec3,
    /// Position of the camera in world space.
    pub camera_pos: Vec3,
}

impl Lighting {
    /// Returns the lit color of a point on a surface (Phong). Position and normal are in world
    /// space; the normal points out of the surface and does not have to be normalized.
    pub fn shade(&self, color: Rgba, world_pos: Vec3, world_normal: Vec3) -> Rgba {
        // ---- Lighting vectors (world space)
        let n = world_normal.normalize();
        let l = (-self.light_dir).normalize();
        let v = (self.camera_pos - world_pos).normalize();

        // ---- Phong (simple, thumbnail-friendly)
        let ambient = 0.15;
        let diffuse = n.dot(l).max(0.0);
        let specular = if diffuse > 0.0 {
            let r = (-l).reflect(n);
            r.dot(v).max(0.0).powf(32.0)
        } else {
            0.0
        };
        let light = ambient + diffuse + specular;

        // ---- Final color
        let c = color.0;
        Rgba([
            (c[0] as f32 * light).clamp(0.0, 255.0) as u8,
            (c[1] as f32 * light).clamp(0.0, 255.0) as u8,
            (c[2] as f32 * light).clamp(0.0, 255.0) as u8,
            255,
        ])
    }
}
