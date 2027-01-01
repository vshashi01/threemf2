//! Project files: the package that is worked on, with the files that were imported and the settings.
//!
//! A project is a ZIP archive with these files:
//!
//! - `project.json`: the version of the format, the settings, and the list of resources
//! - `content.3mf`: the package, as a normal 3MF file
//! - `resources/`: the files to take objects from, unchanged
//!
//! Nothing here depends on drawing or on the browser, so that it can become a crate of its own.

use std::collections::HashSet;
use std::io::{Cursor, Read, Write};
use std::sync::Arc;

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use threemf2::model::domain::model::Unit;
use threemf2::model::domain::types::PathResource;
use threemf2::package::{ReadLimits, ThreemfPackage};
use zip::result::ZipError;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::units::{unit_name, unit_with_name};
use crate::{
    Error, ImportItems, Imported, NodeKey, ObjectCopy, Undo, import_objects, save_package,
};

/// The newest version of the format. Anything that an older reader would lose needs a new one.
///
/// - 2: `objects` of resources. Projects without them are still written as version 1, so that older readers can use them.
const VERSION: u32 = 2;

const MANIFEST: &str = "project.json";
const CONTENT: &str = "content.3mf";
const RESOURCES: &str = "resources/";

/// What a project file holds.
#[derive(Debug, Clone)]
pub struct Project {
    /// The package that is worked on, and that becomes the finished 3MF file.
    pub content: ThreemfPackage,
    pub settings: ProjectSettings,
    resources: Arc<Vec<ProjectResource>>,
}

/// How a project is worked on. Nothing of it is in the finished 3MF file.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectSettings {
    /// The unit to work in, or `None` for the one of the package.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(serialize_with = "write_unit", deserialize_with = "read_unit")]
    pub unit: Option<Unit>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub platform: Option<ProjectPlatform>,
}

/// A file to take objects from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectResource {
    /// Stays the same as long as the resource is in the project.
    pub id: u32,
    /// The name of the file, or what the user has called it since.
    pub name: String,
    pub bytes: Arc<Vec<u8>>,
    /// The objects of it that are in the package.
    pub copies: Vec<ObjectCopy>,
}

/// The result of [`Project::use_objects`].
pub struct UsedObjects {
    /// How to undo it, except for the [copies](ProjectResource::copies) of the resource.
    pub undo: Undo,
    /// How many items the build has got.
    pub item_count: usize,
    /// The ids in the package, in the order of the wanted objects.
    pub ids: Vec<u32>,
}

/// The build platform of a project. All sizes are in millimeters, whatever the unit of the package is.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "shape",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum ProjectPlatform {
    Cuboid {
        width: f64,
        depth: f64,
        height: f64,
        origin: ProjectOrigin,
    },
    RoundedCuboid {
        width: f64,
        depth: f64,
        height: f64,
        corner_radius: f64,
        origin: ProjectOrigin,
    },
    Cylinder {
        diameter: f64,
        height: f64,
        origin: ProjectOrigin,
    },
}

/// Where the origin of the package is on the floor of the platform.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ProjectOrigin {
    Corner,
    Center,
}

/// `project.json`. Unknown fields are errors, as they would be lost when the project is saved again.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    version: u32,
    settings: ProjectSettings,
    resources: Vec<ManifestResource>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ManifestResource {
    id: u32,
    name: String,
    file: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    objects: Vec<ManifestObject>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ManifestObject {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    part: Option<String>,
    id: u32,
    copy: u32,
}

/// The only field that every version has.
#[derive(Deserialize)]
struct Header {
    version: u32,
}

impl Project {
    /// Returns a project without resources and with the default settings.
    pub fn new(content: ThreemfPackage) -> Self {
        Self {
            content,
            settings: ProjectSettings::default(),
            resources: Arc::default(),
        }
    }

    pub fn resources(&self) -> &[ProjectResource] {
        &self.resources
    }

    /// Adds a file and returns its id. A file with the same content is only kept once, with its first name.
    pub fn add_resource(&mut self, name: &str, bytes: Vec<u8>) -> Result<u32, Error> {
        if let Some(same) = self.resources.iter().find(|other| *other.bytes == bytes) {
            return Ok(same.id);
        }
        let last = self.resources.iter().map(|other| other.id).max();
        let id = last.unwrap_or(0).checked_add(1);
        let id = id.ok_or_else(|| Error::Project("there is no id left for another file".into()))?;
        Arc::make_mut(&mut self.resources).push(ProjectResource {
            id,
            name: name.into(),
            bytes: Arc::new(bytes),
            copies: Vec::new(),
        });
        Ok(id)
    }

    /// Returns a resource by its id.
    pub fn resource(&self, id: u32) -> Result<&ProjectResource, Error> {
        let mut resources = self.resources.iter();
        let resource = resources.find(|resource| resource.id == id);
        resource.ok_or_else(|| Error::Project(format!("there is no resource {id}")))
    }

    fn resource_mut(&mut self, id: u32) -> Result<&mut ProjectResource, Error> {
        self.resource(id)?;
        let mut resources = Arc::make_mut(&mut self.resources).iter_mut();
        let resource = resources.find(|resource| resource.id == id);
        resource.ok_or_else(|| Error::Project(format!("there is no resource {id}")))
    }

    /// Changes the name of a resource.
    pub fn rename_resource(&mut self, id: u32, name: &str) -> Result<(), Error> {
        let name = name.trim();
        if name.is_empty() {
            return Err(Error::Project("a resource needs a name".into()));
        }
        self.resource_mut(id)?.name = name.into();
        Ok(())
    }

    /// Removes a resource. What was taken from it stays in the package.
    pub fn remove_resource(&mut self, id: u32) -> Result<(), Error> {
        self.resource(id)?;
        Arc::make_mut(&mut self.resources).retain(|resource| resource.id != id);
        Ok(())
    }

    /// Takes objects from a resource into the package, see [`import_objects`]. Those that were taken before are used again,
    /// as they are now. `source` is the package in the resource.
    pub fn use_objects(
        &mut self,
        id: u32,
        source: &ThreemfPackage,
        objects: &[NodeKey],
        items: ImportItems,
        uuid: &str,
    ) -> Result<UsedObjects, Error> {
        let known = self.resource(id)?.copies.clone();
        let Imported {
            undo,
            item_count,
            copies,
        } = import_objects(&mut self.content, source, objects, &known, items, uuid)?;
        let ids = objects.iter().filter_map(|object| {
            let mut copies = copies.iter();
            let copy = copies.find(|c| (&c.part, Some(c.id)) == (&object.part, object.id));
            Some(copy?.copy)
        });
        let ids = ids.collect();
        self.resource_mut(id)?.copies = copies;
        Ok(UsedObjects {
            undo,
            item_count,
            ids,
        })
    }

    /// Forgets the copies that are not in the package anymore. Call this after every change, as their ids can be used for
    /// something else later.
    pub fn forget_missing_copies(&mut self) {
        let objects = self.content.root.resources.object.iter();
        let ids: HashSet<u32> = objects.map(|object| object.id).collect();
        let is_missing = |copy: &ObjectCopy| !ids.contains(&copy.copy);
        let mut copies = self.resources.iter().flat_map(|resource| &resource.copies);
        if copies.any(is_missing) {
            for resource in Arc::make_mut(&mut self.resources) {
                resource.copies.retain(|copy| !is_missing(copy));
            }
        }
    }

    /// Returns all resources for [`Self::restore_resources`], without copying them.
    pub fn shared_resources(&self) -> Arc<Vec<ProjectResource>> {
        self.resources.clone()
    }

    /// Sets the resources back to those from before.
    pub fn restore_resources(&mut self, resources: Arc<Vec<ProjectResource>>) {
        self.resources = resources;
    }

    /// Returns whether this is a project file, and not a 3MF file for example. It can still be damaged.
    pub fn is_project(file: &[u8]) -> bool {
        // An incomplete project would otherwise be taken for the 3MF file inside of it, which can still be complete. The
        // name of the first file comes after 30 bytes
        if file.starts_with(b"PK\x03\x04")
            && file
                .get(30..)
                .is_some_and(|rest| rest.starts_with(MANIFEST.as_bytes()))
        {
            return true;
        }
        // Another program may have written the files in another order
        ZipArchive::new(Cursor::new(file)).is_ok_and(|archive| {
            archive.index_for_name(MANIFEST).is_some() && archive.index_for_name(CONTENT).is_some()
        })
    }

    /// Writes the project as a file. The package loses what [`list_losses`](crate::list_losses) tells.
    pub fn write(&self) -> Result<Vec<u8>, Error> {
        if let Some(platform) = &self.settings.platform {
            platform.check()?;
        }
        let resources = self.resources.iter().map(|resource| ManifestResource {
            id: resource.id,
            name: resource.name.clone(),
            file: resource.path(),
            objects: resource.copies.iter().map(ManifestObject::new).collect(),
        });
        let has_copies = self.resources.iter().any(|r| !r.copies.is_empty());
        let manifest = Manifest {
            version: if has_copies { VERSION } else { 1 },
            settings: self.settings.clone(),
            resources: resources.collect(),
        };
        let manifest = serde_json::to_vec_pretty(&manifest).map_err(invalid)?;

        let mut archive = ZipWriter::new(Cursor::new(Vec::new()));
        let mut add = |name: &str, bytes: &[u8]| -> Result<(), ZipError> {
            // 3MF files are compressed already
            let method = match bytes.starts_with(b"PK") {
                true => CompressionMethod::Stored,
                false => CompressionMethod::Deflated,
            };
            let options = SimpleFileOptions::default().compression_method(method);
            archive.start_file(name, options)?;
            Ok(archive.write_all(bytes)?)
        };
        add(MANIFEST, &manifest).map_err(invalid)?;
        add(CONTENT, &save_package(&self.content)?).map_err(invalid)?;
        for resource in self.resources.iter() {
            add(&resource.path(), &resource.bytes).map_err(invalid)?;
        }
        Ok(archive.finish().map_err(invalid)?.into_inner())
    }

    /// Reads a project file.
    pub fn read(file: &[u8]) -> Result<Self, Error> {
        Self::read_with_limits(file, ReadLimits::default())
    }

    /// Reads a project file, unless more has to be unpacked than allowed. The limits apply to the files of the project,
    /// and once more to those inside of its package.
    pub fn read_with_limits(file: &[u8], limits: ReadLimits) -> Result<Self, Error> {
        let mut archive = ZipArchive::new(Cursor::new(file)).map_err(invalid)?;
        let mut left = limits.max_package_size();
        let mut unpack = |name: &str| -> Result<Vec<u8>, Error> {
            let entry = archive.by_name(name).map_err(|error| match error {
                ZipError::FileNotFound => Error::Project(format!("{name} is missing")),
                error => Error::Project(format!("{name}: {error}")),
            })?;
            // The size that the archive claims can be wrong
            let allowed = left.min(limits.max_part_size());
            let mut bytes = Vec::new();
            let mut entry = entry.take(allowed.saturating_add(1));
            let result = entry.read_to_end(&mut bytes);
            result.map_err(|error| Error::Project(format!("{name}: {error}")))?;
            let size = bytes.len() as u64;
            if size > allowed {
                return Err(Error::Project(format!("{name} is too large")));
            }
            left -= size;
            Ok(bytes)
        };

        let manifest = unpack(MANIFEST)?;
        // First, as nothing else has to make sense in another version
        let Header { version } = serde_json::from_slice(&manifest).map_err(invalid)?;
        if version > VERSION {
            return Err(Error::Project(
                "it was made with a newer version of the viewer".into(),
            ));
        }
        if version == 0 {
            return Err(Error::Project("there is no version 0".into()));
        }
        let manifest: Manifest = serde_json::from_slice(&manifest).map_err(invalid)?;
        if let Some(platform) = &manifest.settings.platform {
            platform.check()?;
        }

        let content = Cursor::new(unpack(CONTENT)?);
        let content = ThreemfPackage::from_reader_with_limits(content, true, limits)?;
        let mut ids = HashSet::new();
        let mut resources = Vec::new();
        for resource in manifest.resources {
            let ManifestResource {
                id,
                name,
                file,
                objects,
            } = resource;
            if !ids.insert(id) {
                return Err(Error::Project(format!("two resources have the id {id}")));
            }
            if !file.starts_with(RESOURCES) {
                return Err(Error::Project(format!("{file} is not a resource")));
            }
            let bytes = Arc::new(unpack(&file)?);
            let copies = objects.into_iter().map(ManifestObject::copy);
            resources.push(ProjectResource {
                id,
                name,
                bytes,
                copies: copies.collect::<Result<_, _>>()?,
            });
        }
        let mut project = Self {
            content,
            settings: manifest.settings,
            resources: Arc::new(resources),
        };
        // Another program may have changed the package
        project.forget_missing_copies();
        Ok(project)
    }
}

impl ManifestObject {
    fn new(copy: &ObjectCopy) -> Self {
        Self {
            part: copy.part.as_ref().map(ToString::to_string),
            id: copy.id,
            copy: copy.copy,
        }
    }

    fn copy(self) -> Result<ObjectCopy, Error> {
        let part = self.part.map(PathResource::try_from).transpose();
        Ok(ObjectCopy {
            part: part.map_err(invalid)?,
            id: self.id,
            copy: self.copy,
        })
    }
}

impl ProjectResource {
    /// Returns where the file is in the archive. Its own name is only used for the extension, as it can have characters
    /// that do not work everywhere.
    fn path(&self) -> String {
        let extension = self.name.rsplit_once('.').map(|(_, extension)| extension);
        let extension = extension.filter(|extension| {
            (1..=8).contains(&extension.len())
                && extension.bytes().all(|c| c.is_ascii_alphanumeric())
        });
        let extension = extension.unwrap_or("bin").to_ascii_lowercase();
        format!("{RESOURCES}{}.{extension}", self.id)
    }
}

impl ProjectPlatform {
    fn check(&self) -> Result<(), Error> {
        let (sizes, radius) = match *self {
            Self::Cuboid {
                width,
                depth,
                height,
                ..
            } => ([width, depth, height], 0.0),
            Self::RoundedCuboid {
                width,
                depth,
                height,
                corner_radius,
                ..
            } => ([width, depth, height], corner_radius),
            Self::Cylinder {
                diameter, height, ..
            } => ([diameter, diameter, height], 0.0),
        };
        let is_valid = |size: f64| size.is_finite() && size > 0.0;
        if !sizes.into_iter().all(is_valid) || !radius.is_finite() || radius < 0.0 {
            return Err(Error::Project(
                "the build platform has an impossible size".into(),
            ));
        }
        Ok(())
    }
}

fn write_unit<S: Serializer>(unit: &Option<Unit>, serializer: S) -> Result<S::Ok, S::Error> {
    unit.as_ref().map(unit_name).serialize(serializer)
}

fn read_unit<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<Unit>, D::Error> {
    let Some(name) = Option::<String>::deserialize(deserializer)? else {
        return Ok(None);
    };
    let unit = unit_with_name(&name);
    unit.map(Some)
        .ok_or_else(|| serde::de::Error::custom(format!("there is no unit {name}")))
}

fn invalid(error: impl std::fmt::Display) -> Error {
    Error::Project(error.to_string())
}
