//! The objects of a file, to look at their data one by one.

use std::fmt;

use threemf2::model::domain::boolean::BooleanOperation;
use threemf2::model::domain::metadata::MetadataGroup;
use threemf2::model::domain::model::Model;
use threemf2::model::domain::object::{Object, ObjectType};
use threemf2::model::domain::types::{PathResource, ResourceId, UuidResource};
use threemf2::package::ThreemfPackage;
use threemf2_thumbnail::Scene;

use crate::Error;
use crate::transfer::{transfer_enum, transfer_struct};

/// What an object is made of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ObjectKind {
    Mesh,
    /// A mesh object with a beam lattice, and maybe triangles.
    BeamLattice,
    DisplacementMesh,
    BooleanShape,
    Components,
    /// Something that this library does not know.
    Unknown,
}

impl fmt::Display for ObjectKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Mesh => "mesh",
            Self::BeamLattice => "beam lattice",
            Self::DisplacementMesh => "displacement mesh",
            Self::BooleanShape => "boolean shape",
            Self::Components => "components",
            Self::Unknown => "unknown",
        })
    }
}

/// An object of a file. Its text describes it for a list.
#[derive(Debug, Clone, PartialEq)]
pub struct ObjectInfo {
    /// The path of the model part with the object, or `None` for the root model.
    pub part: Option<PathResource>,
    /// Only unique within the model part.
    pub id: ResourceId,
    pub name: Option<String>,
    pub kind: ObjectKind,
    /// What the object is for.
    pub object_type: ObjectType,
    pub part_number: Option<String>,
    pub uuid: Option<String>,
    /// The names and values of its metadata.
    pub metadata: Vec<(String, String)>,
    /// What a boolean shape does with its operands.
    pub operation: Option<BooleanOperation>,
    pub counts: Counts,
}

transfer_enum!(ObjectKind {
    Mesh,
    BeamLattice,
    DisplacementMesh,
    BooleanShape,
    Components,
    Unknown,
});
transfer_struct!(ObjectInfo {
    part,
    id,
    name,
    kind,
    object_type,
    part_number,
    uuid,
    metadata,
    operation,
    counts,
});
transfer_struct!(Counts {
    vertices,
    triangles,
    beams,
    balls,
});

/// How much something is made of.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Counts {
    pub vertices: usize,
    pub triangles: usize,
    pub beams: usize,
    pub balls: usize,
}

impl Counts {
    fn new(object: &Object) -> Self {
        let mut counts = Self::default();
        let mut lattice = None;
        if let Some(mesh) = object.get_mesh() {
            counts.vertices = mesh.vertices.vertex.len();
            counts.triangles = mesh.triangles.triangle.len();
            lattice = mesh.beamlattice.as_ref();
        } else if let Some(mesh) = object.get_displacement_mesh() {
            counts.vertices = mesh.vertices.vertex.len();
            counts.triangles = mesh.triangles.triangle.len();
            lattice = mesh.beamlattice.as_ref();
        }
        if let Some(lattice) = lattice {
            counts.beams = lattice.beams.beam.len();
            counts.balls = lattice.balls.as_ref().map_or(0, |balls| balls.ball.len());
        }
        counts
    }
}

impl std::iter::Sum for Counts {
    fn sum<I: Iterator<Item = Self>>(counts: I) -> Self {
        counts.fold(Self::default(), |sum, counts| Self {
            vertices: sum.vertices + counts.vertices,
            triangles: sum.triangles + counts.triangles,
            beams: sum.beams + counts.beams,
            balls: sum.balls + counts.balls,
        })
    }
}

/// Returns the names and values of the metadata of an object or item.
pub(crate) fn metadata_entries(group: Option<&MetadataGroup>) -> Vec<(String, String)> {
    let entries = group.iter().flat_map(|group| &group.metadata);
    entries
        .map(|entry| {
            let value = entry.value.as_ref().map(ToString::to_string);
            (entry.name.to_string(), value.unwrap_or_default())
        })
        .collect()
}

impl fmt::Display for ObjectInfo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let kind = self.kind_text();
        match &self.name {
            Some(name) => write!(f, "{name} (object {}, {kind})", self.id)?,
            None => write!(f, "Object {} ({kind})", self.id)?,
        }
        match &self.part {
            Some(part) => write!(f, " in {part}"),
            None => Ok(()),
        }
    }
}

impl ObjectInfo {
    /// Returns what the object is made of, and its type if it is not a model.
    pub(crate) fn kind_text(&self) -> String {
        let object_type = match self.object_type {
            ObjectType::Model => return self.kind.to_string(),
            ObjectType::Support => "support",
            ObjectType::SolidSupport => "solid support",
            ObjectType::Surface => "surface",
            ObjectType::Other => "other",
        };
        format!("{object_type}, {}", self.kind)
    }

    pub(crate) fn is_support(&self) -> bool {
        matches!(
            self.object_type,
            ObjectType::Support | ObjectType::SolidSupport
        )
    }

    /// Returns true if the triangles do not have to enclose a solid.
    pub(crate) fn is_open(&self) -> bool {
        matches!(self.object_type, ObjectType::Support | ObjectType::Surface)
    }

    pub(crate) fn new(part: Option<&PathResource>, object: &Object) -> Self {
        let kind = if let Some(mesh) = object.get_mesh() {
            match mesh.beamlattice {
                Some(_) => ObjectKind::BeamLattice,
                None => ObjectKind::Mesh,
            }
        } else if object.get_displacement_mesh().is_some() {
            ObjectKind::DisplacementMesh
        } else if object.get_boolean_shape_object().is_some() {
            ObjectKind::BooleanShape
        } else if object.get_components_object().is_some() {
            ObjectKind::Components
        } else {
            ObjectKind::Unknown
        };
        let name = object.name.as_ref().map(ToString::to_string);
        let shape = object.get_boolean_shape_object();
        Self {
            part: part.cloned(),
            id: object.id,
            name: name.filter(|name| !name.trim().is_empty()),
            kind,
            object_type: object.objecttype.unwrap_or_default(),
            part_number: object.partnumber.as_ref().map(ToString::to_string),
            uuid: object.uuid.as_ref().and_then(UuidResource::to_string),
            metadata: metadata_entries(object.metadatagroup.as_ref()),
            operation: shape.map(|shape| shape.operation),
            counts: Counts::new(object),
        }
    }

    /// Returns the name of the base material of the whole object, if it has one.
    pub fn material(&self, package: &ThreemfPackage) -> Option<String> {
        let model = match &self.part {
            Some(part) => package.sub_models.get(part)?,
            None => &package.root,
        };
        let resources = &model.resources;
        let object = resources
            .object
            .iter()
            .find(|object| object.id == self.id)?;
        let mut materials = resources.basematerials.iter();
        let materials = materials.find(|materials| object.pid.get() == Some(materials.id))?;
        let material = materials
            .base
            .get(object.pindex.get().unwrap_or(0) as usize)?;
        Some(material.name.to_string())
    }

    /// Returns the data of the object as it is stored: in its own coordinates, with complete beam lattices,
    /// and with the base and all operands of boolean shapes.
    pub fn scene<'a>(&self, package: &'a ThreemfPackage) -> Result<Scene<'a>, Error> {
        Ok(Scene::from_object(package, self.part.as_ref(), self.id)?)
    }
}

/// Returns all objects of a package, also those that are not in the build: first those of the root model,
/// then those of the other model parts by their path.
pub fn list_objects(package: &ThreemfPackage) -> Vec<ObjectInfo> {
    let mut parts: Vec<(&PathResource, &Model)> = package.sub_models.iter().collect();
    parts.sort_by_key(|(path, _)| path.to_string());

    let root = std::iter::once((None, &package.root));
    let parts = parts.into_iter().map(|(path, model)| (Some(path), model));
    root.chain(parts)
        .flat_map(|(path, model)| {
            let objects = model.resources.object.iter();
            objects.map(move |object| ObjectInfo::new(path, object))
        })
        .collect()
}
