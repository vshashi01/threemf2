//! Boolean shapes, drawn by combining the stretches of a ray that are inside their parts.

use std::sync::Arc;

use glam::{DVec3, Mat4};
use threemf2::model::domain::boolean::BooleanOperation;

use crate::bbox::BoundingBox;
#[cfg(feature = "scene-parts")]
use crate::height_map::Displacement;
use crate::implicit::ImplicitSurface;
use crate::march::Marcher;
use crate::materials::MeshPaint;
use crate::ray::{Hit, LocalView, ScreenRect, View};
use crate::rgba::Rgba;
use crate::scene::Lattice;
use crate::triangles::{Crossing, TriangleTree};

/// Stretches that are shorter than this, in depth, are the rounding of faces that touch exactly.
/// The whole scene is about half a unit deep.
const MIN_LENGTH: f64 = 1e-6;

/// A boolean shape, with its parts as given.
#[derive(Clone)]
pub struct BooleanSolid {
    pub base: Base,
    /// Places the base in the shape.
    pub base_transform: Mat4,
    pub operation: BooleanOperation,
    pub operands: Vec<Operand>,
}

/// What the operation is applied to.
#[derive(Clone)]
pub enum Base {
    Mesh {
        triangles: Arc<TriangleTree>,
        paint: Option<Arc<MeshPaint>>,
        lattice: Option<Lattice>,
        /// How the surface is displaced, which the triangles leave out.
        #[cfg(feature = "scene-parts")]
        displacement: Option<Arc<Displacement>>,
    },
    Boolean(Arc<BooleanSolid>),
}

#[derive(Clone)]
pub struct Operand {
    pub triangles: Arc<TriangleTree>,
    pub paint: Option<Arc<MeshPaint>>,
    /// Places the operand in the shape.
    pub transform: Mat4,
}

impl BooleanSolid {
    /// Returns how many boolean shapes are nested in this one, itself included.
    pub fn depth(&self) -> usize {
        match &self.base {
            Base::Mesh { .. } => 1,
            Base::Boolean(solid) => 1 + solid.depth(),
        }
    }

    /// Returns a box that contains the shape, placed with `transform`.
    pub fn bounding_box(&self, transform: &Mat4) -> BoundingBox {
        let base_transform = *transform * self.base_transform;
        let mut bounds = match &self.base {
            Base::Mesh {
                triangles, lattice, ..
            } => {
                let mut bounds = mesh_bounds(triangles, &base_transform);
                if let Some(lattice) = lattice {
                    bounds.expand_to_include_bounds(&lattice.surface.bounds(), &base_transform);
                }
                bounds
            }
            Base::Boolean(solid) => solid.bounding_box(&base_transform),
        };

        let operands = self
            .operands
            .iter()
            .map(|operand| mesh_bounds(&operand.triangles, &(*transform * operand.transform)));
        match self.operation {
            BooleanOperation::Union => operands.for_each(|operand| bounds.unite(&operand)),
            BooleanOperation::Difference => {}
            BooleanOperation::Intersection => operands.for_each(|operand| {
                bounds.min = bounds.min.max(operand.min);
                bounds.max = bounds.max.min(operand.max);
            }),
        }

        if bounds.is_empty() {
            BoundingBox::default()
        } else {
            bounds
        }
    }
}

fn mesh_bounds(triangles: &TriangleTree, transform: &Mat4) -> BoundingBox {
    let mut bounds = BoundingBox::default();
    for corner in triangles.triangles().iter().flatten() {
        bounds.expand_to_include(&transform.transform_point3(*corner));
    }
    bounds
}

/// A stretch of a ray inside a solid.
#[derive(Clone, Copy)]
struct Span<'t> {
    start: Boundary<'t>,
    end: Boundary<'t>,
}

/// An end of a [`Span`], with the normal of the surface there, in world space and pointing out of
/// the solid.
#[derive(Clone, Copy)]
struct Boundary<'t> {
    depth: f64,
    normal: Option<DVec3>,
    /// The part that the surface belongs to.
    part: Option<Part<'t>>,
}

/// A part of a boolean shape, to find the color of its surface.
#[derive(Clone, Copy)]
enum Part<'t> {
    Triangle(&'t MeshTracer<'t>, usize),
    Lattice(&'t LatticeTracer<'t>),
}

impl Boundary<'_> {
    /// The end of a stretch that goes on behind what is already drawn.
    const OPEN: Self = Self {
        depth: f64::INFINITY,
        normal: None,
        part: None,
    };
}

/// A boolean shape as seen by the camera, ready to trace rays through it.
pub struct BooleanTracer<'s> {
    base: BaseTracer<'s>,
    operation: BooleanOperation,
    /// `None` for an operand that its transform flattens, which contains nothing.
    operands: Vec<Option<MeshTracer<'s>>>,
}

enum BaseTracer<'s> {
    Mesh {
        triangles: Option<MeshTracer<'s>>,
        lattice: Option<LatticeTracer<'s>>,
    },
    Boolean(Box<BooleanTracer<'s>>),
}

struct MeshTracer<'s> {
    triangles: &'s TriangleTree,
    paint: Option<&'s MeshPaint>,
    local: LocalView,
    rect: ScreenRect,
}

struct LatticeTracer<'s> {
    marcher: Marcher<'s>,
    local: LocalView,
}

impl<'s> BooleanTracer<'s> {
    pub fn new(solid: &'s BooleanSolid, transform: &Mat4, view: &View, steps: u32) -> Self {
        let base_transform = *transform * solid.base_transform;
        let base = match &solid.base {
            Base::Mesh {
                triangles,
                paint,
                lattice,
                ..
            } => BaseTracer::Mesh {
                triangles: MeshTracer::new(triangles, paint.as_deref(), &base_transform, view),
                lattice: lattice.as_ref().and_then(|lattice| {
                    Some(LatticeTracer {
                        marcher: Marcher::new(&lattice.surface, steps)?,
                        local: view.local(&base_transform)?,
                    })
                }),
            },
            Base::Boolean(solid) => {
                BaseTracer::Boolean(Box::new(Self::new(solid, &base_transform, view, steps)))
            }
        };

        let operands: Vec<_> = solid
            .operands
            .iter()
            .map(|operand| {
                let transform = *transform * operand.transform;
                MeshTracer::new(
                    &operand.triangles,
                    operand.paint.as_deref(),
                    &transform,
                    view,
                )
            })
            .collect();

        Self {
            base,
            operation: solid.operation,
            operands,
        }
    }

    /// Returns the first point before `end` where the ray through the pixel is inside the shape.
    pub fn first_hit(&self, view: &View, x: usize, y: usize, end: f64) -> Option<Hit> {
        let start = self.spans(view, x, y, end).first()?.start;
        Some(Hit {
            depth: start.depth,
            normal: start.normal,
            color: start
                .part
                .and_then(|part| part.color(view, x, y, start.depth)),
        })
    }

    /// Returns the stretches of a ray inside the shape, from front to back.
    fn spans(&self, view: &View, x: usize, y: usize, end: f64) -> Vec<Span<'_>> {
        let mut spans = match &self.base {
            BaseTracer::Mesh { triangles, lattice } => {
                let mut spans = Vec::new();
                if let Some(triangles) = triangles {
                    triangles.add_spans(view, x, y, end, &mut Vec::new(), &mut spans);
                }
                if let Some(lattice) = lattice {
                    lattice.add_spans(view, x, y, end, &mut spans);
                }
                unite(&mut spans);
                spans
            }
            BaseTracer::Boolean(tracer) => tracer.spans(view, x, y, end),
        };

        if spans.is_empty() && self.operation != BooleanOperation::Union {
            return spans;
        }

        let mut crossings = Vec::new();
        match self.operation {
            BooleanOperation::Union => {
                for operand in self.operands.iter().flatten() {
                    operand.add_spans(view, x, y, end, &mut crossings, &mut spans);
                }
                unite(&mut spans);
            }
            BooleanOperation::Difference => {
                let mut removed = Vec::new();
                for operand in self.operands.iter().flatten() {
                    operand.add_spans(view, x, y, end, &mut crossings, &mut removed);
                }
                unite(&mut removed);
                spans = subtract(&spans, &removed);
            }
            BooleanOperation::Intersection => {
                let mut kept = Vec::new();
                for operand in &self.operands {
                    kept.clear();
                    if let Some(operand) = operand {
                        operand.add_spans(view, x, y, end, &mut crossings, &mut kept);
                    }
                    spans = intersect(&spans, &kept);
                    if spans.is_empty() {
                        break;
                    }
                }
            }
        }

        spans.retain(|span| span.end.depth - span.start.depth > MIN_LENGTH);
        spans
    }
}

impl Part<'_> {
    /// Returns the color of the surface where the ray through the pixel meets it.
    fn color(&self, view: &View, x: usize, y: usize, depth: f64) -> Option<Rgba> {
        match self {
            Self::Triangle(tracer, triangle) => {
                let paint = tracer.paint?;
                let point = view.ray(&tracer.local, x, y).at(depth);
                let normal = tracer.triangles.normal(*triangle);
                let pixel_area = view.pixel_area(&tracer.local, normal);
                tracer.triangles.color(paint, *triangle, point, pixel_area)
            }
            Self::Lattice(tracer) => {
                let ray = view.ray(&tracer.local, x, y);
                tracer.marcher.color(&ray, depth)
            }
        }
    }
}

impl<'s> MeshTracer<'s> {
    fn new(
        triangles: &'s TriangleTree,
        paint: Option<&'s MeshPaint>,
        transform: &Mat4,
        view: &View,
    ) -> Option<Self> {
        Some(Self {
            triangles,
            paint,
            local: view.local(transform)?,
            rect: view.screen_rect(transform, &triangles.bounds()),
        })
    }

    /// Adds the stretches of a ray inside the mesh.
    fn add_spans<'t>(
        &'t self,
        view: &View,
        x: usize,
        y: usize,
        end: f64,
        crossings: &mut Vec<Crossing>,
        spans: &mut Vec<Span<'t>>,
    ) {
        if !self.rect.contains(x, y) {
            return;
        }

        crossings.clear();
        let ray = view.ray(&self.local, x, y);
        self.triangles.crossings(&ray, end, crossings);
        // At the same depth, going in comes first, so that touching shells join
        crossings
            .sort_unstable_by(|a, b| a.depth.total_cmp(&b.depth).then(b.winding.cmp(&a.winding)));

        let boundary = |crossing: &Crossing| Boundary {
            depth: crossing.depth,
            normal: Some(
                self.local
                    .normal_to_world(self.triangles.normal(crossing.triangle)),
            ),
            part: Some(Part::Triangle(self, crossing.triangle)),
        };
        let mut winding = 0;
        let mut start = None;
        for crossing in crossings.iter() {
            winding += crossing.winding;
            match start {
                None if winding > 0 => start = Some(boundary(crossing)),
                Some(open) if winding <= 0 => {
                    spans.push(Span {
                        start: open,
                        end: boundary(crossing),
                    });
                    start = None;
                }
                _ => {}
            }
        }
        if let Some(start) = start {
            spans.push(Span {
                start,
                end: Boundary::OPEN,
            });
        }
    }
}

impl LatticeTracer<'_> {
    /// Adds the stretches of a ray inside the lattice.
    fn add_spans<'t>(
        &'t self,
        view: &View,
        x: usize,
        y: usize,
        end: f64,
        spans: &mut Vec<Span<'t>>,
    ) {
        let ray = view.ray(&self.local, x, y);
        self.marcher.for_each_span(&ray, end, |start, end| {
            let start = self.local.hit_to_world(start);
            spans.push(Span {
                start: Boundary {
                    depth: start.depth,
                    normal: start.normal,
                    part: Some(Part::Lattice(self)),
                },
                // Only the base has a lattice, and the normals where the base ends are not used
                end: end.map_or(Boundary::OPEN, |depth| Boundary {
                    depth,
                    normal: None,
                    part: None,
                }),
            });
        });
    }
}

/// Sorts the stretches and joins those that overlap.
fn unite(spans: &mut Vec<Span>) {
    spans.sort_unstable_by(|a, b| a.start.depth.total_cmp(&b.start.depth));
    spans.dedup_by(|next, last| {
        let overlap = next.start.depth <= last.end.depth;
        if overlap && next.end.depth > last.end.depth {
            last.end = next.end;
        }
        overlap
    });
}

/// Returns what is left of the stretches without the removed ones. Both are sorted and do not
/// overlap themselves.
fn subtract<'t>(spans: &[Span<'t>], removed: &[Span<'t>]) -> Vec<Span<'t>> {
    // The surface left by a removed solid is its own, seen from the inside
    let flipped = |boundary: Boundary<'t>| Boundary {
        normal: boundary.normal.map(|n| -n),
        ..boundary
    };

    let mut result = Vec::new();
    for span in spans {
        let mut start = span.start;
        for removed in removed {
            if removed.end.depth <= start.depth {
                continue;
            }
            if removed.start.depth >= span.end.depth {
                break;
            }
            if removed.start.depth > start.depth {
                result.push(Span {
                    start,
                    end: flipped(removed.start),
                });
            }
            start = flipped(removed.end);
        }
        if start.depth < span.end.depth {
            result.push(Span {
                start,
                end: span.end,
            });
        }
    }
    result
}

/// Returns the stretches that are in both lists. Both are sorted and do not overlap themselves.
fn intersect<'t>(a: &[Span<'t>], b: &[Span<'t>]) -> Vec<Span<'t>> {
    let mut result = Vec::new();
    let (mut i, mut j) = (0, 0);
    while let (Some(first), Some(second)) = (a.get(i), b.get(j)) {
        let start = if first.start.depth >= second.start.depth {
            first.start
        } else {
            second.start
        };
        let end = if first.end.depth <= second.end.depth {
            i += 1;
            first.end
        } else {
            j += 1;
            second.end
        };
        if start.depth < end.depth {
            result.push(Span { start, end });
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;
    use threemf2::model::builder::{BooleanBuilder, BooleanObjectBuilder, ModelBuilder, ObjectId};
    use threemf2::model::domain::model::Model;
    use threemf2::model::domain::transform::Transform;

    use super::*;
    use crate::scene::to_mat4;
    use crate::test_util::{
        Polyhedron, add_boolean, add_grid, add_mesh, build_model, build_placed, check_depth,
        cuboid, distortion, grid, grid_mesh, joined, root_model, sphere, translation, winds_around,
    };
    use crate::{BeamLatticeSurface, Scene, ThumbnailConfig, ThumbnailGenerator};

    use BooleanOperation::{Difference, Intersection, Union};

    const OPERATIONS: [BooleanOperation; 3] = [Union, Difference, Intersection];

    fn config() -> ThumbnailConfig {
        ThumbnailConfig::default()
            .with_dimensions(160, 160)
            .with_camera_angles(-125.0, 25.0)
    }

    fn add(model: &mut ModelBuilder, surface: &Polyhedron) -> ObjectId {
        add_mesh(model, |mesh| surface.add_to(mesh))
    }

    fn add_shape(
        model: &mut ModelBuilder,
        build: impl FnOnce(&mut BooleanObjectBuilder),
    ) -> ObjectId {
        model
            .add_booleanshape_object(|shape| {
                build(shape);
                Ok(())
            })
            .unwrap()
    }

    /// Tests if a point is inside a mesh placed with a transform.
    fn placed<'s>(
        surface: &'s Polyhedron,
        transform: &Option<Transform>,
    ) -> impl Fn(DVec3) -> bool + 's {
        let inverse = to_mat4(transform.as_ref()).as_dmat4().inverse();
        move |p| winds_around(surface, inverse.transform_point3(p))
    }

    fn combine(
        operation: BooleanOperation,
        base: bool,
        mut operands: impl Iterator<Item = bool>,
    ) -> bool {
        match operation {
            Union => base || operands.any(|inside| inside),
            Difference => base && !operands.any(|inside| inside),
            Intersection => base && operands.all(|inside| inside),
        }
    }

    /// Renders the object that `add` returns and compares it with an inside test. Returns the
    /// number of hits.
    fn check(
        add: impl Fn(&mut ModelBuilder) -> ObjectId,
        contains: impl Fn(DVec3) -> bool,
    ) -> usize {
        let mut hits = 0;
        for transform in [None, Some(distortion())] {
            let mut model = root_model();
            let object = add(&mut model);
            let model = build_placed(model, object, transform.as_ref());
            let scene = Scene::from_model(&model).unwrap();
            let (_, depth) = ThumbnailGenerator::new(config())
                .render_buffers(&scene)
                .unwrap();
            let transform = to_mat4(transform.as_ref());
            hits += check_depth(&config(), &scene, &transform, &depth, &contains);
        }
        hits
    }

    fn error(model: &Model) -> String {
        Scene::from_model(model).unwrap_err().to_string()
    }

    /// Adds the operands and a boolean shape of them.
    fn add_combined(
        model: &mut ModelBuilder,
        base: &Polyhedron,
        operation: BooleanOperation,
        operand: &Polyhedron,
    ) -> ObjectId {
        let base = add(model, base);
        let operand = add(model, operand);
        add_boolean(model, base, operation, &[(operand, None)])
    }

    fn check_stretched_operands(operation: BooleanOperation) {
        let base = cuboid([-5.0; 3], [5.0; 3]);
        let ball = sphere([0.0; 3], 4.0, 6);
        let transforms = [
            Some(translation(-4.0, -3.0, 2.0)),
            // Mirrored and stretched
            Some(Transform([
                -1.5, 0.0, 0.2, 0.0, 0.8, 0.0, 0.3, 0.0, 1.2, -1.0, -2.0, 3.0,
            ])),
        ];
        let inside: Vec<_> = transforms.iter().map(|t| placed(&ball, t)).collect();
        let shape = |model: &mut ModelBuilder| {
            let base = add(model, &base);
            let ball = add(model, &ball);
            let operands = transforms.clone().map(|transform| (ball, transform));
            add_boolean(model, base, operation, &operands)
        };
        let hits = check(shape, |p| {
            combine(
                operation,
                winds_around(&base, p),
                inside.iter().map(|inside| inside(p)),
            )
        });
        assert!(hits > 50, "{operation:?}: {hits}");
    }

    #[test]
    fn test_stretched_operands_union() {
        check_stretched_operands(Union);
    }

    #[test]
    fn test_stretched_operands_difference() {
        check_stretched_operands(Difference);
    }

    #[test]
    fn test_stretched_operands_intersection() {
        check_stretched_operands(Intersection);
    }

    #[test]
    fn test_nested_shapes_with_a_transform_on_the_base() {
        let cube = cuboid([-5.0; 3], [5.0; 3]);
        let ball = sphere([0.0; 3], 6.0, 6);
        let shift = translation(1.0, 2.0, -3.0);
        let hole = translation(-3.0, 0.0, 0.0);

        let shape = |model: &mut ModelBuilder| {
            let cube = add(model, &cube);
            let ball = add(model, &ball);
            let inner = add_boolean(model, cube, Intersection, &[(ball, None)]);
            model
                .add_booleanshape_object(|outer| {
                    outer
                        .base_object(inner, Difference)
                        .base_transform(&shift.to_column_major_matrix())
                        .add_boolean_advanced(ball, |operand| {
                            operand.transform(&hole.to_column_major_matrix());
                            Ok(())
                        })?;
                    Ok(())
                })
                .unwrap()
        };
        let (shift, hole) = (Some(shift.clone()), Some(hole.clone()));
        let (in_cube, in_ball) = (placed(&cube, &shift), placed(&ball, &shift));
        let in_hole = placed(&ball, &hole);
        let hits = check(shape, |p| in_cube(p) && in_ball(p) && !in_hole(p));
        assert!(hits > 50, "{hits}");
    }

    /// Combines a box with another one that has faces at the same place, which leave nothing between
    /// them.
    fn check_touching_faces(min: [f64; 3], max: [f64; 3]) {
        let base = cuboid([-0.3; 3], [0.6; 3]);
        let operand = cuboid(min, max);
        for operation in OPERATIONS {
            let shape = |model: &mut ModelBuilder| add_combined(model, &base, operation, &operand);
            let hits = check(shape, |p| {
                let inside = winds_around(&operand, p);
                combine(operation, winds_around(&base, p), std::iter::once(inside))
            });
            let empty = match operation {
                Union => false,
                Difference => base == operand,
                Intersection => max[0] == -0.3,
            };
            assert_eq!(hits == 0, empty, "{operation:?}: {hits}");
        }
    }

    #[test]
    fn test_touching_faces_with_the_same_box() {
        check_touching_faces([-0.3; 3], [0.6; 3]);
    }

    #[test]
    fn test_touching_faces_with_a_shared_corner() {
        check_touching_faces([-0.3; 3], [0.1; 3]);
    }

    #[test]
    fn test_touching_faces_with_a_neighbor() {
        check_touching_faces([-0.9, -0.3, -0.3], [-0.3, 0.6, 0.6]);
    }

    fn check_beam_lattice_in_the_base(operation: BooleanOperation) {
        let only_box = cuboid([2.0; 3], [8.0; 3]);
        let lattice = BeamLatticeSurface::new(&grid_mesh(2, 1.5)).unwrap();
        // The box and the lattice in one mesh
        let (nodes, beams) = grid(2);
        let base = joined(&[Polyhedron::new(&nodes, &[]), only_box.clone()]);
        let ball = sphere([0.0, 0.0, 10.0], 9.0, 5);

        let shape = |model: &mut ModelBuilder| {
            let base = add_mesh(model, |mesh| {
                base.add_to(mesh);
                mesh.add_beam_lattice(|lattice| {
                    lattice.radius(1.5).add_beams(&beams);
                });
            });
            let ball = add(model, &ball);
            add_boolean(model, base, operation, &[(ball, None)])
        };
        let hits = check(shape, |p| {
            let in_base = lattice.value(p.as_vec3().to_array()) < 0.0 || winds_around(&only_box, p);
            combine(operation, in_base, std::iter::once(winds_around(&ball, p)))
        });
        assert!(hits > 50, "{operation:?}: {hits}");
    }

    #[test]
    fn test_beam_lattice_in_the_base_union() {
        check_beam_lattice_in_the_base(Union);
    }

    #[test]
    fn test_beam_lattice_in_the_base_difference() {
        check_beam_lattice_in_the_base(Difference);
    }

    #[test]
    fn test_beam_lattice_in_the_base_intersection() {
        check_beam_lattice_in_the_base(Intersection);
    }

    #[test]
    fn test_empty_results_draw_nothing() {
        let base = cuboid([-1.0; 3], [1.0; 3]);
        let flat = Transform([1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
        for (operation, transform) in [
            (Intersection, translation(5.0, 0.0, 0.0)),
            (Intersection, flat),
            (
                Difference,
                Transform([2.0, 0.0, 0.0, 0.0, 2.0, 0.0, 0.0, 0.0, 2.0, 0.0, 0.0, 0.0]),
            ),
        ] {
            let shape = |model: &mut ModelBuilder| {
                let base = add(model, &base);
                add_boolean(model, base, operation, &[(base, Some(transform.clone()))])
            };
            assert_eq!(check(shape, |_| false), 0);
        }
    }

    /// The normals point out of the solid, also where another part was cut away.
    #[test]
    fn test_cut_faces_are_lit() {
        let base = cuboid([-5.0; 3], [5.0; 3]);
        let ball = sphere([-5.0, -5.0, 5.0], 5.0, 12);
        let mut model = root_model();
        let shape = add_combined(&mut model, &base, Difference, &ball);
        let model = build_model(model, &[shape]);
        let scene = Scene::from_model(&model).unwrap();
        let (color, depth) = ThumbnailGenerator::new(config())
            .render_buffers(&scene)
            .unwrap();
        // Without direct light, only 15 % of the color is left
        let dark = color
            .raw()
            .iter()
            .zip(depth.raw())
            .filter(|(color, depth)| **depth < 1.0 && color.0[2] < 40);
        assert_eq!(dark.count(), 0);
    }

    #[test]
    fn test_shapes_in_components_are_collected() {
        let mut model = root_model();
        let cube = add(&mut model, &cuboid([-1.0; 3], [1.0; 3]));
        let shape = add_boolean(&mut model, cube, Union, &[(cube, None)]);
        let components = model
            .add_components_object(|components| {
                for x in [-5.0, 5.0] {
                    components.add_component_advanced(shape, |component| {
                        component.transform(&translation(x, 0.0, 0.0).to_column_major_matrix());
                        Ok(())
                    })?;
                }
                Ok(())
            })
            .unwrap();
        let model = build_model(model, &[components]);
        let scene = Scene::from_model(&model).unwrap();
        assert_eq!((scene.booleans.len(), scene.meshes.len()), (2, 0));
        // The shape is only prepared once
        assert!(Arc::ptr_eq(
            &scene.booleans[0].solid,
            &scene.booleans[1].solid
        ));
        let bounds = ThumbnailGenerator::default()
            .calculate_bounding_box(&scene, &glam::Mat4::IDENTITY)
            .unwrap();
        assert_eq!(bounds.delta(), glam::Vec3::new(12.0, 2.0, 2.0));
    }

    #[test]
    fn test_invalid_shapes_are_errors() {
        // The ids that the objects get, and one that no object has
        let [cube, second, third, missing] = [1, 2, 3, 9].map(ObjectId);
        let with_cube = || {
            let mut model = root_model();
            assert_eq!(add(&mut model, &cuboid([-1.0; 3], [1.0; 3])), cube);
            model
        };

        let build = |base, operand| {
            let mut model = with_cube();
            let shape = add_boolean(&mut model, base, Union, &[(operand, None)]);
            assert_eq!(shape, second);
            error(&build_model(model, &[shape]))
        };
        assert!(build(missing, cube).contains("ID 9 not found"));
        assert!(build(cube, missing).contains("ID 9 not found"));
        assert!(build(second, cube).contains("refers back to itself"));
        assert!(build(cube, second).contains("not a plain mesh"));

        const OTHER: &str = "/3D/other.model";
        let build = |configure: fn(&mut BooleanObjectBuilder)| {
            let mut model = with_cube();
            let shape = add_shape(&mut model, configure);
            error(&build_model(model, &[shape]))
        };
        let other_base = build(|shape| {
            let base = ObjectId(1);
            shape.base_object(base, Union).add_boolean(base);
            shape.base_path(OTHER).unwrap();
        });
        assert!(other_base.contains("another model part"));
        let other_operand = build(|shape| {
            let base = ObjectId(1);
            let with_path = |operand: &mut BooleanBuilder| {
                operand.path(OTHER)?;
                Ok(())
            };
            shape.base_object(base, Union);
            shape.add_boolean_advanced(base, with_path).unwrap();
        });
        assert!(other_operand.contains("another model part"));

        // Two shapes that use each other
        let mut model = with_cube();
        assert_eq!(
            add_boolean(&mut model, third, Union, &[(cube, None)]),
            second
        );
        assert_eq!(
            add_boolean(&mut model, second, Union, &[(cube, None)]),
            third
        );
        assert!(error(&build_model(model, &[second])).contains("refers back to itself"));

        let mut model = with_cube();
        let components = model.add_components_object(|_| Ok(())).unwrap();
        let shape = add_boolean(&mut model, components, Union, &[(cube, None)]);
        assert!(error(&build_model(model, &[shape])).contains("not a mesh or a boolean shape"));

        let mut model = with_cube();
        let lattice = add_mesh(&mut model, |mesh| add_grid(mesh, 2, 1.0));
        let shape = add_boolean(&mut model, cube, Union, &[(lattice, None)]);
        assert!(error(&build_model(model, &[shape])).contains("not a plain mesh"));
    }

    #[test]
    fn test_too_deeply_nested_shapes_are_an_error() {
        let build = |items: &[usize]| {
            let mut model = root_model();
            let cube = add(&mut model, &cuboid([-1.0; 3], [1.0; 3]));
            let mut objects = vec![cube];
            for i in 0..998 {
                let shape = add_boolean(&mut model, objects[i], Union, &[(cube, None)]);
                objects.push(shape);
            }
            let items: Vec<_> = items.iter().map(|&i| objects[i]).collect();
            error(&build_model(model, &items))
        };
        assert!(build(&[998]).contains("nested too deeply"));
        // Also when the build items work their way up
        let items: Vec<usize> = (1..999).step_by(100).collect();
        assert!(build(&items).contains("nested too deeply"));
    }
}
