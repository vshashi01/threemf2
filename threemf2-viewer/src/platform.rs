use glam::{Vec2, Vec3, Vec4};

/// A build platform: the space that a printer can fill, with its floor on the XY plane through the origin.
///
/// All sizes are in units of the file.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Platform {
    pub shape: PlatformShape,
    pub height: f32,
    pub origin: PlatformOrigin,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PlatformShape {
    Cuboid {
        width: f32,
        depth: f32,
    },
    /// The upright edges are round. The radius is at most half of the shorter side.
    RoundedCuboid {
        width: f32,
        depth: f32,
        corner_radius: f32,
    },
    Cylinder {
        diameter: f32,
    },
}

/// Where the origin of the file is on the floor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlatformOrigin {
    /// Where the smallest X and Y are. For a cylinder, this is the corner of the square around it.
    Corner,
    Center,
}

impl Platform {
    /// Returns the platform with all sizes multiplied by a factor, to convert them to another unit.
    pub fn scaled(self, factor: f32) -> Self {
        let shape = match self.shape {
            PlatformShape::Cuboid { width, depth } => PlatformShape::Cuboid {
                width: width * factor,
                depth: depth * factor,
            },
            PlatformShape::RoundedCuboid {
                width,
                depth,
                corner_radius,
            } => PlatformShape::RoundedCuboid {
                width: width * factor,
                depth: depth * factor,
                corner_radius: corner_radius * factor,
            },
            PlatformShape::Cylinder { diameter } => PlatformShape::Cylinder {
                diameter: diameter * factor,
            },
        };
        Self {
            shape,
            height: self.height * factor,
            ..self
        }
    }

    /// Returns whether all sizes are positive numbers. Other platforms are not drawn.
    pub fn is_valid(&self) -> bool {
        let (size, radius) = self.outline();
        [size.x, size.y, self.height]
            .iter()
            .all(|size| size.is_normal() && *size > 0.0)
            && radius >= 0.0
    }

    /// Returns the size of the floor and the radius of its corners. A cylinder is a square with round corners
    /// that meet each other.
    fn outline(&self) -> (Vec2, f32) {
        match self.shape {
            PlatformShape::Cuboid { width, depth } => (Vec2::new(width, depth), 0.0),
            PlatformShape::RoundedCuboid {
                width,
                depth,
                corner_radius,
            } => {
                let size = Vec2::new(width, depth);
                // Unlike with `min`, a radius that is not a number stays one
                let largest = 0.5 * size.min_element();
                let radius = if corner_radius > largest {
                    largest
                } else {
                    corner_radius
                };
                (size, radius)
            }
            PlatformShape::Cylinder { diameter } => (Vec2::splat(diameter), 0.5 * diameter),
        }
    }

    /// Returns the smallest and largest corner in the coordinates of the file.
    pub fn bounds(&self) -> (Vec3, Vec3) {
        let (size, _) = self.outline();
        let min = match self.origin {
            PlatformOrigin::Corner => Vec2::ZERO,
            PlatformOrigin::Center => -0.5 * size,
        };
        (min.extend(0.0), (min + size).extend(self.height))
    }

    /// Returns the center of the floor with the height, and half of its size with the radius of its corners.
    pub(crate) fn uniform(&self, origin: Vec3) -> [Vec4; 2] {
        let (size, radius) = self.outline();
        let (min, _) = self.bounds();
        let center = origin + min + 0.5 * size.extend(0.0);
        [
            center.extend(self.height),
            Vec4::new(0.5 * size.x, 0.5 * size.y, radius, 0.0),
        ]
    }
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;

    fn platform(shape: PlatformShape) -> Platform {
        Platform {
            shape,
            height: 300.0,
            origin: PlatformOrigin::Corner,
        }
    }

    #[test]
    fn test_bounds_and_units() {
        let cuboid = platform(PlatformShape::Cuboid {
            width: 250.0,
            depth: 200.0,
        });
        let bounds = |platform: Platform| {
            let (min, max) = platform.bounds();
            (min.to_array(), max.to_array())
        };
        assert_eq!(bounds(cuboid), ([0.0; 3], [250.0, 200.0, 300.0]));
        let centered = Platform {
            origin: PlatformOrigin::Center,
            ..cuboid
        };
        assert_eq!(
            bounds(centered.scaled(0.1)),
            ([-12.5, -10.0, 0.0], [12.5, 10.0, 30.0])
        );
        let cylinder = platform(PlatformShape::Cylinder { diameter: 100.0 });
        assert_eq!(bounds(cylinder), ([0.0; 3], [100.0, 100.0, 300.0]));
        assert_eq!(cylinder.outline().1, 50.0);
    }

    #[test]
    fn test_wrong_sizes() {
        let rounded = |width, corner_radius| {
            platform(PlatformShape::RoundedCuboid {
                width,
                depth: 200.0,
                corner_radius,
            })
        };
        assert!(rounded(250.0, 0.0).is_valid());
        // Too large for the sides
        assert!(rounded(250.0, 1000.0).is_valid());
        assert_eq!(rounded(250.0, 1000.0).outline().1, 100.0);
        assert!(!rounded(250.0, -1.0).is_valid());
        assert!(!rounded(250.0, f32::NAN).is_valid());
        for width in [0.0, -5.0, f32::NAN, f32::INFINITY] {
            assert!(!rounded(width, 5.0).is_valid());
            assert!(!platform(PlatformShape::Cylinder { diameter: width }).is_valid());
        }
    }
}
