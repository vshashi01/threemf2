//! Finds out how much space something takes.

use std::collections::HashMap;
use std::collections::hash_map::Entry;

use glam::{DMat4, Mat4, Vec3};
use threemf2::model::domain::boolean::BooleanOperation;
use threemf2_thumbnail::Scene;
use threemf2_thumbnail::parts::{
    Aabb, Base, BooleanSolid, BoundingBox, Displacement, Lattice, TriangleTree,
};

use super::record::Record;
use crate::Error;
use crate::bounds::SceneBounds;
use crate::displacement::{Shell, shells};
use crate::surface::ShaderSurface;

/// The displaced triangles of the bases of boolean shapes, by their displacement.
pub(super) type SolidShells<'s> = HashMap<*const Displacement, Vec<Shell<'s>>>;

/// Returns the shells of all bases that have any.
pub(super) fn solid_shells<'s>(scene: &'s Scene) -> SolidShells<'s> {
    let mut result = HashMap::new();
    for entry in scene.booleans() {
        if let Some((triangles, displacement)) = displaced_base(&entry.solid)
            && let Entry::Vacant(place) = result.entry(std::ptr::from_ref(displacement))
        {
            let order = triangles.order().iter().map(|i| *i as usize);
            let corners = triangles.triangles().iter().copied();
            place.insert(shells(order.zip(corners), displacement));
        }
    }
    result.retain(|_, shells: &mut Vec<_>| !shells.is_empty());
    result
}

/// Returns the mesh at the start of a boolean shape if it has a displacement.
fn displaced_base(solid: &BooleanSolid) -> Option<(&TriangleTree, &Displacement)> {
    match &solid.base {
        Base::Boolean(solid) => displaced_base(solid),
        Base::Mesh {
            triangles,
            displacement,
            ..
        } => Some((triangles, displacement.as_deref()?)),
    }
}

pub(super) fn base_shells<'s, 'a>(
    solid: &BooleanSolid,
    shells: &'a SolidShells<'s>,
) -> Option<&'a [Shell<'s>]> {
    let (_, displacement) = displaced_base(solid)?;
    shells
        .get(&std::ptr::from_ref(displacement))
        .map(Vec::as_slice)
}

/// Returns a box that contains a boolean shape, with the space that its surface can be displaced to.
pub(super) fn solid_bounds(solid: &BooleanSolid, transform: &Mat4, shells: &SolidShells) -> Aabb {
    let Some(displaced) = base_shells(solid, shells) else {
        return to_aabb(&solid.bounding_box(transform));
    };
    let base_transform = *transform * solid.base_transform;
    let unite = |a: Aabb, b: Aabb| a.union(&b);
    let mut bounds = match &solid.base {
        Base::Boolean(solid) => solid_bounds(solid, &base_transform, shells),
        Base::Mesh {
            triangles, lattice, ..
        } => {
            let transform = base_transform.as_dmat4();
            let mut bounds = mesh_bounds(triangles, &transform);
            if let Some(lattice) = lattice {
                bounds = unite(bounds, lattice_bounds(lattice, &transform));
            }
            let reach = displaced.iter().map(Shell::bounds);
            let reach = reach.fold(Aabb::EMPTY, unite);
            unite(bounds, outer_bounds(&Record::new(transform, &reach)))
        }
    };
    for operand in &solid.operands {
        let transform = (*transform * operand.transform).as_dmat4();
        let operand = mesh_bounds(&operand.triangles, &transform);
        bounds = match solid.operation {
            BooleanOperation::Union => unite(bounds, operand),
            BooleanOperation::Difference => bounds,
            BooleanOperation::Intersection => Aabb {
                min: bounds.min.max(operand.min),
                max: bounds.max.min(operand.max),
            },
        };
    }
    if bounds.min.cmple(bounds.max).all() {
        bounds
    } else {
        Aabb::EMPTY
    }
}

/// Returns the size of a scene.
pub(super) fn measure(
    scene: &Scene,
    surfaces: &[ShaderSurface],
    trees: &[&TriangleTree],
    shells: &[Vec<Shell>],
    solid_shells: &SolidShells,
) -> Result<SceneBounds, Error> {
    let displaced: Vec<(_, Vec<Vec3>)> = scene
        .meshes()
        .into_iter()
        .zip(shells)
        .filter(|(_, shells)| !shells.is_empty())
        .map(|((_, entries), shells)| (entries, shells.iter().flat_map(Shell::reach).collect()))
        .collect();
    let along = |transform: &Mat4| -> Result<Aabb, Error> {
        let bounds = scene.bounding_box(transform, trees)?;
        let mut bounds = Aabb {
            min: bounds.min,
            max: bounds.max,
        };
        for (entries, points) in &displaced {
            for entry in entries {
                let transform = *transform * entry.transform;
                for point in points {
                    bounds.include(transform.transform_point3(*point));
                }
            }
        }
        for entry in scene.booleans() {
            if base_shells(&entry.solid, solid_shells).is_some() {
                let solid =
                    solid_bounds(&entry.solid, &(*transform * entry.transform), solid_shells);
                bounds.min = bounds.min.min(solid.min);
                bounds.max = bounds.max.max(solid.max);
            }
        }
        for surface in surfaces {
            let (min, max) = (Vec3::from(surface.min), Vec3::from(surface.max));
            if !(min.cmple(max).all() && min.is_finite() && max.is_finite()) {
                return Err(Error::InvalidBounds);
            }
            let transform = *transform * surface.transform;
            for corner in 0..8 {
                let far = glam::BVec3::new(corner & 1 != 0, corner & 2 != 0, corner & 4 != 0);
                bounds.include(transform.transform_point3(Vec3::select(far, max, min)));
            }
        }
        Ok(bounds)
    };

    SceneBounds::measure(along)
}

/// Returns the exact box around a mesh.
pub(super) fn mesh_bounds(mesh: &TriangleTree, transform: &DMat4) -> Aabb {
    to_aabb(&mesh.bounding_box(transform))
}

/// Returns a box around a beam lattice. It is exact unless the lattice is cut or has flat ends.
pub(super) fn lattice_bounds(lattice: &Lattice, transform: &DMat4) -> Aabb {
    let transform = transform.as_mat4();
    let mut bounds = BoundingBox::default();
    bounds.expand_to_include_bounds(&lattice.surface.bounds(), &transform);
    bounds.intersect(&lattice.beams.bounding_box(&transform));
    to_aabb(&bounds)
}

pub(super) fn to_aabb(bounds: &BoundingBox) -> Aabb {
    Aabb {
        min: bounds.min,
        max: bounds.max,
    }
}

/// Returns a box around an object or part, in the coordinates that it is placed in.
pub(super) fn outer_bounds(part: &Record) -> Aabb {
    let mut bounds = Aabb::EMPTY;
    for corner in 0..8 {
        let far = glam::BVec3::new(corner & 1 != 0, corner & 2 != 0, corner & 4 != 0);
        let corner = Vec3::select(far, part.max, part.min).as_dvec3();
        bounds.include(part.world_from_local.transform_point3(corner).as_vec3());
    }
    bounds
}
