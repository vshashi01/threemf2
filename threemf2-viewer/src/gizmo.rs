//! Handles over the image that move and turn an object where it is used.
//!
//! They belong to the coordinates that the position is stored in: those of the build, or of the object around it.

use std::collections::{BTreeSet, HashMap};

use glam::{DMat3, DMat4, DVec2, DVec3, Vec2, Vec3};
use threemf2::model::domain::transform::Transform;
use threemf2::model::domain::types::PathResource;
use threemf2::package::ThreemfPackage;

use crate::layer_rules::LayeredObjects;
use crate::layers::is_upright;
use crate::places::{IDENTITY, places};
use crate::transfer::transfer_struct;
use crate::{Camera, NodeDetails, NodeRole, ObjectTree, rotation};

// Sizes in pixels of the page
const ARROW_LENGTH: f64 = 110.0;
const RING_RADIUS: f64 = 80.0;
const SQUARE_START: f64 = 26.0;
const SQUARE_END: f64 = 44.0;

/// How far something has to move at least for each of the round steps.
const STEP_SIZE: f64 = 5.0;
const ROUND_ANGLE: f64 = 15.0;
const ANGLE: f64 = 0.1;

const RING_POINTS: usize = 72;

/// Where a node of the [`ObjectTree`] is used in the file.
#[derive(Debug, Clone, PartialEq)]
pub struct NodePlace {
    /// The path of the model part of the user, or `None` for the root model.
    pub part: Option<PathResource>,
    /// The object that uses it, or `None` for the build.
    pub id: Option<u32>,
    /// What the names of its [fields](crate::FieldKey) start with, such as `item.0`.
    pub name: String,
    /// The numbers of its transform in the file.
    pub transform: [f64; 12],
    /// The transform of everything around it.
    pub around: [f64; 12],
    /// How many nodes change with it, including this one.
    pub copies: usize,
    /// The object around it whose slices keep it from changing.
    pub locked_by: Option<String>,
    /// The object in it, or itself, whose slices keep it from being tilted.
    pub upright_for: Option<String>,
    /// Whether the toolpaths of the build keep it from changing.
    pub is_built: bool,
}

transfer_struct!(NodePlace {
    part,
    id,
    name,
    transform,
    around,
    copies,
    locked_by,
    upright_for,
    is_built,
});

/// Returns the places of all nodes. An object that is shown on its own has none.
pub(crate) fn node_places(
    package: &ThreemfPackage,
    tree: &ObjectTree,
    is_build: bool,
) -> Vec<Option<NodePlace>> {
    let slices = LayeredObjects::new(package);
    let mut used = HashMap::<_, Vec<_>>::new();
    for place in places(package) {
        let key = (place.part.clone(), place.owner);
        used.entry(key).or_default().push(place);
    }

    /// An object around the next nodes, and how many of those inside of it came already.
    struct Around {
        user: (Option<PathResource>, Option<u32>),
        transform: DMat4,
        count: usize,
    }
    let mut around = vec![Around {
        user: (None, None),
        transform: DMat4::IDENTITY,
        count: 0,
    }];
    let mut found = Vec::with_capacity(tree.nodes().len());
    for node in tree.nodes() {
        around.truncate(node.depth + 1);
        let mut inside = DMat4::IDENTITY;
        let place = around.last_mut().and_then(|user| {
            inside = user.transform;
            if node.role == NodeRole::Item && !is_build {
                return None;
            }
            // They are in the same order
            let place = used.get(&user.user)?.get(user.count)?;
            user.count += 1;
            let Transform(transform) = place.transform.unwrap_or(&IDENTITY);
            inside = user.transform * matrix(transform);
            Some(NodePlace {
                part: place.part.clone(),
                id: place.owner,
                name: place.name.clone(),
                transform: *transform,
                around: numbers(&user.transform),
                copies: 1,
                locked_by: slices.locked_by(place).map(str::to_string),
                // One that is tilted already can be turned back
                upright_for: slices
                    .upright_for(place)
                    .filter(|_| is_upright(&matrix(transform)))
                    .map(str::to_string),
                is_built: slices.is_built(place),
            })
        });
        found.push(place);
        around.push(Around {
            user: (node.object.part.clone(), Some(node.object.id)),
            transform: inside,
            count: 0,
        });
    }

    let mut copies = HashMap::new();
    for place in found.iter().flatten() {
        *copies
            .entry((place.part.clone(), place.id, place.name.clone()))
            .or_insert(0) += 1;
    }
    for place in found.iter_mut().flatten() {
        place.copies = copies[&(place.part.clone(), place.id, place.name.clone())];
    }
    found
}

/// Something to drag. The numbers are axes: 0 for X, 1 for Y and 2 for Z.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GizmoHandle {
    /// An arrow that moves along an axis.
    Move(usize),
    /// A square that moves along both other axes.
    MoveAcross(usize),
    /// A ring that turns around an axis.
    Turn(usize),
}

/// What a handle looks like.
#[derive(Debug, Clone, PartialEq)]
pub struct HandleShape {
    pub handle: GizmoHandle,
    /// A line through the image, as fractions of its size from the top left corner.
    pub points: Vec<Vec2>,
    /// Whether the last point is connected to the first one.
    pub is_closed: bool,
}

/// How to round what a handle does.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DragSteps {
    /// The size of the unit to work in, in the unit of the file.
    pub unit: f64,
    /// Whether to go in large, round steps.
    pub is_round: bool,
}

/// How much a handle changed.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum DragAmount {
    /// The lengths along all three axes, in the unit of the file.
    Move([f64; 3]),
    /// Degrees around an axis.
    Turn(usize, f64),
}

/// The result of dragging a handle.
#[derive(Debug, Clone, PartialEq)]
pub struct Drag {
    pub amount: DragAmount,
    /// Where the handles are afterwards, like the center for [`Gizmo::around_center`].
    pub center: [f64; 3],
    /// The new numbers of the transform of every object.
    pub transforms: Vec<[f64; 12]>,
    /// Moves every object from where it was, in the coordinates of the file. This is the same for all, unless each turns
    /// on its own.
    pub moved: Vec<DMat4>,
}

/// Returns the outermost of the selected nodes with their places, if they can be moved together.
///
/// Nodes inside of other selected ones move with these. All others have to be used by the same thing, such as the build
/// or one copy of an assembly, as their positions are in its coordinates.
pub fn places_to_move<'a>(
    tree: &ObjectTree,
    details: &'a [NodeDetails],
    selected: &BTreeSet<usize>,
) -> Option<Vec<(usize, &'a NodePlace)>> {
    let mut end = 0;
    let mut found = Vec::new();
    for node in selected {
        if *node >= end {
            end = tree.inside(*node).end;
            found.push((*node, details.get(*node)?.place.as_ref()?));
        }
    }
    let user = tree.parent(found.first()?.0);
    let is_together = found.iter().all(|(node, _)| tree.parent(*node) == user);
    is_together.then_some(found)
}

/// Returns the center for [`Gizmo::around_center`] from a box around all objects, in the coordinates of the file.
pub fn center_to_move((min, max): (Vec3, Vec3), around: &[f64; 12]) -> [f64; 3] {
    let center = (min.as_dvec3() + max.as_dvec3()) / 2.0;
    let center = matrix(around).inverse().transform_point3(center);
    // Digits that are not visible would end up in the positions
    let size = (max - min).length().max(f32::MIN_POSITIVE);
    let digits = 4 - f64::from(size).log10().floor() as i32;
    let scale = 10f64.powi(digits);
    center
        .to_array()
        .map(|value| clean((value * scale).round() / scale))
}

/// The handles for one or several places, as seen by a camera in an image of some size, in pixels of the page.
#[derive(Debug, Clone)]
pub struct Gizmo<'a> {
    camera: &'a Camera,
    size: DVec2,
    transforms: Vec<[f64; 12]>,
    around: DMat4,
    /// What everything turns around, in the coordinates of the positions, unless each object turns on its own.
    center: DVec3,
    turns_each: bool,
    /// The center in the coordinates of the file.
    origin: DVec3,
    /// Where the axes point to, with a length of 1.
    axes: [DVec3; 3],
    /// The direction from the camera to the origin.
    view: DVec3,
    /// How long a pixel is at the origin.
    pixel: f64,
}

impl<'a> Gizmo<'a> {
    /// Creates the handles for one place, at the origin of the object.
    ///
    /// Returns `None` if the origin is behind the camera, or if what is around the place is flattened.
    pub fn new(
        camera: &'a Camera,
        size: [f32; 2],
        transform: [f64; 12],
        around: [f64; 12],
    ) -> Option<Self> {
        let center = [transform[9], transform[10], transform[11]];
        Self::around_center(camera, size, vec![transform], around, center)
    }

    /// Creates the handles for several places with the same things around them. They are at the `center`, in the
    /// coordinates of the positions, and turn everything around it.
    pub fn around_center(
        camera: &'a Camera,
        size: [f32; 2],
        transforms: Vec<[f64; 12]>,
        around: [f64; 12],
        center: [f64; 3],
    ) -> Option<Self> {
        let around = matrix(&around);
        let center = DVec3::from_array(center);
        let origin = around.transform_point3(center);
        let size = DVec2::from_array(size.map(f64::from));
        let height = camera.height_at(origin);
        if !around.inverse().is_finite()
            || !height.is_finite()
            || height <= 0.0
            || size.min_element() <= 0.0
        {
            return None;
        }
        Some(Self {
            camera,
            size,
            transforms,
            around,
            center,
            turns_each: false,
            origin,
            axes: DVec3::AXES.map(|axis| around.transform_vector3(axis).normalize()),
            view: camera.view_toward(origin),
            pixel: height / size.y,
        })
    }

    /// Sets whether every object turns around its own origin instead of the center, and stays where it is.
    pub fn with_turns_each(mut self, turns_each: bool) -> Self {
        self.turns_each = turns_each;
        self
    }

    /// Returns where the center is in the image.
    pub fn origin(&self) -> Option<Vec2> {
        self.project(self.origin)
    }

    fn project(&self, point: DVec3) -> Option<Vec2> {
        self.camera.project(point.as_vec3(), self.aspect_ratio())
    }

    fn aspect_ratio(&self) -> f32 {
        (self.size.x / self.size.y) as f32
    }

    /// Returns everything that can be dragged. Handles that cannot be used from this side are left out, and so are
    /// rings if a transform flattens its object.
    pub fn shapes(&self) -> Vec<HandleShape> {
        let can_turn = self.transforms.iter().all(|transform| {
            let linear = std::array::from_fn(|i| transform[i]);
            rotation::angles(&linear).is_some()
        });
        let rings = (0..3).filter(|_| can_turn).map(GizmoHandle::Turn);
        let squares = (0..3).map(GizmoHandle::MoveAcross);
        let arrows = (0..3).map(GizmoHandle::Move);
        rings
            .chain(squares)
            .chain(arrows)
            .filter_map(|handle| self.shape(handle))
            .collect()
    }

    fn shape(&self, handle: GizmoHandle) -> Option<HandleShape> {
        let (points, is_closed) = match handle {
            GizmoHandle::Move(axis) => {
                let axis = self.axes[axis];
                // It would be a point
                if axis.dot(self.view).abs() > 0.97 {
                    return None;
                }
                let end = self.origin + axis * ARROW_LENGTH * self.pixel;
                (vec![self.origin, end], false)
            }
            GizmoHandle::MoveAcross(axis) => {
                let [a, b] = others(axis).map(|axis| self.axes[axis] * self.pixel);
                if a.cross(b).normalize().dot(self.view).abs() < 0.2 {
                    return None;
                }
                let corners = [
                    (SQUARE_START, SQUARE_START),
                    (SQUARE_END, SQUARE_START),
                    (SQUARE_END, SQUARE_END),
                    (SQUARE_START, SQUARE_END),
                ];
                let corners = corners.map(|(x, y)| self.origin + a * x + b * y);
                (corners.to_vec(), true)
            }
            GizmoHandle::Turn(axis) => {
                let step = 360.0 / RING_POINTS as f64;
                let points: Vec<_> = (0..RING_POINTS)
                    .map(|i| self.ring_point(axis, i as f64 * step))
                    .collect();
                // Only the half in front, or the whole ring if it faces the camera
                let is_front = |point: DVec3| {
                    (point - self.origin).dot(self.view) < 0.1 * RING_RADIUS * self.pixel
                };
                let count = points.len();
                let first = (0..count)
                    .find(|i| is_front(points[*i]) && !is_front(points[(i + count - 1) % count]));
                match first {
                    None => (points, true),
                    Some(first) => {
                        let points = points.iter().cycle().skip(first).take(count);
                        let points = points.copied().take_while(|point| is_front(*point));
                        (points.collect(), false)
                    }
                }
            }
        };
        let points = points.into_iter().map(|point| self.project(point));
        Some(HandleShape {
            handle,
            points: points.collect::<Option<_>>()?,
            is_closed,
        })
    }

    /// Returns a point of a ring. It is an ellipse if what is around the object stretches it.
    fn ring_point(&self, axis: usize, degrees: f64) -> DVec3 {
        let [a, b] = others(axis).map(|axis| self.around.transform_vector3(DVec3::AXES[axis]));
        let (sin, cos) = degrees.to_radians().sin_cos();
        let radius = RING_RADIUS * self.pixel / a.length().max(b.length());
        self.origin + (a * cos + b * sin) * radius
    }

    /// Returns what dragging a handle from one point of the image to another one does. The points are those of
    /// [`HandleShape::points`]. Returns `None` if the handle cannot be used from this side.
    pub fn drag(
        &self,
        handle: GizmoHandle,
        from: Vec2,
        to: Vec2,
        steps: DragSteps,
    ) -> Option<Drag> {
        let mut transforms = self.transforms.clone();
        let inside = match handle {
            GizmoHandle::Move(_) | GizmoHandle::MoveAcross(_) => {
                let (axes, moved) = match handle {
                    GizmoHandle::Move(axis) => {
                        let along = self.along(axis, to)? - self.along(axis, from)?;
                        (vec![axis], self.axes[axis] * along)
                    }
                    GizmoHandle::MoveAcross(axis) | GizmoHandle::Turn(axis) => {
                        let moved = self.across(axis, to)? - self.across(axis, from)?;
                        (others(axis).to_vec(), moved)
                    }
                };
                let moved = self.around.inverse().transform_vector3(moved);
                let mut amount = DVec3::ZERO;
                for axis in axes {
                    amount[axis] = clean(self.round_length(axis, moved[axis], steps));
                    if amount[axis] != 0.0 {
                        for transform in &mut transforms {
                            transform[9 + axis] = clean(transform[9 + axis] + amount[axis]);
                        }
                    }
                }
                let moved = vec![DMat4::from_translation(amount); transforms.len()];
                let center = self.center + amount;
                return self.result(
                    DragAmount::Move(amount.to_array()),
                    center,
                    transforms,
                    moved,
                );
            }
            GizmoHandle::Turn(axis) => axis,
        };

        let degrees = self.turned(inside, from, to)?;
        let step = if steps.is_round { ROUND_ANGLE } else { ANGLE };
        let degrees = clean((degrees / step).round() * step);
        let (sin, cos) = rotation::sin_cos(degrees);
        let [a, b] = others(inside);
        let mut turn = DMat3::IDENTITY;
        turn.col_mut(a)[a] = cos;
        turn.col_mut(a)[b] = sin;
        turn.col_mut(b)[a] = -sin;
        turn.col_mut(b)[b] = cos;
        let mut moved = Vec::with_capacity(transforms.len());
        for transform in &mut transforms {
            let position = DVec3::from_slice(&transform[9..]);
            let center = if self.turns_each {
                position
            } else {
                self.center
            };
            moved.push(
                DMat4::from_translation(center)
                    * DMat4::from_mat3(turn)
                    * DMat4::from_translation(-center),
            );
            if degrees == 0.0 {
                continue;
            }
            for row in transform[..9].as_chunks_mut::<3>().0 {
                // Adding 0 leaves no -0
                let turned = turn * DVec3::from_array(*row) + 0.0;
                *row = turned.to_array();
            }
            if position != center {
                let turned = center + turn * (position - center);
                transform[9..].copy_from_slice(&turned.to_array().map(clean));
            }
        }
        let amount = DragAmount::Turn(inside, degrees);
        self.result(amount, self.center, transforms, moved)
    }

    fn result(
        &self,
        amount: DragAmount,
        center: DVec3,
        transforms: Vec<[f64; 12]>,
        mut moved: Vec<DMat4>,
    ) -> Option<Drag> {
        let back = self.around.inverse();
        for moved in &mut moved {
            *moved = self.around * *moved * back;
        }
        let is_finite = moved.iter().all(|moved| moved.is_finite())
            && transforms.iter().flatten().all(|value| value.is_finite());
        is_finite.then_some(Drag {
            amount,
            center: center.to_array(),
            transforms,
            moved,
        })
    }

    /// Returns how far along an axis the point is that is nearest to what is at a point of the image.
    fn along(&self, axis: usize, place: Vec2) -> Option<f64> {
        let axis = self.axes[axis];
        let (start, direction) = self.camera.ray(place, self.aspect_ratio());
        let direction = direction.normalize();
        let across = axis - direction * axis.dot(direction);
        let size = across.dot(axis);
        (size > 1e-3).then(|| (start - self.origin).dot(across) / size)
    }

    /// Returns the point of the image in the plane through the origin across an axis, from there.
    fn across(&self, axis: usize, place: Vec2) -> Option<DVec3> {
        let [a, b] = others(axis).map(|axis| self.axes[axis]);
        let normal = a.cross(b).normalize();
        let (start, direction) = self.camera.ray(place, self.aspect_ratio());
        let start = start - self.origin;
        let speed = normal.dot(direction.normalize());
        if speed.abs() < 0.02 {
            return None;
        }
        let way = -normal.dot(start) / speed;
        Some(start + direction.normalize() * way)
    }

    /// Returns the angle in degrees between two points of the image, around an axis.
    fn turned(&self, axis: usize, from: Vec2, to: Vec2) -> Option<f64> {
        let [a, b] = others(axis);
        let normal = self.axes[a].cross(self.axes[b]).normalize();
        if normal.dot(self.view).abs() > 0.2 {
            let back = self.around.inverse();
            let angle = |place| {
                let point = back.transform_vector3(self.across(axis, place)?);
                Some(point[b].atan2(point[a]))
            };
            let turned = angle(to)? - angle(from)?;
            let turned = turned.to_degrees();
            return Some(turned - (turned / 360.0).round() * 360.0);
        }
        // From the side, the ring is a line, so this goes by the way along it where it was taken
        let pixels = |place: Vec2| place.as_dvec2() * self.size;
        let at = |degrees| Some(pixels(self.project(self.ring_point(axis, degrees))?));
        let is_front =
            |degrees: &f64| (self.ring_point(axis, *degrees) - self.origin).dot(self.view) <= 0.0;
        let distance =
            |degrees: f64| at(degrees).map_or(f64::INFINITY, |point| point.distance(pixels(from)));
        let taken = (0..360)
            .map(f64::from)
            .filter(is_front)
            .min_by(|one, other| distance(*one).total_cmp(&distance(*other)))?;
        // The ends of the line have no direction
        let speed = (at(taken + 0.5)? - at(taken - 0.5)?).length();
        let direction = (at(taken + 0.5)? - at(taken - 0.5)?).try_normalize()?;
        let way = (pixels(to) - pixels(from)).dot(direction);
        Some(way / speed.max(RING_RADIUS.to_radians() * 0.5))
    }

    fn round_length(&self, axis: usize, length: f64, steps: DragSteps) -> f64 {
        // The smallest step that is visible, in the coordinates of the position
        let scale = self.around.transform_vector3(DVec3::AXES[axis]).length();
        let pixel = self.pixel / scale / steps.unit;
        let step = if steps.is_round {
            let least = STEP_SIZE * pixel;
            let power = 10f64.powf(least.log10().floor());
            let factor = [1.0, 2.0, 5.0].into_iter().find(|f| f * power >= least);
            factor.unwrap_or(10.0) * power
        } else {
            10f64.powf(pixel.log10().floor())
        };
        (length / steps.unit / step).round() * step * steps.unit
    }
}

/// Returns the other two axes, in the order that turns from one to the other.
fn others(axis: usize) -> [usize; 2] {
    [(axis + 1) % 3, (axis + 2) % 3]
}

/// Removes the digits that only come from calculating.
fn clean(value: f64) -> f64 {
    format!("{value:.11e}").parse().unwrap_or(value) + 0.0
}

pub(crate) fn matrix(values: &[f64; 12]) -> DMat4 {
    let [x, y, z, position] = std::array::from_fn(|i| DVec3::from_slice(&values[3 * i..3 * i + 3]));
    DMat4::from_cols(
        x.extend(0.0),
        y.extend(0.0),
        z.extend(0.0),
        position.extend(1.0),
    )
}

fn numbers(matrix: &DMat4) -> [f64; 12] {
    std::array::from_fn(|i| matrix.col(i / 3)[i % 3])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{SceneData, ShaderSurface};
    use threemf2_thumbnail::Scene;

    const SIZE: [f32; 2] = [800.0, 600.0];
    const FINE: DragSteps = DragSteps {
        unit: 1.0,
        is_round: false,
    };
    const ROUND: DragSteps = DragSteps {
        unit: 1.0,
        is_round: true,
    };
    /// Turned, stretched and mirrored.
    const AROUND: [f64; 12] = [0.0, 2.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 3.0, 5.0, -4.0, 2.0];

    fn camera(yaw: f32, pitch: f32, perspective: bool) -> Camera {
        let surface = ShaderSurface::new(
            "fn surface_value(p: vec3f) -> f32 { return length(p) - 1.0; }",
            [-50.0; 3],
            [50.0; 3],
        );
        let data = SceneData::new(&Scene::new(), &[surface]).unwrap();
        let mut camera = Camera::new(&data);
        camera.set_angles(yaw, pitch);
        camera.set_perspective(perspective);
        camera.fit(SIZE[0] / SIZE[1]);
        camera
    }

    fn at(position: [f64; 3]) -> [f64; 12] {
        let mut transform = IDENTITY.0;
        transform[9..].copy_from_slice(&position);
        transform
    }

    /// Returns where a point in the coordinates around the object is in the image.
    fn place(camera: &Camera, around: &[f64; 12], point: [f64; 3]) -> Vec2 {
        let point = matrix(around).transform_point3(point.into());
        camera.project(point.as_vec3(), SIZE[0] / SIZE[1]).unwrap()
    }

    fn assert_near(actual: &[f64], expected: &[f64], tolerance: f64) {
        let is_near = |(a, b): (&f64, &f64)| (a - b).abs() <= tolerance;
        assert!(
            actual.iter().zip(expected).all(is_near),
            "{actual:?} is not {expected:?}"
        );
    }

    #[test]
    fn test_moving_follows_the_pointer() {
        for perspective in [false, true] {
            let camera = camera(120.0, 30.0, perspective);
            for around in [IDENTITY.0, AROUND] {
                let start = [1.0, 2.0, 3.0];
                let gizmo = Gizmo::new(&camera, SIZE, at(start), around).unwrap();
                let from = place(&camera, &around, start);
                for axis in 0..3 {
                    let mut end = start;
                    end[axis] += 10.0;
                    let to = place(&camera, &around, end);
                    let drag = gizmo.drag(GizmoHandle::Move(axis), from, to, FINE).unwrap();
                    assert_near(&drag.transforms[0], &at(end), 0.1);
                    // Only the moved one changes at all
                    for other in others(axis) {
                        assert_eq!(drag.transforms[0][9 + other], start[other]);
                    }

                    let [a, b] = others(axis);
                    end = start;
                    end[a] += 6.0;
                    end[b] -= 4.0;
                    let to = place(&camera, &around, end);
                    let handle = GizmoHandle::MoveAcross(axis);
                    let drag = gizmo.drag(handle, from, to, FINE).unwrap();
                    assert_near(&drag.transforms[0], &at(end), 0.2);
                    assert_eq!(drag.transforms[0][9 + axis], start[axis]);

                    // The preview is where the file says
                    let before = matrix(&around) * matrix(&at(start));
                    let after = matrix(&around) * matrix(&drag.transforms[0]);
                    let moved = drag.moved[0] * before;
                    assert_near(&moved.to_cols_array(), &after.to_cols_array(), 1e-9);
                }
            }
        }
    }

    #[test]
    fn test_turning_follows_the_pointer() {
        for perspective in [false, true] {
            let camera = camera(120.0, 30.0, perspective);
            for around in [IDENTITY.0, AROUND] {
                let start = at([1.0, 2.0, 3.0]);
                let gizmo = Gizmo::new(&camera, SIZE, start, around).unwrap();
                for axis in 0..3 {
                    let place = |degrees| gizmo.project(gizmo.ring_point(axis, degrees)).unwrap();
                    for degrees in [-170.0, -33.3, 90.0] {
                        let handle = GizmoHandle::Turn(axis);
                        let (from, to) = (place(20.0), place(20.0 + degrees));
                        let drag = gizmo.drag(handle, from, to, FINE).unwrap();
                        let DragAmount::Turn(around_axis, amount) = drag.amount else {
                            panic!("it did not turn");
                        };
                        assert_eq!(around_axis, axis);
                        assert_near(&[amount], &[degrees], 0.11);
                        // It stays where it is
                        assert_eq!(drag.transforms[0][9..], start[9..]);

                        let mut angles = [0.0; 3];
                        angles[axis] = amount;
                        let linear = std::array::from_fn(|i| IDENTITY.0[i]);
                        let expected = rotation::rotate(&linear, angles).unwrap();
                        assert_near(&drag.transforms[0][..9], &expected, 1e-9);

                        let before = matrix(&around) * matrix(&start);
                        let after = matrix(&around) * matrix(&drag.transforms[0]);
                        let moved = drag.moved[0] * before;
                        assert_near(&moved.to_cols_array(), &after.to_cols_array(), 1e-9);
                    }
                }
            }
        }
    }

    #[test]
    fn test_steps() {
        let camera = camera(90.0, 0.0, false);
        let gizmo = Gizmo::new(&camera, SIZE, at([0.1, 0.0, 0.0]), IDENTITY.0).unwrap();
        let from = place(&camera, &IDENTITY.0, [0.1, 0.0, 0.0]);
        let to = place(&camera, &IDENTITY.0, [12.345, 0.0, 0.0]);
        let drag = |steps| gizmo.drag(GizmoHandle::Move(0), from, to, steps).unwrap();
        // A pixel is about 0.18, so one digit is enough
        assert_eq!(drag(FINE).transforms[0][9], 12.3);
        assert_eq!(drag(ROUND).amount, DragAmount::Move([12.0, 0.0, 0.0]));
        assert_eq!(drag(ROUND).transforms[0][9], 12.1);
        // Steps of 0.05 inches
        let inches = DragSteps {
            unit: 25.4,
            ..ROUND
        };
        assert_eq!(drag(inches).amount, DragAmount::Move([12.7, 0.0, 0.0]));

        // Quarter turns are exact. The Y axis looks away from the camera
        let place = |degrees| gizmo.project(gizmo.ring_point(1, degrees)).unwrap();
        let handle = GizmoHandle::Turn(1);
        let drag = gizmo.drag(handle, place(0.0), place(93.0), ROUND).unwrap();
        assert_eq!(drag.amount, DragAmount::Turn(1, 90.0));
        let expected = [0.0, 0.0, -1.0, 0.0, 1.0, 0.0, 1.0, 0.0, 0.0];
        assert_eq!(drag.transforms[0][..9], expected);
    }

    #[test]
    fn test_nothing_moves_without_a_way() {
        let camera = camera(120.0, 30.0, false);
        let start = [0.123456789012345, 2.0, 3.0];
        let gizmo = Gizmo::new(&camera, SIZE, at(start), AROUND).unwrap();
        for shape in gizmo.shapes() {
            let point = shape.points[0];
            let drag = gizmo.drag(shape.handle, point, point, FINE).unwrap();
            assert_eq!(drag.transforms[0], at(start), "{:?}", shape.handle);
            assert_near(
                &drag.moved[0].to_cols_array(),
                &DMat4::IDENTITY.to_cols_array(),
                1e-9,
            );
        }
    }

    #[test]
    fn test_only_useful_handles_are_shown() {
        let handles = |yaw, pitch, transform| {
            let camera = camera(yaw, pitch, false);
            let gizmo = Gizmo::new(&camera, SIZE, transform, IDENTITY.0).unwrap();
            let shapes = gizmo.shapes().into_iter();
            shapes.map(|shape| shape.handle).collect::<Vec<_>>()
        };
        use GizmoHandle::{Move, MoveAcross, Turn};
        assert_eq!(handles(120.0, 30.0, at([0.0; 3])).len(), 9);
        // From the front, Y is only a point
        let front = [Turn(0), Turn(1), Turn(2), MoveAcross(1), Move(0), Move(2)];
        assert_eq!(handles(90.0, 0.0, at([0.0; 3])), front);
        // Without an angle, there is nothing to turn
        let flat = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
        assert_eq!(handles(120.0, 30.0, flat).len(), 6);

        let camera = camera(120.0, 30.0, false);
        assert!(Gizmo::new(&camera, SIZE, at([0.0; 3]), flat).is_none());
    }

    #[test]
    fn test_rings_turn_from_the_side() {
        // X goes to the right, so the ring around Z is a horizontal line
        let camera = camera(90.0, 0.0, false);
        let gizmo = Gizmo::new(&camera, SIZE, at([0.0; 3]), IDENTITY.0).unwrap();
        let from = gizmo.project(gizmo.ring_point(2, 270.0)).unwrap();
        let to = from + Vec2::new(10.0 / SIZE[0], 0.0);
        let drag = gizmo.drag(GizmoHandle::Turn(2), from, to, FINE).unwrap();
        let expected = (10.0 / RING_RADIUS).to_degrees();
        let DragAmount::Turn(2, degrees) = drag.amount else {
            panic!("it did not turn around Z");
        };
        // The side in front goes to the right
        assert_near(&[degrees], &[expected], 0.1);
    }
}
