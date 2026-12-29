//! Drawing with one ray per pixel into the buffers the rasterizer uses.

use std::sync::Mutex;

use glam::{DMat3, DMat4, DVec3, DVec4, Mat4};

use crate::euc::buffer::Buffer2d;
use crate::euc::texture::Texture;
use crate::implicit::Bounds;
use crate::lighting::Lighting;
use crate::rgba::Rgba;

/// Images with fewer pixels to draw are not worth starting threads for.
const MIN_PARALLEL_PIXELS: usize = 1024;

/// The camera, as the rays see it.
///
/// Positions along a ray are given as the depth the depth buffer stores. The camera is
/// orthographic, so the depth changes linearly along a ray, in any coordinate system.
#[derive(Debug, Clone)]
pub struct View {
    clip_from_world: DMat4,
    world_from_clip: DMat4,
    lighting: Lighting,
    size: [usize; 2],
}

/// The coordinate system of an object, as seen by the [`View`].
#[derive(Debug, Clone)]
pub struct LocalView {
    local_from_clip: DMat4,
    normal_to_world: DMat3,
}

/// A ray in the coordinates of an object. The parameter is the depth.
#[derive(Debug, Clone, Copy)]
pub struct Ray {
    pub origin: DVec3,
    pub direction: DVec3,
}

/// A point where a ray meets a surface.
#[derive(Debug, Clone, Copy)]
pub struct Hit {
    pub depth: f64,
    /// Normal of the surface, not normalized. `None` if the surface has none there, which draws it
    /// facing the camera.
    pub normal: Option<DVec3>,
    /// Color of the surface, if it has its own there.
    pub color: Option<Rgba>,
}

/// The pixels an object can cover, with the ends excluded.
#[derive(Debug, Clone, Copy)]
pub struct ScreenRect {
    pub min: [usize; 2],
    pub max: [usize; 2],
}

impl Ray {
    pub fn at(&self, depth: f64) -> DVec3 {
        self.origin + self.direction * depth
    }
}

impl ScreenRect {
    pub const EMPTY: Self = Self {
        min: [0; 2],
        max: [0; 2],
    };

    pub fn contains(&self, x: usize, y: usize) -> bool {
        (self.min[0]..self.max[0]).contains(&x) && (self.min[1]..self.max[1]).contains(&y)
    }

    pub fn is_empty(&self) -> bool {
        self.min[0] >= self.max[0] || self.min[1] >= self.max[1]
    }
}

impl View {
    pub fn new(view_projection: &Mat4, lighting: Lighting, size: [usize; 2]) -> Self {
        let clip_from_world = view_projection.as_dmat4();
        Self {
            clip_from_world,
            world_from_clip: clip_from_world.inverse(),
            lighting,
            size,
        }
    }

    /// Returns the coordinate system of an object, or `None` if its transform flattens it, which
    /// leaves nothing solid to draw.
    pub fn local(&self, transform: &Mat4) -> Option<LocalView> {
        let world_from_local = transform.as_dmat4();
        let local_from_world = world_from_local.inverse();
        if world_from_local.determinant() == 0.0 || !local_from_world.is_finite() {
            return None;
        }

        Some(LocalView {
            local_from_clip: local_from_world * self.world_from_clip,
            normal_to_world: DMat3::from_mat4(local_from_world).transpose(),
        })
    }

    /// Returns the pixels that a box in the coordinates of an object can cover.
    pub fn screen_rect(&self, transform: &Mat4, bounds: &Bounds) -> ScreenRect {
        if bounds.is_empty() {
            return ScreenRect::EMPTY;
        }

        let clip_from_local = self.clip_from_world * transform.as_dmat4();
        let mut rect_min = [f64::INFINITY; 2];
        let mut rect_max = [f64::NEG_INFINITY; 2];
        for corner in 0..8 {
            let [x, y, z] = std::array::from_fn(|i| {
                let side = if corner >> i & 1 == 0 {
                    bounds.min
                } else {
                    bounds.max
                };
                side[i] as f64
            });
            let clip = clip_from_local.transform_point3(DVec3::new(x, y, z));
            for i in 0..2 {
                let pixel = (clip[i] + 1.0) * 0.5 * self.size[i] as f64;
                rect_min[i] = rect_min[i].min(pixel);
                rect_max[i] = rect_max[i].max(pixel);
            }
        }

        // One pixel of margin on each side covers the rounding
        let clamp = |value: f64, i: usize| (value.max(0.0) as usize).min(self.size[i]);
        ScreenRect {
            min: std::array::from_fn(|i| clamp(rect_min[i] - 1.0, i)),
            max: std::array::from_fn(|i| clamp(rect_max[i] + 2.0, i)),
        }
    }

    /// Returns the point of the pixel that the rasterizer samples, its corner.
    fn clip_position(&self, x: usize, y: usize) -> DVec4 {
        DVec4::new(
            2.0 * x as f64 / self.size[0] as f64 - 1.0,
            2.0 * y as f64 / self.size[1] as f64 - 1.0,
            0.0,
            1.0,
        )
    }

    /// Returns the ray through a pixel in the coordinates of an object.
    pub fn ray(&self, local: &LocalView, x: usize, y: usize) -> Ray {
        Ray {
            origin: (local.local_from_clip * self.clip_position(x, y)).truncate(),
            direction: local.local_from_clip.z_axis.truncate(),
        }
    }

    /// Returns the area in pixels that a triangle covers. `normal` is the cross product of two of
    /// its edges, in the coordinates of the object.
    pub fn pixel_area(&self, local: &LocalView, normal: DVec3) -> f32 {
        let across = local.local_from_clip.x_axis.truncate() * (2.0 / self.size[0] as f64);
        let up = local.local_from_clip.y_axis.truncate() * (2.0 / self.size[1] as f64);
        let direction = local.local_from_clip.z_axis.truncate();
        let pixel = across.cross(up).dot(direction).abs();
        (0.5 * normal.dot(direction).abs() / pixel) as f32
    }

    /// Traces a ray through every pixel of `rect` and draws the hits that are nearer than what is
    /// already in the buffers.
    ///
    /// `trace` gets the pixel and the depth to stop at, and returns a hit with its normal in world
    /// space. Hits without a color get the base color.
    pub fn draw(
        &self,
        rect: ScreenRect,
        base_color: Rgba,
        color_buffer: &mut Buffer2d<Rgba>,
        depth_buffer: &mut Buffer2d<f32>,
        trace: impl Fn(usize, usize, f64) -> Option<Hit> + Sync,
    ) {
        if rect.is_empty() {
            return;
        }

        let [width, _] = self.size;
        let columns = rect.min[0]..rect.max[0];
        let row_count = rect.max[1] - rect.min[1];

        let draw_row = |y: usize, colors: &mut [Rgba], depths: &mut [f32]| {
            for x in columns.clone() {
                let Some(hit) = trace(x, y, depths[x] as f64) else {
                    continue;
                };
                let depth = hit.depth as f32;
                if depth < depths[x] {
                    depths[x] = depth;
                    colors[x] = self.shade(hit.color.unwrap_or(base_color), x, y, &hit);
                }
            }
        };

        let rows = color_buffer
            .raw_mut()
            .chunks_mut(width)
            .zip(depth_buffer.raw_mut().chunks_mut(width))
            .enumerate()
            .skip(rect.min[1])
            .take(row_count);

        let threads = std::thread::available_parallelism().map_or(1, |n| n.get());
        if threads == 1 || columns.len() * row_count < MIN_PARALLEL_PIXELS {
            rows.for_each(|(y, (colors, depths))| draw_row(y, colors, depths));
            return;
        }

        let rows = Mutex::new(rows);
        std::thread::scope(|scope| {
            for _ in 0..threads.min(row_count) {
                scope.spawn(|| {
                    loop {
                        // The lock is released before the row is drawn
                        let row = rows.lock().unwrap().next();
                        let Some((y, (colors, depths))) = row else {
                            break;
                        };
                        draw_row(y, colors, depths);
                    }
                });
            }
        });
    }

    fn shade(&self, color: Rgba, x: usize, y: usize, hit: &Hit) -> Rgba {
        let clip = self.clip_position(x, y).with_z(hit.depth);
        let world_pos = (self.world_from_clip * clip).truncate();
        let to_camera = -self.world_from_clip.z_axis.truncate();
        let normal = hit
            .normal
            .and_then(|n| n.try_normalize())
            .unwrap_or_else(|| to_camera.normalize());
        self.lighting
            .shade(color, world_pos.as_vec3(), normal.as_vec3())
    }
}

impl LocalView {
    /// Converts a normal of the object to world space. The result is not normalized.
    pub fn normal_to_world(&self, normal: DVec3) -> DVec3 {
        self.normal_to_world * normal
    }

    /// Converts the normal of a hit to world space.
    pub fn hit_to_world(&self, hit: Hit) -> Hit {
        Hit {
            normal: hit.normal.map(|n| self.normal_to_world(n)),
            ..hit
        }
    }
}
