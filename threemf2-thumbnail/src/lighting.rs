use glam::Vec3;

use crate::rgba::Rgba;

/// How strong highlights are. Flat faces that reflect the light to the camera are highlighted as a
/// whole, and should still show their color.
const HIGHLIGHT: f32 = 0.3;

/// The light and the viewer, shared by everything that draws a lit surface, so that all kinds of
/// surfaces look the same.
#[derive(Debug, Clone, Copy)]
pub struct Lighting {
    /// Direction of the light in world space.
    pub light_dir: Vec3,
    /// Direction in which the camera looks in world space. It is the same everywhere, as the
    /// camera is orthographic.
    pub view_dir: Vec3,
}

impl Lighting {
    /// Returns the lit color of a point on a surface (Phong). The normal is in world
    /// space, points out of the surface and does not have to be normalized.
    pub fn shade(&self, color: Rgba, world_normal: Vec3) -> Rgba {
        // ---- Lighting vectors (world space)
        let n = world_normal.normalize();
        let l = (-self.light_dir).normalize();
        let v = (-self.view_dir).normalize();

        // ---- Phong (simple, thumbnail-friendly)
        let ambient = 0.15;
        let diffuse = n.dot(l).max(0.0);
        let specular = if diffuse > 0.0 {
            let r = (-l).reflect(n);
            HIGHLIGHT * r.dot(v).max(0.0).powf(32.0)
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
