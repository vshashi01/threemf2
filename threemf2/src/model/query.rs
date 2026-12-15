//! Query API for inspecting model-level data with stable views.

#![allow(clippy::needless_lifetimes)]

use crate::model::domain::{
    beamlattice::{self},
    boolean::{self},
    build::Item,
    component::Components,
    displacement::{self},
    material::{self},
    mesh::Mesh,
    metadata::Metadata,
    model::{Model, Unit},
    object::{self, Object},
    resources::BaseMaterials,
    slice::{self},
    toolpath::{
        LaserSource, SyncGroup, ToolpathLayer, ToolpathProfile, ToolpathProfileModifier,
        ToolpathResource, ToolpathType,
    },
    toolpath_layer::{Hatch, Layer, Point, Point3d, Point6d, Segment, SegmentType},
    transform::Transform,
    triangle_set::TriangleSet,
};
use crate::model::{Color, OptionalResourceId, OptionalResourceIndex, UuidResource};
use crate::threemf_namespaces::ThreemfNamespace;

#[cfg(feature = "any")]
use crate::model::domain::any::AnyElement;
#[cfg(feature = "any")]
use crate::model::domain::any_extensions::{AnyExtensions, any_extensions_view_methods};

use std::{borrow::Cow, num::NonZeroU32};

/// Stable classification for object kinds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ObjectKindView {
    /// Object contains a triangle mesh.
    Mesh,
    /// Object is an assembly of components.
    Components,
    /// Object defines a boolean shape.
    BooleanShape,
    /// Object contains a displacement mesh.
    DisplacementMesh,
    /// Object shape is a foreign element (`xs:any`). Only produced with the `any` feature.
    Any,
}

/// Stable view over a model.
pub struct ModelView<'a> {
    model: &'a Model,
}

impl<'a> ModelView<'a> {
    pub(crate) fn new(model: &'a Model) -> Self {
        Self { model }
    }

    /// Returns the unit of measurement for the model.
    pub fn unit(&self) -> Unit {
        self.model.unit.clone().unwrap_or(Unit::Millimeter)
    }

    /// Returns the language of the model's text content (`xml:lang`), if any.
    pub fn lang(&self) -> Option<&'a str> {
        self.model.lang.as_deref()
    }

    /// Returns the number of objects in the model.
    pub fn object_count(&self) -> usize {
        self.model.resources.object.len()
    }

    /// Returns the number of items in the build.
    pub fn build_item_count(&self) -> usize {
        self.model.build.item.len()
    }

    /// Returns the UUID of the build, if any.
    pub fn build_uuid(&self) -> Option<Cow<'a, str>> {
        self.model.build.uuid.as_ref().map(|uuid| match uuid {
            #[cfg(feature = "uuid")]
            UuidResource::NotUuid(res) => Cow::Borrowed(res.as_ref()),
            #[cfg(feature = "uuid")]
            UuidResource::Uuid(uuid) => Cow::Owned(uuid.to_string()),
            #[cfg(not(feature = "uuid"))]
            UuidResource::MaybeUuid(res) => Cow::Borrowed(res.as_ref()),
        })
    }

    /// Returns the id of the toolpath resource selected for the build (`tp:toolpathid`), if any.
    pub fn build_toolpath_id(&self) -> Option<u32> {
        self.model.build.toolpathid.get()
    }

    /// Returns the number of toolpath resources in the model.
    pub fn toolpath_resource_count(&self) -> usize {
        self.model.resources.toolpathresource.len()
    }

    /// Returns the number of slice stacks in the model.
    pub fn slice_stack_count(&self) -> usize {
        self.model.resources.slicestack.len()
    }

    /// Returns the number of color groups in the model.
    pub fn color_group_count(&self) -> usize {
        self.model.resources.colorgroup.len()
    }

    /// Returns the number of texture 2D groups in the model.
    pub fn texture2d_group_count(&self) -> usize {
        self.model.resources.texture2dgroup.len()
    }

    /// Returns the number of texture 2D resources in the model.
    pub fn texture2d_count(&self) -> usize {
        self.model.resources.texture2d.len()
    }

    /// Returns the number of composite materials in the model.
    pub fn composite_materials_count(&self) -> usize {
        self.model.resources.compositematerials.len()
    }

    /// Returns the number of multi-properties in the model.
    pub fn multi_properties_count(&self) -> usize {
        self.model.resources.multiproperties.len()
    }

    /// Returns the number of base materials in the model.
    pub fn base_materials_count(&self) -> usize {
        self.model.resources.basematerials.len()
    }

    /// Returns the number of displacement 2D resources in the model.
    pub fn displacement2d_count(&self) -> usize {
        self.model.resources.displacement2d.len()
    }

    /// Returns the number of normal vector groups in the model.
    pub fn normvectorgroup_count(&self) -> usize {
        self.model.resources.normvectorgroup.len()
    }

    /// Returns the number of displacement 2D groups in the model.
    pub fn disp2dgroup_count(&self) -> usize {
        self.model.resources.disp2dgroup.len()
    }

    /// Returns the number of metadata entries in the model.
    pub fn metadata_count(&self) -> usize {
        self.model.metadata.len()
    }

    /// Returns an iterator over the metadata entries in the model.
    pub fn metadata_iter(&self) -> impl Iterator<Item = MetadataView<'a>> + '_ {
        self.model.metadata.iter().map(MetadataView::new)
    }

    /// Returns the required extensions for the model, if any.
    pub fn required_extensions(&self) -> Option<&[ThreemfNamespace]> {
        let extensions = self.model.requiredextensions.get();
        if extensions.is_empty() {
            None
        } else {
            Some(extensions)
        }
    }

    /// Returns the recommended extensions for the model, if any.
    pub fn recommended_extensions(&self) -> Option<&[ThreemfNamespace]> {
        let extensions = self.model.recommendedextensions.get();
        if extensions.is_empty() {
            None
        } else {
            Some(extensions)
        }
    }

    /// Returns an iterator over the namespaces used by the model.
    pub fn used_namespaces(&self) -> impl Iterator<Item = ThreemfNamespace> {
        self.model.used_namespaces().into_iter()
    }
}

/// Stable view over a metadata entry.
pub struct MetadataView<'a> {
    metadata: &'a Metadata,
}

impl<'a> MetadataView<'a> {
    pub(crate) fn new(metadata: &'a Metadata) -> Self {
        Self { metadata }
    }

    /// Returns the name of the metadata entry.
    pub fn name(&self) -> &str {
        self.metadata.name.as_ref()
    }

    /// Returns the namespace bound to the prefix of the name, such as the namespace of
    /// `slic3rpe` in `slic3rpe:Version3mf`; `None` for the names of the core specification.
    pub fn namespace(&self) -> Option<&str> {
        self.metadata.namespace.as_deref()
    }

    /// Returns the preserve flag of the metadata entry, if any.
    pub fn preserve(&self) -> Option<bool> {
        self.metadata.preserve.as_ref().map(|p| p.0)
    }

    /// Returns the value of the metadata entry, if any.
    pub fn value(&self) -> Option<&str> {
        self.metadata.value.as_ref().map(|v| v.as_ref())
    }
}

/// Stable view over a model object.
pub struct ObjectView<'a> {
    object: &'a Object,
}

impl<'a> ObjectView<'a> {
    pub(crate) fn new(object: &'a Object) -> Self {
        Self { object }
    }

    /// Returns the identifier of the object.
    pub fn id(&self) -> u32 {
        self.object.id
    }

    /// Returns the name of the object, if any.
    pub fn name(&self) -> Option<&'a str> {
        self.object.name.as_deref()
    }

    /// Returns the part number of the object, if any.
    pub fn part_number(&self) -> Option<&'a str> {
        self.object.partnumber.as_deref()
    }

    /// Returns the UUID of the object, if any.
    pub fn uuid(&self) -> Option<Cow<'a, str>> {
        self.object.uuid.as_ref().map(|uuid| match uuid {
            #[cfg(feature = "uuid")]
            super::UuidResource::NotUuid(res) => Cow::Borrowed(res.as_ref()),
            #[cfg(feature = "uuid")]
            super::UuidResource::Uuid(uuid) => Cow::Owned(uuid.to_string()),
            #[cfg(not(feature = "uuid"))]
            super::UuidResource::MaybeUuid(res) => Cow::Borrowed(res.as_ref()),
        })
    }

    /// Returns the type of the object.
    pub fn object_type(&self) -> object::ObjectType {
        self.object.objecttype.unwrap_or(object::ObjectType::Model)
    }

    /// Returns the kind of the object.
    pub fn kind(&self) -> ObjectKindView {
        match &self.object.kind {
            Some(object::ObjectKind::Mesh(_)) => ObjectKindView::Mesh,
            Some(object::ObjectKind::Components(_)) => ObjectKindView::Components,
            Some(object::ObjectKind::BooleanShape(_)) => ObjectKindView::BooleanShape,
            Some(object::ObjectKind::DisplacementMesh(_)) => ObjectKindView::DisplacementMesh,
            #[cfg(feature = "any")]
            Some(object::ObjectKind::Any(_)) => ObjectKindView::Any,
            None => panic!("Invalid object found"),
        }
    }

    /// Returns true if the object is a mesh.
    pub fn is_mesh(&self) -> bool {
        matches!(self.object.kind, Some(object::ObjectKind::Mesh(_)))
    }

    /// Returns true if the object is a components assembly.
    pub fn is_components(&self) -> bool {
        matches!(self.object.kind, Some(object::ObjectKind::Components(_)))
    }

    /// Returns true if the object is a boolean shape.
    pub fn is_boolean_shape(&self) -> bool {
        matches!(self.object.kind, Some(object::ObjectKind::BooleanShape(_)))
    }

    /// Returns true if the object shape is a foreign element. Requires the `any` feature.
    #[cfg(feature = "any")]
    pub fn is_any_shape(&self) -> bool {
        matches!(self.object.kind, Some(object::ObjectKind::Any(_)))
    }

    /// Returns true if the object is a displacement mesh.
    /// Returns true if the object is a displacement mesh.
    pub fn is_displacement_mesh(&self) -> bool {
        matches!(
            self.object.kind,
            Some(object::ObjectKind::DisplacementMesh(_))
        )
    }

    /// Returns the property group id of the object.
    pub fn pid(&self) -> OptionalResourceId {
        self.object.pid
    }

    /// Returns the property index of the object.
    pub fn pindex(&self) -> OptionalResourceIndex {
        self.object.pindex
    }

    /// Returns the slice path of the object, if any.
    pub fn slicepath(&self) -> Option<&str> {
        self.object.slicepath.as_ref().map(|p| p.as_str())
    }

    /// Returns the slice stack id of the object, if any.
    pub fn slicestack_id(&self) -> Option<u32> {
        self.object.slicestackid.get()
    }
}

/// Stable view over a mesh object.
pub struct MeshObjectView<'a> {
    object: &'a Object,
    mesh: &'a Mesh,
}

/// Stable view over a beam lattice.
#[derive(Debug, Clone, PartialEq)]
pub struct LatticeView<'a> {
    lattice: &'a beamlattice::BeamLattice,
}

/// Summary data for a beam lattice.
pub struct LatticeData {
    /// Number of beams in the lattice.
    pub beam_count: u32,
    /// Number of balls in the lattice.
    pub ball_count: u32,
    /// Minimum beam length.
    pub minlength: f64,
    /// Default beam radius.
    pub radius: f64,
    /// Optional clipping mesh object id.
    pub clipping_mesh_id: Option<NonZeroU32>,
    /// Clipping mode for the lattice.
    pub clippingmode: beamlattice::ClippingMode,
    /// Optional representation mesh object id.
    pub representation_mesh_id: Option<NonZeroU32>,
    /// Optional property group id.
    pub pid: Option<NonZeroU32>,
    /// Optional property index.
    pub pindex: Option<u32>,
    /// Optional ball radius.
    pub ball_radius: Option<f64>,
    /// Ball mode for the lattice.
    pub ball_mode: beamlattice::BallMode,
}

/// Stable view over a beam.
#[derive(Debug, Clone, PartialEq)]
pub struct BeamView {
    /// First vertex index.
    pub v1: u32,
    /// Second vertex index.
    pub v2: u32,
    /// Radius at the first vertex.
    pub r1: f64,
    /// Radius at the second vertex.
    pub r2: f64,
    /// Cap mode at the first vertex.
    pub cap1: beamlattice::CapMode,
    /// Cap mode at the second vertex.
    pub cap2: beamlattice::CapMode,
}

/// Stable view over a ball in a beam lattice.
#[derive(Debug, Clone, PartialEq)]
pub struct BallView {
    /// Vertex index where the ball is centered.
    pub vindex: u32,
    /// Radius of the ball.
    pub radius: f64,
    /// Optional property index.
    pub pindex: Option<u32>,
    /// Optional property group id.
    pub pid: Option<NonZeroU32>,
}

/// Stable view over a beam set.
pub struct BeamSetView<'a> {
    set: &'a beamlattice::BeamSet,
}

impl<'a> BeamSetView<'a> {
    /// Returns the name of the beam set, if any.
    pub fn name(&self) -> Option<&str> {
        self.set.name.as_ref().map(|n| n.as_ref())
    }

    /// Returns the identifier of the beam set, if any.
    pub fn identifier(&self) -> Option<&str> {
        self.set.identifier.as_ref().map(|i| i.as_ref())
    }

    /// Returns the number of beams in the set.
    pub fn beam_count(&self) -> u32 {
        self.set.refs.len() as u32
    }

    /// Returns an iterator over the beam indices in the set.
    pub fn beam_refs(&self) -> impl Iterator<Item = u32> + '_ {
        self.set.refs.iter().map(|r| r.index)
    }

    /// Returns the number of balls in the set.
    pub fn ball_count(&self) -> u32 {
        self.set.ballref.len() as u32
    }

    /// Returns an iterator over the ball indices in the set.
    pub fn ball_refs(&self) -> impl Iterator<Item = u32> + '_ {
        self.set.ballref.iter().map(|r| r.index)
    }
}

impl<'a> LatticeView<'a> {
    /// Returns summary data for the beam lattice.
    pub fn data(&self) -> LatticeData {
        LatticeData {
            beam_count: self.lattice.beams.beam.len() as u32,
            ball_count: self
                .lattice
                .balls
                .as_ref()
                .map_or_else(|| 0, |b| b.ball.len()) as u32,
            minlength: self.lattice.minlength.into(),
            radius: self.lattice.radius.into(),
            clipping_mesh_id: self.lattice.clippingmesh.into(),
            clippingmode: self
                .lattice
                .clippingmode
                .clone()
                .unwrap_or(beamlattice::ClippingMode::None),
            representation_mesh_id: self.lattice.representationmesh.into(),
            pid: self.lattice.pid.into(),
            pindex: self.lattice.pindex.into(),
            ball_radius: self.lattice.ballradius.map(f64::from),
            ball_mode: self
                .lattice
                .ballmode
                .clone()
                .unwrap_or(beamlattice::BallMode::None),
        }
    }

    /// Returns the number of beams in the lattice.
    pub fn beam_count(&self) -> usize {
        self.lattice.beams.beam.len()
    }

    /// Returns an iterator over the beams in the lattice.
    pub fn beams(&self) -> impl Iterator<Item = BeamView> {
        let default_radius = self.lattice.radius;
        let default_cap_mode = self
            .lattice
            .cap
            .clone()
            .unwrap_or(beamlattice::CapMode::Sphere);
        self.lattice.beams.beam.iter().map(move |beam| BeamView {
            v1: beam.v1,
            v2: beam.v2,
            r1: beam.r1.unwrap_or(default_radius).into(),
            r2: beam.r2.unwrap_or(default_radius).into(),
            cap1: beam.cap1.clone().unwrap_or(default_cap_mode.clone()),
            cap2: beam.cap2.clone().unwrap_or(default_cap_mode.clone()),
        })
    }

    /// Returns the number of balls in the lattice.
    pub fn ball_count(&self) -> usize {
        self.lattice
            .balls
            .as_ref()
            .map_or_else(|| 0, |b| b.ball.len())
    }

    /// Returns an iterator over the balls in the lattice, if any.
    pub fn balls(&self) -> Option<impl Iterator<Item = BallView>> {
        let default_ball_radius = self.lattice.ballradius.map_or(0.0, f64::from);
        self.lattice.balls.as_ref().map(|b| {
            b.ball.iter().map(move |ball| BallView {
                vindex: ball.vindex,
                radius: ball.r.map_or(default_ball_radius, f64::from),
                pindex: ball.p.into(),
                pid: ball.pid.into(),
            })
        })
    }

    /// Returns the number of beam sets in the lattice.
    pub fn beamset_count(&self) -> usize {
        self.lattice
            .beamsets
            .as_ref()
            .map_or_else(|| 0, |sets| sets.beamset.len())
    }

    /// Returns an iterator over the beam sets in the lattice, if any.
    pub fn beamsets(&self) -> Option<impl Iterator<Item = BeamSetView<'a>> + '_> {
        self.lattice
            .beamsets
            .as_ref()
            .map(|sets| sets.beamset.iter().map(|set| BeamSetView { set }))
    }
}

/// Stable view over a triangle set.
pub struct TriangleSetView<'a> {
    set: &'a TriangleSet,
}

impl<'a> TriangleSetView<'a> {
    /// Returns the name of the triangle set.
    pub fn name(&self) -> &str {
        self.set.name.as_ref()
    }

    /// Returns the identifier of the triangle set.
    pub fn identifier(&self) -> &str {
        self.set.identifier.as_ref()
    }

    /// Returns an iterator over the triangle indices in the set.
    pub fn triangles_iter(&self) -> impl Iterator<Item = u32> + '_ {
        self.set.triangle_ref.iter().map(|r| r.index).chain(
            self.set
                .triangle_refrange
                .iter()
                .flat_map(|range| range.startindex..=range.endindex),
        )
    }
}

impl<'a> MeshObjectView<'a> {
    pub(crate) fn from_object(object: &'a Object) -> Option<Self> {
        object.get_mesh().map(|mesh| Self { object, mesh })
    }

    /// Returns the identifier of the mesh object.
    pub fn id(&self) -> u32 {
        self.object.id
    }

    /// Returns the name of the mesh object, if any.
    pub fn name(&self) -> Option<&'a str> {
        self.object.name.as_deref()
    }

    /// Returns the property group id of the mesh object.
    pub fn pid(&self) -> OptionalResourceId {
        self.object.pid
    }

    /// Returns the property index of the mesh object.
    pub fn pindex(&self) -> OptionalResourceIndex {
        self.object.pindex
    }

    /// Returns the UUID of the mesh object, if any.
    pub fn uuid(&self) -> Option<Cow<'a, str>> {
        self.object
            .uuid
            .as_ref()
            .and_then(|uuid| uuid.to_string())
            .map(Cow::Owned)
    }

    /// Returns the number of vertices in the mesh.
    pub fn vertex_count(&self) -> usize {
        self.mesh.vertices.vertex.len()
    }

    /// Returns the number of triangles in the mesh.
    pub fn triangle_count(&self) -> usize {
        self.mesh.triangles.triangle.len()
    }

    /// Returns true if the mesh has a beam lattice.
    pub fn has_beamlattice(&self) -> bool {
        self.mesh.beamlattice.is_some()
    }

    /// Returns true if the mesh has triangle sets.
    pub fn has_triangle_sets(&self) -> bool {
        self.mesh.trianglesets.is_some()
    }

    /// Returns an iterator over the vertex positions in the mesh.
    pub fn vertices(&self) -> impl Iterator<Item = [f64; 3]> {
        self.mesh
            .vertices
            .vertex
            .iter()
            .map(|v| [v.x.value(), v.y.value(), v.z.value()])
    }

    /// Returns an iterator over the triangle vertex indices in the mesh.
    pub fn triangles(&self) -> impl Iterator<Item = [u32; 3]> {
        self.mesh
            .triangles
            .triangle
            .iter()
            .map(|t| [t.v1, t.v2, t.v3])
    }

    /// Returns an iterator over the triangle property data in the mesh.
    pub fn triangles_data(&self) -> impl Iterator<Item = [Option<u32>; 4]> {
        self.mesh
            .triangles
            .triangle
            .iter()
            .map(|t| [t.p1.into(), t.p2.into(), t.p3.into(), t.pid.into()])
    }

    /// Returns the number of triangle sets in the mesh.
    pub fn triangle_set_count(&self) -> usize {
        self.mesh
            .trianglesets
            .as_ref()
            .map_or_else(|| 0, |sets| sets.trianglesets.len())
    }

    /// Returns an iterator over the triangle sets in the mesh, if any.
    pub fn triangle_sets(&self) -> Option<impl Iterator<Item = TriangleSetView<'a>> + '_> {
        self.mesh
            .trianglesets
            .as_ref()
            .map(|sets| sets.trianglesets.iter().map(|set| TriangleSetView { set }))
    }

    /// Returns the beam lattice of the mesh, if any.
    pub fn lattice(&self) -> Option<LatticeView<'a>> {
        self.mesh
            .beamlattice
            .as_ref()
            .map(|b| LatticeView { lattice: b })
    }
}

/// Stable view over a displacement mesh object.
pub struct DisplacementMeshObjectView<'a> {
    object: &'a Object,
    mesh: &'a displacement::DisplacementMesh,
}

impl<'a> DisplacementMeshObjectView<'a> {
    pub(crate) fn from_object(object: &'a Object) -> Option<Self> {
        object
            .get_displacement_mesh()
            .map(|mesh| Self { object, mesh })
    }

    /// Returns the identifier of the displacement mesh object.
    pub fn id(&self) -> u32 {
        self.object.id
    }

    /// Returns the name of the displacement mesh object, if any.
    pub fn name(&self) -> Option<Cow<'a, str>> {
        self.object.name.as_deref().map(Cow::Borrowed)
    }

    /// Returns true if the displacement mesh has a beam lattice.
    pub fn has_beamlattice(&self) -> bool {
        self.mesh.beamlattice.is_some()
    }

    /// Returns true if the displacement mesh has triangle sets.
    pub fn has_triangle_sets(&self) -> bool {
        self.mesh.trianglesets.is_some()
    }

    /// Returns an iterator over the vertex positions in the displacement mesh.
    pub fn vertices(&self) -> impl Iterator<Item = [f64; 3]> {
        self.mesh
            .vertices
            .vertex
            .iter()
            .map(|v| [v.x.value(), v.y.value(), v.z.value()])
    }

    /// Returns an iterator over the triangle vertex indices in the displacement mesh.
    pub fn triangles(&self) -> impl Iterator<Item = [u32; 3]> {
        self.mesh
            .triangles
            .triangle
            .iter()
            .map(|t| [t.v1, t.v2, t.v3])
    }

    /// Returns an iterator over the triangle property data in the displacement mesh.
    pub fn triangles_data(&self) -> impl Iterator<Item = [Option<u32>; 4]> {
        self.mesh
            .triangles
            .triangle
            .iter()
            .map(|t| [t.p1.into(), t.p2.into(), t.p3.into(), t.pid.into()])
    }

    /// Returns an iterator over the triangle displacement data in the displacement mesh.
    pub fn triangles_displacement_data(&self) -> impl Iterator<Item = [Option<u32>; 4]> {
        self.mesh
            .triangles
            .triangle
            .iter()
            .map(|t| [t.d1.into(), t.d2.into(), t.d3.into(), t.did.into()])
    }

    /// Returns the number of triangle sets in the displacement mesh.
    pub fn triangle_set_count(&self) -> usize {
        self.mesh
            .trianglesets
            .as_ref()
            .map_or_else(|| 0, |sets| sets.trianglesets.len())
    }

    /// Returns an iterator over the triangle sets in the displacement mesh, if any.
    pub fn triangle_sets(&self) -> Option<impl Iterator<Item = TriangleSetView<'a>> + '_> {
        self.mesh
            .trianglesets
            .as_ref()
            .map(|sets| sets.trianglesets.iter().map(|set| TriangleSetView { set }))
    }

    /// Returns the beam lattice of the displacement mesh, if any.
    pub fn lattice(&self) -> Option<LatticeView<'a>> {
        self.mesh
            .beamlattice
            .as_ref()
            .map(|b| LatticeView { lattice: b })
    }
}

/// Stable view over a component entry.
pub struct ComponentView<'a> {
    objectid: u32,
    transform: Option<[f64; 16]>,
    path: Option<&'a str>,
    uuid: Option<Cow<'a, str>>,
    #[cfg(feature = "any")]
    any_extensions: &'a AnyExtensions,
}

impl<'a> ComponentView<'a> {
    /// Returns the object id of the component.
    pub fn object_id(&self) -> u32 {
        self.objectid
    }

    /// Returns the transform matrix of the component, if any.
    pub fn transform(&self) -> Option<[f64; 16]> {
        self.transform
    }

    /// Returns the path of the component, if any.
    pub fn path(&self) -> Option<&str> {
        self.path
    }

    /// Returns the UUID of the component, if any.
    pub fn uuid(&self) -> Option<&str> {
        self.uuid.as_deref()
    }
}

/// Stable view over a components object.
pub struct ComponentsObjectView<'a> {
    object: &'a Object,
    components: &'a Components,
}

impl<'a> ComponentsObjectView<'a> {
    pub(crate) fn from_object(object: &'a Object) -> Option<Self> {
        object
            .get_components_object()
            .map(|components| Self { object, components })
    }

    /// Returns the identifier of the components object.
    pub fn id(&self) -> u32 {
        self.object.id
    }

    /// Returns the name of the components object, if any.
    pub fn name(&self) -> Option<Cow<'a, str>> {
        self.object.name.as_deref().map(Cow::Borrowed)
    }

    /// Returns the number of components in the object.
    pub fn component_count(&self) -> usize {
        self.components.component.len()
    }

    /// Returns an iterator over the components in the object.
    pub fn components(&self) -> impl Iterator<Item = ComponentView<'a>> + '_ {
        self.components.component.iter().map(|c| ComponentView {
            objectid: c.objectid,
            #[cfg(feature = "any")]
            any_extensions: &c.any_extensions,
            transform: c.transform.as_ref().map(Transform::to_column_major_matrix),
            path: c.path.as_ref().map(|path| path.as_str()),
            uuid: c
                .uuid
                .as_ref()
                .and_then(|uuid| uuid.to_string())
                .map(Cow::Owned),
        })
    }
}

/// Stable view over a boolean operand.
pub struct BooleanOperandView<'a> {
    objectid: u32,
    transform: Option<[f64; 16]>,
    path: Option<&'a str>,
}

impl<'a> BooleanOperandView<'a> {
    /// Returns the object id of the operand.
    pub fn object_id(&self) -> u32 {
        self.objectid
    }

    /// Returns the transform matrix of the operand, if any.
    pub fn transform(&self) -> Option<[f64; 16]> {
        self.transform
    }

    /// Returns the path of the operand, if any.
    pub fn path(&self) -> Option<&str> {
        self.path
    }
}

/// Stable view over a boolean shape object.
pub struct BooleanShapeView<'a> {
    object: &'a Object,
    shape: &'a boolean::BooleanShape,
}

impl<'a> BooleanShapeView<'a> {
    pub(crate) fn from_object(object: &'a Object) -> Option<Self> {
        object
            .get_boolean_shape_object()
            .map(|shape| Self { object, shape })
    }

    /// Returns the identifier of the boolean shape object.
    pub fn id(&self) -> u32 {
        self.object.id
    }

    /// Returns the name of the boolean shape object, if any.
    pub fn name(&self) -> Option<&'a str> {
        self.object.name.as_deref()
    }

    /// Returns the base object id of the boolean shape.
    pub fn base_objectid(&self) -> u32 {
        self.shape.objectid
    }

    /// Returns the boolean operation of the shape.
    pub fn operation(&self) -> boolean::BooleanOperation {
        self.shape.operation
    }

    /// Returns true if the operation is a union.
    pub fn is_union(&self) -> bool {
        matches!(self.shape.operation, boolean::BooleanOperation::Union)
    }

    /// Returns true if the operation is a difference.
    pub fn is_difference(&self) -> bool {
        matches!(self.shape.operation, boolean::BooleanOperation::Difference)
    }

    /// Returns true if the operation is an intersection.
    pub fn is_intersection(&self) -> bool {
        matches!(
            self.shape.operation,
            boolean::BooleanOperation::Intersection
        )
    }

    /// Returns an iterator over the boolean operands in the shape.
    pub fn booleans(&self) -> impl Iterator<Item = BooleanOperandView<'a>> + '_ {
        self.shape.booleans.iter().map(|b| BooleanOperandView {
            objectid: b.objectid,
            transform: b.transform.as_ref().map(Transform::to_column_major_matrix),
            path: b.path.as_ref().map(|p| p.as_str()),
        })
    }
}

/// Stable view over an object whose shape is a foreign element (`xs:any`) instead of a mesh,
/// components, boolean shape or displacement mesh. Requires the `any` feature.
#[cfg(feature = "any")]
pub struct AnyShapeObjectView<'a> {
    object: &'a Object,
    shape: &'a AnyElement,
}

#[cfg(feature = "any")]
impl<'a> AnyShapeObjectView<'a> {
    pub(crate) fn from_object(object: &'a Object) -> Option<Self> {
        match &object.kind {
            Some(object::ObjectKind::Any(shape)) => Some(Self { object, shape }),
            _ => None,
        }
    }

    /// Returns the identifier of the object.
    pub fn id(&self) -> u32 {
        self.object.id
    }

    /// Returns the name of the object, if any.
    pub fn name(&self) -> Option<&'a str> {
        self.object.name.as_deref()
    }

    /// Returns the type of the object.
    pub fn object_type(&self) -> object::ObjectType {
        self.object.objecttype.unwrap_or(object::ObjectType::Model)
    }

    /// Returns the part number of the object, if any.
    pub fn part_number(&self) -> Option<&'a str> {
        self.object.partnumber.as_deref()
    }

    /// Returns the UUID of the object, if any.
    pub fn uuid(&self) -> Option<Cow<'a, str>> {
        self.object().uuid()
    }

    /// Returns the general view of the object, for example for its material properties.
    pub fn object(&self) -> ObjectView<'a> {
        ObjectView::new(self.object)
    }

    /// Returns the foreign element that defines the shape, with its full subtree.
    ///
    /// Use [`AnyElement::decode`] to read it into a type modelling the extension.
    pub fn shape(&self) -> &'a AnyElement {
        self.shape
    }

    /// Returns `true` if the shape element has namespace `ns` and local name `name`.
    pub fn is_shape(&self, ns: &str, name: &str) -> bool {
        self.shape.is(ns, name)
    }
}

/// Stable view over a build item.
pub struct ItemView<'a> {
    item: &'a Item,
}

impl<'a> ItemView<'a> {
    pub(crate) fn new(item: &'a Item) -> Self {
        Self { item }
    }

    /// Returns the object id of the build item.
    pub fn object_id(&self) -> u32 {
        self.item.objectid
    }

    /// Returns the transform matrix of the build item, if any.
    pub fn transform(&self) -> Option<[f64; 16]> {
        self.item
            .transform
            .as_ref()
            .map(Transform::to_column_major_matrix)
    }

    /// Returns the part number of the build item, if any.
    pub fn part_number(&self) -> Option<&str> {
        self.item.partnumber.as_deref()
    }

    /// Returns the path of the build item, if any.
    pub fn path(&self) -> Option<&str> {
        self.item.path.as_ref().map(|p| p.as_str())
    }

    /// Returns the UUID of the build item, if any.
    pub fn uuid(&self) -> Option<Cow<'a, str>> {
        self.item
            .uuid
            .as_ref()
            .and_then(|uuid| uuid.to_string())
            .map(Cow::Owned)
    }

    /// Foreign content (`xs:anyAttribute` / `xs:any`) of the build item. Requires the `any` feature.
    #[cfg(feature = "any")]
    pub fn any_extensions(&self) -> &'a AnyExtensions {
        &self.item.any_extensions
    }
}

#[cfg(feature = "any")]
any_extensions_view_methods!(ItemView);

/// Stable view over a slicestack reference.
pub struct SliceRefView<'a> {
    slicestack_id: u32,
    slicepath: &'a str,
    #[cfg(feature = "any")]
    any_extensions: &'a crate::model::domain::any_extensions::AnyAttributeExtensions,
}

impl<'a> SliceRefView<'a> {
    /// Returns the slice stack id of the reference.
    pub fn slicestack_id(&self) -> u32 {
        self.slicestack_id
    }

    /// Returns the slice path of the reference.
    pub fn slicepath(&self) -> &str {
        self.slicepath
    }
}

/// Stable view over a polygon.
pub struct PolygonView<'a> {
    polygon: &'a slice::Polygon,
    segment_count: usize,
}

impl<'a> PolygonView<'a> {
    /// Returns the number of segments in the polygon.
    pub fn segment_count(&self) -> usize {
        self.segment_count
    }

    /// Returns an iterator over the segment vertex pairs in the polygon.
    pub fn segments(self) -> impl Iterator<Item = [u32; 2]> {
        self.polygon
            .segment
            .iter()
            .scan(self.polygon.startv, |prev, s| {
                let pair = [*prev, s.v2];
                *prev = s.v2;
                Some(pair)
            })
    }

    /// Returns an iterator over the segment property data in the polygon.
    pub fn segments_data(self) -> impl Iterator<Item = [Option<u32>; 3]> {
        self.polygon
            .segment
            .iter()
            .map(|s| [s.p1.into(), s.p2.into(), s.pid.into()])
    }
}

/// Stable view over a slice.
pub struct SliceView<'a> {
    slice: &'a slice::Slice,
}

impl<'a> SliceView<'a> {
    fn new(slice: &'a slice::Slice) -> Self {
        Self { slice }
    }

    /// Returns the top Z position of the slice.
    pub fn ztop(&self) -> f64 {
        self.slice.ztop.value()
    }

    /// Returns the number of vertices in the slice, if any.
    pub fn vertex_count(&self) -> Option<usize> {
        self.slice.vertices.as_ref().map(|v| v.vertex.len())
    }

    /// Returns an iterator over the vertex positions in the slice, if any.
    pub fn vertices(&self) -> Option<impl Iterator<Item = [f64; 2]>> {
        self.slice
            .vertices
            .as_ref()
            .map(|v| v.vertex.iter().map(|v| [v.x.into(), v.y.into()]))
    }

    /// Returns the number of polygons in the slice.
    pub fn polygon_count(&self) -> usize {
        self.slice.polygon.len()
    }

    /// Returns an iterator over the polygons in the slice.
    pub fn polygons(&self) -> impl Iterator<Item = PolygonView<'a>> + '_ {
        self.slice.polygon.iter().map(|p| PolygonView {
            polygon: p,
            segment_count: p.segment.len(),
        })
    }
}

/// Stable view over a slice stack.
pub struct SliceStackView<'a> {
    stack: &'a slice::SliceStack,
}

impl<'a> SliceStackView<'a> {
    pub(crate) fn new(stack: &'a slice::SliceStack) -> Self {
        Self { stack }
    }

    /// Returns the identifier of the slice stack.
    pub fn id(&self) -> u32 {
        self.stack.id
    }

    /// Returns the bottom Z position of the slice stack, if any.
    pub fn zbottom(&self) -> Option<f64> {
        self.stack.zbottom.map(|d| d.value())
    }

    /// Returns true if the slice stack contains owned slices.
    pub fn has_owned_slices(&self) -> bool {
        self.stack.has_owned_slices()
    }

    /// Returns the number of slices in the stack.
    pub fn slice_count(&self) -> usize {
        self.stack.slice.len()
    }

    /// Returns the number of slice references in the stack.
    pub fn sliceref_count(&self) -> usize {
        self.stack.sliceref.len()
    }

    /// Returns an iterator over the slice references in the stack.
    pub fn slicerefs(&self) -> impl Iterator<Item = SliceRefView<'a>> + '_ {
        self.stack.sliceref.iter().map(|r| SliceRefView {
            slicestack_id: r.slicestackid,
            slicepath: r.slicepath.as_str(),
            #[cfg(feature = "any")]
            any_extensions: &r.any_extensions,
        })
    }

    /// Returns an iterator over the slices in the stack.
    pub fn slices(&self) -> impl Iterator<Item = SliceView<'a>> + '_ {
        self.stack.slice.iter().map(SliceView::new)
    }
}

/// Stable view over a color group.
pub struct ColorGroupView<'a> {
    group: &'a material::ColorGroup,
}

impl<'a> ColorGroupView<'a> {
    pub(crate) fn new(group: &'a material::ColorGroup) -> Self {
        Self { group }
    }

    /// Returns the identifier of the color group.
    pub fn id(&self) -> u32 {
        self.group.id
    }

    /// Returns the number of colors in the group.
    pub fn color_count(&self) -> usize {
        self.group.color.len()
    }

    /// Returns the color at the given index, if any.
    pub fn color_at(&self, index: usize) -> Option<Color> {
        self.group.color.get(index).map(|c| c.color)
    }
}

/// Stable view over a texture 2d group.
pub struct Texture2DGroupView<'a> {
    group: &'a material::Texture2DGroup,
}

impl<'a> Texture2DGroupView<'a> {
    pub(crate) fn new(group: &'a material::Texture2DGroup) -> Self {
        Self { group }
    }

    /// Returns the identifier of the texture 2D group.
    pub fn id(&self) -> u32 {
        self.group.id
    }

    /// Returns the texture id of the group.
    pub fn texid(&self) -> u32 {
        self.group.texid
    }

    /// Returns the number of texture coordinates in the group.
    pub fn texcoord_count(&self) -> usize {
        self.group.tex2coord.len()
    }

    /// Returns an iterator over the texture coordinates in the group.
    pub fn tex_coords(&self) -> impl Iterator<Item = [f64; 2]> {
        self.group
            .tex2coord
            .iter()
            .map(|t| [t.u.into(), t.v.into()])
    }
}

/// Stable view over composite materials.
pub struct CompositeMaterialsView<'a> {
    materials: &'a material::CompositeMaterials,
}

impl<'a> CompositeMaterialsView<'a> {
    pub(crate) fn new(materials: &'a material::CompositeMaterials) -> Self {
        Self { materials }
    }

    /// Returns the identifier of the composite materials.
    pub fn id(&self) -> u32 {
        self.materials.id
    }

    /// Returns the number of composite entries in the materials.
    pub fn composite_count(&self) -> usize {
        self.materials.composite.len()
    }
}

/// Stable view over multi-properties.
pub struct MultiPropertiesView<'a> {
    props: &'a material::MultiProperties,
}

impl<'a> MultiPropertiesView<'a> {
    pub(crate) fn new(props: &'a material::MultiProperties) -> Self {
        Self { props }
    }

    /// Returns the identifier of the multi-properties.
    pub fn id(&self) -> u32 {
        self.props.id
    }

    /// Returns the number of multi-property entries.
    pub fn multi_count(&self) -> usize {
        self.props.multi.len()
    }
}

/// Stable view over a texture2d resource.
pub struct Texture2DView<'a> {
    texture: &'a material::Texture2D,
}

impl<'a> Texture2DView<'a> {
    pub(crate) fn new(texture: &'a material::Texture2D) -> Self {
        Self { texture }
    }

    /// Returns the identifier of the texture 2D resource.
    pub fn id(&self) -> u32 {
        self.texture.id
    }

    /// Returns the path of the texture 2D resource.
    pub fn path(&self) -> &str {
        self.texture.path.as_str()
    }

    /// Returns the content type of the texture.
    pub fn content_type(&self) -> material::TextureContentType {
        self.texture.contenttype.clone()
    }

    /// Returns the tile style in the U direction.
    pub fn tile_style_u(&self) -> material::TileStyle {
        self.texture.tilestyleu.unwrap_or(material::TileStyle::Wrap)
    }

    /// Returns the tile style in the V direction.
    pub fn tile_style_v(&self) -> material::TileStyle {
        self.texture.tilestylev.unwrap_or(material::TileStyle::Wrap)
    }

    /// Returns the filter mode of the texture.
    pub fn filter(&self) -> material::Filter {
        self.texture.filter.unwrap_or(material::Filter::Auto)
    }
}

/// Stable view over a displacement2d resource.
pub struct Displacement2DView<'a> {
    displacement: &'a displacement::Displacement2D,
}

impl<'a> Displacement2DView<'a> {
    pub(crate) fn new(displacement: &'a displacement::Displacement2D) -> Self {
        Self { displacement }
    }

    /// Returns the identifier of the displacement 2D resource.
    pub fn id(&self) -> u32 {
        self.displacement.id
    }
}

/// Stable view over a norm vector group.
pub struct NormVectorGroupView<'a> {
    group: &'a displacement::NormVectorGroup,
}

impl<'a> NormVectorGroupView<'a> {
    pub(crate) fn new(group: &'a displacement::NormVectorGroup) -> Self {
        Self { group }
    }

    /// Returns the identifier of the normal vector group.
    pub fn id(&self) -> u32 {
        self.group.id
    }

    /// Returns an iterator over the normal vectors in the group.
    pub fn norm_vectors(&self) -> impl Iterator<Item = [f64; 3]> {
        self.group
            .normvector
            .iter()
            .map(|n| [n.x.into(), n.y.into(), n.z.into()])
    }
}

/// Stable view over a displacement 2d group.
pub struct Disp2DGroupView<'a> {
    group: &'a displacement::Disp2DGroup,
}

/// Stable view over a 2D displacement coordinate.
pub struct Disp2DCoordView {
    /// U texture coordinate.
    pub u: f64,
    /// V texture coordinate.
    pub v: f64,
    /// Index into the normal vector group.
    pub norm_index: u32,
    /// Scaling factor for displacement.
    pub f: f64,
}

impl<'a> Disp2DGroupView<'a> {
    pub(crate) fn new(group: &'a displacement::Disp2DGroup) -> Self {
        Self { group }
    }

    /// Returns the identifier of the displacement 2D group.
    pub fn id(&self) -> u32 {
        self.group.id
    }

    /// Returns the displacement map id of the group.
    pub fn displacement_map_id(&self) -> u32 {
        self.group.dispid
    }

    /// Returns the normal vector group id of the group.
    pub fn norm_vector_group_id(&self) -> u32 {
        self.group.nid
    }

    /// Returns the height of the displacement.
    pub fn height(&self) -> f64 {
        self.group.height.into()
    }

    /// Returns the offset of the displacement.
    pub fn offset(&self) -> f64 {
        self.group.offset.map_or(0.0, |o| o.into())
    }

    /// Returns an iterator over the displacement 2D coordinates in the group.
    pub fn disp_2d_coords(&self) -> impl Iterator<Item = Disp2DCoordView> {
        self.group.disp2dcoord.iter().map(|d| Disp2DCoordView {
            u: d.u.into(),
            v: d.v.into(),
            norm_index: d.n,
            f: d.f.map_or(0.0, |f| f.into()),
        })
    }
}

/// Stable view over base materials.
pub struct BaseMaterialsView<'a> {
    materials: &'a BaseMaterials,
}

impl<'a> BaseMaterialsView<'a> {
    pub(crate) fn new(materials: &'a BaseMaterials) -> Self {
        Self { materials }
    }

    /// Returns the identifier of the base materials.
    pub fn id(&self) -> u32 {
        self.materials.id
    }

    /// Returns the number of base materials entries.
    pub fn base_count(&self) -> usize {
        self.materials.base.len()
    }
}

/// Stable material property value.
#[derive(Debug, Clone, PartialEq)]
pub enum MaterialPropertyValue {
    /// Solid color property.
    Color(Color),
    /// Texture coordinate property.
    TextureCoord {
        /// U texture coordinate.
        u: f64,
        /// V texture coordinate.
        v: f64,
    },
    /// Composite material values.
    Composite {
        /// Composite material values.
        values: Vec<f64>,
    },
    /// Multi-property indices.
    Multi {
        /// Multi-property indices.
        indices: Vec<u32>,
    },
    /// Base material name and color.
    Base {
        /// Base material name.
        name: String,
        /// Base material display color.
        displaycolor: String,
    },
}

/// Returns a stable view over the given model.
pub fn get_model_view<'a>(model: &'a Model) -> ModelView<'a> {
    ModelView::new(model)
}

/// Returns a view over the object with the given id from the model, if found.
pub fn get_object_from_model<'a>(object_id: u32, model: &'a Model) -> Option<ObjectView<'a>> {
    model
        .resources
        .object
        .iter()
        .find(|o| o.id == object_id)
        .map(ObjectView::new)
}

/// Returns an iterator over all objects in the model.
pub fn get_objects_from_model<'a>(model: &'a Model) -> impl Iterator<Item = ObjectView<'a>> {
    model.resources.object.iter().map(ObjectView::new)
}

/// Returns an iterator over all mesh objects in the model.
pub fn get_mesh_objects_from_model<'a>(
    model: &'a Model,
) -> impl Iterator<Item = MeshObjectView<'a>> {
    model
        .resources
        .object
        .iter()
        .filter_map(MeshObjectView::from_object)
}

/// Returns an iterator over all displacement mesh objects in the model.
pub fn get_displacement_mesh_objects_from_model<'a>(
    model: &'a Model,
) -> impl Iterator<Item = DisplacementMeshObjectView<'a>> {
    model
        .resources
        .object
        .iter()
        .filter_map(DisplacementMeshObjectView::from_object)
}

/// Returns an iterator over all components objects in the model.
pub fn get_components_objects_from_model<'a>(
    model: &'a Model,
) -> impl Iterator<Item = ComponentsObjectView<'a>> {
    model
        .resources
        .object
        .iter()
        .filter_map(ComponentsObjectView::from_object)
}

/// Returns an iterator over all boolean shape objects in the model.
pub fn get_boolean_shape_objects_from_model<'a>(
    model: &'a Model,
) -> impl Iterator<Item = BooleanShapeView<'a>> {
    model
        .resources
        .object
        .iter()
        .filter_map(BooleanShapeView::from_object)
}

/// Returns an iterator over all objects whose shape is a foreign element. Requires the `any`
/// feature.
#[cfg(feature = "any")]
pub fn get_any_shape_objects_from_model<'a>(
    model: &'a Model,
) -> impl Iterator<Item = AnyShapeObjectView<'a>> {
    model
        .resources
        .object
        .iter()
        .filter_map(AnyShapeObjectView::from_object)
}

/// Returns an iterator over all build items in the model.
pub fn get_items_from_model<'a>(model: &'a Model) -> impl Iterator<Item = ItemView<'a>> {
    model.build.item.iter().map(ItemView::new)
}

/// Returns an iterator over all slice stacks in the model.
pub fn get_slice_stacks_from_model<'a>(
    model: &'a Model,
) -> impl Iterator<Item = SliceStackView<'a>> {
    model.resources.slicestack.iter().map(SliceStackView::new)
}

/// Returns a view over the slice stack with the given id from the model, if found.
pub fn get_slice_stack_from_model<'a>(
    slicestack_id: u32,
    model: &'a Model,
) -> Option<SliceStackView<'a>> {
    model
        .resources
        .slicestack
        .iter()
        .find(|s| s.id == slicestack_id)
        .map(SliceStackView::new)
}

/// Returns an iterator over all toolpath resources in the model.
pub fn get_toolpath_resources_from_model<'a>(
    model: &'a Model,
) -> impl Iterator<Item = ToolpathResourceView<'a>> {
    model
        .resources
        .toolpathresource
        .iter()
        .map(ToolpathResourceView::new)
}

/// Returns the toolpath resource with the given id from the model, if found.
pub fn get_toolpath_resource_from_model<'a>(
    toolpath_id: u32,
    model: &'a Model,
) -> Option<ToolpathResourceView<'a>> {
    model
        .resources
        .toolpathresource
        .iter()
        .find(|t| t.id == toolpath_id)
        .map(ToolpathResourceView::new)
}

/// Stable view over a toolpath resource (Toolpath extension).
#[derive(Clone, Copy)]
pub struct ToolpathResourceView<'a> {
    resource: &'a ToolpathResource,
}

impl<'a> ToolpathResourceView<'a> {
    pub(crate) fn new(resource: &'a ToolpathResource) -> Self {
        Self { resource }
    }

    /// Returns the identifier of the toolpath resource.
    pub fn id(&self) -> u32 {
        self.resource.id
    }

    /// Returns the UUID of the toolpath resource.
    pub fn uuid(&self) -> Option<Cow<'a, str>> {
        self.resource.uuid.to_string().map(Cow::Owned)
    }

    /// Returns the factor that scales the integer toolpath coordinates to document units.
    pub fn unit_factor(&self) -> f64 {
        self.resource.unitfactor.value()
    }

    /// Returns the kind of toolpath ([`ToolpathType::Planar`] if not given).
    pub fn toolpath_type(&self) -> ToolpathType {
        self.resource.toolpathtype.unwrap_or_default()
    }

    /// Returns the laser used when neither a segment nor its profile selects one, if declared.
    pub fn default_laser(&self) -> Option<u32> {
        self.resource
            .lasersources
            .as_ref()
            .and_then(|lasers| lasers.default_laser)
    }

    /// Returns an iterator over the laser sources of the machine.
    pub fn laser_sources(&self) -> impl Iterator<Item = &'a LaserSource> + use<'a> {
        self.resource
            .lasersources
            .iter()
            .flat_map(|lasers| &lasers.lasersource)
    }

    /// Returns the laser source with the given index, if declared.
    pub fn laser_source(&self, index: u32) -> Option<&'a LaserSource> {
        self.laser_sources().find(|laser| laser.index == index)
    }

    /// Returns an iterator over the laser sync groups.
    pub fn sync_groups(&self) -> impl Iterator<Item = &'a SyncGroup> + use<'a> {
        self.resource
            .lasersources
            .iter()
            .flat_map(|lasers| &lasers.syncgroup)
    }

    /// Returns the number of process profiles.
    pub fn profile_count(&self) -> usize {
        self.resource
            .toolpathprofiles
            .as_ref()
            .map_or(0, |profiles| profiles.toolpathprofile.len())
    }

    /// Returns an iterator over the process profiles.
    pub fn profiles(&self) -> impl Iterator<Item = ToolpathProfileView<'a>> + use<'a> {
        self.resource
            .toolpathprofiles
            .iter()
            .flat_map(|profiles| &profiles.toolpathprofile)
            .map(|profile| ToolpathProfileView { profile })
    }

    /// Returns the process profile with the given UUID, as a layer's `<profile>` references it.
    pub fn profile_by_uuid(&self, uuid: &str) -> Option<ToolpathProfileView<'a>> {
        self.profiles()
            .find(|profile| profile.uuid().as_deref() == Some(uuid))
    }

    /// Returns the bottom z of the first layer, in device units, if given.
    pub fn z_bottom(&self) -> Option<u32> {
        self.resource
            .toolpathlayers
            .as_ref()
            .and_then(|layers| layers.zbottom)
    }

    /// Returns the number of layers.
    pub fn layer_count(&self) -> usize {
        self.resource
            .toolpathlayers
            .as_ref()
            .map_or(0, |layers| layers.toolpathlayer.len())
    }

    /// Returns an iterator over the layer references, in execution order.
    pub fn layers(&self) -> impl Iterator<Item = ToolpathLayerView<'a>> + use<'a> {
        self.resource
            .toolpathlayers
            .iter()
            .flat_map(|layers| &layers.toolpathlayer)
            .map(|layer| ToolpathLayerView { layer })
    }
}

/// Stable view over a process profile of a toolpath resource.
pub struct ToolpathProfileView<'a> {
    profile: &'a ToolpathProfile,
}

impl<'a> ToolpathProfileView<'a> {
    /// Returns the UUID of the profile.
    pub fn uuid(&self) -> Option<Cow<'a, str>> {
        self.profile.uuid.to_string().map(Cow::Owned)
    }

    /// Returns the name of the profile.
    pub fn name(&self) -> &'a str {
        &self.profile.name
    }

    /// Returns the laser power, in W.
    pub fn laser_power(&self) -> Option<f64> {
        self.profile.laserpower.map(|v| v.value())
    }

    /// Returns the marking speed, in mm/s.
    pub fn laser_speed(&self) -> Option<f64> {
        self.profile.laserspeed.map(|v| v.value())
    }

    /// Returns the jump speed, in mm/s.
    pub fn jump_speed(&self) -> Option<f64> {
        self.profile.jumpspeed.map(|v| v.value())
    }

    /// Returns the focus offset, in mm.
    pub fn laser_focus(&self) -> Option<f64> {
        self.profile.laserfocus.map(|v| v.value())
    }

    /// Returns the spot radius, in mm.
    pub fn spot_radius(&self) -> Option<f64> {
        self.profile.spotradius.map(|v| v.value())
    }

    /// Returns the laser that marks with this profile, if set.
    pub fn laser_index(&self) -> Option<u32> {
        self.profile.laserindex
    }

    /// Returns the deposition speed, in mm/s.
    pub fn deposition_speed(&self) -> Option<f64> {
        self.profile.depositionspeed.map(|v| v.value())
    }

    /// Returns the bead width, in mm.
    pub fn bead_width(&self) -> Option<f64> {
        self.profile.beadwidth.map(|v| v.value())
    }

    /// Returns the bead height, in mm.
    pub fn bead_height(&self) -> Option<f64> {
        self.profile.beadheight.map(|v| v.value())
    }

    /// Returns the wait time before marking, in microseconds.
    pub fn pre_wait_time(&self) -> Option<f64> {
        self.profile.prewaittime.map(|v| v.value())
    }

    /// Returns the wait time after marking, in microseconds.
    pub fn post_wait_time(&self) -> Option<f64> {
        self.profile.postwaittime.map(|v| v.value())
    }

    /// Returns the modifiers of the profile.
    pub fn modifiers(&self) -> &'a [ToolpathProfileModifier] {
        &self.profile.modifier
    }
}

/// Stable view over a layer reference of a toolpath resource.
pub struct ToolpathLayerView<'a> {
    layer: &'a ToolpathLayer,
}

impl<'a> ToolpathLayerView<'a> {
    /// Returns the path of the layer part in the package.
    pub fn path(&self) -> &'a str {
        self.layer.path.as_str()
    }

    /// Returns the top z of the layer, in device units, if given.
    pub fn z_top(&self) -> Option<u32> {
        self.layer.ztop
    }
}

/// Stable view over a toolpath layer part ([`Layer`]).
///
/// Created on its own with [`LayerView::new`], or tied to the toolpath resource that lists the
/// layer with [`ToolpathResourceView::layer_view`]. The resource resolves what the layer only
/// references: the profiles, the laser that marks a segment and the unit factor of the
/// coordinates; without it, those methods return `None`.
#[derive(Clone, Copy)]
pub struct LayerView<'a> {
    layer: &'a Layer,
    resource: Option<ToolpathResourceView<'a>>,
}

impl<'a> LayerView<'a> {
    /// Creates a view over `layer` without its toolpath resource.
    pub fn new(layer: &'a Layer) -> Self {
        Self {
            layer,
            resource: None,
        }
    }

    /// Returns the toolpath resource the view is tied to, if any.
    pub fn resource(&self) -> Option<ToolpathResourceView<'a>> {
        self.resource
    }

    /// Returns the number of part references.
    pub fn part_count(&self) -> usize {
        self.layer
            .parts
            .as_ref()
            .map_or(0, |parts| parts.part.len())
    }

    /// Returns the part references as `(layer-local id, build item UUID)`.
    pub fn parts(&self) -> impl Iterator<Item = (u32, Option<String>)> + use<'a> {
        self.layer
            .parts
            .iter()
            .flat_map(|parts| &parts.part)
            .map(|part| (part.id, part.uuid.to_string()))
    }

    /// Returns the UUID of the build item with the layer-local part id `id`, if declared.
    pub fn part_uuid(&self, id: u32) -> Option<String> {
        self.layer
            .parts
            .iter()
            .flat_map(|parts| &parts.part)
            .find(|part| part.id == id)
            .and_then(|part| part.uuid.to_string())
    }

    /// Returns the number of profile references.
    pub fn profile_count(&self) -> usize {
        self.layer
            .profiles
            .as_ref()
            .map_or(0, |profiles| profiles.profile.len())
    }

    /// Returns the profile references as `(layer-local id, profile UUID)`.
    pub fn profiles(&self) -> impl Iterator<Item = (u32, Option<String>)> + use<'a> {
        self.layer
            .profiles
            .iter()
            .flat_map(|profiles| &profiles.profile)
            .map(|profile| (profile.id, profile.uuid.to_string()))
    }

    /// Returns the UUID of the profile with the layer-local profile id `id`, if declared.
    pub fn profile_uuid(&self, id: u32) -> Option<String> {
        self.layer
            .profiles
            .iter()
            .flat_map(|profiles| &profiles.profile)
            .find(|profile| profile.id == id)
            .and_then(|profile| profile.uuid.to_string())
    }

    /// Returns the profile of the toolpath resource that the layer-local profile id `id` refers
    /// to. Needs the resource.
    pub fn profile(&self, id: u32) -> Option<ToolpathProfileView<'a>> {
        let uuid = self.profile_uuid(id)?;
        self.resource?.profile_by_uuid(&uuid)
    }

    /// Returns the number of segments.
    pub fn segment_count(&self) -> usize {
        self.layer
            .segments
            .as_ref()
            .map_or(0, |segments| segments.segment.len())
    }

    /// Returns the segments, in execution order.
    pub fn segments(&self) -> impl Iterator<Item = SegmentView<'a>> + use<'a> {
        let layer = *self;
        self.layer
            .segments
            .iter()
            .flat_map(|segments| &segments.segment)
            .map(move |segment| SegmentView { segment, layer })
    }
}

impl<'a> ToolpathResourceView<'a> {
    /// Returns a view over `layer`, one of the layer parts of this resource, that resolves its
    /// profiles, lasers and unit factor with this resource.
    pub fn layer_view(&self, layer: &'a Layer) -> LayerView<'a> {
        LayerView {
            layer,
            resource: Some(*self),
        }
    }
}

/// Stable view over a segment of a toolpath layer.
#[derive(Clone, Copy)]
pub struct SegmentView<'a> {
    segment: &'a Segment,
    layer: LayerView<'a>,
}

impl<'a> SegmentView<'a> {
    /// Returns the geometry form of the segment.
    pub fn segment_type(&self) -> SegmentType {
        self.segment.segmenttype
    }

    /// Returns the layer-local profile id of the segment.
    pub fn profile_id(&self) -> u32 {
        self.segment.profileid
    }

    /// Returns the layer-local part id of the segment.
    pub fn part_id(&self) -> u32 {
        self.segment.partid
    }

    /// Returns the laser the segment selects itself, if any; see
    /// [`effective_laser_index`](Self::effective_laser_index).
    pub fn laser_index(&self) -> Option<u32> {
        self.segment.laserindex
    }

    /// Returns the id of the sync group the segment waits for, if any.
    pub fn laser_sync(&self) -> Option<u32> {
        self.segment.lasersync
    }

    /// Returns the estimated marking time, in microseconds.
    pub fn time_prediction(&self) -> Option<u32> {
        self.segment.timeprediction
    }

    /// Returns the estimated jump time to the start of the segment, in microseconds.
    pub fn jump_prediction(&self) -> Option<u32> {
        self.segment.jumpprediction
    }

    /// Returns the producer-defined grouping or ordering hint.
    pub fn tag(&self) -> Option<u32> {
        self.segment.tag
    }

    /// Returns the UUID of the build item the segment belongs to.
    pub fn part_uuid(&self) -> Option<String> {
        self.layer.part_uuid(self.segment.partid)
    }

    /// Returns the UUID of the segment's profile.
    pub fn profile_uuid(&self) -> Option<String> {
        self.layer.profile_uuid(self.segment.profileid)
    }

    /// Returns the segment's profile in the toolpath resource. Needs the resource.
    pub fn profile(&self) -> Option<ToolpathProfileView<'a>> {
        self.layer.profile(self.segment.profileid)
    }

    /// Returns the laser that marks the segment: its own `laserindex`, else its profile's, else
    /// the default laser of the resource. Without the resource, only the segment's own.
    pub fn effective_laser_index(&self) -> Option<u32> {
        self.segment
            .laserindex
            .or_else(|| self.profile().and_then(|profile| profile.laser_index()))
            .or_else(|| {
                self.layer
                    .resource
                    .and_then(|resource| resource.default_laser())
            })
    }

    /// Returns the planar points (loops and polylines), in device units.
    pub fn points(&self) -> &'a [Point] {
        &self.segment.point
    }

    /// Returns the hatch lines, in device units.
    pub fn hatches(&self) -> &'a [Hatch] {
        &self.segment.hatch
    }

    /// Returns the 3D points (3-axis polylines), in device units.
    pub fn points3d(&self) -> &'a [Point3d] {
        &self.segment.point3d
    }

    /// Returns the 6D points (6-axis polylines), in device units.
    pub fn points6d(&self) -> &'a [Point6d] {
        &self.segment.point6d
    }

    fn unit_factor(&self) -> Option<f64> {
        self.layer.resource.map(|resource| resource.unit_factor())
    }

    /// Returns the planar points as `[x, y]` in document units. Needs the resource.
    pub fn points_scaled(&self) -> Option<impl Iterator<Item = [f64; 2]> + use<'a>> {
        let f = self.unit_factor()?;
        Some(
            self.segment
                .point
                .iter()
                .map(move |p| [p.x as f64 * f, p.y as f64 * f]),
        )
    }

    /// Returns the hatch lines as `[x1, y1, x2, y2]` in document units. Needs the resource.
    pub fn hatches_scaled(&self) -> Option<impl Iterator<Item = [f64; 4]> + use<'a>> {
        let f = self.unit_factor()?;
        Some(self.segment.hatch.iter().map(move |h| {
            [
                h.x1 as f64 * f,
                h.y1 as f64 * f,
                h.x2 as f64 * f,
                h.y2 as f64 * f,
            ]
        }))
    }

    /// Returns the 3D points as `[x, y, z]` in document units. Needs the resource.
    pub fn points3d_scaled(&self) -> Option<impl Iterator<Item = [f64; 3]> + use<'a>> {
        let f = self.unit_factor()?;
        Some(
            self.segment
                .point3d
                .iter()
                .map(move |p| [p.x as f64 * f, p.y as f64 * f, p.z as f64 * f]),
        )
    }

    /// Returns the 6D points as (`[x, y, z]` in document units, normalized quaternion
    /// `[i, j, k, w]`). An all-zero quaternion, which cannot be normalized, is returned as is.
    /// Needs the resource.
    pub fn points6d_scaled(&self) -> Option<impl Iterator<Item = ([f64; 3], [f64; 4])> + use<'a>> {
        let f = self.unit_factor()?;
        Some(self.segment.point6d.iter().map(move |p| {
            let q = [p.i.value(), p.j.value(), p.k.value(), p.w.value()];
            let norm = q.iter().map(|v| v * v).sum::<f64>().sqrt();
            let q = if norm > 0.0 { q.map(|v| v / norm) } else { q };
            ([p.x as f64 * f, p.y as f64 * f, p.z as f64 * f], q)
        }))
    }
}

/// Returns an iterator over all color groups in the model.
pub fn get_color_groups_from_model<'a>(
    model: &'a Model,
) -> impl Iterator<Item = ColorGroupView<'a>> {
    model.resources.colorgroup.iter().map(ColorGroupView::new)
}

/// Returns a view over the color group with the given id from the model, if found.
pub fn get_color_group_by_id<'a>(
    colorgroup_id: u32,
    model: &'a Model,
) -> Option<ColorGroupView<'a>> {
    model
        .resources
        .colorgroup
        .iter()
        .find(|cg| cg.id == colorgroup_id)
        .map(ColorGroupView::new)
}

/// Returns an iterator over all texture 2D groups in the model.
pub fn get_texture2d_groups_from_model<'a>(
    model: &'a Model,
) -> impl Iterator<Item = Texture2DGroupView<'a>> {
    model
        .resources
        .texture2dgroup
        .iter()
        .map(Texture2DGroupView::new)
}

/// Returns a view over the texture 2D group with the given id from the model, if found.
pub fn get_texture2d_group_by_id<'a>(
    texture2dgroup_id: u32,
    model: &'a Model,
) -> Option<Texture2DGroupView<'a>> {
    model
        .resources
        .texture2dgroup
        .iter()
        .find(|tg| tg.id == texture2dgroup_id)
        .map(Texture2DGroupView::new)
}

/// Returns an iterator over all composite materials in the model.
pub fn get_composite_materials_from_model<'a>(
    model: &'a Model,
) -> impl Iterator<Item = CompositeMaterialsView<'a>> {
    model
        .resources
        .compositematerials
        .iter()
        .map(CompositeMaterialsView::new)
}

/// Returns a view over the composite materials with the given id from the model, if found.
pub fn get_composite_materials_by_id<'a>(
    compositematerials_id: u32,
    model: &'a Model,
) -> Option<CompositeMaterialsView<'a>> {
    model
        .resources
        .compositematerials
        .iter()
        .find(|cm| cm.id == compositematerials_id)
        .map(CompositeMaterialsView::new)
}

/// Returns an iterator over all multi-properties in the model.
pub fn get_multi_properties_from_model<'a>(
    model: &'a Model,
) -> impl Iterator<Item = MultiPropertiesView<'a>> {
    model
        .resources
        .multiproperties
        .iter()
        .map(MultiPropertiesView::new)
}

/// Returns a view over the multi-properties with the given id from the model, if found.
pub fn get_multi_properties_by_id<'a>(
    multiproperties_id: u32,
    model: &'a Model,
) -> Option<MultiPropertiesView<'a>> {
    model
        .resources
        .multiproperties
        .iter()
        .find(|mp| mp.id == multiproperties_id)
        .map(MultiPropertiesView::new)
}

/// Returns an iterator over all texture 2D resources in the model.
pub fn get_texture2ds_from_model<'a>(model: &'a Model) -> impl Iterator<Item = Texture2DView<'a>> {
    model.resources.texture2d.iter().map(Texture2DView::new)
}

/// Returns a view over the texture 2D resource with the given id from the model, if found.
pub fn get_texture2d_by_id<'a>(texture2d_id: u32, model: &'a Model) -> Option<Texture2DView<'a>> {
    model
        .resources
        .texture2d
        .iter()
        .find(|t| t.id == texture2d_id)
        .map(Texture2DView::new)
}

/// Returns an iterator over all displacement 2D resources in the model.
pub fn get_displacement2ds_from_model<'a>(
    model: &'a Model,
) -> impl Iterator<Item = Displacement2DView<'a>> {
    model
        .resources
        .displacement2d
        .iter()
        .map(Displacement2DView::new)
}

/// Returns a view over the displacement 2D resource with the given id from the model, if found.
pub fn get_displacement2d_by_id<'a>(
    displacement2d_id: u32,
    model: &'a Model,
) -> Option<Displacement2DView<'a>> {
    model
        .resources
        .displacement2d
        .iter()
        .find(|d| d.id == displacement2d_id)
        .map(Displacement2DView::new)
}

/// Returns an iterator over all normal vector groups in the model.
pub fn get_normvectorgroups_from_model<'a>(
    model: &'a Model,
) -> impl Iterator<Item = NormVectorGroupView<'a>> {
    model
        .resources
        .normvectorgroup
        .iter()
        .map(NormVectorGroupView::new)
}

/// Returns a view over the normal vector group with the given id from the model, if found.
pub fn get_normvectorgroup_by_id<'a>(
    normvectorgroup_id: u32,
    model: &'a Model,
) -> Option<NormVectorGroupView<'a>> {
    model
        .resources
        .normvectorgroup
        .iter()
        .find(|n| n.id == normvectorgroup_id)
        .map(NormVectorGroupView::new)
}

/// Returns an iterator over all displacement 2D groups in the model.
pub fn get_disp2dgroups_from_model<'a>(
    model: &'a Model,
) -> impl Iterator<Item = Disp2DGroupView<'a>> {
    model.resources.disp2dgroup.iter().map(Disp2DGroupView::new)
}

/// Returns a view over the displacement 2D group with the given id from the model, if found.
pub fn get_disp2dgroup_by_id<'a>(
    disp2dgroup_id: u32,
    model: &'a Model,
) -> Option<Disp2DGroupView<'a>> {
    model
        .resources
        .disp2dgroup
        .iter()
        .find(|d| d.id == disp2dgroup_id)
        .map(Disp2DGroupView::new)
}

/// Returns an iterator over all base materials in the model.
pub fn get_base_materials_from_model<'a>(
    model: &'a Model,
) -> impl Iterator<Item = BaseMaterialsView<'a>> {
    model
        .resources
        .basematerials
        .iter()
        .map(BaseMaterialsView::new)
}

/// Returns a view over the base materials with the given id from the model, if found.
pub fn get_base_materials_by_id<'a>(
    basematerials_id: u32,
    model: &'a Model,
) -> Option<BaseMaterialsView<'a>> {
    model
        .resources
        .basematerials
        .iter()
        .find(|bm| bm.id == basematerials_id)
        .map(BaseMaterialsView::new)
}

/// Resolves a material property from the model using the given property group id and index.
pub fn resolve_material_property<'a>(
    pid: OptionalResourceId,
    pindex: OptionalResourceIndex,
    model: &'a Model,
) -> Option<MaterialPropertyValue> {
    let pid = pid.get()?;
    let pindex = pindex.get()? as usize;

    if let Some(cg_ref) = get_color_group_by_id(pid, model) {
        return cg_ref
            .group
            .color
            .get(pindex)
            .map(|c| MaterialPropertyValue::Color(c.color));
    }

    if let Some(tg_ref) = get_texture2d_group_by_id(pid, model) {
        return tg_ref
            .group
            .tex2coord
            .get(pindex)
            .map(|tc| MaterialPropertyValue::TextureCoord {
                u: tc.u.value(),
                v: tc.v.value(),
            });
    }

    if let Some(cm_ref) = get_composite_materials_by_id(pid, model) {
        return cm_ref
            .materials
            .composite
            .get(pindex)
            .map(|c| MaterialPropertyValue::Composite {
                values: c.values.iter().map(|d| d.value()).collect(),
            });
    }

    if let Some(mp_ref) = get_multi_properties_by_id(pid, model) {
        return mp_ref
            .props
            .multi
            .get(pindex)
            .map(|m| MaterialPropertyValue::Multi {
                indices: m.pindices.iter().copied().collect(),
            });
    }

    if let Some(bm_ref) = get_base_materials_by_id(pid, model) {
        return bm_ref
            .materials
            .base
            .get(pindex)
            .map(|b| MaterialPropertyValue::Base {
                name: b.name.to_string(),
                displaycolor: b.displaycolor.to_string(),
            });
    }

    None
}

/// Returns the texture 2D resource associated with the given texture 2D group from the model, if found.
pub fn get_texture_for_group<'a>(
    texture2dgroup: &material::Texture2DGroup,
    model: &'a Model,
) -> Option<Texture2DView<'a>> {
    get_texture2d_by_id(texture2dgroup.texid, model)
}

#[cfg(feature = "any")]
mod any_views {
    use super::{
        AnyShapeObjectView, BaseMaterialsView, BeamSetView, BooleanShapeView, ColorGroupView,
        ComponentView, ComponentsObjectView, CompositeMaterialsView, Disp2DGroupView,
        Displacement2DView, DisplacementMeshObjectView, LatticeView, LayerView, MeshObjectView,
        MetadataView, ModelView, MultiPropertiesView, NormVectorGroupView, ObjectView, PolygonView,
        SegmentView, SliceRefView, SliceStackView, SliceView, Texture2DGroupView, Texture2DView,
        ToolpathLayerView, ToolpathProfileView, ToolpathResourceView, TriangleSetView,
    };
    use crate::model::domain::{
        any::AnyElement,
        any_extensions::{
            AnyAttributeExtensions, AnyElementExtensions, AnyExtensions, ItemAnyExtensions,
            ItemAttributeExtensions, any_extensions_view_methods, foreign_content_getters,
        },
        object::ObjectKind,
    };

    foreign_content_getters!(ModelView {
        /// Foreign content (`xs:anyAttribute` / trailing `xs:any`) of the `<model>` element.
        /// Requires the `any` feature.
        any_extensions: AnyExtensions = model.any_extensions,
        /// Foreign attributes of the `<build>` element. Requires the `any` feature.
        build_any_extensions: AnyAttributeExtensions = model.build.any_extensions,
        /// Foreign attributes and foreign resources of the `<resources>` element.
        /// Requires the `any` feature.
        resources_any_extensions: AnyExtensions = model.resources.any_extensions,
    });

    foreign_content_getters!(ObjectView {
        /// Foreign content (`xs:anyAttribute` / trailing `xs:any`) of the object.
        /// Requires the `any` feature.
        any_extensions: AnyExtensions = object.any_extensions,
    });

    impl<'a> ObjectView<'a> {
        /// The object shape, if it is a foreign element instead of a mesh, components, boolean
        /// shape or displacement mesh. Requires the `any` feature.
        pub fn any_shape(&self) -> Option<&'a AnyElement> {
            match &self.object.kind {
                Some(ObjectKind::Any(element)) => Some(element),
                _ => None,
            }
        }
    }

    foreign_content_getters!(MeshObjectView {
        /// Foreign content of the object. Requires the `any` feature.
        any_extensions: AnyExtensions = object.any_extensions,
        /// Foreign content (`xs:anyAttribute` / trailing `xs:any`) of the `<mesh>` element.
        /// Requires the `any` feature.
        mesh_any_extensions: AnyExtensions = mesh.any_extensions,
    });

    foreign_content_getters!(DisplacementMeshObjectView {
        /// Foreign content of the object. Requires the `any` feature.
        any_extensions: AnyExtensions = object.any_extensions,
    });

    foreign_content_getters!(ComponentsObjectView {
        /// Foreign content of the object. Requires the `any` feature.
        any_extensions: AnyExtensions = object.any_extensions,
        /// Foreign attributes of the `<components>` element. Requires the `any` feature.
        components_any_extensions: AnyAttributeExtensions = components.any_extensions,
    });

    foreign_content_getters!(BooleanShapeView {
        /// Foreign content of the object. Requires the `any` feature.
        any_extensions: AnyExtensions = object.any_extensions,
    });

    foreign_content_getters!(AnyShapeObjectView {
        /// Foreign content (`xs:anyAttribute` / trailing `xs:any`) of the object.
        /// Requires the `any` feature.
        any_extensions: AnyExtensions = object.any_extensions,
    });

    impl<'a> ComponentView<'a> {
        /// Foreign content (`xs:anyAttribute` / trailing `xs:any`) of the component.
        /// Requires the `any` feature.
        pub fn any_extensions(&self) -> &'a AnyExtensions {
            self.any_extensions
        }
    }

    any_extensions_view_methods!(ModelView);
    any_extensions_view_methods!(ObjectView);
    any_extensions_view_methods!(MeshObjectView);
    any_extensions_view_methods!(DisplacementMeshObjectView);
    any_extensions_view_methods!(ComponentsObjectView);
    any_extensions_view_methods!(BooleanShapeView);
    any_extensions_view_methods!(AnyShapeObjectView);
    any_extensions_view_methods!(ComponentView);

    foreign_content_getters!(MeshObjectView {
        /// Foreign attributes of the individual `<vertex>` entries, by entry index.
        /// Requires the `any` feature.
        vertex_any_extensions: ItemAttributeExtensions = mesh.vertices.vertex_any_extensions,
        /// Foreign attributes of the individual `<triangle>` entries, by entry index.
        /// Requires the `any` feature.
        triangle_any_extensions: ItemAttributeExtensions = mesh.triangles.triangle_any_extensions,
    });

    foreign_content_getters!(LatticeView {
        /// Foreign attributes and child elements of the individual `<b:beam>` entries, by entry index.
        /// Requires the `any` feature.
        beam_any_extensions: ItemAnyExtensions = lattice.beams.beam_any_extensions,
    });

    impl<'a> LatticeView<'a> {
        /// Foreign attributes and child elements of the individual `<b2:ball>` entries, by entry index, or `None` if the
        /// list is absent. Requires the `any` feature.
        pub fn ball_any_extensions(&self) -> Option<&'a ItemAnyExtensions> {
            self.lattice
                .balls
                .as_ref()
                .map(|balls| &balls.ball_any_extensions)
        }
    }

    foreign_content_getters!(BeamSetView {
        /// Foreign attributes and child elements of the individual `<b:ref>` entries, by entry index.
        /// Requires the `any` feature.
        ref_any_extensions: ItemAnyExtensions = set.refs_any_extensions,
        /// Foreign attributes and child elements of the individual `<b2:ballref>` entries, by entry index.
        /// Requires the `any` feature.
        ballref_any_extensions: ItemAnyExtensions = set.ballref_any_extensions,
    });

    foreign_content_getters!(TriangleSetView {
        /// Foreign attributes and child elements of the individual `<t:ref>` entries, by entry index.
        /// Requires the `any` feature.
        ref_any_extensions: ItemAnyExtensions = set.triangle_ref_any_extensions,
        /// Foreign attributes and child elements of the individual `<t:refrange>` entries, by entry index.
        /// Requires the `any` feature.
        refrange_any_extensions: ItemAnyExtensions = set.triangle_refrange_any_extensions,
    });

    foreign_content_getters!(SegmentView {
        /// Foreign attributes and child elements of the `<segment>` element. Requires the `any`
        /// feature.
        any_extensions: AnyExtensions = segment.any_extensions,
    });

    any_extensions_view_methods!(SegmentView);

    impl<'a> SegmentView<'a> {
        /// Foreign attributes of the individual points or lines of the segment's geometry, by
        /// entry index. Requires the `any` feature.
        pub fn entry_any_extensions(&self) -> &'a ItemAttributeExtensions {
            use crate::model::domain::toolpath_layer::SegmentType;

            match self.segment.segmenttype {
                SegmentType::Loop | SegmentType::Polyline => &self.segment.point_any_extensions,
                SegmentType::Hatch => &self.segment.hatch_any_extensions,
                SegmentType::Polyline3d => &self.segment.point3d_any_extensions,
                SegmentType::Polyline6d => &self.segment.point6d_any_extensions,
            }
        }
    }

    impl<'a> LayerView<'a> {
        /// Foreign attributes of the `<layer>` element. Requires the `any` feature.
        pub fn any_extensions(&self) -> &'a AnyAttributeExtensions {
            &self.layer.any_extensions
        }

        /// Foreign attributes of the `<segments>` element, if present. Requires the `any` feature.
        pub fn segments_any_extensions(&self) -> Option<&'a AnyAttributeExtensions> {
            self.layer
                .segments
                .as_ref()
                .map(|segments| &segments.any_extensions)
        }

        /// Foreign content of `<data>`, the vendor data of the layer, if present. Requires the
        /// `any` feature.
        pub fn data_any_extensions(&self) -> Option<&'a AnyExtensions> {
            self.layer.data.as_ref().map(|data| &data.any_extensions)
        }
    }

    foreign_content_getters!(ToolpathResourceView {
        /// Foreign attributes of the `<tp:toolpathresource>` element. Requires the `any` feature.
        any_extensions: AnyAttributeExtensions = resource.any_extensions,
    });

    impl<'a> ToolpathResourceView<'a> {
        /// Foreign content of `<tp:toolpathdata>`, the vendor data of the resource, if present.
        /// Requires the `any` feature.
        pub fn data_any_extensions(&self) -> Option<&'a AnyExtensions> {
            self.resource
                .toolpathdata
                .as_ref()
                .map(|data| &data.any_extensions)
        }
    }

    foreign_content_getters!(ToolpathProfileView {
        /// Foreign attributes of the `<tp:toolpathprofile>` element, such as machine-specific
        /// process parameters. Requires the `any` feature.
        any_extensions: AnyAttributeExtensions = profile.any_extensions,
    });

    foreign_content_getters!(ToolpathLayerView {
        /// Foreign attributes of the `<tp:toolpathlayer>` element. Requires the `any` feature.
        any_extensions: AnyAttributeExtensions = layer.any_extensions,
    });

    foreign_content_getters!(Texture2DGroupView {
        /// Foreign attributes of the individual `<m:tex2coord>` entries, by entry index.
        /// Requires the `any` feature.
        tex2coord_any_extensions: ItemAttributeExtensions = group.tex2coord_any_extensions,
    });

    foreign_content_getters!(MultiPropertiesView {
        /// Foreign attributes of the individual `<m:multi>` entries, by entry index.
        /// Requires the `any` feature.
        multi_any_extensions: ItemAttributeExtensions = props.multi_any_extensions,
    });

    foreign_content_getters!(NormVectorGroupView {
        /// Foreign attributes of the individual `<d:normvector>` entries, by entry index.
        /// Requires the `any` feature.
        normvector_any_extensions: ItemAttributeExtensions = group.normvector_any_extensions,
    });

    foreign_content_getters!(Disp2DGroupView {
        /// Foreign attributes of the individual `<d:disp2dcoord>` entries, by entry index.
        /// Requires the `any` feature.
        disp2dcoord_any_extensions: ItemAttributeExtensions = group.disp2dcoord_any_extensions,
    });

    impl<'a> SliceView<'a> {
        /// Foreign attributes of the individual `<s:vertex>` entries, by entry index, or `None` if the
        /// list is absent. Requires the `any` feature.
        pub fn vertex_any_extensions(&self) -> Option<&'a ItemAttributeExtensions> {
            self.slice
                .vertices
                .as_ref()
                .map(|vertices| &vertices.vertex_any_extensions)
        }
    }

    foreign_content_getters!(PolygonView {
        /// Foreign attributes of the individual `<s:segment>` entries, by entry index.
        /// Requires the `any` feature.
        segment_any_extensions: ItemAttributeExtensions = polygon.segment_any_extensions,
    });

    foreign_content_getters!(TriangleSetView {
        /// Foreign attributes and child elements of the triangle set (`<t:triangleset>`).
        /// Requires the `any` feature.
        any_extensions: AnyExtensions = set.any_extensions,
    });

    any_extensions_view_methods!(TriangleSetView);

    foreign_content_getters!(LatticeView {
        /// Foreign attributes and child elements of the beam lattice (`<b:beamlattice>`).
        /// Requires the `any` feature.
        any_extensions: AnyExtensions = lattice.any_extensions,
        /// Foreign child elements of `<b:beams>`. Requires the `any` feature.
        beams_any_extensions: AnyElementExtensions = lattice.beams.any_extensions,
    });

    impl<'a> LatticeView<'a> {
        /// Foreign child elements of `<b2:balls>`, if present. Requires the `any` feature.
        pub fn balls_any_extensions(&self) -> Option<&'a AnyElementExtensions> {
            self.lattice
                .balls
                .as_ref()
                .map(|balls| &balls.any_extensions)
        }

        /// Foreign child elements of `<b:beamsets>`, if present. Requires the `any` feature.
        pub fn beamsets_any_extensions(&self) -> Option<&'a AnyElementExtensions> {
            self.lattice
                .beamsets
                .as_ref()
                .map(|sets| &sets.any_extensions)
        }
    }

    any_extensions_view_methods!(LatticeView);

    foreign_content_getters!(BeamSetView {
        /// Foreign attributes and child elements of the beam set (`<b:beamset>`).
        /// Requires the `any` feature.
        any_extensions: AnyExtensions = set.any_extensions,
    });

    any_extensions_view_methods!(BeamSetView);

    foreign_content_getters!(SliceView {
        /// Foreign attributes and child elements of the slice (`<s:slice>`).
        /// Requires the `any` feature.
        any_extensions: AnyExtensions = slice.any_extensions,
    });

    any_extensions_view_methods!(SliceView);

    foreign_content_getters!(NormVectorGroupView {
        /// Foreign attributes and child elements of the normal vector group (`<d:normvectorgroup>`).
        /// Requires the `any` feature.
        any_extensions: AnyExtensions = group.any_extensions,
    });

    any_extensions_view_methods!(NormVectorGroupView);

    foreign_content_getters!(Disp2DGroupView {
        /// Foreign attributes and child elements of the displacement coordinate group (`<d:disp2dgroup>`).
        /// Requires the `any` feature.
        any_extensions: AnyExtensions = group.any_extensions,
    });

    any_extensions_view_methods!(Disp2DGroupView);

    foreign_content_getters!(SliceStackView {
        /// Foreign attributes of the slice stack (`<s:slicestack>`). Requires the `any` feature.
        any_extensions: AnyAttributeExtensions = stack.any_extensions,
    });

    impl<'a> SliceRefView<'a> {
        /// Foreign attributes of the slice reference (`<s:sliceref>`). Requires the `any` feature.
        pub fn any_extensions(&self) -> &'a AnyAttributeExtensions {
            self.any_extensions
        }
    }

    foreign_content_getters!(ColorGroupView {
        /// Foreign attributes of the color group (`<m:colorgroup>`). Requires the `any` feature.
        any_extensions: AnyAttributeExtensions = group.any_extensions,
    });

    foreign_content_getters!(Texture2DGroupView {
        /// Foreign attributes of the texture coordinate group (`<m:texture2dgroup>`). Requires the `any` feature.
        any_extensions: AnyAttributeExtensions = group.any_extensions,
    });

    foreign_content_getters!(CompositeMaterialsView {
        /// Foreign attributes of the composite materials (`<m:compositematerials>`). Requires the `any` feature.
        any_extensions: AnyAttributeExtensions = materials.any_extensions,
    });

    foreign_content_getters!(MultiPropertiesView {
        /// Foreign attributes of the multi properties (`<m:multiproperties>`). Requires the `any` feature.
        any_extensions: AnyAttributeExtensions = props.any_extensions,
    });

    foreign_content_getters!(Texture2DView {
        /// Foreign attributes of the texture (`<m:texture2d>`). Requires the `any` feature.
        any_extensions: AnyAttributeExtensions = texture.any_extensions,
    });

    foreign_content_getters!(Displacement2DView {
        /// Foreign attributes of the displacement texture (`<d:displacement2d>`). Requires the `any` feature.
        any_extensions: AnyAttributeExtensions = displacement.any_extensions,
    });

    foreign_content_getters!(BooleanShapeView {
        /// Foreign attributes and child elements of `<bo:booleanshape>`.
        /// Requires the `any` feature.
        shape_any_extensions: AnyExtensions = shape.any_extensions,
    });

    foreign_content_getters!(DisplacementMeshObjectView {
        /// Foreign attributes and child elements of `<d:displacementmesh>`.
        /// Requires the `any` feature.
        mesh_any_extensions: AnyExtensions = mesh.any_extensions,
        /// Foreign attributes of `<d:vertices>`. Requires the `any` feature.
        vertices_any_extensions: AnyAttributeExtensions = mesh.vertices.any_extensions,
        /// Foreign attributes of `<d:triangles>`. Requires the `any` feature.
        triangles_any_extensions: AnyAttributeExtensions = mesh.triangles.any_extensions,
    });

    foreign_content_getters!(MeshObjectView {
        /// Foreign attributes of `<vertices>`. Requires the `any` feature.
        vertices_any_extensions: AnyAttributeExtensions = mesh.vertices.any_extensions,
        /// Foreign attributes of `<triangles>`. Requires the `any` feature.
        triangles_any_extensions: AnyAttributeExtensions = mesh.triangles.any_extensions,
    });

    foreign_content_getters!(MetadataView {
        /// Foreign attributes of the `<metadata>` entry. Requires the `any` feature.
        any_extensions: AnyAttributeExtensions = metadata.any_extensions,
    });

    foreign_content_getters!(BaseMaterialsView {
        /// Foreign attributes of the base materials group (`<basematerials>`). Requires the `any` feature.
        any_extensions: AnyAttributeExtensions = materials.any_extensions,
    });

    impl<'a> BaseMaterialsView<'a> {
        /// Foreign attributes of the `<base>` entry at `index`, or `None` if there is no such
        /// entry. Requires the `any` feature.
        pub fn base_any_extensions(&self, index: usize) -> Option<&'a AnyAttributeExtensions> {
            self.materials
                .base
                .get(index)
                .map(|base| &base.any_extensions)
        }
    }

    impl<'a> MeshObjectView<'a> {
        /// Foreign attributes of `<t:trianglesets>`, if present. Requires the `any` feature.
        pub fn triangle_sets_any_extensions(&self) -> Option<&'a AnyAttributeExtensions> {
            self.mesh
                .trianglesets
                .as_ref()
                .map(|sets| &sets.any_extensions)
        }
    }
}

fn group_metadata<'a>(
    group: &'a Option<crate::model::domain::metadata::MetadataGroup>,
) -> &'a [Metadata] {
    group.as_ref().map_or(&[], |group| &group.metadata)
}

macro_rules! metadata_group_view_methods {
    ($view:ident, $($path:ident).+) => {
        impl<'a> $view<'a> {
            /// Returns the number of metadata entries in the `<metadatagroup>`.
            pub fn metadata_count(&self) -> usize {
                group_metadata(&self.$($path).+.metadatagroup).len()
            }

            /// Returns an iterator over the metadata entries in the `<metadatagroup>`.
            pub fn metadata_iter(&self) -> impl Iterator<Item = MetadataView<'a>> + use<'a> {
                group_metadata(&self.$($path).+.metadatagroup)
                    .iter()
                    .map(MetadataView::new)
            }

            /// Foreign attributes of the `<metadatagroup>`, or `None` if there is no group.
            /// Requires the `any` feature.
            #[cfg(feature = "any")]
            pub fn metadata_group_any_extensions(
                &self,
            ) -> Option<&'a crate::model::domain::any_extensions::AnyAttributeExtensions> {
                self.$($path).+.metadatagroup.as_ref().map(|group| &group.any_extensions)
            }
        }
    };
}

metadata_group_view_methods!(ItemView, item);
metadata_group_view_methods!(ObjectView, object);
metadata_group_view_methods!(MeshObjectView, object);
metadata_group_view_methods!(DisplacementMeshObjectView, object);
metadata_group_view_methods!(ComponentsObjectView, object);
metadata_group_view_methods!(BooleanShapeView, object);
#[cfg(feature = "any")]
metadata_group_view_methods!(AnyShapeObjectView, object);
