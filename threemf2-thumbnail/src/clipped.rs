use crate::implicit::{Bounds, ImplicitSurface};
use crate::rgba::Rgba;

/// An [`ImplicitSurface`] cut by another one. The cut faces are solid, and have the color of the
/// surface that cuts them.
#[derive(Debug, Clone, Copy)]
pub struct Clipped<S, C> {
    surface: S,
    clip: C,
    keep: Keep,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Keep {
    Inside,
    Outside,
}

impl<S: ImplicitSurface, C: ImplicitSurface> Clipped<S, C> {
    /// Keeps the parts of `surface` that are inside `clip`.
    pub fn inside(surface: S, clip: C) -> Self {
        Self {
            surface,
            clip,
            keep: Keep::Inside,
        }
    }

    /// Keeps the parts of `surface` that are outside `clip`.
    pub fn outside(surface: S, clip: C) -> Self {
        Self {
            surface,
            clip,
            keep: Keep::Outside,
        }
    }

    /// Returns the value of the clip, negative where the surface is kept.
    fn clip_value(&self, p: [f32; 3]) -> f32 {
        let value = self.clip.value(p);
        match self.keep {
            Keep::Inside => value,
            // Undefined points are outside of the clip
            Keep::Outside if value.is_nan() => f32::NEG_INFINITY,
            Keep::Outside => -value,
        }
    }
}

impl<S: ImplicitSurface, C: ImplicitSurface> ImplicitSurface for Clipped<S, C> {
    fn value(&self, p: [f32; 3]) -> f32 {
        let value = self.surface.value(p);
        if value > 0.0 || value.is_nan() {
            // Already outside, however the clip cuts. This saves looking at the clip for most
            // points, and the value is still a safe distance to advance
            return value;
        }

        let clip = self.clip_value(p);
        if clip.is_nan() { clip } else { value.max(clip) }
    }

    fn bounds(&self) -> Bounds {
        let bounds = self.surface.bounds();
        match self.keep {
            Keep::Inside => {
                let clip = self.clip.bounds();
                Bounds::new(
                    std::array::from_fn(|i| bounds.min[i].max(clip.min[i])),
                    std::array::from_fn(|i| bounds.max[i].min(clip.max[i])),
                )
            }
            Keep::Outside => bounds,
        }
    }

    fn gradient(&self, p: [f32; 3]) -> Option<[f32; 3]> {
        if self.clip_value(p) > self.surface.value(p) {
            let gradient = self.clip.gradient(p)?;
            Some(match self.keep {
                Keep::Inside => gradient,
                Keep::Outside => gradient.map(|e| -e),
            })
        } else {
            self.surface.gradient(p)
        }
    }

    fn max_slope(&self) -> Option<f32> {
        Some(self.surface.max_slope()?.max(self.clip.max_slope()?))
    }

    fn color(&self, p: [f32; 3]) -> Option<Rgba> {
        if self.clip_value(p) > self.surface.value(p) {
            self.clip.color(p)
        } else {
            self.surface.color(p)
        }
    }

    fn min_feature_size(&self) -> Option<f32> {
        match (
            self.surface.min_feature_size(),
            self.clip.min_feature_size(),
        ) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        }
    }
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;
    use threemf2::model::builder::{BeamLatticeBuilder, MeshBuilder, ObjectId};
    use threemf2::model::domain::beamlattice::ClippingMode;
    use threemf2::model::domain::model::Model;
    use threemf2::model::domain::transform::Transform;
    use threemf2::package::Error;

    use super::*;
    use crate::implicit::from_fn;
    use crate::rgba::Rgba;
    use crate::scene::to_mat4;
    use crate::test_util::{
        Polyhedron, add_grid, add_mesh, build_placed, check_depth, cuboid, distortion, grid_mesh,
        inverted, joined, root_model, sphere, winds_around,
    };
    use crate::{BeamLatticeSurface, MeshDistance, Scene, ThumbnailConfig, ThumbnailGenerator};

    fn config() -> ThumbnailConfig {
        ThumbnailConfig::default()
            .with_dimensions(128, 128)
            .with_camera_angles(-125.0, 25.0)
    }

    /// A model that builds a lattice, object 2, after `clip` was added as object 1.
    fn lattice_model(
        clip: impl FnOnce(&mut MeshBuilder),
        transform: Option<&Transform>,
        configure: impl FnOnce(&mut BeamLatticeBuilder),
    ) -> Model {
        let mut model = root_model();
        add_mesh(&mut model, clip);
        let lattice = add_mesh(&mut model, |mesh| {
            add_grid(mesh, 3, 2.5);
            mesh.add_beam_lattice(configure);
        });
        build_placed(model, lattice, transform)
    }

    /// A lattice, object 2, that is clipped by object 1.
    fn clipped_model(
        clip: &Polyhedron,
        mode: ClippingMode,
        transform: Option<&Transform>,
    ) -> Model {
        lattice_model(
            |mesh| clip.add_to(mesh),
            transform,
            |lattice| {
                lattice.clippingmode(mode).clippingmesh(ObjectId(1));
            },
        )
    }

    fn check(clip: Polyhedron) {
        let lattice = BeamLatticeSurface::new(&grid_mesh(3, 2.5)).unwrap();
        for mode in [ClippingMode::Inside, ClippingMode::Outside] {
            for transform in [None, Some(distortion())] {
                let model = clipped_model(&clip, mode.clone(), transform.as_ref());
                let scene = Scene::from_model(&model).unwrap();
                let (color, depth) = ThumbnailGenerator::new(config())
                    .render_buffers(&scene)
                    .unwrap();
                let hits = check_depth(
                    &config(),
                    &scene,
                    &to_mat4(transform.as_ref()),
                    &depth,
                    |p| {
                        lattice.value(p.as_vec3().to_array()) < 0.0
                            && winds_around(&clip, p) == (mode == ClippingMode::Inside)
                    },
                );
                assert!(hits > 30, "{hits}");

                // Every face is lit, so the normals of the cut faces point out of the solid
                let black = Rgba([0, 0, 0, 255]);
                assert!(!color.raw().contains(&black));
            }
        }
    }

    #[test]
    fn test_lattice_clipped_by_a_sphere() {
        check(sphere([10.0; 3], 11.0, 8));
    }

    #[test]
    fn test_lattice_clipped_by_a_mesh_with_a_cavity() {
        check(joined(&[
            cuboid([-1.0; 3], [18.0; 3]),
            inverted(sphere([9.0; 3], 8.0, 6)),
        ]));
    }

    #[test]
    fn test_lattice_clipped_by_overlapping_shells() {
        check(joined(&[
            cuboid([-1.0; 3], [12.0; 3]),
            cuboid([8.0; 3], [21.0; 3]),
        ]));
    }

    /// With `inside`, the camera fits what is left; the clipping mesh itself is not drawn.
    #[test]
    fn test_camera_fits_what_is_left() {
        let bounds = |mode| {
            let model = clipped_model(&cuboid([-50.0; 3], [5.0; 3]), mode, None);
            let scene = Scene::from_model(&model).unwrap();
            assert_eq!(scene.meshes.len(), 1);
            scene.lattices[0].surface.bounds()
        };
        assert_eq!(
            bounds(ClippingMode::Inside),
            Bounds::new([-2.5; 3], [5.0; 3])
        );
        assert_eq!(
            bounds(ClippingMode::Outside),
            Bounds::new([-2.5; 3], [22.5; 3])
        );
    }

    #[test]
    fn test_lattice_clipped_away() {
        for (clip, mode) in [
            (cuboid([50.0; 3], [60.0; 3]), ClippingMode::Inside),
            (cuboid([-50.0; 3], [60.0; 3]), ClippingMode::Outside),
        ] {
            let model = clipped_model(&clip, mode, None);
            let scene = Scene::from_model(&model).unwrap();
            let (_, depth) = ThumbnailGenerator::new(config())
                .render_buffers(&scene)
                .unwrap();
            assert!(depth.raw().iter().all(|d| *d == 1.0));
        }
    }

    #[test]
    fn test_clipping_mode_none_ignores_the_mesh() {
        // Not even a missing one is an error
        let model = lattice_model(
            |_| {},
            None,
            |lattice| {
                lattice
                    .clippingmode(ClippingMode::None)
                    .clippingmesh(ObjectId(9));
            },
        );
        let scene = Scene::from_model(&model).unwrap();
        assert_eq!(
            scene.lattices[0].surface.bounds(),
            Bounds::new([-2.5; 3], [22.5; 3])
        );
    }

    #[test]
    fn test_invalid_clipping_meshes_are_errors() {
        let refer_to = |id: Option<u32>| {
            let clip = cuboid([-1.0; 3], [5.0; 3]);
            let model = lattice_model(
                |mesh| clip.add_to(mesh),
                None,
                |lattice| {
                    lattice.clippingmode(ClippingMode::Inside);
                    if let Some(id) = id {
                        lattice.clippingmesh(ObjectId(id));
                    }
                },
            );
            Scene::from_model(&model).unwrap_err().to_string()
        };
        assert!(refer_to(None).contains("has no clipping mesh"));
        assert!(refer_to(Some(2)).contains("its own object"));
        assert!(refer_to(Some(9)).contains("not found"));

        let with_lattice = lattice_model(
            |mesh| add_grid(mesh, 2, 1.0),
            None,
            |lattice| {
                lattice
                    .clippingmode(ClippingMode::Inside)
                    .clippingmesh(ObjectId(1));
            },
        );
        let error = Scene::from_model(&with_lattice).unwrap_err();
        assert!(matches!(&error, Error::ThumbnailError(m) if m.contains("a beam lattice itself")));
    }

    /// Clipping works with any two surfaces.
    #[test]
    fn test_clip_functions() {
        let bounds = Bounds::new([-2.0; 3], [2.0; 3]);
        let ball = from_fn(bounds, |[x, y, z]| (x * x + y * y + z * z).sqrt() - 1.0);
        let half = from_fn(bounds, |[x, ..]| if x > 1.5 { f32::NAN } else { x });
        let inside = Clipped::inside(&ball, &half);
        let outside = Clipped::outside(&ball, &half);

        assert_eq!(inside.value([-0.25, 0.0, 0.0]), -0.25);
        assert_eq!(inside.value([0.25, 0.0, 0.0]), 0.25);
        assert_eq!(outside.value([-0.25, 0.0, 0.0]), 0.25);
        assert_eq!(outside.value([0.25, 0.0, 0.0]), -0.25);
        assert_eq!(inside.max_slope(), None);

        // An undefined clip does not count as inside
        let all = from_fn(bounds, |_| -1.0);
        assert!(
            Clipped::inside(&all, &half)
                .value([1.75, 0.0, 0.0])
                .is_nan()
        );
        assert_eq!(Clipped::outside(&all, &half).value([1.75, 0.0, 0.0]), -1.0);

        let mesh = MeshDistance::new(&cuboid([0.0; 3], [2.0; 3]).mesh()).unwrap();
        assert_eq!(Clipped::outside(&mesh, &mesh).max_slope(), Some(1.0));
    }
}
