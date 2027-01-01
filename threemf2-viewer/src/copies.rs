//! Finds free places for more copies of an object.

use std::collections::HashMap;

use glam::{DMat4, DVec3, Vec4Swizzles};
use threemf2::model::domain::beamlattice::BeamLattice;
use threemf2::model::domain::object::ObjectKind;
use threemf2::model::domain::transform::Transform;
use threemf2::model::domain::types::Double;
use threemf2::package::ThreemfPackage;

use crate::NodeKey;
use crate::change::used_places;
use crate::edit::{Place, find_model};
use crate::layers::{millimeters, to_dmat4};

/// The free space between copies, in millimeters.
const GAP: f64 = 5.0;

/// How deep objects can contain each other, as the file decides this.
const MAX_DEPTH: usize = 200;

/// A box by its two corners.
#[derive(Clone, Copy)]
pub(crate) struct Bounds {
    min: DVec3,
    max: DVec3,
}

/// Returns the sizes of an object in the unit of its package, or `None` if there is nothing in it.
pub(crate) fn object_size(package: &ThreemfPackage, node: &NodeKey) -> Option<[f64; 3]> {
    let bounds = object_bounds(package, node, &mut HashMap::new(), 0)?;
    Some((bounds.max - bounds.min).into())
}

impl Bounds {
    fn join(self, other: Self) -> Self {
        Self {
            min: self.min.min(other.min),
            max: self.max.max(other.max),
        }
    }

    /// Returns a box around the turned one.
    fn turned(self, transform: &DMat4) -> Self {
        let center = transform.transform_point3((self.min + self.max) / 2.0);
        let half = (self.max - self.min) / 2.0;
        let axis = |column: glam::DVec4, half: f64| column.xyz().abs() * half;
        let half = axis(transform.x_axis, half.x)
            + axis(transform.y_axis, half.y)
            + axis(transform.z_axis, half.z);
        Self {
            min: center - half,
            max: center + half,
        }
    }
}

/// Returns how far to move more copies of things that are used in `copied`, so that they are next to everything in the
/// `places` of a node. They keep their places among each other. A few copies are in a row, and more of them in several.
pub(crate) fn place_copies(
    package: &ThreemfPackage,
    user: &NodeKey,
    places: &[Place],
    copied: &[&Place],
    count: usize,
) -> Vec<[f64; 2]> {
    let mut known = HashMap::new();
    let mut bounds = |place: &Place| {
        let (part, id) = place.used.clone();
        let node = NodeKey { part, id: Some(id) };
        let transform = to_dmat4(place.transform);
        // Something empty is only a point
        let origin = Bounds {
            min: DVec3::ZERO,
            max: DVec3::ZERO,
        };
        let bounds = object_bounds(package, &node, &mut known, 0);
        bounds.unwrap_or(origin).turned(&transform)
    };
    let copy = copied.iter().map(|place| bounds(place));
    let Some(copy) = copy.reduce(Bounds::join) else {
        return Vec::new();
    };
    let all = places.iter().map(bounds).reduce(Bounds::join);
    let all = all.unwrap_or(copy);

    let unit = find_model(package, user.part.as_ref()).and_then(|model| model.unit.as_ref());
    let gap = GAP / millimeters(unit);
    let step = copy.max - copy.min + gap;
    let start = all.max.x + gap - copy.min.x;
    // About as wide as deep
    let columns = match count {
        ..=5 => count,
        _ => (count as f64 * step.y / step.x).sqrt().ceil().max(1.0) as usize,
    };
    (0..count)
        .map(|i| {
            let [column, row] = [i % columns, i / columns].map(|i| i as f64);
            [start + column * step.x, row * step.y]
        })
        .collect()
}

/// Returns a transform that is moved after everything else.
pub(crate) fn moved(transform: Option<&Transform>, [x, y]: [f64; 2]) -> Transform {
    const IDENTITY: [f64; 12] = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0];
    let mut numbers = transform.map_or(IDENTITY, |transform| transform.0);
    numbers[9] += x;
    numbers[10] += y;
    Transform(numbers)
}

/// Returns a box around an object, or `None` if there is nothing in it. It can be larger than the object if that contains
/// others that are turned, or if parts of it are cut off.
fn object_bounds(
    package: &ThreemfPackage,
    node: &NodeKey,
    known: &mut HashMap<NodeKey, Option<Bounds>>,
    depth: usize,
) -> Option<Bounds> {
    if let Some(bounds) = known.get(node) {
        return *bounds;
    }
    if depth > MAX_DEPTH {
        return None;
    }
    // Also ends circles
    known.insert(node.clone(), None);
    let mut objects = find_model(package, node.part.as_ref())?
        .resources
        .object
        .iter();
    let object = objects.find(|object| Some(object.id) == node.id)?;
    let bounds = match &object.kind {
        Some(ObjectKind::Mesh(mesh)) => mesh_bounds(
            mesh.vertices.vertex.iter().map(|v| [&v.x, &v.y, &v.z]),
            mesh.beamlattice.as_ref(),
        ),
        Some(ObjectKind::DisplacementMesh(mesh)) => mesh_bounds(
            mesh.vertices.vertex.iter().map(|v| [&v.x, &v.y, &v.z]),
            mesh.beamlattice.as_ref(),
        ),
        _ => used_places(package, &node.part, object)
            .into_iter()
            .filter_map(|(used, transform)| {
                let bounds = object_bounds(package, &used, known, depth + 1)?;
                Some(bounds.turned(&to_dmat4(transform)))
            })
            .reduce(Bounds::join),
    };
    known.insert(node.clone(), bounds);
    bounds
}

fn mesh_bounds<'a>(
    vertices: impl Iterator<Item = [&'a Double; 3]>,
    lattice: Option<&BeamLattice>,
) -> Option<Bounds> {
    let points = vertices.map(|axes| DVec3::from(axes.map(Double::value)));
    let points = points.map(|point| Bounds {
        min: point,
        max: point,
    });
    let mut bounds = points.reduce(Bounds::join)?;
    if let Some(lattice) = lattice {
        let beams = lattice
            .beams
            .beam
            .iter()
            .flat_map(|beam| [&beam.r1, &beam.r2]);
        let balls = lattice.balls.iter().flat_map(|balls| &balls.ball);
        let radii = beams.chain(balls.map(|ball| &ball.r)).flatten();
        let radii = radii.chain(&lattice.ballradius).chain([&lattice.radius]);
        let radius = radii.map(Double::value).fold(0.0, f64::max);
        bounds.min -= radius;
        bounds.max += radius;
    }
    Some(bounds)
}
