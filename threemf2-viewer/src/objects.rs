//! The objects of a file, to look at their data one by one.

use std::fmt;

use threemf2::model::domain::model::Model;
use threemf2::model::domain::object::{Object, ObjectType};
use threemf2::model::domain::types::{PathResource, ResourceId};
use threemf2::package::ThreemfPackage;
use threemf2_thumbnail::Scene;

use crate::Error;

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
        Self {
            part: part.cloned(),
            id: object.id,
            name: name.filter(|name| !name.trim().is_empty()),
            kind,
            object_type: object.objecttype.unwrap_or_default(),
        }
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
