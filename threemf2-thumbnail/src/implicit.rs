use std::sync::Arc;

use crate::rgba::Rgba;

/// An axis-aligned box in the coordinates of an [`ImplicitSurface`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bounds {
    pub min: [f32; 3],
    pub max: [f32; 3],
}

impl Bounds {
    /// Creates a box from its smallest and largest corner.
    pub const fn new(min: [f32; 3], max: [f32; 3]) -> Self {
        Self { min, max }
    }

    /// Returns true if the box contains no point.
    pub fn is_empty(&self) -> bool {
        (0..3).any(|i| self.min[i] > self.max[i])
    }

    /// Returns true if all coordinates are finite numbers.
    pub(crate) fn is_finite(&self) -> bool {
        self.min.iter().chain(&self.max).all(|e| e.is_finite())
    }
}

/// A solid described by a function: every point where the function is negative is inside.
///
/// Only [`value`](Self::value) and [`bounds`](Self::bounds) are required. The renderer calls the
/// functions from several threads at once.
///
/// The solid ends at its bounds. Where they cut through it, the cut is drawn as a flat face.
pub trait ImplicitSurface: Send + Sync {
    /// Negative inside, positive outside, NaN where undefined. Undefined points are outside.
    fn value(&self, p: [f32; 3]) -> f32;

    /// Box to search, in the surface's own coordinates.
    fn bounds(&self) -> Bounds;

    /// Exact gradient, if known. Otherwise estimated from [`value`](Self::value).
    fn gradient(&self, _p: [f32; 3]) -> Option<[f32; 3]> {
        None
    }

    /// Most the value can change per unit of distance, if known. It is 1 for a true distance.
    ///
    /// The renderer then takes steps as long as the value allows, instead of fixed ones. A number
    /// that is too small makes it miss parts of the surface.
    fn max_slope(&self) -> Option<f32> {
        None
    }

    /// Smallest detail worth finding, if known. Shortens the fixed steps, up to a limit.
    fn min_feature_size(&self) -> Option<f32> {
        None
    }

    /// Color at a point on the surface, if it has its own there.
    ///
    /// The color given when the surface is added to a [`Scene`](crate::Scene) takes precedence.
    fn color(&self, _p: [f32; 3]) -> Option<Rgba> {
        None
    }
}

macro_rules! forward_implicit_surface {
    ($($pointer:ty),*) => {
        $(impl<T: ImplicitSurface + ?Sized> ImplicitSurface for $pointer {
            fn value(&self, p: [f32; 3]) -> f32 {
                (**self).value(p)
            }

            fn bounds(&self) -> Bounds {
                (**self).bounds()
            }

            fn gradient(&self, p: [f32; 3]) -> Option<[f32; 3]> {
                (**self).gradient(p)
            }

            fn max_slope(&self) -> Option<f32> {
                (**self).max_slope()
            }

            fn min_feature_size(&self) -> Option<f32> {
                (**self).min_feature_size()
            }

            fn color(&self, p: [f32; 3]) -> Option<Rgba> {
                (**self).color(p)
            }
        })*
    };
}

forward_implicit_surface!(&T, Box<T>, Arc<T>);

/// An [`ImplicitSurface`] made from a function with [`from_fn`].
#[derive(Debug, Clone, Copy)]
pub struct FromFn<F> {
    bounds: Bounds,
    function: F,
    max_slope: Option<f32>,
    min_feature_size: Option<f32>,
}

impl<F> FromFn<F> {
    /// Sets the most the function can change per unit of distance, see
    /// [`ImplicitSurface::max_slope`].
    pub fn with_max_slope(mut self, slope: f32) -> Self {
        self.max_slope = Some(slope);
        self
    }

    /// Sets the smallest detail worth finding, see [`ImplicitSurface::min_feature_size`].
    pub fn with_min_feature_size(mut self, size: f32) -> Self {
        self.min_feature_size = Some(size);
        self
    }
}

/// Creates an [`ImplicitSurface`] from a function that is negative inside the solid.
pub fn from_fn<F>(bounds: Bounds, function: F) -> FromFn<F>
where
    F: Fn([f32; 3]) -> f32 + Send + Sync,
{
    FromFn {
        bounds,
        function,
        max_slope: None,
        min_feature_size: None,
    }
}

impl<F> ImplicitSurface for FromFn<F>
where
    F: Fn([f32; 3]) -> f32 + Send + Sync,
{
    fn value(&self, p: [f32; 3]) -> f32 {
        (self.function)(p)
    }

    fn bounds(&self) -> Bounds {
        self.bounds
    }

    fn max_slope(&self) -> Option<f32> {
        self.max_slope
    }

    fn min_feature_size(&self) -> Option<f32> {
        self.min_feature_size
    }
}
