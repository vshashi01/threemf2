//! Finding where a ray meets an [`ImplicitSurface`], by stepping along the ray.

use glam::DVec3;

use crate::implicit::{Bounds, ImplicitSurface};
use crate::ray::{Hit, Ray};
use crate::rgba::Rgba;

/// Most fixed steps across the longest side of the box, however small the details are.
pub const MAX_STEPS: u32 = 8192;

/// Shortest step along the ray, as a fraction of the longest side of the box. It keeps the marcher
/// moving when it follows a surface closely.
const MIN_STEP: f64 = 1e-5;

/// How exactly a crossing is located, as a fraction of the longest side of the box.
const TOLERANCE: f64 = 1e-7;

/// Marches rays through one surface.
pub struct Marcher<'s> {
    surface: &'s dyn ImplicitSurface,
    min: DVec3,
    max: DVec3,
    /// Longest side of the box.
    size: f64,
    fixed_step: f64,
    /// How far the ray can advance per unit of the value, for surfaces with a known slope.
    step_per_value: Option<f64>,
}

/// The part of a ray inside the box of a surface.
struct Entry {
    start: f64,
    end: f64,
    /// Outward normal of the face of the box where the ray enters.
    normal: Option<DVec3>,
}

impl<'s> Marcher<'s> {
    /// Returns `None` if the box of the surface is empty.
    pub fn new(surface: &'s dyn ImplicitSurface, steps: u32) -> Option<Self> {
        let bounds: Bounds = surface.bounds();
        if bounds.is_empty() || !bounds.is_finite() {
            return None;
        }

        let min = DVec3::from_array(bounds.min.map(f64::from));
        let max = DVec3::from_array(bounds.max.map(f64::from));
        let size = (max - min).max_element();
        if size == 0.0 {
            return None;
        }

        let mut fixed_step = size / steps.clamp(1, MAX_STEPS) as f64;
        if let Some(feature) = surface.min_feature_size()
            && feature > 0.0
        {
            fixed_step = fixed_step
                .min(feature as f64 * 0.5)
                .max(size / MAX_STEPS as f64);
        }

        let step_per_value = surface
            .max_slope()
            .filter(|slope| slope.is_finite() && *slope > 0.0)
            .map(|slope| 1.0 / slope as f64);

        Some(Self {
            surface,
            min,
            max,
            size,
            fixed_step,
            step_per_value,
        })
    }

    /// Returns the color of the surface at a hit.
    pub fn color(&self, ray: &Ray, depth: f64) -> Option<Rgba> {
        self.surface.color(ray.at(depth).as_vec3().to_array())
    }

    /// Returns the first point before `end` where the ray is inside the surface. Its color is left
    /// out, see [`Self::color`].
    pub fn first_hit(&self, ray: &Ray, end: f64) -> Option<Hit> {
        let entry = self.enter(ray, end)?;
        let value = self.value(ray, entry.start);
        if value < 0.0 {
            // The box cuts through the solid
            return Some(Hit {
                depth: entry.start,
                normal: entry.normal,
                color: None,
            });
        }

        let depth = self.next_change(ray, entry.start, value, entry.end)?;
        Some(Hit {
            depth,
            normal: self.normal(ray.at(depth)),
            color: None,
        })
    }

    /// Calls `visit` with the start and the depth of the end of every stretch of the ray inside the
    /// surface. The last one may have no end before `end`.
    pub fn for_each_span(&self, ray: &Ray, end: f64, mut visit: impl FnMut(Hit, Option<f64>)) {
        let Some(entry) = self.enter(ray, end) else {
            return;
        };
        let mut value = self.value(ray, entry.start);
        let mut start = (value < 0.0).then_some(Hit {
            depth: entry.start,
            normal: entry.normal,
            color: None,
        });
        let mut depth = entry.start;

        while let Some(change) = self.next_change(ray, depth, value, entry.end) {
            start = match start {
                Some(start) => {
                    visit(start, Some(change));
                    None
                }
                None => Some(Hit {
                    depth: change,
                    normal: self.normal(ray.at(change)),
                    color: None,
                }),
            };
            depth = change;
            value = self.value(ray, change);
        }
        if let Some(start) = start {
            // The solid ends at its box, unless the ray stops before
            visit(start, (entry.end < end).then_some(entry.end));
        }
    }

    /// Clips the ray to the box.
    fn enter(&self, ray: &Ray, end: f64) -> Option<Entry> {
        let mut entry = Entry {
            start: 0.0,
            end,
            normal: None,
        };

        for axis in 0..3 {
            let (origin, direction) = (ray.origin[axis], ray.direction[axis]);
            if direction == 0.0 {
                if origin < self.min[axis] || origin > self.max[axis] {
                    return None;
                }
                continue;
            }

            let (near, far, side) = if direction > 0.0 {
                (self.min[axis], self.max[axis], -1.0)
            } else {
                (self.max[axis], self.min[axis], 1.0)
            };
            let near = (near - origin) / direction;
            if near > entry.start {
                entry.start = near;
                let mut normal = DVec3::ZERO;
                normal[axis] = side;
                entry.normal = Some(normal);
            }
            entry.end = entry.end.min((far - origin) / direction);
        }

        (entry.start < entry.end).then_some(entry)
    }

    fn value(&self, ray: &Ray, depth: f64) -> f32 {
        self.surface.value(ray.at(depth).as_vec3().to_array())
    }

    /// Advances from `depth`, where the surface has the given value, until the ray enters or
    /// leaves the solid, and returns the depth just after that.
    fn next_change(&self, ray: &Ray, mut depth: f64, mut value: f32, end: f64) -> Option<f64> {
        let inside = value < 0.0;
        let depth_per_length = ray.direction.length_recip();

        while depth < end {
            let length = match self.step_per_value {
                Some(scale) if !value.is_nan() => {
                    (value.abs() as f64 * scale).max(self.size * MIN_STEP)
                }
                _ => self.fixed_step,
            };
            let next = (depth + length * depth_per_length).min(end);
            let next_value = self.value(ray, next);
            if (next_value < 0.0) != inside {
                return Some(self.bisect(ray, depth, next, inside));
            }
            depth = next;
            value = next_value;
        }

        None
    }

    /// Narrows down a change between two depths. The result is on the far side of it.
    fn bisect(&self, ray: &Ray, mut near: f64, mut far: f64, inside: bool) -> f64 {
        let tolerance = self.size * TOLERANCE * ray.direction.length_recip();
        while far - near > tolerance {
            let middle = 0.5 * (near + far);
            if middle <= near || middle >= far {
                break;
            }
            if (self.value(ray, middle) < 0.0) == inside {
                near = middle;
            } else {
                far = middle;
            }
        }
        far
    }

    /// Returns the normal of the surface at a point on it.
    fn normal(&self, point: DVec3) -> Option<DVec3> {
        let usable = |n: &DVec3| n.is_finite() && *n != DVec3::ZERO;

        self.surface
            .gradient(point.as_vec3().to_array())
            .map(|g| DVec3::from_array(g.map(f64::from)))
            .filter(usable)
            .or_else(|| Some(self.estimate_gradient(point)).filter(usable))
    }

    /// Estimates the gradient from the values around a point. Undefined values are left out.
    fn estimate_gradient(&self, point: DVec3) -> DVec3 {
        // Far from the origin, single precision needs a wider distance between the samples
        let distance = (self.size * 2.5e-4).max(point.abs().max_element() * 1e-5);
        let value = |p: DVec3| self.surface.value(p.as_vec3().to_array()) as f64;
        let center = value(point);

        DVec3::from_array(DVec3::AXES.map(|axis| {
            let before = value(point - axis * distance);
            let after = value(point + axis * distance);
            match (before.is_nan(), after.is_nan()) {
                (false, false) => (after - before) * 0.5,
                (false, true) => center - before,
                (true, false) => after - center,
                (true, true) => 0.0,
            }
        }))
    }
}
