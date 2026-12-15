//! Builder API for constructing 3MF models programmatically.
//!
//! This module provides a builder based API to make 3MF Models.
//! The builder pattern makes it easy to construct complex 3D models with proper validation
//! and automatic handling of IDs, extensions, and relationships.
//!
//! # Overview
//!
//! The builder API is organized around several key builders:
//!
//! - [`ModelBuilder`] - Main entry point for creating 3MF models (root or sub-models)
//! - [`MeshObjectBuilder`] - Creates objects with triangle mesh geometry
//! - [`ComponentsObjectBuilder`] - Creates assembly objects that reference other objects
//! - [`BooleanObjectBuilder`] - Creates boolean shape objects for CSG operations
//! - [`BeamLatticeBuilder`] - Adds beam lattice structures to meshes
//! - [`BuildBuilder`] - Configures the build section (what gets printed)
//! - [`TriangleSetsBuilder`] - Organizes triangles into named groups
//!
//! # Root vs Sub-Models
//!
//! 3MF models can be either root models or sub-models:
//!
//! - **Root models** (`is_root = true`): Must have a `Build` section that specifies which
//!   objects should be printed. This is the main model file in a 3MF package.
//! - **Sub-models** (`is_root = false`): Cannot have a `Build` section. These are referenced
//!   by other models and stored in separate files within the 3MF package.
//!
//! # Production Extension
//!
//! The 3MF Production extension adds UUIDs for tracking objects through the manufacturing
//! process. When enabled via [`ModelBuilder::make_production_extension_required()`], the
//! builder enforces that all objects, components, build items, and builds have UUIDs set.
//!
//! # Automatic Extension Management
//!
//! The builder automatically detects and adds required 3MF extensions based on features used:
//!
//! - Beam lattice extension when beams are added
//! - Beam lattice balls extension when balls are used
//! - Boolean operations extension when boolean shapes are added
//! - Production extension when enabled
//! - Toolpath extension when toolpath resources are added or the build selects one
//! - Triangle sets as recommended extension
//!
//! # Type Safety
//!
//! The builder uses [`ObjectId`] as a type-safe wrapper around object IDs to prevent
//! accidental misuse of raw integer IDs. Object IDs are automatically assigned and managed
//! by the [`ModelBuilder`]. If you prefer to opt out of them, you can use the `from_builder` methods
//! to create and add custom objects based on specific object builders.

use thiserror::Error;

use crate::{
    model::domain::{
        beamlattice::{self},
        boolean::{self},
        build::{Build, Item},
        component::{Component, Components},
        displacement::{self},
        material::{self},
        mesh::{self},
        metadata::{Metadata, MetadataGroup},
        model::{self, Model, ThreemfExtensions},
        object::{self},
        resources::{Base, BaseMaterials, Resources},
        slice::{self},
        toolpath::{
            LaserSource, LaserSources, ModifierFactor, ModifierType, SyncGroup, ToolpathData,
            ToolpathLayer, ToolpathLayers, ToolpathProfile, ToolpathProfileModifier,
            ToolpathProfiles, ToolpathResource, ToolpathType,
        },
        toolpath_layer::{
            Hatch, Layer, LayerData, LayerPart, LayerParts, LayerProfile, LayerProfiles, Point,
            Point3d, Point6d, Segment, SegmentType, Segments,
        },
        transform::Transform,
        triangle_set,
    },
    threemf_namespaces::ThreemfNamespace,
};

pub use beamlattice::{BallMode, CapMode};
pub use boolean::BooleanOperation;
pub use model::Unit;
pub use object::ObjectType;
pub use slice::MeshResolution;

use crate::model::{
    Double, OptionalResourceId, OptionalResourceIndex, PathResource, PathResourceError, ResourceId,
    ResourceIdCollection, ResourceIndex, ResourceIndexCollection, StrResource, UuidResource,
};

#[cfg(feature = "any")]
use crate::model::domain::any::{AnyElement, is_foreign_namespace};
#[cfg(feature = "any")]
use crate::model::domain::any_extensions::any_extensions_builder_methods;
use crate::model::domain::any_extensions::foreign_content_accessor;
use crate::model::domain::any_extensions::{
    AnyAttributeExtensions, AnyElementExtensions, AnyError, AnyExtensions, ItemAnyExtensions,
    ItemAttributeExtensions,
};

use std::ops::{Deref, DerefMut};

/// A metadata entry as the builders' `add_metadata` / `add_namespaced_metadata` add it.
fn metadata_entry(name: StrResource, namespace: Option<&str>, value: Option<&str>) -> Metadata {
    Metadata {
        name,
        namespace: namespace.map(Into::into),
        preserve: None,
        value: value.map(Into::into),
        any_extensions: Default::default(),
    }
}

/// Errors that can occur when building a [`Model`].
///
/// These errors are returned from [`ModelBuilder::build()`] and related methods
/// when validation fails or invalid state is detected.
#[derive(Debug, Error, Clone)]
pub enum ModelError {
    /// Root model requires a Build section but none was added.
    ///
    /// Root models must have at least one build item. Call [`ModelBuilder::add_build()`]
    /// before calling [`ModelBuilder::build()`].
    #[error("Build is not set for the Model. Root Model and adding Build Items requires a Build!")]
    BuildItemNotSet,

    /// Attempted to add a Build section to a non-root model.
    ///
    /// Sub-models cannot have Build sections. Either create a root model
    /// (`is_root = true`) or don't call [`ModelBuilder::add_build()`].
    #[error("Build is not allowed in non-root Model")]
    BuildOnlyAllowedInRootModel,

    /// Error occurred while building the Build section.
    #[error("Something wrong when adding Build")]
    BuildError(#[from] BuildError),

    /// Error occurred while building a build item.
    #[error("Something wrong when adding Items")]
    ItemError(#[from] ItemError),

    /// A resource id is 0 or larger than the 3MF limit of 2,147,483,647.
    #[error("Resource id {0} is outside the valid range 1..=2147483647")]
    InvalidResourceId(ResourceId),
}

/// Errors related to the 3MF Production extension.
///
/// When the Production extension is enabled via [`ModelBuilder::make_production_extension_required()`],
/// all objects, components, build items, and builds must have UUIDs. Additionally, the `path`
/// attribute is only allowed when the Production extension is enabled.
#[derive(Debug, Error, Clone, Copy, PartialEq)]
pub enum ProductionExtensionError {
    /// Object is missing a UUID when Production extension is required.
    ///
    /// Call [`MeshObjectBuilder::uuid()`] or [`ComponentsObjectBuilder::uuid()`] to set it.
    #[error("Object Uuid is not set with Production extension enabled!")]
    ObjectUuidNotSet,

    /// Component is missing a UUID when Production extension is required.
    ///
    /// Call [`ComponentBuilder::uuid()`] when configuring the component.
    #[error("Component Uuid is not set with Production extension enabled!")]
    ComponentUuidNotSet,

    /// Build item is missing a UUID when Production extension is required.
    ///
    /// Use [`ModelBuilder::add_build_item_advanced()`] with [`ItemBuilder::uuid()`].
    #[error("Item Uuid is not set with Production extension enabled!")]
    ItemUuidNotSet,

    /// Build is missing a UUID when Production extension is required.
    ///
    /// Pass a UUID when calling [`ModelBuilder::add_build()`].
    #[error("Build Uuid is not set with Production extension enabled!")]
    BuildUuidNotSet,

    /// Component has a path set but Production extension is not enabled.
    ///
    /// Call [`ModelBuilder::make_production_extension_required()`] before setting paths.
    #[error("Component Path is set without Production extension enabled!")]
    PathUsedOnComponent,

    /// Build item has a path set but Production extension is not enabled.
    ///
    /// Call [`ModelBuilder::make_production_extension_required()`] before setting paths.
    #[error("Item Path is set without Production extension enabled!")]
    PathUsedOnItem,
}

/// Builder for constructing 3MF [`Model`] structs with a fluent API.
///
/// `ModelBuilder` is the main entry point for programmatically creating 3MF models.
/// It manages object IDs, validates relationships, and automatically handles 3MF
/// extensions based on features used.
///
/// # Root vs Sub-Models
///
/// Models can be either root models or sub-models:
///
/// - **Root models** (`is_root = true`): Must contain a Build section. This is the main
///   model file in a 3MF package (typically `/3D/3dmodel.model`).
/// - **Sub-models** (`is_root = false`): Cannot have a Build section. These are auxiliary
///   models referenced by the root model or other sub-models.
pub struct ModelBuilder {
    unit: Option<Unit>,
    lang: StrResource,
    requiredextensions: Vec<ThreemfNamespace>,
    recommendedextensions: Vec<ThreemfNamespace>,
    metadata: Vec<Metadata>,
    resources: ResourcesBuilder,
    build: Option<BuildBuilder>, //in submodels, Build item is not allowed

    // tracks if the model is intended as a root model
    // if true, Build is required
    // else adding Build is not allowed
    is_root: bool,

    // the id the next resource gets: resource ids are unique across all resource types
    next_resource_id: ResourceId,

    // tracks if the model requires production ext
    // ensures UUID is set at the minimum
    is_production_ext_required: bool,
    any_extensions: AnyExtensions,
}

#[cfg(feature = "any")]
any_extensions_builder_methods!(ModelBuilder);

impl ModelBuilder {
    /// Language (`xml:lang`) of models built without calling [`ModelBuilder::lang`].
    pub const DEFAULT_LANG: &str = "en-US";

    /// Marks `id` as used, so that later resources get higher ids. Resource ids are unique across
    /// all resource types of a model; an id set on a builder passed to a `*_from_builder` method
    /// moves the counter past it.
    fn claim_resource_id(&mut self, id: ResourceId) {
        self.next_resource_id = self.next_resource_id.max(id.saturating_add(1));
    }

    /// Create a new `ModelBuilder` with default values.
    ///
    /// # Parameters
    ///
    /// - `unit`: The unit of measurement for the model (e.g., [`Unit::Millimeter`])
    /// - `is_root`: Whether this is a root model (`true`) or sub-model (`false`)
    ///
    /// Root models must have a Build section, while sub-models cannot have one.
    /// The language (`xml:lang`) is [`ModelBuilder::DEFAULT_LANG`] until set with
    /// [`ModelBuilder::lang`].
    pub fn new(unit: Unit, is_root: bool) -> Self {
        Self {
            unit: Some(unit),
            lang: StrResource::new(Self::DEFAULT_LANG),
            requiredextensions: vec![],
            recommendedextensions: vec![],
            metadata: Vec::new(),
            resources: ResourcesBuilder::new(),
            build: None,
            is_root,
            next_resource_id: 1,
            is_production_ext_required: false,
            any_extensions: AnyExtensions::default(),
        }
    }

    /// Set the unit of measurement for the model.
    ///
    /// This can be called multiple times; the last value set will be used.
    pub fn unit(&mut self, unit: Unit) -> &mut Self {
        self.unit = Some(unit);
        self
    }

    /// Set the language of the model's text content (`xml:lang`), such as `de-DE`.
    ///
    /// Defaults to [`ModelBuilder::DEFAULT_LANG`]. This can be called multiple times; the last
    /// value set will be used.
    pub fn lang(&mut self, lang: &str) -> &mut Self {
        self.lang = StrResource::new(lang);
        self
    }

    /// Change whether this model is a root model or sub-model.
    ///
    /// - `true`: Root model (must have Build section)
    /// - `false`: Sub-model (cannot have Build section)
    pub fn make_root(&mut self, is_root: bool) -> &mut Self {
        self.is_root = is_root;
        self
    }

    /// Enable the 3MF Production extension and enforce UUID requirements.
    ///
    /// When the Production extension is enabled:
    /// - All objects must have UUIDs set via [`MeshObjectBuilder::uuid()`] or [`ComponentsObjectBuilder::uuid()`]
    /// - All components must have UUIDs set via [`ComponentBuilder::uuid()`]
    /// - The build must have a UUID passed to [`ModelBuilder::add_build()`]
    /// - All build items must have UUIDs set via [`ItemBuilder::uuid()`]
    /// - The `path` attribute becomes available on components and items
    ///
    /// This method validates that all existing objects, components, and build items
    /// already have UUIDs set. If any are missing, it returns an error.
    ///
    /// The Production extension namespace is automatically added to required extensions.
    ///
    /// # Errors
    ///
    /// Returns [`ProductionExtensionError`] if any existing objects, components, builds,
    /// or build items are missing required UUIDs.
    pub fn make_production_extension_required(
        &mut self,
    ) -> Result<&mut Self, ProductionExtensionError> {
        // at the time the production extension is set as required,
        // we should anyway check if existing items fulfil the contract
        //
        for o in &self.resources.objects {
            if o.uuid.is_none() {
                return Err(ProductionExtensionError::ObjectUuidNotSet);
            } else if let Some(kind) = &o.kind
                && let object::ObjectKind::Components(components) = kind
                && components.component.iter().any(|c| c.uuid.is_none())
            {
                return Err(ProductionExtensionError::ComponentUuidNotSet);
            }

            if let Some(build) = &self.build {
                if build.uuid.is_some() {
                    if build.items.iter().any(|i| i.uuid.is_none()) {
                        return Err(ProductionExtensionError::ItemUuidNotSet);
                    }
                } else {
                    return Err(ProductionExtensionError::BuildUuidNotSet);
                }
            }
        }
        self.is_production_ext_required = true;
        Ok(self)
    }

    /// Add a required 3MF extension to the model.
    ///
    /// Required extensions must be understood by readers to process the file.
    /// Some extensions are automatically added based on features used (e.g., beam lattice).
    pub fn add_required_extension(&mut self, extension: ThreemfNamespace) -> &mut Self {
        match extension {
            ThreemfNamespace::Core => self,
            _ => {
                self.requiredextensions.push(extension);
                self
            }
        }
    }

    /// Add a recommended 3MF extension to the model.
    ///
    /// Recommended extensions can be ignored by readers if not supported.
    /// Some extensions are automatically added based on features used (e.g., triangle sets).
    pub fn add_recommended_extension(&mut self, extension: ThreemfNamespace) -> &mut Self {
        match extension {
            ThreemfNamespace::Core => self,
            _ => {
                self.recommendedextensions.push(extension);
                self
            }
        }
    }

    /// Add metadata key-value pair to the model.
    ///
    /// Metadata provides information about the model such as application name,
    /// author, creation date, etc.
    ///
    /// # Parameters
    ///
    /// - `name`: The metadata key
    /// - `value`: The metadata value (or `None` for an empty value)
    pub fn add_metadata(&mut self, name: &str, value: Option<&str>) -> &mut Self {
        self.metadata.push(metadata_entry(name.into(), None, value));
        self
    }

    /// Add a vendor-defined metadata entry named `prefix:name`, whose `prefix` is bound to the
    /// namespace `ns`. Writing the model declares `xmlns:prefix="ns"` on `<model>`, as the core
    /// specification requires.
    pub fn add_namespaced_metadata(
        &mut self,
        prefix: &str,
        ns: &str,
        name: &str,
        value: Option<&str>,
    ) -> &mut Self {
        self.metadata.push(metadata_entry(
            format!("{prefix}:{name}").into(),
            Some(ns),
            value,
        ));
        self
    }

    foreign_content_accessor!(entry metadata_any_extensions_mut => metadata[]: AnyAttributeExtensions, "metadata");

    /// Direct access to the foreign attributes and foreign resources (`xs:any`) of
    /// `<resources>`. Foreign resources are written after the resources of this library.
    ///
    /// Content added here is checked when the model is written. Requires the `any` feature.
    #[cfg(feature = "any")]
    pub fn resources_any_extensions_mut(&mut self) -> &mut AnyExtensions {
        &mut self.resources.any_extensions
    }

    /// Direct access to the foreign attributes of `<build>`, or `None` before
    /// [`add_build()`](ModelBuilder::add_build) is called.
    ///
    /// Content added here is checked when the model is written. Requires the `any` feature.
    #[cfg(feature = "any")]
    pub fn build_any_extensions_mut(&mut self) -> Option<&mut AnyAttributeExtensions> {
        self.build.as_mut().map(|build| &mut build.any_extensions)
    }

    /// Selects the toolpath resource used to fabricate the build (`tp:toolpathid`, Toolpath
    /// extension).
    ///
    /// # Errors
    ///
    /// Returns [`ModelError::BuildItemNotSet`] if [`add_build()`](ModelBuilder::add_build) hasn't
    /// been called yet, and [`ModelError::InvalidResourceId`] for an id outside the 3MF range.
    pub fn build_toolpath_id(&mut self, id: ResourceId) -> Result<&mut Self, ModelError> {
        if !(1..=2_147_483_647).contains(&id) {
            return Err(ModelError::InvalidResourceId(id));
        }
        let build = self.build.as_mut().ok_or(ModelError::BuildItemNotSet)?;
        build.toolpathid = OptionalResourceId::new(id);
        Ok(self)
    }

    /// Add a toolpath resource (Toolpath extension) using a builder closure and return its id.
    ///
    /// The Toolpath extension is added to the required extensions. It also requires the Production
    /// extension, so call
    /// [`make_production_extension_required()`](ModelBuilder::make_production_extension_required)
    /// first.
    ///
    /// # Errors
    ///
    /// Returns [`ToolpathResourceError::ProductionNotRequired`] if the Production extension is not
    /// required yet, and otherwise the [`ToolpathResourceError`] of the closure or of the checks
    /// of [`ToolpathResourceBuilder`] when the resource is built.
    pub fn add_toolpath_resource<F>(&mut self, f: F) -> Result<ResourceId, ToolpathResourceError>
    where
        F: FnOnce(&mut ToolpathResourceBuilder) -> Result<(), ToolpathResourceError>,
    {
        if !self.is_production_ext_required {
            return Err(ToolpathResourceError::ProductionNotRequired);
        }
        let id = self.next_resource_id;
        let mut builder = ToolpathResourceBuilder::new(id);
        f(&mut builder)?;
        self.resources.toolpathresource.push(builder.build()?);
        self.claim_resource_id(id);
        Ok(id)
    }

    /// Add a mesh object to the model using a builder closure.
    ///
    /// The object is automatically assigned a unique [`ObjectId`] which is returned.
    /// Use this ID to reference the object in build items or components.
    ///
    /// # Parameters
    ///
    /// - `f`: A closure that configures the [`MeshObjectBuilder`]
    ///
    /// # Returns
    ///
    /// The auto-assigned [`ObjectId`] for the created object.
    pub fn add_mesh_object<F>(&mut self, f: F) -> Result<ObjectId, MeshObjectError>
    where
        F: FnOnce(&mut MeshObjectBuilder) -> Result<(), MeshObjectError>,
    {
        let id = ObjectId(self.next_resource_id);

        let mut obj_builder = MeshObjectBuilder::new(id, self.is_production_ext_required);
        f(&mut obj_builder)?;

        self.add_mesh_object_from_builder(obj_builder)
    }

    /// Add a mesh object from a pre-configured [`MeshObjectBuilder`].
    ///
    /// This is an advanced method for cases where you need to construct the builder
    /// separately. Most users should use [`add_mesh_object()`](ModelBuilder::add_mesh_object) instead.
    pub fn add_mesh_object_from_builder(
        &mut self,
        builder: MeshObjectBuilder,
    ) -> Result<ObjectId, MeshObjectError> {
        let id = builder.object_id;
        let object = builder.build()?;

        if let Some(mesh) = object.get_mesh() {
            self.set_recommended_namespaces_for_mesh(mesh);
        }

        self.resources.objects.push(object);
        self.claim_resource_id(id.0);

        Ok(id)
    }

    /// Add a displacement mesh object to the model using a builder closure.
    pub fn add_displacement_mesh_object<F>(
        &mut self,
        f: F,
    ) -> Result<ObjectId, DisplacementMeshObjectError>
    where
        F: FnOnce(&mut DisplacementMeshObjectBuilder) -> Result<(), DisplacementMeshObjectError>,
    {
        let id = ObjectId(self.next_resource_id);

        let mut obj_builder =
            DisplacementMeshObjectBuilder::new(id, self.is_production_ext_required);
        f(&mut obj_builder)?;

        self.add_displacement_mesh_object_from_builder(obj_builder)
    }

    /// Add a displacement mesh object from a pre-configured [`DisplacementMeshObjectBuilder`].
    pub fn add_displacement_mesh_object_from_builder(
        &mut self,
        builder: DisplacementMeshObjectBuilder,
    ) -> Result<ObjectId, DisplacementMeshObjectError> {
        let id = builder.object_id;
        let object = builder.build()?;

        if let Some(mesh) = object.get_displacement_mesh() {
            self.set_recommended_namespaces_for_triangle_sets(mesh.trianglesets.is_some());
        }

        self.resources.objects.push(object);
        self.claim_resource_id(id.0);

        Ok(id)
    }

    /// Add a components (assembly) object to the model using a builder closure.
    ///
    /// Components objects reference other objects to create assemblies or composed parts.
    /// Each component can have its own transform and references an existing object by ID.
    ///
    /// The object is automatically assigned a unique [`ObjectId`] which is returned.
    ///
    /// # Parameters
    ///
    /// - `f`: A closure that configures the [`ComponentsObjectBuilder`]
    ///
    /// # Returns
    ///
    /// The auto-assigned [`ObjectId`] for the created object.
    pub fn add_components_object<F>(&mut self, f: F) -> Result<ObjectId, ComponentsObjectError>
    where
        F: FnOnce(&mut ComponentsObjectBuilder) -> Result<(), ComponentsObjectError>,
    {
        let id = ObjectId(self.next_resource_id);

        let all_object_ids = self
            .resources
            .objects
            .iter()
            .map(|o| ObjectId(o.id))
            .collect::<Vec<_>>();

        let mut obj_builder =
            ComponentsObjectBuilder::new(id, &all_object_ids, self.is_production_ext_required);
        f(&mut obj_builder)?;

        self.add_composed_part_object_from_builder(obj_builder)
    }

    /// Add a components object from a pre-configured [`ComponentsObjectBuilder`].
    ///
    /// This is an advanced method for cases where you need to construct the builder
    /// separately. Most users should use [`add_components_object()`](ModelBuilder::add_components_object) instead.
    pub fn add_composed_part_object_from_builder(
        &mut self,
        builder: ComponentsObjectBuilder,
    ) -> Result<ObjectId, ComponentsObjectError> {
        let id = builder.object_id;
        let object = builder.build()?;

        self.resources.objects.push(object);
        self.claim_resource_id(id.0);

        Ok(id)
    }

    /// Add a boolean shape object to the model using a builder closure.
    ///
    /// Boolean shape objects define CSG (Constructive Solid Geometry) operations between
    /// a base object and one or more operand objects. The supported operations are:
    /// - **Union**: Merges shapes together
    /// - **Difference**: Subtracts operands from the base
    /// - **Intersection**: Keeps only the overlapping volume
    ///
    /// The object is automatically assigned a unique [`ObjectId`] which is returned.
    /// The boolean operations extension is automatically marked as required.
    ///
    /// # Parameters
    ///
    /// - `f`: A closure that configures the [`BooleanObjectBuilder`]
    ///
    /// # Returns
    ///
    /// The auto-assigned [`ObjectId`] for the created object.
    ///
    /// # Errors
    ///
    /// Returns [`BooleanShapeError`] if validation fails (e.g., missing base object,
    /// no operands, or missing UUID when Production extension is enabled).
    pub fn add_booleanshape_object<F>(&mut self, f: F) -> Result<ObjectId, BooleanShapeError>
    where
        F: FnOnce(&mut BooleanObjectBuilder) -> Result<(), BooleanShapeError>,
    {
        let id = ObjectId(self.next_resource_id);

        let mut obj_builder = BooleanObjectBuilder::new(id, self.is_production_ext_required);
        f(&mut obj_builder)?;

        self.add_booleanshape_object_from_builder(obj_builder)
    }

    /// Add a boolean shape object from a pre-configured [`BooleanObjectBuilder`].
    ///
    /// This is an advanced method for cases where you need to construct the builder
    /// separately. Most users should use [`add_booleanshape_object()`](ModelBuilder::add_booleanshape_object) instead.
    pub fn add_booleanshape_object_from_builder(
        &mut self,
        builder: BooleanObjectBuilder,
    ) -> Result<ObjectId, BooleanShapeError> {
        let id = builder.object_id;
        let object = builder.build()?;

        self.resources.objects.push(object);
        self.claim_resource_id(id.0);

        Ok(id)
    }

    /// Add an object whose shape is a foreign element (`xs:any`), as defined by a custom or
    /// future extension, using a builder closure. Requires the `any` feature.
    ///
    /// The object is automatically assigned a unique [`ObjectId`] which is returned. No
    /// extension is marked as required automatically; register the shape's namespace with
    /// [`add_required_extension()`](ModelBuilder::add_required_extension) if consumers must
    /// understand it.
    ///
    /// # Parameters
    ///
    /// - `f`: A closure that configures the [`AnyShapeObjectBuilder`]
    ///
    /// # Errors
    ///
    /// Returns [`AnyShapeObjectError`] if the shape is not set or not in a foreign namespace, or
    /// the UUID is missing when the Production extension is enabled.
    #[cfg(feature = "any")]
    pub fn add_any_shape_object<F>(&mut self, f: F) -> Result<ObjectId, AnyShapeObjectError>
    where
        F: FnOnce(&mut AnyShapeObjectBuilder) -> Result<(), AnyShapeObjectError>,
    {
        let id = ObjectId(self.next_resource_id);

        let mut obj_builder = AnyShapeObjectBuilder::new(id, self.is_production_ext_required);
        f(&mut obj_builder)?;

        self.add_any_shape_object_from_builder(obj_builder)
    }

    /// Add an object with a foreign shape from a pre-configured [`AnyShapeObjectBuilder`].
    /// Requires the `any` feature.
    ///
    /// This is an advanced method for cases where you need to construct the builder
    /// separately. Most users should use [`add_any_shape_object()`](ModelBuilder::add_any_shape_object) instead.
    #[cfg(feature = "any")]
    pub fn add_any_shape_object_from_builder(
        &mut self,
        builder: AnyShapeObjectBuilder,
    ) -> Result<ObjectId, AnyShapeObjectError> {
        let id = builder.object_id;
        let object = builder.build()?;

        self.resources.objects.push(object);
        self.claim_resource_id(id.0);

        Ok(id)
    }

    /// Add a Build section to the model.
    ///
    /// The Build section specifies which objects should be manufactured (printed).
    /// Only root models can have a Build section.
    ///
    /// After calling this method, use [`add_build_item()`](ModelBuilder::add_build_item) or
    /// [`add_build_item_advanced()`](ModelBuilder::add_build_item_advanced) to add objects
    /// to the build plate.
    ///
    /// # Parameters
    ///
    /// - `uuid`: Optional UUID for the build (required if Production extension is enabled)
    ///
    /// # Errors
    ///
    /// Returns [`ModelError::BuildOnlyAllowedInRootModel`] if called on a sub-model.
    /// Returns [`BuildError::BuildUuidNotSet`] if Production extension is enabled but no UUID is provided.
    pub fn add_build(&mut self, uuid: Option<UuidResource>) -> Result<&mut Self, ModelError> {
        if !self.is_root {
            return Err(ModelError::BuildOnlyAllowedInRootModel);
        }
        let mut build_builder = BuildBuilder::new();
        if let Some(uuid) = uuid {
            build_builder.uuid(uuid);
        }

        //check if the Build can be created at this time
        build_builder.can_build(self.is_production_ext_required)?;
        self.build = Some(build_builder);

        Ok(self)
    }

    /// Add a simple build item referencing an object by ID.
    ///
    /// The object will be added to the build plate with default settings (no transform,
    /// no partnumber, no UUID unless required by Production extension).
    ///
    /// # Parameters
    ///
    /// - `object_id`: The ID of the object to add to the build plate
    ///
    /// # Errors
    ///
    /// Returns [`ModelError::BuildItemNotSet`] if [`add_build()`](ModelBuilder::add_build) hasn't been called yet.
    pub fn add_build_item(&mut self, object_id: ObjectId) -> Result<&mut Self, ModelError> {
        self.add_build_item_advanced(object_id, |_| Ok(()))
    }

    /// Add a build item with advanced configuration.
    ///
    /// This method allows you to configure transforms, partnumber, UUID, and path
    /// for the build item using a closure.
    ///
    /// # Parameters
    ///
    /// - `object_id`: The ID of the object to add to the build plate
    /// - `f`: A closure that configures the [`ItemBuilder`]
    ///
    /// # Errors
    ///
    /// Returns [`ModelError::BuildItemNotSet`] if [`add_build()`](ModelBuilder::add_build) hasn't been called yet.
    /// Returns [`ModelError::ItemError`] if the closure returns an error or the item is invalid.
    pub fn add_build_item_advanced<F>(
        &mut self,
        object_id: ObjectId,
        f: F,
    ) -> Result<&mut Self, ModelError>
    where
        F: FnOnce(&mut ItemBuilder) -> Result<(), ItemError>,
    {
        match &mut self.build {
            Some(build) => {
                build.add_build_item(object_id, self.is_production_ext_required, f)?;

                Ok(self)
            }
            None => Err(ModelError::BuildItemNotSet),
        }
    }

    /// Add a slice stack to the model using a builder closure.
    ///
    /// Slice stacks contain 2.5D slice data (layers of 2D polygons) that can be
    /// referenced by objects. The slice stack ID is automatically assigned and returned.
    ///
    /// # Parameters
    ///
    /// - `f`: A closure that configures the [`SliceStackBuilder`]
    ///
    /// # Returns
    ///
    /// The assigned slice stack ID as [`ResourceId`]
    ///
    pub fn add_slice_stack<F>(&mut self, f: F) -> Result<SliceStackId, SliceStackBuilderError>
    where
        F: FnOnce(&mut SliceStackBuilder) -> Result<(), SliceStackBuilderError>,
    {
        let id = SliceStackId(self.next_resource_id);
        let mut builder = SliceStackBuilder::new(id);

        f(&mut builder)?;
        let slice_stack = builder.build()?;

        self.resources.slicestack.push(slice_stack);
        self.claim_resource_id(id.0);

        Ok(id)
    }

    /// Add a boolean shape object from a pre-configured [`BooleanObjectBuilder`].
    ///
    /// This is an advanced method for cases where you need to construct the builder
    /// separately. Most users should use [`add_booleanshape_object()`](ModelBuilder::add_booleanshape_object) instead.
    pub fn add_slice_stack_from_builder(
        &mut self,
        builder: SliceStackBuilder,
    ) -> Result<SliceStackId, SliceStackBuilderError> {
        let id = builder.id;
        let object = builder.build()?;

        self.resources.slicestack.push(object);
        self.claim_resource_id(id.0);

        Ok(SliceStackId(id.0))
    }

    /// Add a color group resource.
    pub fn add_color_group<F>(&mut self, f: F) -> ResourceId
    where
        F: FnOnce(&mut ColorGroupBuilder),
    {
        let id = self.next_resource_id;
        let mut builder = ColorGroupBuilder::new(id);
        f(&mut builder);
        self.resources.colorgroup.push(builder.build());
        self.claim_resource_id(id);
        id
    }

    /// Add a texture2d resource.
    pub fn add_texture2d<F>(&mut self, f: F) -> Result<ResourceId, Texture2DError>
    where
        F: FnOnce(&mut Texture2DBuilder) -> Result<(), Texture2DError>,
    {
        let id = self.next_resource_id;
        let mut builder = Texture2DBuilder::new(id);
        f(&mut builder)?;
        let texture = builder.build()?;
        self.resources.texture2d.push(texture);
        self.claim_resource_id(id);
        Ok(id)
    }

    /// Add a texture2d group resource.
    pub fn add_texture2d_group<F>(&mut self, f: F) -> Result<ResourceId, Texture2DGroupError>
    where
        F: FnOnce(&mut Texture2DGroupBuilder),
    {
        let id = self.next_resource_id;
        let mut builder = Texture2DGroupBuilder::new(id);
        f(&mut builder);
        let group = builder.build()?;
        self.resources.texture2dgroup.push(group);
        self.claim_resource_id(id);
        Ok(id)
    }

    /// Add a composite materials resource.
    pub fn add_composite_materials<F>(
        &mut self,
        f: F,
    ) -> Result<ResourceId, CompositeMaterialsError>
    where
        F: FnOnce(&mut CompositeMaterialsBuilder),
    {
        let id = self.next_resource_id;
        let mut builder = CompositeMaterialsBuilder::new(id);
        f(&mut builder);
        let materials = builder.build()?;
        self.resources.compositematerials.push(materials);
        self.claim_resource_id(id);
        Ok(id)
    }

    /// Add a multi-properties resource.
    pub fn add_multi_properties<F>(&mut self, f: F) -> Result<ResourceId, MultiPropertiesError>
    where
        F: FnOnce(&mut MultiPropertiesBuilder),
    {
        let id = self.next_resource_id;
        let mut builder = MultiPropertiesBuilder::new(id);
        f(&mut builder);
        let props = builder.build()?;
        self.resources.multiproperties.push(props);
        self.claim_resource_id(id);
        Ok(id)
    }

    /// Add a base materials resource.
    pub fn add_base_materials<F>(&mut self, f: F) -> ResourceId
    where
        F: FnOnce(&mut BaseMaterialsBuilder),
    {
        let id = self.next_resource_id;
        let mut builder = BaseMaterialsBuilder::new(id);
        f(&mut builder);
        self.resources.basematerials.push(builder.build());
        self.claim_resource_id(id);
        id
    }

    /// Add a displacement2d resource.
    pub fn add_displacement2d<F>(&mut self, f: F) -> Result<ResourceId, Displacement2DError>
    where
        F: FnOnce(&mut Displacement2DBuilder) -> Result<(), Displacement2DError>,
    {
        let id = self.next_resource_id;
        let mut builder = Displacement2DBuilder::new(id);
        f(&mut builder)?;
        let displacement = builder.build()?;
        self.resources.displacement2d.push(displacement);
        self.claim_resource_id(id);
        Ok(id)
    }

    /// Add a norm vector group resource.
    pub fn add_norm_vector_group<F>(&mut self, f: F) -> ResourceId
    where
        F: FnOnce(&mut NormVectorGroupBuilder),
    {
        let id = self.next_resource_id;
        let mut builder = NormVectorGroupBuilder::new(id);
        f(&mut builder);
        self.resources.normvectorgroup.push(builder.build());
        self.claim_resource_id(id);
        id
    }

    /// Add a displacement 2d group resource.
    pub fn add_disp2d_group<F>(&mut self, f: F) -> Result<ResourceId, Disp2DGroupError>
    where
        F: FnOnce(&mut Disp2DGroupBuilder),
    {
        let id = self.next_resource_id;
        let mut builder = Disp2DGroupBuilder::new(id);
        f(&mut builder);
        let group = builder.build()?;
        self.resources.disp2dgroup.push(group);
        self.claim_resource_id(id);
        Ok(id)
    }

    /// Build the final [`Model`].
    ///
    /// This consumes the builder and performs final validation:
    /// - Root models must have a Build section
    /// - Sub-models must not have a Build section
    /// - All required extensions are added automatically
    ///
    /// # Errors
    ///
    /// Returns [`ModelError`] if validation fails.
    pub fn build(self) -> Result<Model, ModelError> {
        let required_extensions = self.process_required_extensions();

        let requiredextensions = ThreemfExtensions::new(&required_extensions);
        let recommendedextensions = ThreemfExtensions::new(&self.recommendedextensions);

        if self.is_root && self.build.is_none() {
            return Err(ModelError::BuildItemNotSet);
        }

        if !self.is_root && self.build.is_some() {
            return Err(ModelError::BuildOnlyAllowedInRootModel);
        }

        let build = if let Some(builder) = self.build {
            builder.build(self.is_production_ext_required)?
        } else {
            Build {
                uuid: None,
                toolpathid: OptionalResourceId::none(),
                item: vec![],
                any_extensions: Default::default(),
            }
        };

        Ok(Model {
            unit: self.unit,
            lang: Some(self.lang),
            requiredextensions,
            recommendedextensions,
            metadata: self.metadata,
            resources: self.resources.build(),
            build,
            any_extensions: self.any_extensions,
        })
    }

    fn set_recommended_namespaces_for_mesh(&mut self, mesh: &mesh::Mesh) {
        self.set_recommended_namespaces_for_triangle_sets(mesh.trianglesets.is_some());
    }

    fn set_recommended_namespaces_for_triangle_sets(&mut self, has_triangle_sets: bool) {
        if has_triangle_sets
            && !self
                .recommendedextensions
                .contains(&ThreemfNamespace::CoreTriangleSet)
        {
            self.recommendedextensions
                .push(ThreemfNamespace::CoreTriangleSet);
        }
    }

    fn process_required_extensions(&self) -> Vec<ThreemfNamespace> {
        let mut required_extensions = self.requiredextensions.clone();
        if self.is_production_ext_required {
            let is_prod_ext_set = required_extensions
                .iter()
                .find(|ns| **ns == ThreemfNamespace::Prod);
            if is_prod_ext_set.is_none() {
                required_extensions.push(ThreemfNamespace::Prod);
            }
        }

        let mut is_beam_lattice_required = false;
        let mut is_beam_lattice_balls_required = false;

        for object in &self.resources.objects {
            if let Some(mesh) = object.get_mesh()
                && let Some(beam_lattice) = &mesh.beamlattice
            {
                is_beam_lattice_required = true;
                is_beam_lattice_balls_required = beam_lattice.balls.is_some();
            }
            if let Some(mesh) = object.get_displacement_mesh()
                && let Some(beam_lattice) = &mesh.beamlattice
            {
                is_beam_lattice_required = true;
                is_beam_lattice_balls_required = beam_lattice.balls.is_some();
            }
        }

        if is_beam_lattice_required {
            let is_bl_ext_set = required_extensions
                .iter()
                .find(|ns| **ns == ThreemfNamespace::BeamLattice);
            if is_bl_ext_set.is_none() {
                required_extensions.push(ThreemfNamespace::BeamLattice);
            }

            if is_beam_lattice_balls_required {
                let is_bl_balls_ext_set = required_extensions
                    .iter()
                    .find(|ns| **ns == ThreemfNamespace::BeamLatticeBalls);
                if is_bl_balls_ext_set.is_none() {
                    required_extensions.push(ThreemfNamespace::BeamLatticeBalls);
                }
            }
        }

        // Detect boolean operations extension
        let is_boolean_required = self
            .resources
            .objects
            .iter()
            .any(|obj| obj.get_boolean_shape_object().is_some());

        if is_boolean_required {
            let is_boolean_ext_set = required_extensions
                .iter()
                .find(|ns| **ns == ThreemfNamespace::Boolean);
            if is_boolean_ext_set.is_none() {
                required_extensions.push(ThreemfNamespace::Boolean);
            }
        }

        // Detect toolpath extension
        let is_toolpath_required = !self.resources.toolpathresource.is_empty()
            || self
                .build
                .as_ref()
                .is_some_and(|build| build.toolpathid.is_some());
        if is_toolpath_required && !required_extensions.contains(&ThreemfNamespace::Toolpath) {
            required_extensions.push(ThreemfNamespace::Toolpath);
        }

        // Detect slice extension
        let is_slice_required = !self.resources.slicestack.is_empty()
            || self.resources.objects.iter().any(|obj| {
                obj.slicestackid.is_some()
                    || obj.slicepath.is_some()
                    || matches!(obj.meshresolution, Some(slice::MeshResolution::LowRes))
            });

        if is_slice_required {
            let is_slice_ext_set = required_extensions
                .iter()
                .find(|ns| **ns == ThreemfNamespace::Slice);
            if is_slice_ext_set.is_none() {
                required_extensions.push(ThreemfNamespace::Slice);
            }
        }

        let has_material_resources = !self.resources.basematerials.is_empty()
            || !self.resources.colorgroup.is_empty()
            || !self.resources.texture2dgroup.is_empty()
            || !self.resources.texture2d.is_empty()
            || !self.resources.compositematerials.is_empty()
            || !self.resources.multiproperties.is_empty();

        let has_material_references =
            self.resources.objects.iter().any(|obj| {
                if obj.pid.is_some() || obj.pindex.is_some() {
                    return true;
                }

                if let Some(mesh) = obj.get_mesh() {
                    if mesh.triangles.triangle.iter().any(|t| {
                        t.pid.is_some() || t.p1.is_some() || t.p2.is_some() || t.p3.is_some()
                    }) {
                        return true;
                    }

                    if let Some(lattice) = &mesh.beamlattice {
                        if lattice.pid.is_some() || lattice.pindex.is_some() {
                            return true;
                        }

                        if lattice.beams.beam.iter().any(|beam| {
                            beam.pid.is_some() || beam.p1.is_some() || beam.p2.is_some()
                        }) {
                            return true;
                        }

                        if let Some(balls) = &lattice.balls
                            && balls
                                .ball
                                .iter()
                                .any(|ball| ball.pid.is_some() || ball.p.is_some())
                        {
                            return true;
                        }
                    }
                }

                if let Some(mesh) = obj.get_displacement_mesh() {
                    if mesh.triangles.triangle.iter().any(|t| {
                        t.pid.is_some() || t.p1.is_some() || t.p2.is_some() || t.p3.is_some()
                    }) {
                        return true;
                    }

                    if let Some(lattice) = &mesh.beamlattice {
                        if lattice.pid.is_some() || lattice.pindex.is_some() {
                            return true;
                        }

                        if lattice.beams.beam.iter().any(|beam| {
                            beam.pid.is_some() || beam.p1.is_some() || beam.p2.is_some()
                        }) {
                            return true;
                        }

                        if let Some(balls) = &lattice.balls
                            && balls
                                .ball
                                .iter()
                                .any(|ball| ball.pid.is_some() || ball.p.is_some())
                        {
                            return true;
                        }
                    }
                }

                false
            }) || self.resources.slicestack.iter().any(|stack| {
                stack.slice.iter().any(|slice| {
                    slice.polygon.iter().any(|polygon| {
                        polygon
                            .segment
                            .iter()
                            .any(|seg| seg.pid.is_some() || seg.p1.is_some() || seg.p2.is_some())
                    })
                })
            });

        if has_material_resources || has_material_references {
            let is_material_ext_set = required_extensions
                .iter()
                .find(|ns| **ns == ThreemfNamespace::Material);
            if is_material_ext_set.is_none() {
                required_extensions.push(ThreemfNamespace::Material);
            }
        }

        let has_displacement_resources = !self.resources.displacement2d.is_empty()
            || !self.resources.normvectorgroup.is_empty()
            || !self.resources.disp2dgroup.is_empty();

        let has_displacement_mesh = self
            .resources
            .objects
            .iter()
            .any(|obj| obj.get_displacement_mesh().is_some());

        if has_displacement_resources || has_displacement_mesh {
            let is_displacement_ext_set = required_extensions
                .iter()
                .find(|ns| **ns == ThreemfNamespace::Displacement);
            if is_displacement_ext_set.is_none() {
                required_extensions.push(ThreemfNamespace::Displacement);
            }
        }

        required_extensions
    }
}

impl Default for ModelBuilder {
    fn default() -> Self {
        Self::new(Unit::Millimeter, true)
    }
}

/// Builder for Resources
pub struct ResourcesBuilder {
    objects: Vec<object::Object>,
    slicestack: Vec<slice::SliceStack>,
    colorgroup: Vec<material::ColorGroup>,
    texture2dgroup: Vec<material::Texture2DGroup>,
    texture2d: Vec<material::Texture2D>,
    compositematerials: Vec<material::CompositeMaterials>,
    multiproperties: Vec<material::MultiProperties>,
    basematerials: Vec<BaseMaterials>,
    displacement2d: Vec<displacement::Displacement2D>,
    normvectorgroup: Vec<displacement::NormVectorGroup>,
    disp2dgroup: Vec<displacement::Disp2DGroup>,
    toolpathresource: Vec<ToolpathResource>,
    any_extensions: AnyExtensions,
}

impl ResourcesBuilder {
    fn new() -> Self {
        Self {
            objects: Vec::new(),
            slicestack: Vec::new(),
            colorgroup: Vec::new(),
            texture2dgroup: Vec::new(),
            texture2d: Vec::new(),
            compositematerials: Vec::new(),
            multiproperties: Vec::new(),
            basematerials: Vec::new(),
            displacement2d: Vec::new(),
            normvectorgroup: Vec::new(),
            disp2dgroup: Vec::new(),
            toolpathresource: Vec::new(),
            any_extensions: Default::default(),
        }
    }

    fn build(self) -> Resources {
        Resources {
            object: self.objects,
            basematerials: self.basematerials,
            slicestack: self.slicestack,
            colorgroup: self.colorgroup,
            texture2dgroup: self.texture2dgroup,
            compositematerials: self.compositematerials,
            multiproperties: self.multiproperties,
            texture2d: self.texture2d,
            displacement2d: self.displacement2d,
            normvectorgroup: self.normvectorgroup,
            disp2dgroup: self.disp2dgroup,
            toolpathresource: self.toolpathresource,
            any_extensions: self.any_extensions,
        }
    }
}

/// Errors that can occur when building the Build section.
#[derive(Debug, Error, Clone, Copy)]
pub enum BuildError {
    /// Build is missing a UUID when Production extension is required.
    ///
    /// Pass a UUID when calling [`ModelBuilder::add_build()`].
    #[error("Production extension is enabled but Uuid for the Build is not set")]
    BuildUuidNotSet,
}

/// Builder for the Build section of a 3MF model.
///
/// The Build section specifies which objects should be manufactured. It is only
/// used in root models (not sub-models). This builder is primarily used internally
/// by [`ModelBuilder`].
pub struct BuildBuilder {
    items: Vec<Item>,
    uuid: Option<UuidResource>,
    toolpathid: OptionalResourceId,
    any_extensions: AnyAttributeExtensions,
}

impl BuildBuilder {
    fn new() -> Self {
        Self {
            items: Vec::new(),
            uuid: None,
            toolpathid: OptionalResourceId::none(),
            any_extensions: Default::default(),
        }
    }

    fn uuid(&mut self, uuid: UuidResource) -> &mut Self {
        self.uuid = Some(uuid);

        self
    }

    fn add_build_item<F>(
        &mut self,
        objectid: ObjectId,
        is_production_ext_enabled: bool,
        f: F,
    ) -> Result<&mut Self, ItemError>
    where
        F: FnOnce(&mut ItemBuilder) -> Result<(), ItemError>,
    {
        let mut builder = ItemBuilder::new(objectid);
        f(&mut builder)?;

        let item = builder.build(is_production_ext_enabled)?;
        self.items.push(item);
        Ok(self)
    }

    fn can_build(&self, is_production_ext_enabled: bool) -> Result<(), BuildError> {
        if is_production_ext_enabled && self.uuid.is_none() {
            return Err(BuildError::BuildUuidNotSet);
        }

        Ok(())
    }

    fn build(self, is_production_ext_required: bool) -> Result<Build, BuildError> {
        self.can_build(is_production_ext_required)?;

        Ok(Build {
            uuid: self.uuid,
            toolpathid: self.toolpathid,
            item: self.items,
            any_extensions: self.any_extensions,
        })
    }
}

/// Errors that can occur when building a build item.
#[derive(Debug, Error, Clone, PartialEq)]
pub enum ItemError {
    /// Build item has a path set but Production extension is not enabled.
    ///
    /// Call [`ModelBuilder::make_production_extension_required()`] before setting paths.
    #[error("Item path is set without the Production extension enabled!")]
    ItemPathSetWithoutProductionExtension,

    /// Build item is missing a UUID when Production extension is required.
    ///
    /// Use [`ModelBuilder::add_build_item_advanced()`] with [`ItemBuilder::uuid()`].
    #[error("Production extension is enabled but Uuid is not set!")]
    ItemUuidNotSet,

    /// The path passed to [`ItemBuilder::path()`] is not a valid package path.
    #[error("Invalid build item path: {0}")]
    InvalidPath(#[from] PathResourceError),

    /// Foreign content passed to `ItemBuilder::any_attribute` or `ItemBuilder::any_element` is
    /// invalid: a name is not a valid XML name or a namespace is not foreign.
    ///
    /// Only produced with the `any` feature.
    #[error("Invalid foreign (xs:any) content on the build item: {0}")]
    InvalidAnyExtension(#[from] AnyError),
}

/// Errors that can occur when building a Texture2D resource.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum Texture2DError {
    /// Texture2D path is not set.
    #[error("Texture2D path is not set")]
    PathNotSet,
    /// Texture2D content type is not set.
    #[error("Texture2D content type is not set")]
    ContentTypeNotSet,

    /// A path passed to a builder method is not a valid package path.
    #[error("Invalid path: {0}")]
    InvalidPath(#[from] PathResourceError),
}

/// Errors that can occur when building a Texture2DGroup resource.
#[derive(Debug, Error, Clone, Copy, PartialEq, Eq)]
pub enum Texture2DGroupError {
    /// Texture2DGroup texid is not set.
    #[error("Texture2DGroup texid is not set")]
    TexIdNotSet,
}

/// Errors that can occur when building CompositeMaterials.
#[derive(Debug, Error, Clone, Copy, PartialEq, Eq)]
pub enum CompositeMaterialsError {
    /// CompositeMaterials matid is not set.
    #[error("CompositeMaterials matid is not set")]
    MatIdNotSet,
    /// CompositeMaterials matindices are empty.
    #[error("CompositeMaterials matindices are empty")]
    MatIndicesEmpty,
}

/// Errors that can occur when building MultiProperties.
#[derive(Debug, Error, Clone, Copy, PartialEq, Eq)]
pub enum MultiPropertiesError {
    /// MultiProperties pids are empty.
    #[error("MultiProperties pids are empty")]
    PidsEmpty,
}

/// Errors that can occur when building Displacement2D.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum Displacement2DError {
    /// Displacement2D path is not set.
    #[error("Displacement2D path is not set")]
    PathNotSet,

    /// A path passed to a builder method is not a valid package path.
    #[error("Invalid path: {0}")]
    InvalidPath(#[from] PathResourceError),
}

/// Errors that can occur when building Disp2DGroup.
#[derive(Debug, Error, Clone, Copy, PartialEq, Eq)]
pub enum Disp2DGroupError {
    /// Disp2DGroup displacement id is not set.
    #[error("Disp2DGroup displacement id is not set")]
    DispIdNotSet,
    /// Disp2DGroup norm vector group id is not set.
    #[error("Disp2DGroup norm vector group id is not set")]
    NormVectorGroupIdNotSet,
    /// Disp2DGroup height is not set.
    #[error("Disp2DGroup height is not set")]
    HeightNotSet,
}

/// Builder for configuring a build item.
///
/// Build items specify which objects should be manufactured and how they should
/// be positioned on the build plate. Each item references an object and can have
/// a transform, partnumber, UUID, and path.
///
/// This builder is used via [`ModelBuilder::add_build_item_advanced()`].
pub struct ItemBuilder {
    objectid: ObjectId,
    metadata: Vec<Metadata>,
    metadata_group_any_extensions: AnyAttributeExtensions,
    transform: Option<Transform>,
    partnumber: Option<String>,
    path: Option<PathResource>,
    uuid: Option<UuidResource>,
    any_extensions: AnyExtensions,
}

#[cfg(feature = "any")]
any_extensions_builder_methods!(ItemBuilder);

impl ItemBuilder {
    fn new(objectid: ObjectId) -> Self {
        Self {
            objectid,
            metadata: Vec::new(),
            metadata_group_any_extensions: Default::default(),
            transform: None,
            partnumber: None,
            path: None,
            uuid: None,
            any_extensions: AnyExtensions::default(),
        }
    }

    /// Set the transformation matrix for this build item.
    ///
    /// The transform is a 4x4 transformation matrix as column major 1D array
    /// in row-major order.
    pub fn transform(&mut self, transform: &[f64; 16]) -> &mut Self {
        self.transform = Some(Transform::from_column_major_matrix(transform));
        self
    }

    /// Add a metadata entry to this build item, written in its `<metadatagroup>`.
    pub fn add_metadata(&mut self, name: &str, value: Option<&str>) -> &mut Self {
        self.metadata.push(metadata_entry(name.into(), None, value));
        self
    }

    /// Add a vendor-defined metadata entry named `prefix:name`, whose `prefix` is bound to the
    /// namespace `ns`. Writing the model declares `xmlns:prefix="ns"` on `<model>`, as the core
    /// specification requires.
    pub fn add_namespaced_metadata(
        &mut self,
        prefix: &str,
        ns: &str,
        name: &str,
        value: Option<&str>,
    ) -> &mut Self {
        self.metadata.push(metadata_entry(
            format!("{prefix}:{name}").into(),
            Some(ns),
            value,
        ));
        self
    }

    foreign_content_accessor!(entry metadata_any_extensions_mut => metadata[]: AnyAttributeExtensions, "metadata");

    /// Direct access to the foreign attributes of the item's `<metadatagroup>`.
    ///
    /// The group is only written when the item has at least one metadata entry.
    /// Requires the `any` feature.
    #[cfg(feature = "any")]
    pub fn metadata_group_any_extensions_mut(&mut self) -> &mut AnyAttributeExtensions {
        &mut self.metadata_group_any_extensions
    }

    /// Set the part number for this build item.
    ///
    /// Part numbers can be used to identify specific manufacturing runs or variants.
    pub fn partnumber(&mut self, partnumber: &str) -> &mut Self {
        self.partnumber = Some(partnumber.to_owned());
        self
    }

    /// Set the UUID for this build item.
    ///
    /// Required when Production extension is enabled.
    pub fn uuid(&mut self, uuid: &str) -> &mut Self {
        self.uuid = Some(UuidResource::from(uuid));
        self
    }

    /// Set the path for this build item.
    ///
    /// Only allowed when Production extension is enabled. The path specifies
    /// an alternative model file where the referenced object can be found.
    ///
    /// # Errors
    ///
    /// Returns [`PathResourceError`] if `path` is not a valid package path.
    pub fn path(&mut self, path: &str) -> Result<&mut Self, PathResourceError> {
        self.path = Some(PathResource::try_from(path)?);
        Ok(self)
    }

    fn build(self, is_production_ext_enabled: bool) -> Result<Item, ItemError> {
        if !is_production_ext_enabled && self.path.is_some() {
            return Err(ItemError::ItemPathSetWithoutProductionExtension);
        } else if is_production_ext_enabled && self.uuid.is_none() {
            return Err(ItemError::ItemUuidNotSet);
        }

        Ok(Item {
            objectid: self.objectid.0,
            transform: self.transform,
            partnumber: self.partnumber.map(Into::into),
            path: self.path,
            uuid: self.uuid,
            any_extensions: self.any_extensions,
            metadatagroup: MetadataGroup::from_parts(
                self.metadata,
                self.metadata_group_any_extensions,
            ),
        })
    }
}

/// Type-safe wrapper for object IDs to prevent mix-ups
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ObjectId(pub ResourceId);

impl From<ResourceId> for ObjectId {
    fn from(id: ResourceId) -> Self {
        ObjectId(id)
    }
}

impl From<ObjectId> for ResourceId {
    fn from(id: ObjectId) -> ResourceId {
        id.0
    }
}

/// Type-safe wrapper for SliceStack Ids to prevent mix-ups
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SliceStackId(ResourceId);

impl From<ResourceId> for SliceStackId {
    fn from(id: ResourceId) -> Self {
        SliceStackId(id)
    }
}

impl From<SliceStackId> for ResourceId {
    fn from(id: SliceStackId) -> ResourceId {
        id.0
    }
}

/// Builder for Object
pub struct ObjectBuilder<T> {
    entity: T,
    metadata: Vec<Metadata>,
    metadata_group_any_extensions: AnyAttributeExtensions,
    object_id: ObjectId,
    objecttype: Option<object::ObjectType>,
    thumbnail: Option<PathResource>,
    partnumber: Option<String>,
    name: Option<String>,
    pid: OptionalResourceId,
    pindex: OptionalResourceIndex,
    uuid: Option<UuidResource>,
    slicestackid: OptionalResourceId,
    slicepath: Option<PathResource>,
    meshresolution: Option<slice::MeshResolution>,
    any_extensions: AnyExtensions,

    // sets if the production ext is required.
    // if yes will ensure UUID is set before building the object
    is_production_ext_required: bool,
}

impl<T> ObjectBuilder<T> {
    /// Set the object type
    pub fn object_type(&mut self, object_type: object::ObjectType) -> &mut Self {
        self.objecttype = Some(object_type);
        self
    }

    /// Set a thumbnail path for this object.
    ///
    /// # Errors
    ///
    /// Returns [`PathResourceError`] if the path is not a valid package path.
    pub fn thumbnail(&mut self, path: &str) -> Result<&mut Self, PathResourceError> {
        self.thumbnail = Some(PathResource::try_from(path)?);
        Ok(self)
    }

    /// Set the object name
    pub fn name(&mut self, name: &str) -> &mut Self {
        self.name = Some(name.to_owned());
        self
    }

    /// Set the part number
    pub fn part_number(&mut self, part_number: &str) -> &mut Self {
        self.partnumber = Some(part_number.to_owned());
        self
    }

    /// Sets the UUID for this object.
    pub fn uuid(&mut self, uuid: &str) -> &mut Self {
        self.uuid = Some(UuidResource::from(uuid));
        self
    }

    /// Set the property resource ID for this object.
    pub fn pid(&mut self, pid: ResourceId) -> &mut Self {
        self.pid = OptionalResourceId::new(pid);
        self
    }

    /// Set the property index for this object.
    pub fn pindex(&mut self, pindex: ResourceIndex) -> &mut Self {
        self.pindex = OptionalResourceIndex::new(pindex);
        self
    }

    /// Set the slice stack reference for this object.
    pub fn slice_stack_id(&mut self, slicestack_id: SliceStackId) -> &mut Self {
        self.slicestackid = OptionalResourceId::new(slicestack_id.0);
        self
    }

    /// Set the slice path for this object.
    ///
    /// # Errors
    ///
    /// Returns [`PathResourceError`] if the path is not a valid package path.
    pub fn slicepath(&mut self, slicepath: &str) -> Result<&mut Self, PathResourceError> {
        self.slicepath = Some(PathResource::try_from(slicepath)?);
        Ok(self)
    }

    /// Add a metadata entry to this object, written in its `<metadatagroup>`.
    pub fn add_metadata(&mut self, name: &str, value: Option<&str>) -> &mut Self {
        self.metadata.push(metadata_entry(name.into(), None, value));
        self
    }

    /// Add a vendor-defined metadata entry named `prefix:name`, whose `prefix` is bound to the
    /// namespace `ns`. Writing the model declares `xmlns:prefix="ns"` on `<model>`, as the core
    /// specification requires.
    pub fn add_namespaced_metadata(
        &mut self,
        prefix: &str,
        ns: &str,
        name: &str,
        value: Option<&str>,
    ) -> &mut Self {
        self.metadata.push(metadata_entry(
            format!("{prefix}:{name}").into(),
            Some(ns),
            value,
        ));
        self
    }

    foreign_content_accessor!(entry metadata_any_extensions_mut => metadata[]: AnyAttributeExtensions, "metadata");

    /// Direct access to the foreign attributes of the object's `<metadatagroup>`.
    ///
    /// The group is only written when the object has at least one metadata entry.
    /// Requires the `any` feature.
    #[cfg(feature = "any")]
    pub fn metadata_group_any_extensions_mut(&mut self) -> &mut AnyAttributeExtensions {
        &mut self.metadata_group_any_extensions
    }

    /// Set the mesh resolution for this object when slice data is present.
    pub fn meshresolution(&mut self, resolution: slice::MeshResolution) -> &mut Self {
        self.meshresolution = Some(resolution);
        self
    }

    /// Configure slice stack attributes together.
    ///
    /// # Errors
    ///
    /// Returns [`PathResourceError`] if `slicepath` is not a valid package path.
    pub fn slice_stack(
        &mut self,
        slicestack_id: SliceStackId,
        slicepath: Option<&str>,
        meshresolution: Option<slice::MeshResolution>,
    ) -> Result<&mut Self, PathResourceError> {
        self.slice_stack_id(slicestack_id);
        if let Some(path) = slicepath {
            self.slicepath(path)?;
        }
        if let Some(resolution) = meshresolution {
            self.meshresolution(resolution);
        }
        Ok(self)
    }
}

#[cfg(feature = "any")]
any_extensions_builder_methods!(ObjectBuilder<T>, T);

impl<T> Deref for ObjectBuilder<T> {
    type Target = T;

    fn deref(&self) -> &Self::Target {
        &self.entity
    }
}

impl<T> DerefMut for ObjectBuilder<T> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.entity
    }
}

/// Errors that can occur when building a mesh object.
#[derive(Debug, Error, Clone, PartialEq)]
pub enum MeshObjectError {
    /// Object is missing a UUID when Production extension is required.
    ///
    /// Call [`MeshObjectBuilder::uuid()`] to set the UUID.
    #[error("Production extension is enabled but Uuid is not set!")]
    ObjectUuidNotSet,

    /// A path passed to a builder method is not a valid package path.
    #[error("Invalid path: {0}")]
    InvalidPath(#[from] PathResourceError),

    /// Foreign content passed to an `any_attribute` / `any_element` builder method is invalid.
    #[error("Invalid foreign (xs:any) content: {0}")]
    InvalidAnyExtension(#[from] AnyError),
}

/// Errors that can occur when building a displacement mesh object.
#[derive(Debug, Error, Clone, PartialEq)]
pub enum DisplacementMeshObjectError {
    /// Object is missing a UUID when Production extension is required.
    ///
    /// Call [`DisplacementMeshObjectBuilder::uuid()`] to set the UUID.
    #[error("Production extension is enabled but Uuid is not set!")]
    ObjectUuidNotSet,

    /// A path passed to a builder method is not a valid package path.
    #[error("Invalid path: {0}")]
    InvalidPath(#[from] PathResourceError),

    /// Foreign content passed to an `any_attribute` / `any_element` builder method is invalid.
    #[error("Invalid foreign (xs:any) content: {0}")]
    InvalidAnyExtension(#[from] AnyError),
}

/// Builder for creating mesh objects with triangle geometry.
///
/// `MeshObjectBuilder` combines object metadata (name, type, UUID, etc.) with
/// mesh geometry. Access mesh-building methods directly via [`Deref`] to [`MeshBuilder`].
pub type MeshObjectBuilder = ObjectBuilder<MeshBuilder>;

impl MeshObjectBuilder {
    fn new(object_id: ObjectId, is_production_ext_required: bool) -> Self {
        Self {
            entity: MeshBuilder::new(),
            metadata: Vec::new(),
            metadata_group_any_extensions: Default::default(),
            object_id,
            objecttype: Some(object::ObjectType::Model),
            thumbnail: None,
            partnumber: None,
            name: None,
            pid: OptionalResourceId::none(),
            pindex: OptionalResourceIndex::none(),
            uuid: None,
            slicestackid: OptionalResourceId::none(),
            slicepath: None,
            meshresolution: None,
            any_extensions: AnyExtensions::default(),
            is_production_ext_required,
        }
    }

    fn build(self) -> Result<object::Object, MeshObjectError> {
        let mesh = self.entity.build_mesh()?;

        if self.is_production_ext_required && self.uuid.is_none() {
            return Err(MeshObjectError::ObjectUuidNotSet);
        }

        Ok(object::Object {
            id: self.object_id.0,
            objecttype: self.objecttype,
            thumbnail: self.thumbnail,
            partnumber: self.partnumber.map(Into::into),
            name: self.name.map(Into::into),
            pid: self.pid,
            pindex: self.pindex,
            uuid: self.uuid,
            slicestackid: self.slicestackid,
            slicepath: self.slicepath,
            meshresolution: self.meshresolution,
            kind: Some(object::ObjectKind::Mesh(mesh)),
            // mesh: Some(mesh),
            any_extensions: self.any_extensions,
            metadatagroup: MetadataGroup::from_parts(
                self.metadata,
                self.metadata_group_any_extensions,
            ),
        })
    }
}

/// Builder for creating displacement mesh objects.
pub type DisplacementMeshObjectBuilder = ObjectBuilder<DisplacementMeshBuilder>;

impl DisplacementMeshObjectBuilder {
    fn new(object_id: ObjectId, is_production_ext_required: bool) -> Self {
        Self {
            entity: DisplacementMeshBuilder::new(),
            metadata: Vec::new(),
            metadata_group_any_extensions: Default::default(),
            object_id,
            objecttype: Some(object::ObjectType::Model),
            thumbnail: None,
            partnumber: None,
            name: None,
            pid: OptionalResourceId::none(),
            pindex: OptionalResourceIndex::none(),
            uuid: None,
            slicestackid: OptionalResourceId::none(),
            slicepath: None,
            meshresolution: None,
            any_extensions: AnyExtensions::default(),
            is_production_ext_required,
        }
    }

    fn build(self) -> Result<object::Object, DisplacementMeshObjectError> {
        let mesh = self.entity.build_mesh();

        if self.is_production_ext_required && self.uuid.is_none() {
            return Err(DisplacementMeshObjectError::ObjectUuidNotSet);
        }

        Ok(object::Object {
            id: self.object_id.0,
            objecttype: self.objecttype,
            thumbnail: self.thumbnail,
            partnumber: self.partnumber.map(Into::into),
            name: self.name.map(Into::into),
            pid: self.pid,
            pindex: self.pindex,
            uuid: self.uuid,
            slicestackid: self.slicestackid,
            slicepath: self.slicepath,
            meshresolution: self.meshresolution,
            kind: Some(object::ObjectKind::DisplacementMesh(mesh)),
            any_extensions: self.any_extensions,
            metadatagroup: MetadataGroup::from_parts(
                self.metadata,
                self.metadata_group_any_extensions,
            ),
        })
    }
}

/// Builder for constructing triangle mesh geometry.
///
/// `MeshBuilder` allows you to define 3D geometry by adding vertices and triangles.
/// It also supports optional features like triangle sets and beam lattices.
///
/// Vertices are referenced by their 0-based index in the order they were added.
/// Triangles reference vertices by index.
pub struct MeshBuilder {
    triangle_any_extensions: ItemAttributeExtensions,
    vertex_any_extensions: ItemAttributeExtensions,
    vertices_any_extensions: AnyAttributeExtensions,
    triangles_any_extensions: AnyAttributeExtensions,
    any_extensions: AnyExtensions,
    vertices: Vec<mesh::Vertex>,
    triangles: Vec<mesh::Triangle>,
    triangle_sets: Option<TriangleSetsBuilder>,
    beam_lattice: Option<BeamLatticeBuilder>,
}

impl MeshBuilder {
    fn new() -> Self {
        Self {
            triangle_any_extensions: Default::default(),
            vertex_any_extensions: Default::default(),
            vertices_any_extensions: Default::default(),
            triangles_any_extensions: Default::default(),
            any_extensions: Default::default(),
            vertices: Vec::new(),
            triangles: Vec::new(),
            triangle_sets: None,
            beam_lattice: None,
        }
    }

    /// Add a single vertex at the specified coordinates.
    ///
    /// Returns the builder for method chaining.
    ///
    /// # Parameters
    ///
    /// - `coords`: 3D coordinates as `[x, y, z]`
    pub fn add_vertex(&mut self, coords: &[f64; 3]) -> &mut Self {
        self.vertices
            .push(mesh::Vertex::new(coords[0], coords[1], coords[2]));
        self
    }

    /// Add multiple vertices from a slice of coordinate arrays.
    ///
    /// Each element should be a 3D coordinate `[x, y, z]`.
    pub fn add_vertices(&mut self, vertices: &[[f64; 3]]) -> &mut Self {
        for vertex in vertices {
            self.add_vertex(vertex);
        }

        self
    }

    /// Add vertices from a flattened coordinate array.
    ///
    /// The slice should contain coordinate values in sequence: `[x0, y0, z0, x1, y1, z1, ...]`.
    /// The length must be a multiple of 3.
    pub fn add_vertices_flat(&mut self, vertices: &[f64]) -> &mut Self {
        for vertex in vertices.as_chunks::<3>().0 {
            self.vertices
                .push(mesh::Vertex::new(vertex[0], vertex[1], vertex[2]));
        }

        self
    }

    /// Add a single triangle referencing three vertices by index.
    ///
    /// Vertices are referenced by their 0-based index in the order they were added.
    /// Indices must reference existing vertices.
    ///
    /// # Parameters
    ///
    /// - `indices`: Triangle vertex indices as `[v1, v2, v3]`
    pub fn add_triangle(&mut self, indices: &[usize; 3]) -> &mut Self {
        self.triangles.push(mesh::Triangle {
            v1: indices[0] as ResourceIndex,
            v2: indices[1] as ResourceIndex,
            v3: indices[2] as ResourceIndex,
            p1: OptionalResourceIndex::none(),
            p2: OptionalResourceIndex::none(),
            p3: OptionalResourceIndex::none(),
            pid: OptionalResourceId::none(),
        });
        self
    }

    /// Add a triangle with explicit property references.
    pub fn add_triangle_with_properties(
        &mut self,
        indices: &[usize; 3],
        p1: OptionalResourceIndex,
        p2: OptionalResourceIndex,
        p3: OptionalResourceIndex,
        pid: OptionalResourceId,
    ) -> &mut Self {
        self.triangles.push(mesh::Triangle {
            v1: indices[0] as ResourceIndex,
            v2: indices[1] as ResourceIndex,
            v3: indices[2] as ResourceIndex,
            p1,
            p2,
            p3,
            pid,
        });
        self
    }

    /// Add a triangle with advanced configuration.
    pub fn add_triangle_advanced<F>(&mut self, indices: &[usize; 3], f: F) -> &mut Self
    where
        F: FnOnce(TriangleBuilder) -> TriangleBuilder,
    {
        let builder = TriangleBuilder::new(
            indices[0] as ResourceIndex,
            indices[1] as ResourceIndex,
            indices[2] as ResourceIndex,
        );
        self.triangles.push(f(builder).build());
        self
    }

    /// Add multiple triangles from a slice of index arrays.
    ///
    /// Each element should be a triangle with three vertex indices.
    pub fn add_triangles(&mut self, triangles: &[[usize; 3]]) -> &mut Self {
        for triangle in triangles {
            self.add_triangle(triangle);
        }

        self
    }

    /// Add triangles from a flattened index array.
    ///
    /// The slice should contain vertex indices in sequence: `[v1, v2, v3, v1, v2, v3, ...]`.
    /// The length must be a multiple of 3.
    pub fn add_triangles_flat(&mut self, triangles: &[usize]) -> &mut Self {
        for triangle in triangles.as_chunks::<3>().0 {
            self.triangles.push(mesh::Triangle {
                v1: triangle[0] as ResourceIndex,
                v2: triangle[1] as ResourceIndex,
                v3: triangle[2] as ResourceIndex,
                p1: OptionalResourceIndex::none(),
                p2: OptionalResourceIndex::none(),
                p3: OptionalResourceIndex::none(),
                pid: OptionalResourceId::none(),
            });
        }

        self
    }

    /// Add triangle sets to organize triangles into named groups.
    ///
    /// Triangle sets allow you to group triangles by name and identifier for
    /// organizational purposes. See [`TriangleSetsBuilder`] for details.
    ///
    /// # Parameters
    ///
    /// - `f`: A closure that configures the [`TriangleSetsBuilder`]
    pub fn add_triangle_sets<F>(&mut self, f: F) -> &mut Self
    where
        F: FnOnce(&mut TriangleSetsBuilder),
    {
        if let Some(ref mut builder) = self.triangle_sets {
            f(builder);
        } else {
            let mut builder = TriangleSetsBuilder::new();
            f(&mut builder);
            self.triangle_sets = Some(builder);
        }

        self
    }

    /// Add a beam lattice structure to the mesh.
    ///
    /// Beam lattices define strut-like structures connecting vertices. See
    /// [`BeamLatticeBuilder`] for details.
    ///
    /// # Parameters
    ///
    /// - `f`: A closure that configures the [`BeamLatticeBuilder`]
    pub fn add_beam_lattice<F>(&mut self, f: F) -> &mut Self
    where
        F: FnOnce(&mut BeamLatticeBuilder),
    {
        if let Some(builder) = &mut self.beam_lattice {
            f(builder);
        } else {
            let mut builder = BeamLatticeBuilder::new();
            f(&mut builder);
            self.beam_lattice = Some(builder);
        }
        self
    }

    fn build_mesh(self) -> Result<mesh::Mesh, MeshObjectError> {
        let trianglesets = self.triangle_sets.map(|b| b.build());
        let beamlattice = self.beam_lattice.map(|b| b.build());
        Ok(mesh::Mesh {
            vertices: mesh::Vertices {
                vertex: self.vertices,
                any_extensions: self.vertices_any_extensions,
                vertex_any_extensions: self.vertex_any_extensions,
            },
            triangles: mesh::Triangles {
                triangle: self.triangles,
                any_extensions: self.triangles_any_extensions,
                triangle_any_extensions: self.triangle_any_extensions,
            },
            trianglesets,
            beamlattice,
            any_extensions: self.any_extensions,
        })
    }

    foreign_content_accessor!(content mesh_any_extensions_mut => any_extensions: AnyExtensions, "mesh");

    foreign_content_accessor!(content vertices_any_extensions_mut => vertices_any_extensions: AnyAttributeExtensions, "vertices");

    foreign_content_accessor!(content triangles_any_extensions_mut => triangles_any_extensions: AnyAttributeExtensions, "triangles");

    foreign_content_accessor!(entries vertex_any_extensions_mut => vertex_any_extensions: ItemAttributeExtensions, "vertex");

    foreign_content_accessor!(entries triangle_any_extensions_mut => triangle_any_extensions: ItemAttributeExtensions, "triangle");
}

/// Builder for triangle properties in a mesh.
pub struct TriangleBuilder {
    v1: ResourceIndex,
    v2: ResourceIndex,
    v3: ResourceIndex,
    p1: OptionalResourceIndex,
    p2: OptionalResourceIndex,
    p3: OptionalResourceIndex,
    pid: OptionalResourceId,
}

impl TriangleBuilder {
    fn new(v1: ResourceIndex, v2: ResourceIndex, v3: ResourceIndex) -> Self {
        Self {
            v1,
            v2,
            v3,
            p1: OptionalResourceIndex::none(),
            p2: OptionalResourceIndex::none(),
            p3: OptionalResourceIndex::none(),
            pid: OptionalResourceId::none(),
        }
    }

    /// Sets the property index for vertex 1.
    pub fn pindex_1(mut self, pindex: OptionalResourceIndex) -> Self {
        self.p1 = pindex;
        self
    }

    /// Sets the property index for vertex 2.
    pub fn pindex_2(mut self, pindex: OptionalResourceIndex) -> Self {
        self.p2 = pindex;
        self
    }

    /// Sets the property index for vertex 3.
    pub fn pindex_3(mut self, pindex: OptionalResourceIndex) -> Self {
        self.p3 = pindex;
        self
    }

    /// Sets the property resource ID for this triangle.
    pub fn pid(mut self, pid: ResourceId) -> Self {
        self.pid = OptionalResourceId::new(pid);
        self
    }

    fn build(self) -> mesh::Triangle {
        mesh::Triangle {
            v1: self.v1,
            v2: self.v2,
            v3: self.v3,
            p1: self.p1,
            p2: self.p2,
            p3: self.p3,
            pid: self.pid,
        }
    }
}

/// Builder for constructing displacement mesh geometry.
pub struct DisplacementMeshBuilder {
    any_extensions: AnyExtensions,
    vertices_any_extensions: AnyAttributeExtensions,
    triangles_any_extensions: AnyAttributeExtensions,
    vertices: Vec<displacement::Vertex>,
    triangles: Vec<displacement::Triangle>,
    triangle_sets: Option<TriangleSetsBuilder>,
    beam_lattice: Option<BeamLatticeBuilder>,
    triangles_did: OptionalResourceId,
}

impl DisplacementMeshBuilder {
    fn new() -> Self {
        Self {
            any_extensions: Default::default(),
            vertices_any_extensions: Default::default(),
            triangles_any_extensions: Default::default(),
            vertices: Vec::new(),
            triangles: Vec::new(),
            triangle_sets: None,
            beam_lattice: None,
            triangles_did: OptionalResourceId::none(),
        }
    }

    /// Set the default displacement group ID for triangles.
    pub fn displacement_id(&mut self, disp2dgroup_id: ResourceId) -> &mut Self {
        self.triangles_did = OptionalResourceId::new(disp2dgroup_id);
        self
    }

    /// Adds a vertex to the displacement mesh.
    pub fn add_vertex(&mut self, coords: &[f64; 3]) -> &mut Self {
        self.vertices
            .push(crate::model::domain::displacement::Vertex {
                x: coords[0].into(),
                y: coords[1].into(),
                z: coords[2].into(),
            });
        self
    }

    /// Adds multiple vertices to the displacement mesh.
    pub fn add_vertices(&mut self, vertices: &[[f64; 3]]) -> &mut Self {
        for vertex in vertices {
            self.add_vertex(vertex);
        }
        self
    }

    /// Adds multiple vertices from a flat array to the displacement mesh.
    pub fn add_vertices_flat(&mut self, vertices: &[f64]) -> &mut Self {
        for vertex in vertices.as_chunks::<3>().0 {
            self.vertices
                .push(crate::model::domain::displacement::Vertex {
                    x: vertex[0].into(),
                    y: vertex[1].into(),
                    z: vertex[2].into(),
                });
        }
        self
    }

    /// Adds a triangle to the displacement mesh.
    pub fn add_triangle(&mut self, indices: &[usize; 3]) -> &mut Self {
        self.triangles
            .push(crate::model::domain::displacement::Triangle {
                v1: indices[0] as ResourceIndex,
                v2: indices[1] as ResourceIndex,
                v3: indices[2] as ResourceIndex,
                d1: OptionalResourceIndex::none(),
                d2: OptionalResourceIndex::none(),
                d3: OptionalResourceIndex::none(),
                did: OptionalResourceId::none(),
                p1: OptionalResourceIndex::none(),
                p2: OptionalResourceIndex::none(),
                p3: OptionalResourceIndex::none(),
                pid: OptionalResourceId::none(),
            });
        self
    }

    /// Adds a triangle with property indices to the displacement mesh.
    pub fn add_triangle_with_properties(
        &mut self,
        indices: &[usize; 3],
        p1: OptionalResourceIndex,
        p2: OptionalResourceIndex,
        p3: OptionalResourceIndex,
        pid: OptionalResourceId,
    ) -> &mut Self {
        self.triangles
            .push(crate::model::domain::displacement::Triangle {
                v1: indices[0] as ResourceIndex,
                v2: indices[1] as ResourceIndex,
                v3: indices[2] as ResourceIndex,
                d1: OptionalResourceIndex::none(),
                d2: OptionalResourceIndex::none(),
                d3: OptionalResourceIndex::none(),
                did: OptionalResourceId::none(),
                p1,
                p2,
                p3,
                pid,
            });
        self
    }

    /// Adds a triangle using an advanced builder closure.
    pub fn add_triangle_advanced<F>(&mut self, indices: &[usize; 3], f: F) -> &mut Self
    where
        F: FnOnce(DisplacementTriangleBuilder) -> DisplacementTriangleBuilder,
    {
        let builder = DisplacementTriangleBuilder::new(
            indices[0] as ResourceIndex,
            indices[1] as ResourceIndex,
            indices[2] as ResourceIndex,
        );
        self.triangles.push(f(builder).build());
        self
    }

    /// Adds multiple triangles to the displacement mesh.
    pub fn add_triangles(&mut self, triangles: &[[usize; 3]]) -> &mut Self {
        for triangle in triangles {
            self.add_triangle(triangle);
        }
        self
    }

    /// Adds multiple triangles from a flat array to the displacement mesh.
    pub fn add_triangles_flat(&mut self, triangles: &[usize]) -> &mut Self {
        for triangle in triangles.as_chunks::<3>().0 {
            self.triangles
                .push(crate::model::domain::displacement::Triangle {
                    v1: triangle[0] as ResourceIndex,
                    v2: triangle[1] as ResourceIndex,
                    v3: triangle[2] as ResourceIndex,
                    d1: OptionalResourceIndex::none(),
                    d2: OptionalResourceIndex::none(),
                    d3: OptionalResourceIndex::none(),
                    did: OptionalResourceId::none(),
                    p1: OptionalResourceIndex::none(),
                    p2: OptionalResourceIndex::none(),
                    p3: OptionalResourceIndex::none(),
                    pid: OptionalResourceId::none(),
                });
        }
        self
    }

    /// Adds triangle sets to the displacement mesh.
    pub fn add_triangle_sets<F>(&mut self, f: F) -> &mut Self
    where
        F: FnOnce(&mut TriangleSetsBuilder),
    {
        if let Some(ref mut builder) = self.triangle_sets {
            f(builder);
        } else {
            let mut builder = TriangleSetsBuilder::new();
            f(&mut builder);
            self.triangle_sets = Some(builder);
        }
        self
    }

    /// Adds a beam lattice to the displacement mesh.
    pub fn add_beam_lattice<F>(&mut self, f: F) -> &mut Self
    where
        F: FnOnce(&mut BeamLatticeBuilder),
    {
        if let Some(builder) = &mut self.beam_lattice {
            f(builder);
        } else {
            let mut builder = BeamLatticeBuilder::new();
            f(&mut builder);
            self.beam_lattice = Some(builder);
        }
        self
    }

    fn build_mesh(self) -> displacement::DisplacementMesh {
        let trianglesets = self.triangle_sets.map(|b| b.build());
        let beamlattice = self.beam_lattice.map(|b| b.build());
        displacement::DisplacementMesh {
            vertices: crate::model::domain::displacement::Vertices {
                vertex: self.vertices,
                any_extensions: self.vertices_any_extensions,
            },
            triangles: crate::model::domain::displacement::Triangles {
                did: self.triangles_did,
                triangle: self.triangles,
                any_extensions: self.triangles_any_extensions,
            },
            trianglesets,
            beamlattice,
            any_extensions: self.any_extensions,
        }
    }

    foreign_content_accessor!(content mesh_any_extensions_mut => any_extensions: AnyExtensions, "d:displacementmesh");

    foreign_content_accessor!(content vertices_any_extensions_mut => vertices_any_extensions: AnyAttributeExtensions, "d:vertices");

    foreign_content_accessor!(content triangles_any_extensions_mut => triangles_any_extensions: AnyAttributeExtensions, "d:triangles");
}

/// Builder for displacement mesh triangles.
pub struct DisplacementTriangleBuilder {
    v1: ResourceIndex,
    v2: ResourceIndex,
    v3: ResourceIndex,
    d1: OptionalResourceIndex,
    d2: OptionalResourceIndex,
    d3: OptionalResourceIndex,
    did: OptionalResourceId,
    p1: OptionalResourceIndex,
    p2: OptionalResourceIndex,
    p3: OptionalResourceIndex,
    pid: OptionalResourceId,
}

impl DisplacementTriangleBuilder {
    fn new(v1: ResourceIndex, v2: ResourceIndex, v3: ResourceIndex) -> Self {
        Self {
            v1,
            v2,
            v3,
            d1: OptionalResourceIndex::none(),
            d2: OptionalResourceIndex::none(),
            d3: OptionalResourceIndex::none(),
            did: OptionalResourceId::none(),
            p1: OptionalResourceIndex::none(),
            p2: OptionalResourceIndex::none(),
            p3: OptionalResourceIndex::none(),
            pid: OptionalResourceId::none(),
        }
    }

    /// Sets the displacement index for vertex 1.
    pub fn displacement_index_1(mut self, index: OptionalResourceIndex) -> Self {
        self.d1 = index;
        self
    }

    /// Sets the displacement index for vertex 2.
    pub fn displacement_index_2(mut self, index: OptionalResourceIndex) -> Self {
        self.d2 = index;
        self
    }

    /// Sets the displacement index for vertex 3.
    pub fn displacement_index_3(mut self, index: OptionalResourceIndex) -> Self {
        self.d3 = index;
        self
    }

    /// Sets the displacement group ID for this triangle.
    pub fn displacement_id(mut self, disp2dgroup_id: ResourceId) -> Self {
        self.did = OptionalResourceId::new(disp2dgroup_id);
        self
    }

    /// Sets the property index for vertex 1.
    pub fn pindex_1(mut self, pindex: OptionalResourceIndex) -> Self {
        self.p1 = pindex;
        self
    }

    /// Sets the property index for vertex 2.
    pub fn pindex_2(mut self, pindex: OptionalResourceIndex) -> Self {
        self.p2 = pindex;
        self
    }

    /// Sets the property index for vertex 3.
    pub fn pindex_3(mut self, pindex: OptionalResourceIndex) -> Self {
        self.p3 = pindex;
        self
    }

    /// Sets the property resource ID for this triangle.
    pub fn pid(mut self, pid: ResourceId) -> Self {
        self.pid = OptionalResourceId::new(pid);
        self
    }

    fn build(self) -> crate::model::domain::displacement::Triangle {
        crate::model::domain::displacement::Triangle {
            v1: self.v1,
            v2: self.v2,
            v3: self.v3,
            d1: self.d1,
            d2: self.d2,
            d3: self.d3,
            did: self.did,
            p1: self.p1,
            p2: self.p2,
            p3: self.p3,
            pid: self.pid,
        }
    }
}

/// Errors that can occur when building a components (assembly) object.
#[derive(Debug, Error, Clone)]
pub enum ComponentsObjectError {
    /// Component is missing a UUID when Production extension is required.
    ///
    /// Call [`ComponentBuilder::uuid()`] when configuring components.
    #[error("production extension is enabled but uuid is not set")]
    ComponentUuidNotSet,

    /// Component has a path set but Production extension is not enabled.
    ///
    /// Call [`ModelBuilder::make_production_extension_required()`] before setting paths.
    #[error("Path is set for a Component without enabling the Production extension")]
    PathSetWithoutProductionExtension,

    /// Component references an object ID that doesn't exist.
    ///
    /// Ensure the referenced object has been added to the model before creating
    /// components that reference it.
    #[error("One or more Component References unknown objects")]
    ObjectReferenceNotFoundForComponent,

    /// Object is missing a UUID when Production extension is required.
    ///
    /// Call [`ComponentsObjectBuilder::uuid()`] to set the UUID.
    #[error("Production extension is enabled but Uuid is not set")]
    ObjectUuidNotSet,

    /// The path passed to [`ComponentBuilder::path()`] is not a valid package path.
    #[error("Invalid component path: {0}")]
    InvalidPath(#[from] PathResourceError),

    /// Foreign content passed to an `any_attribute` / `any_element` builder method is invalid.
    #[error("Invalid foreign (xs:any) content: {0}")]
    InvalidAnyExtension(#[from] AnyError),
}

/// Builder for creating assembly objects that reference other objects.
///
/// `ComponentsObjectBuilder` creates objects that don't have their own geometry,
/// but instead reference other objects (mesh objects or other assemblies) as components.
/// Each component can have its own transform.
///
/// This is useful for:
/// - Creating assemblies of multiple parts
/// - Building hierarchical model structures
///
/// Access component-building methods directly via [`Deref`] to [`ComponentsBuilder`].
///
/// # Examples
///
/// ```rust,ignore
/// // First create a mesh object to reference
/// let bolt_id = builder.add_mesh_object(|obj| {
///     obj.name("Bolt");
///     // ... add geometry
///     Ok(())
/// })?;
///
/// // Create an assembly referencing the bolt multiple times
/// let assembly_id = builder.add_components_object(|obj| {
///     obj.name("BoltAssembly");
///
///     // Add first bolt
///     obj.add_component(bolt_id);
///
///     // Add second bolt with transform
///     obj.add_component_advanced(bolt_id, |comp| {
///         comp.transform(Transform([
///             1.0, 0.0, 0.0,
///             0.0, 1.0, 0.0,
///             0.0, 0.0, 1.0,
///             10.0, 0.0, 0.0  // Translated 10mm in X
///         ]));
///     });
///
///     Ok(())
/// })?;
/// ```
pub type ComponentsObjectBuilder = ObjectBuilder<ComponentsBuilder>;

impl ComponentsObjectBuilder {
    fn new(
        object_id: ObjectId,
        all_existing_object_ids: &[ObjectId],
        is_production_ext_required: bool,
    ) -> Self {
        Self {
            entity: ComponentsBuilder::new(all_existing_object_ids),
            metadata: Vec::new(),
            metadata_group_any_extensions: Default::default(),
            object_id,
            objecttype: Some(object::ObjectType::Model),
            thumbnail: None,
            partnumber: None,
            name: None,
            pid: OptionalResourceId::none(),
            pindex: OptionalResourceIndex::none(),
            uuid: None,
            slicestackid: OptionalResourceId::none(),
            slicepath: None,
            meshresolution: None,
            any_extensions: AnyExtensions::default(),
            is_production_ext_required,
        }
    }

    fn build(self) -> Result<object::Object, ComponentsObjectError> {
        let components = self
            .entity
            .build_components(self.is_production_ext_required)?;

        if self.is_production_ext_required && self.uuid.is_none() {
            return Err(ComponentsObjectError::ObjectUuidNotSet);
        }

        Ok(object::Object {
            id: self.object_id.0,
            objecttype: self.objecttype,
            thumbnail: self.thumbnail,
            partnumber: self.partnumber.map(Into::into),
            name: self.name.map(Into::into),
            pid: self.pid,
            pindex: self.pindex,
            uuid: self.uuid,
            slicestackid: self.slicestackid,
            slicepath: self.slicepath,
            meshresolution: self.meshresolution,
            kind: Some(object::ObjectKind::Components(components)),
            // components: Some(components),
            any_extensions: self.any_extensions,
            metadatagroup: MetadataGroup::from_parts(
                self.metadata,
                self.metadata_group_any_extensions,
            ),
        })
    }
}

/// Builder for managing components in an assembly object.
///
/// Components are references to other objects with optional transforms, UUIDs, and paths.
/// The builder validates that referenced objects exist in the model.
pub struct ComponentsBuilder {
    components: Vec<Component>,
    any_extensions: AnyAttributeExtensions,

    all_existing_object_ids: Vec<ObjectId>,
}

impl ComponentsBuilder {
    fn new(all_existing_object_ids: &[ObjectId]) -> Self {
        ComponentsBuilder {
            components: vec![],
            any_extensions: Default::default(),
            all_existing_object_ids: all_existing_object_ids.to_vec(),
        }
    }

    foreign_content_accessor!(content components_any_extensions_mut => any_extensions: AnyAttributeExtensions, "components");

    /// Add a simple component referencing an object by ID.
    ///
    /// The component will use the identity transform and have no UUID or path
    /// (unless required by Production extension).
    ///
    /// # Parameters
    ///
    /// - `object_id`: The ID of the object to reference
    ///
    /// # Examples
    ///
    /// ```rust,ignore
    /// obj.add_component(part_id);
    /// ```
    pub fn add_component(&mut self, object_id: ObjectId) -> &mut Self {
        self.components
            .push(ComponentBuilder::new(object_id).build());
        self
    }

    /// Add a component with advanced configuration.
    ///
    /// This method allows you to configure transforms, UUID, and path for the
    /// component using a closure.
    ///
    /// # Parameters
    ///
    /// - `object_id`: The ID of the object to reference
    /// - `f`: A closure that configures the [`ComponentBuilder`]
    ///
    /// # Examples
    ///
    /// ```rust,ignore
    /// obj.add_component_advanced(part_id, |comp| {
    ///     comp.transform(Transform([1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 10.0, 0.0, 0.0]));
    ///     comp.uuid("component-uuid");
    ///     comp.path("/path/to/model.model")?;
    ///     Ok(())
    /// })?;
    /// ```
    ///
    /// # Errors
    ///
    /// Returns the error returned by the closure.
    pub fn add_component_advanced<F>(
        &mut self,
        object_id: ObjectId,
        f: F,
    ) -> Result<&mut Self, ComponentsObjectError>
    where
        F: FnOnce(&mut ComponentBuilder) -> Result<(), ComponentsObjectError>,
    {
        let mut builder = ComponentBuilder::new(object_id);
        f(&mut builder)?;

        let component = builder.build();
        self.components.push(component);

        Ok(self)
    }

    fn build_components(
        self,
        is_production_ext_required: bool,
    ) -> Result<Components, ComponentsObjectError> {
        if is_production_ext_required {
            let all_uuid_set = self.components.iter().all(|c| c.uuid.is_some());
            if !all_uuid_set {
                return Err(ComponentsObjectError::ComponentUuidNotSet);
            }
        } else {
            let all_path_is_not_set = self.components.iter().all(|c| c.path.is_none());
            if !all_path_is_not_set {
                return Err(ComponentsObjectError::PathSetWithoutProductionExtension);
            }
        }

        let all_object_exists = self
            .components
            .iter()
            .all(|c| self.all_existing_object_ids.contains(&ObjectId(c.objectid)));

        if !all_object_exists {
            return Err(ComponentsObjectError::ObjectReferenceNotFoundForComponent);
        }

        Ok(Components {
            component: self.components,
            any_extensions: self.any_extensions,
        })
    }
}

/// Builder for configuring an individual component within an assembly.
///
/// Components reference existing objects and can have their own transform,
/// UUID, and path attributes.
pub struct ComponentBuilder {
    objectid: u32,
    transform: Option<Transform>,
    path: Option<PathResource>,
    uuid: Option<UuidResource>,
    any_extensions: AnyExtensions,
}

#[cfg(feature = "any")]
any_extensions_builder_methods!(ComponentBuilder);

impl ComponentBuilder {
    /// Creates a new ComponentBuilder for the given object ID.
    pub fn new(object_id: ObjectId) -> Self {
        Self {
            objectid: object_id.0,
            transform: None,
            path: None,
            uuid: None,
            any_extensions: AnyExtensions::default(),
        }
    }

    /// Sets the transform for this component.
    pub fn transform(&mut self, transform: &[f64; 16]) -> &mut Self {
        self.transform = Some(Transform::from_column_major_matrix(transform));
        self
    }

    /// Set the UUID for this component.
    ///
    /// Required when Production extension is enabled.
    pub fn uuid(&mut self, uuid: &str) -> &mut Self {
        self.uuid = Some(UuidResource::from(uuid));
        self
    }

    /// Set the path for this component.
    ///
    /// Only allowed when Production extension is enabled. The path specifies
    /// an alternative model file where the referenced object can be found.
    ///
    /// # Errors
    ///
    /// Returns [`PathResourceError`] if `path` is not a valid package path.
    pub fn path(&mut self, path: &str) -> Result<&mut Self, PathResourceError> {
        self.path = Some(PathResource::try_from(path)?);
        Ok(self)
    }

    fn build(self) -> Component {
        Component {
            objectid: self.objectid,
            transform: self.transform,
            path: self.path,
            uuid: self.uuid,
            any_extensions: self.any_extensions,
        }
    }
}

/// Errors that can occur when building a boolean shape object.
#[derive(Debug, Error, Clone, PartialEq)]
pub enum BooleanShapeError {
    /// Base object ID is not set.
    ///
    /// Call [`BooleanShapeBuilder::base_object()`] before building.
    #[error("Base object ID is not set")]
    BaseObjectNotSet,

    /// No boolean operands were added.
    ///
    /// At least one boolean operand must be added via [`BooleanShapeBuilder::add_boolean()`].
    #[error("At least one boolean operand is required")]
    NoBooleanOperands,

    /// Object is missing a UUID when Production extension is required.
    ///
    /// Call [`BooleanObjectBuilder::uuid()`] to set the UUID.
    #[error("Production extension is enabled but Uuid is not set")]
    ObjectUuidNotSet,

    /// The path passed to [`BooleanBuilder::path()`] is not a valid package path.
    #[error("Invalid boolean operand path: {0}")]
    InvalidPath(#[from] PathResourceError),

    /// Foreign content passed to an `any_attribute` / `any_element` builder method is invalid.
    #[error("Invalid foreign (xs:any) content: {0}")]
    InvalidAnyExtension(#[from] AnyError),
}

/// Builder for creating boolean shape objects for CSG operations.
///
/// `BooleanObjectBuilder` creates objects that define boolean operations (union, difference,
/// intersection) between a base object and one or more operand objects. This is useful for
/// creating complex shapes through constructive solid geometry (CSG).
///
/// Access boolean operation configuration methods directly via [`Deref`] to [`BooleanShapeBuilder`].
///
/// # Examples
///
/// ```rust,ignore
/// // First create base mesh and operand meshes
/// let cube_id = builder.add_mesh_object(|obj| {
///     obj.name("Cube");
///     // ... add cube geometry
///     Ok(())
/// })?;
///
/// let sphere_id = builder.add_mesh_object(|obj| {
///     obj.name("Sphere");
///     // ... add sphere geometry
///     Ok(())
/// })?;
///
/// // Create boolean shape: cube minus sphere
/// let result_id = builder.add_booleanshape_object(|obj| {
///     obj.name("CubeMinusSphere");
///     obj.base_object(cube_id, BooleanOperation::Difference);
///     obj.add_boolean(sphere_id);
///     Ok(())
/// })?;
/// ```
pub type BooleanObjectBuilder = ObjectBuilder<BooleanShapeBuilder>;

impl BooleanObjectBuilder {
    fn new(object_id: ObjectId, is_production_ext_required: bool) -> Self {
        Self {
            entity: BooleanShapeBuilder::new(),
            metadata: Vec::new(),
            metadata_group_any_extensions: Default::default(),
            object_id,
            objecttype: Some(object::ObjectType::Model),
            thumbnail: None,
            partnumber: None,
            name: None,
            pid: OptionalResourceId::none(),
            pindex: OptionalResourceIndex::none(),
            uuid: None,
            slicestackid: OptionalResourceId::none(),
            slicepath: None,
            meshresolution: None,
            any_extensions: AnyExtensions::default(),
            is_production_ext_required,
        }
    }

    fn build(self) -> Result<object::Object, BooleanShapeError> {
        let boolean_shape = self.entity.build_boolean_shape()?;

        if self.is_production_ext_required && self.uuid.is_none() {
            return Err(BooleanShapeError::ObjectUuidNotSet);
        }

        Ok(object::Object {
            id: self.object_id.0,
            objecttype: self.objecttype,
            thumbnail: self.thumbnail,
            partnumber: self.partnumber.map(Into::into),
            name: self.name.map(Into::into),
            pid: self.pid,
            pindex: self.pindex,
            uuid: self.uuid,
            slicestackid: self.slicestackid,
            slicepath: self.slicepath,
            meshresolution: self.meshresolution,
            kind: Some(object::ObjectKind::BooleanShape(boolean_shape)),
            any_extensions: self.any_extensions,
            metadatagroup: MetadataGroup::from_parts(
                self.metadata,
                self.metadata_group_any_extensions,
            ),
        })
    }
}

/// Builder for configuring boolean operations in a boolean shape object.
///
/// `BooleanShapeBuilder` manages the base object reference, boolean operation type,
/// and the list of operand objects for CSG operations.
pub struct BooleanShapeBuilder {
    any_extensions: AnyExtensions,
    base_object_id: Option<ObjectId>,
    operation: boolean::BooleanOperation,
    base_transform: Option<Transform>,
    base_path: Option<PathResource>,
    booleans: Vec<boolean::Boolean>,
}

impl BooleanShapeBuilder {
    fn new() -> Self {
        Self {
            any_extensions: Default::default(),
            base_object_id: None,
            operation: boolean::BooleanOperation::Union,
            base_transform: None,
            base_path: None,
            booleans: Vec::new(),
        }
    }

    /// Set the base object and boolean operation type.
    ///
    /// The base object is the primary object to which boolean operations are applied.
    /// The operation type determines how operands are combined with the base.
    ///
    /// # Parameters
    ///
    /// - `object_id`: The ID of the base object
    /// - `operation`: The boolean operation (Union, Difference, or Intersection)
    ///
    /// # Examples
    ///
    /// ```rust,ignore
    /// obj.base_object(cube_id, BooleanOperation::Difference);
    /// ```
    pub fn base_object(
        &mut self,
        object_id: ObjectId,
        operation: boolean::BooleanOperation,
    ) -> &mut Self {
        self.base_object_id = Some(object_id);
        self.operation = operation;
        self
    }

    /// Set a transform to apply to the base object.
    ///
    /// # Parameters
    ///
    /// - `transform`: A 4x4 transformation matrix as column major 1D matrix
    pub fn base_transform(&mut self, transform: &[f64; 16]) -> &mut Self {
        self.base_transform = Some(Transform::from_column_major_matrix(transform));
        self
    }

    /// Set a path for the base object (Production extension).
    ///
    /// Only valid when used with the Production extension in root model files.
    ///
    /// # Parameters
    ///
    /// - `path`: Path to the model file containing the base object
    ///
    /// # Errors
    ///
    /// Returns [`PathResourceError`] if the path is not a valid package path.
    pub fn base_path(&mut self, path: &str) -> Result<&mut Self, PathResourceError> {
        self.base_path = Some(PathResource::try_from(path)?);
        Ok(self)
    }

    /// Add a boolean operand with the default configuration.
    ///
    /// This is a convenience method that adds an operand with no transform.
    ///
    /// # Parameters
    ///
    /// - `object_id`: The ID of the operand object
    pub fn add_boolean(&mut self, object_id: ObjectId) -> &mut Self {
        self.booleans.push(BooleanBuilder::new(object_id).build());
        self
    }

    /// Add a boolean operand with advanced configuration.
    ///
    /// This method allows you to configure transform and path for the operand
    /// using a closure.
    ///
    /// # Parameters
    ///
    /// - `object_id`: The ID of the operand object
    /// - `f`: A closure that configures the [`BooleanBuilder`]
    ///
    /// # Errors
    ///
    /// Returns the error returned by the closure.
    pub fn add_boolean_advanced<F>(
        &mut self,
        object_id: ObjectId,
        f: F,
    ) -> Result<&mut Self, BooleanShapeError>
    where
        F: FnOnce(&mut BooleanBuilder) -> Result<(), BooleanShapeError>,
    {
        let mut builder = BooleanBuilder::new(object_id);
        f(&mut builder)?;
        self.booleans.push(builder.build());
        Ok(self)
    }

    fn build_boolean_shape(self) -> Result<boolean::BooleanShape, BooleanShapeError> {
        let base_object_id = self
            .base_object_id
            .ok_or(BooleanShapeError::BaseObjectNotSet)?;

        if self.booleans.is_empty() {
            return Err(BooleanShapeError::NoBooleanOperands);
        }

        Ok(boolean::BooleanShape {
            objectid: base_object_id.0,
            operation: self.operation,
            transform: self.base_transform,
            path: self.base_path,
            booleans: self.booleans,
            any_extensions: self.any_extensions,
        })
    }

    foreign_content_accessor!(content shape_any_extensions_mut => any_extensions: AnyExtensions, "bo:booleanshape");
}

/// Builder for configuring individual boolean operands.
///
/// `BooleanBuilder` allows you to set transforms and paths for boolean operands.
pub struct BooleanBuilder {
    any_extensions: AnyAttributeExtensions,
    objectid: ObjectId,
    transform: Option<Transform>,
    path: Option<PathResource>,
}

impl BooleanBuilder {
    fn new(objectid: ObjectId) -> Self {
        Self {
            any_extensions: Default::default(),
            objectid,
            transform: None,
            path: None,
        }
    }

    /// Set a transform to apply to this operand.
    ///
    /// # Parameters
    ///
    /// - `transform`: A 4x4 transformation matrix as column major 1D array
    pub fn transform(&mut self, transform: &[f64; 16]) -> &mut Self {
        self.transform = Some(Transform::from_column_major_matrix(transform));
        self
    }

    /// Set a path for this operand (Production extension).
    ///
    /// Only valid when used with the Production extension in root model files.
    ///
    /// # Parameters
    ///
    /// - `path`: Path to the model file containing the operand object
    ///
    /// # Errors
    ///
    /// Returns [`PathResourceError`] if `path` is not a valid package path.
    pub fn path(&mut self, path: &str) -> Result<&mut Self, PathResourceError> {
        self.path = Some(PathResource::try_from(path)?);
        Ok(self)
    }

    fn build(self) -> boolean::Boolean {
        boolean::Boolean {
            objectid: self.objectid.0,
            transform: self.transform,
            path: self.path,
            any_extensions: self.any_extensions,
        }
    }

    foreign_content_accessor!(content any_extensions_mut => any_extensions: AnyAttributeExtensions, "bo:boolean");
}

/// Errors that can occur when building an object whose shape is a foreign element.
/// Requires the `any` feature.
#[cfg(feature = "any")]
#[derive(Debug, Error)]
pub enum AnyShapeObjectError {
    /// The shape element is not set.
    ///
    /// Call [`AnyShapeBuilder::shape()`] before building.
    #[error("Shape element is not set")]
    ShapeNotSet,

    /// Object is missing a UUID when Production extension is required.
    ///
    /// Call [`AnyShapeObjectBuilder::uuid()`] to set the UUID.
    #[error("Production extension is enabled but Uuid is not set")]
    ObjectUuidNotSet,

    /// The shape element or foreign content passed to an `any_attribute` / `any_element` builder
    /// method is invalid.
    #[error("Invalid foreign (xs:any) content: {0}")]
    InvalidAnyExtension(#[from] AnyError),
}

/// Builder for objects whose shape is a foreign element (`xs:any`) instead of a mesh,
/// components, boolean shape or displacement mesh, as defined by a custom or future extension.
/// Requires the `any` feature.
///
/// Access the shape configuration via [`Deref`] to [`AnyShapeBuilder`].
///
/// A consumer has to understand the shape to use the object, so consider also registering its
/// namespace with [`ModelBuilder::add_required_extension`]; the shape then uses that prefix.
///
/// # Examples
///
/// ```rust,ignore
/// let id = builder.add_any_shape_object(|obj| {
///     obj.name("Sphere");
///     obj.shape(AnyElement::new(ACME_NS, "sphere")?.with_attribute("", "radius", "5")?)?;
///     Ok(())
/// })?;
/// ```
#[cfg(feature = "any")]
pub type AnyShapeObjectBuilder = ObjectBuilder<AnyShapeBuilder>;

#[cfg(feature = "any")]
impl AnyShapeObjectBuilder {
    fn new(object_id: ObjectId, is_production_ext_required: bool) -> Self {
        Self {
            entity: AnyShapeBuilder { shape: None },
            metadata: Vec::new(),
            metadata_group_any_extensions: Default::default(),
            object_id,
            objecttype: Some(object::ObjectType::Model),
            thumbnail: None,
            partnumber: None,
            name: None,
            pid: OptionalResourceId::none(),
            pindex: OptionalResourceIndex::none(),
            uuid: None,
            slicestackid: OptionalResourceId::none(),
            slicepath: None,
            meshresolution: None,
            any_extensions: AnyExtensions::default(),
            is_production_ext_required,
        }
    }

    fn build(self) -> Result<object::Object, AnyShapeObjectError> {
        let shape = self.entity.shape.ok_or(AnyShapeObjectError::ShapeNotSet)?;

        if self.is_production_ext_required && self.uuid.is_none() {
            return Err(AnyShapeObjectError::ObjectUuidNotSet);
        }

        Ok(object::Object {
            id: self.object_id.0,
            objecttype: self.objecttype,
            thumbnail: self.thumbnail,
            partnumber: self.partnumber.map(Into::into),
            name: self.name.map(Into::into),
            pid: self.pid,
            pindex: self.pindex,
            uuid: self.uuid,
            slicestackid: self.slicestackid,
            slicepath: self.slicepath,
            meshresolution: self.meshresolution,
            kind: Some(object::ObjectKind::Any(shape)),
            any_extensions: self.any_extensions,
            metadatagroup: MetadataGroup::from_parts(
                self.metadata,
                self.metadata_group_any_extensions,
            ),
        })
    }
}

/// Builder for the foreign element that defines the shape of an [`AnyShapeObjectBuilder`].
/// Requires the `any` feature.
#[cfg(feature = "any")]
pub struct AnyShapeBuilder {
    shape: Option<AnyElement>,
}

#[cfg(feature = "any")]
impl AnyShapeBuilder {
    /// Set the element that defines the shape, replacing an earlier one.
    ///
    /// The element keeps its full subtree. Use [`AnyElement::encode`] to create it from a type
    /// modelling the extension.
    ///
    /// # Errors
    ///
    /// Returns [`AnyShapeObjectError::InvalidAnyExtension`] if the element is not in a foreign
    /// namespace (empty or the 3MF core namespace).
    pub fn shape(&mut self, element: AnyElement) -> Result<&mut Self, AnyShapeObjectError> {
        if !is_foreign_namespace(element.ns()) {
            return Err(AnyError::NotForeignNamespace(element.ns().to_owned()).into());
        }
        self.shape = Some(element);
        Ok(self)
    }
}

/// Builder for organizing triangles into named sets.
///
/// Triangle sets allow you to group triangles within a mesh for organizational purposes,
/// such as identifying different faces or regions. Each set has a name and identifier,
/// and references triangles either individually or as ranges.
///
/// Triangle sets are added as a recommended extension (not required).
pub struct TriangleSetsBuilder {
    any_extensions: AnyAttributeExtensions,
    sets: Vec<triangle_set::TriangleSet>,
}

impl TriangleSetsBuilder {
    fn new() -> Self {
        Self {
            any_extensions: Default::default(),
            sets: Vec::new(),
        }
    }

    /// Add a triangle set with a name, identifier, and triangle references.
    ///
    /// Triangles can be referenced either individually (via `refs`) or as ranges
    /// (via `ranges`). Both methods can be used together.
    ///
    /// # Parameters
    ///
    /// - `name`: Human-readable name for the set
    /// - `identifier`: Unique identifier for the set
    /// - `refs`: Slice of individual triangle indices to include
    /// - `ranges`: Slice of triangle index ranges (inclusive start, inclusive end)
    pub fn add_set(
        &mut self,
        name: &str,
        identifier: &str,
        refs: &[u32],
        ranges: &[(u32, u32)],
    ) -> &mut Self {
        use crate::model::domain::triangle_set::{TriangleRef, TriangleRefRange, TriangleSet};

        let triangle_ref = refs.iter().map(|&index| TriangleRef { index }).collect();
        let triangle_refrange = ranges
            .iter()
            .map(|&(start, end)| TriangleRefRange {
                startindex: start,
                endindex: end,
            })
            .collect();

        self.sets.push(TriangleSet {
            name: name.into(),
            identifier: identifier.into(),
            triangle_ref,
            triangle_refrange,
            any_extensions: Default::default(),
            triangle_ref_any_extensions: Default::default(),
            triangle_refrange_any_extensions: Default::default(),
        });
        self
    }

    /// Add a triangle set configured with a [`TriangleSetBuilder`] closure, for example to add
    /// foreign content to the set or its references.
    ///
    /// # Parameters
    ///
    /// - `name`: Human-readable name for the set
    /// - `identifier`: Unique identifier for the set
    /// - `f`: A closure that configures the [`TriangleSetBuilder`]
    pub fn add_set_advanced<F>(&mut self, name: &str, identifier: &str, f: F) -> &mut Self
    where
        F: FnOnce(&mut TriangleSetBuilder),
    {
        let mut builder = TriangleSetBuilder::new(name, identifier);
        f(&mut builder);
        self.sets.push(builder.build());
        self
    }

    fn build(self) -> crate::model::domain::triangle_set::TriangleSets {
        crate::model::domain::triangle_set::TriangleSets {
            trianglesets: self.sets,
            any_extensions: self.any_extensions,
        }
    }

    foreign_content_accessor!(content any_extensions_mut => any_extensions: AnyAttributeExtensions, "t:trianglesets");
}

/// Builder for a single triangle set, used by [`TriangleSetsBuilder::add_set_advanced()`].
pub struct TriangleSetBuilder {
    name: StrResource,
    identifier: StrResource,
    refs: Vec<triangle_set::TriangleRef>,
    ranges: Vec<triangle_set::TriangleRefRange>,
    any_extensions: AnyExtensions,
    ref_any_extensions: ItemAnyExtensions,
    refrange_any_extensions: ItemAnyExtensions,
}

impl TriangleSetBuilder {
    fn new(name: &str, identifier: &str) -> Self {
        Self {
            name: name.into(),
            identifier: identifier.into(),
            refs: Vec::new(),
            ranges: Vec::new(),
            any_extensions: Default::default(),
            ref_any_extensions: Default::default(),
            refrange_any_extensions: Default::default(),
        }
    }

    /// Add a reference to a triangle by index.
    pub fn add_ref(&mut self, index: ResourceIndex) -> &mut Self {
        self.refs.push(triangle_set::TriangleRef { index });
        self
    }

    /// Add references to several triangles by index.
    pub fn add_refs(&mut self, indices: &[ResourceIndex]) -> &mut Self {
        self.refs.extend(
            indices
                .iter()
                .map(|&index| triangle_set::TriangleRef { index }),
        );
        self
    }

    /// Add a range of triangle indices (inclusive start, inclusive end).
    pub fn add_range(&mut self, start: ResourceIndex, end: ResourceIndex) -> &mut Self {
        self.ranges.push(triangle_set::TriangleRefRange {
            startindex: start,
            endindex: end,
        });
        self
    }

    /// Add several ranges of triangle indices (inclusive start, inclusive end).
    pub fn add_ranges(&mut self, ranges: &[(ResourceIndex, ResourceIndex)]) -> &mut Self {
        for &(start, end) in ranges {
            self.add_range(start, end);
        }
        self
    }

    fn build(self) -> triangle_set::TriangleSet {
        triangle_set::TriangleSet {
            name: self.name,
            identifier: self.identifier,
            triangle_ref: self.refs,
            triangle_refrange: self.ranges,
            any_extensions: self.any_extensions,
            triangle_ref_any_extensions: self.ref_any_extensions,
            triangle_refrange_any_extensions: self.refrange_any_extensions,
        }
    }

    foreign_content_accessor!(content any_extensions_mut => any_extensions: AnyExtensions, "t:triangleset");

    foreign_content_accessor!(entries ref_any_extensions_mut => ref_any_extensions: ItemAnyExtensions, "t:ref");

    foreign_content_accessor!(entries refrange_any_extensions_mut => refrange_any_extensions: ItemAnyExtensions, "t:refrange");
}

/// Builder for constructing beam lattice structures.
///
/// Beam lattices define strut-like structures connecting vertices in a mesh.
/// They are part of the 3MF Beam Lattice extension and are useful for representing
/// lightweight lattice structures, supports, or truss designs.
///
/// The builder allows you to:
/// - Define beams connecting pairs of vertices
/// - Add balls (spherical nodes) at vertices
/// - Organize beams and balls into named sets
/// - Configure default properties like radius, ball mode, clipping, etc.
///
/// The Beam Lattice extension namespace is automatically added when beams are present.
pub struct BeamLatticeBuilder {
    ball_any_extensions: ItemAnyExtensions,
    beam_any_extensions: ItemAnyExtensions,
    beams_any_extensions: AnyElementExtensions,
    balls_any_extensions: AnyElementExtensions,
    beamsets_any_extensions: AnyElementExtensions,
    any_extensions: AnyExtensions,
    minlength: Option<f64>,
    radius: Option<f64>,
    ballmode: Option<beamlattice::BallMode>,
    ballradius: Option<f64>,
    clippingmode: Option<beamlattice::ClippingMode>,
    clippingmesh: OptionalResourceId,
    representationmesh: OptionalResourceId,
    pid: OptionalResourceId,
    pindex: OptionalResourceIndex,
    cap: Option<beamlattice::CapMode>,
    beams: Vec<beamlattice::Beam>,
    balls: Vec<beamlattice::Ball>,
    beamsets: Vec<beamlattice::BeamSet>,
}

impl BeamLatticeBuilder {
    fn new() -> Self {
        Self {
            ball_any_extensions: Default::default(),
            beam_any_extensions: Default::default(),
            beams_any_extensions: Default::default(),
            balls_any_extensions: Default::default(),
            beamsets_any_extensions: Default::default(),
            any_extensions: Default::default(),
            minlength: None,
            radius: None,
            ballmode: None,
            ballradius: None,
            clippingmode: None,
            clippingmesh: OptionalResourceId::none(),
            representationmesh: OptionalResourceId::none(),
            pid: OptionalResourceId::none(),
            pindex: OptionalResourceIndex::none(),
            cap: None,
            beams: Vec::new(),
            balls: Vec::new(),
            beamsets: Vec::new(),
        }
    }

    /// Set the minimum length for beams (default: 0.0001).
    ///
    /// Beams shorter than this length may be ignored during processing.
    pub fn minlength(&mut self, minlength: f64) -> &mut Self {
        self.minlength = Some(minlength);
        self
    }

    /// Set the default radius for all beams (default: 0.0001).
    ///
    /// Individual beams can override this with their own radius values.
    pub fn radius(&mut self, radius: f64) -> &mut Self {
        self.radius = Some(radius);
        self
    }

    /// Set how balls (nodes) are rendered at beam connections.
    ///
    /// See [`BallMode`] for available options.
    pub fn ballmode(&mut self, mode: beamlattice::BallMode) -> &mut Self {
        self.ballmode = Some(mode);
        self
    }

    /// Set the default radius for all balls.
    ///
    /// Individual balls can override this with their own radius values.
    pub fn ballradius(&mut self, radius: f64) -> &mut Self {
        self.ballradius = Some(radius);
        self
    }

    /// Set how the lattice is clipped by the clipping mesh.
    ///
    /// See `ClippingMode` for available options.
    pub fn clippingmode(&mut self, mode: beamlattice::ClippingMode) -> &mut Self {
        self.clippingmode = Some(mode);
        self
    }

    /// Set the mesh object used for clipping the lattice.
    ///
    /// The lattice will be clipped to the bounds of this mesh based on the clipping mode.
    pub fn clippingmesh(&mut self, object_id: ObjectId) -> &mut Self {
        self.clippingmesh = OptionalResourceId::new(object_id.0);
        self
    }

    /// Set an alternative mesh for visualization.
    ///
    /// This mesh can be used as a simplified representation of the lattice.
    pub fn representationmesh(&mut self, object_id: ObjectId) -> &mut Self {
        self.representationmesh = OptionalResourceId::new(object_id.0);
        self
    }

    /// Set the property ID for the lattice.
    pub fn pid(&mut self, pid: ResourceId) -> &mut Self {
        self.pid = OptionalResourceId::new(pid);
        self
    }

    /// Set the property index for the lattice.
    pub fn pindex(&mut self, pindex: ResourceIndex) -> &mut Self {
        self.pindex = Some(pindex).into();
        self
    }

    /// Set the default cap mode for beam ends.
    ///
    /// Individual beams can override this. See [`CapMode`] for available options.
    pub fn cap(&mut self, cap: beamlattice::CapMode) -> &mut Self {
        self.cap = Some(cap);
        self
    }

    /// Add a simple beam connecting two vertices.
    ///
    /// The beam will use default properties (radius, cap mode, etc.).
    ///
    /// # Parameters
    ///
    /// - `v1`: Index of the first vertex
    /// - `v2`: Index of the second vertex
    pub fn add_beam(&mut self, v1: ResourceIndex, v2: ResourceIndex) -> &mut Self {
        let beam = BeamBuilder::new(v1, v2).build();
        self.beams.push(beam);
        self
    }

    /// Add a beam with custom configuration.
    ///
    /// Use this method to configure individual beam properties like radius, cap modes, etc.
    ///
    /// # Parameters
    ///
    /// - `v1`: Index of the first vertex
    /// - `v2`: Index of the second vertex
    /// - `f`: A closure that configures the [`BeamBuilder`]
    pub fn add_beam_advanced<F>(&mut self, v1: ResourceIndex, v2: ResourceIndex, f: F) -> &mut Self
    where
        F: FnOnce(BeamBuilder) -> BeamBuilder,
    {
        let builder = BeamBuilder::new(v1, v2);
        let beam = f(builder).build();
        self.beams.push(beam);
        self
    }

    /// Add multiple simple beams from vertex pairs.
    ///
    /// # Parameters
    ///
    /// - `vertex_pairs`: Slice of `(v1, v2)` vertex index pairs
    pub fn add_beams(&mut self, vertex_pairs: &[(ResourceIndex, ResourceIndex)]) -> &mut Self {
        for &(v1, v2) in vertex_pairs {
            self.add_beam(v1, v2);
        }
        self
    }

    /// Add a simple ball (spherical node) at a vertex.
    ///
    /// The ball will use default properties (radius, etc.).
    ///
    /// # Parameters
    ///
    /// - `vindex`: Index of the vertex where the ball is located
    pub fn add_ball(&mut self, vindex: ResourceIndex) -> &mut Self {
        let ball = BallBuilder::new(vindex).build();
        self.balls.push(ball);
        self
    }

    /// Add a ball with custom configuration.
    ///
    /// Use this method to configure individual ball properties like radius.
    ///
    /// # Parameters
    ///
    /// - `vindex`: Index of the vertex where the ball is located
    /// - `f`: A closure that configures the [`BallBuilder`]
    pub fn add_ball_advanced<F>(&mut self, vindex: ResourceIndex, f: F) -> &mut Self
    where
        F: FnOnce(BallBuilder) -> BallBuilder,
    {
        let builder = BallBuilder::new(vindex);
        let ball = f(builder).build();
        self.balls.push(ball);
        self
    }

    /// Add multiple simple balls from vertex indices.
    ///
    /// # Parameters
    ///
    /// - `vindices`: Slice of vertex indices where balls should be placed
    pub fn add_balls(&mut self, vindices: &[ResourceIndex]) -> &mut Self {
        for &vindex in vindices {
            self.add_ball(vindex);
        }
        self
    }

    /// Add a beam set to organize beams and balls into named groups.
    ///
    /// # Parameters
    ///
    /// - `f`: A closure that configures the [`BeamSetBuilder`]
    pub fn add_beamset<F>(&mut self, f: F) -> &mut Self
    where
        F: FnOnce(&mut BeamSetBuilder),
    {
        let mut builder = BeamSetBuilder::new();
        f(&mut builder);
        self.beamsets.push(builder.build());
        self
    }

    fn build(self) -> beamlattice::BeamLattice {
        let beams = beamlattice::Beams {
            beam: self.beams,
            any_extensions: self.beams_any_extensions,
            beam_any_extensions: self.beam_any_extensions,
        };

        let balls = if self.balls.is_empty() {
            None
        } else {
            Some(beamlattice::Balls {
                ball: self.balls,
                any_extensions: self.balls_any_extensions,
                ball_any_extensions: self.ball_any_extensions,
            })
        };

        let beamsets = if self.beamsets.is_empty() {
            None
        } else {
            Some(beamlattice::BeamSets {
                beamset: self.beamsets,
                any_extensions: self.beamsets_any_extensions,
            })
        };

        beamlattice::BeamLattice {
            minlength: self.minlength.unwrap_or(0.0001).into(),
            radius: self.radius.unwrap_or(0.0001).into(),
            ballmode: self.ballmode,
            ballradius: self.ballradius.map(Double::from),
            clippingmode: self.clippingmode,
            clippingmesh: self.clippingmesh,
            representationmesh: self.representationmesh,
            pid: self.pid,
            pindex: self.pindex,
            cap: self.cap,
            beams,
            balls,
            beamsets,
            any_extensions: self.any_extensions,
        }
    }

    foreign_content_accessor!(content any_extensions_mut => any_extensions: AnyExtensions, "b:beamlattice");

    foreign_content_accessor!(entries beam_any_extensions_mut => beam_any_extensions: ItemAnyExtensions, "b:beam");

    foreign_content_accessor!(entries ball_any_extensions_mut => ball_any_extensions: ItemAnyExtensions, "b2:ball");

    foreign_content_accessor!(content beams_any_extensions_mut => beams_any_extensions: AnyElementExtensions, "b:beams");

    /// Direct access to the foreign child elements of `<b2:balls>`.
    ///
    /// The element is only written when at least one ball is added. Content added here is
    /// checked when the model is written. Requires the `any` feature.
    #[cfg(feature = "any")]
    pub fn balls_any_extensions_mut(&mut self) -> &mut AnyElementExtensions {
        &mut self.balls_any_extensions
    }

    /// Direct access to the foreign child elements of `<b:beamsets>`.
    ///
    /// The element is only written when at least one beam set is added. Content added here is
    /// checked when the model is written. Requires the `any` feature.
    #[cfg(feature = "any")]
    pub fn beamsets_any_extensions_mut(&mut self) -> &mut AnyElementExtensions {
        &mut self.beamsets_any_extensions
    }
}

/// Builder for individual beams in a beam lattice
pub struct BeamBuilder {
    v1: ResourceIndex,
    v2: ResourceIndex,
    r1: Option<f64>,
    r2: Option<f64>,
    p1: OptionalResourceIndex,
    p2: OptionalResourceIndex,
    pid: OptionalResourceId,
    cap1: Option<beamlattice::CapMode>,
    cap2: Option<beamlattice::CapMode>,
}

impl BeamBuilder {
    /// Create a new beam with the specified vertex indices
    pub fn new(v1: ResourceIndex, v2: ResourceIndex) -> Self {
        Self {
            v1,
            v2,
            r1: None,
            r2: None,
            p1: OptionalResourceIndex::none(),
            p2: OptionalResourceIndex::none(),
            pid: OptionalResourceId::none(),
            cap1: None,
            cap2: None,
        }
    }

    /// Set the radius at the first vertex
    pub fn radius_1(mut self, radius: f64) -> Self {
        self.r1 = Some(radius);
        self
    }

    /// Set the radius at the second vertex
    pub fn radius_2(mut self, radius: f64) -> Self {
        self.r2 = Some(radius);
        self
    }

    /// Set the property index for the first vertex
    pub fn pindex_1(mut self, pindex: OptionalResourceIndex) -> Self {
        self.p1 = pindex;
        self
    }

    /// Set the property index for the second vertex
    pub fn pindex_2(mut self, pindex: OptionalResourceIndex) -> Self {
        self.p2 = pindex;
        self
    }

    /// Set the property ID for the beam
    pub fn pid(mut self, pid: ResourceId) -> Self {
        self.pid = OptionalResourceId::new(pid);
        self
    }

    /// Set the cap mode for the first end of the beam
    pub fn cap_1(mut self, cap: beamlattice::CapMode) -> Self {
        self.cap1 = Some(cap);
        self
    }

    /// Set the cap mode for the second end of the beam
    pub fn cap_2(mut self, cap: beamlattice::CapMode) -> Self {
        self.cap2 = Some(cap);
        self
    }

    fn build(self) -> beamlattice::Beam {
        beamlattice::Beam {
            v1: self.v1,
            v2: self.v2,
            r1: self.r1.map(Double::from),
            r2: self.r2.map(Double::from),
            p1: self.p1,
            p2: self.p2,
            pid: self.pid,
            cap1: self.cap1,
            cap2: self.cap2,
        }
    }
}

/// Builder for balls in a beam lattice
pub struct BallBuilder {
    vindex: ResourceIndex,
    r: Option<f64>,
    p: OptionalResourceIndex,
    pid: OptionalResourceId,
}

impl BallBuilder {
    /// Create a new ball at the specified vertex index
    pub fn new(vindex: ResourceIndex) -> Self {
        Self {
            vindex,
            r: None,
            p: OptionalResourceIndex::none(),
            pid: OptionalResourceId::none(),
        }
    }

    /// Set the radius of the ball
    pub fn radius(mut self, radius: f64) -> Self {
        self.r = Some(radius);
        self
    }

    /// Set the property index for the ball
    pub fn pindex(mut self, pindex: OptionalResourceIndex) -> Self {
        self.p = pindex;
        self
    }

    /// Set the property ID for the ball
    pub fn pid(mut self, pid: ResourceIndex) -> Self {
        self.pid = OptionalResourceId::new(pid);
        self
    }

    fn build(self) -> beamlattice::Ball {
        beamlattice::Ball {
            vindex: self.vindex,
            r: self.r.map(Double::from),
            p: self.p,
            pid: self.pid,
        }
    }
}

/// Builder for beam sets in a beam lattice
pub struct BeamSetBuilder {
    ballref_any_extensions: ItemAnyExtensions,
    refs_any_extensions: ItemAnyExtensions,
    any_extensions: AnyExtensions,
    name: Option<String>,
    identifier: Option<String>,
    beam_refs: Vec<ResourceIndex>,
    ball_refs: Vec<ResourceIndex>,
}

impl BeamSetBuilder {
    fn new() -> Self {
        Self {
            ballref_any_extensions: Default::default(),
            refs_any_extensions: Default::default(),
            any_extensions: Default::default(),
            name: None,
            identifier: None,
            beam_refs: Vec::new(),
            ball_refs: Vec::new(),
        }
    }

    /// Set the name of the beam set
    pub fn name(&mut self, name: &str) -> &mut Self {
        self.name = Some(name.to_owned());
        self
    }

    /// Set the identifier of the beam set
    pub fn identifier(&mut self, id: &str) -> &mut Self {
        self.identifier = Some(id.to_owned());
        self
    }

    /// Add a reference to a beam by index
    pub fn add_beam_ref(&mut self, index: ResourceIndex) -> &mut Self {
        self.beam_refs.push(index);
        self
    }

    /// Add multiple beam references
    pub fn add_beam_refs(&mut self, indices: &[ResourceIndex]) -> &mut Self {
        self.beam_refs.extend_from_slice(indices);
        self
    }

    /// Add a reference to a ball by index
    pub fn add_ball_ref(&mut self, index: ResourceIndex) -> &mut Self {
        self.ball_refs.push(index);
        self
    }

    /// Add multiple ball references
    pub fn add_ball_refs(&mut self, indices: &[ResourceIndex]) -> &mut Self {
        self.ball_refs.extend_from_slice(indices);
        self
    }

    fn build(self) -> beamlattice::BeamSet {
        beamlattice::BeamSet {
            name: self.name.map(Into::into),
            identifier: self.identifier.map(Into::into),
            refs: self
                .beam_refs
                .into_iter()
                .map(|index| beamlattice::BeamRef { index })
                .collect(),
            ballref: self
                .ball_refs
                .into_iter()
                .map(|index| beamlattice::BallRef { index })
                .collect(),
            any_extensions: self.any_extensions,
            refs_any_extensions: self.refs_any_extensions,
            ballref_any_extensions: self.ballref_any_extensions,
        }
    }

    foreign_content_accessor!(content any_extensions_mut => any_extensions: AnyExtensions, "b:beamset");

    foreign_content_accessor!(entries refs_any_extensions_mut => refs_any_extensions: ItemAnyExtensions, "b:ref");

    foreign_content_accessor!(entries ballref_any_extensions_mut => ballref_any_extensions: ItemAnyExtensions, "b2:ballref");
}

/// Builder for a color group resource.
pub struct ColorGroupBuilder {
    any_extensions: AnyAttributeExtensions,
    id: ResourceId,
    colors: Vec<material::ColorElement>,
}

impl ColorGroupBuilder {
    fn new(id: ResourceId) -> Self {
        Self {
            any_extensions: Default::default(),
            id,
            colors: Vec::new(),
        }
    }

    /// Adds a color to the color group.
    pub fn add_color(&mut self, color: crate::model::Color) -> &mut Self {
        self.colors.push(material::ColorElement { color });
        self
    }

    /// Adds multiple colors to the color group.
    pub fn add_colors(&mut self, colors: &[crate::model::Color]) -> &mut Self {
        for color in colors {
            self.add_color(*color);
        }
        self
    }

    fn build(self) -> material::ColorGroup {
        material::ColorGroup {
            id: self.id,
            color: self.colors,
            any_extensions: self.any_extensions,
        }
    }

    foreign_content_accessor!(content any_extensions_mut => any_extensions: AnyAttributeExtensions, "m:colorgroup");
}

/// Builder for a texture2d resource.
pub struct Texture2DBuilder {
    any_extensions: AnyAttributeExtensions,
    id: ResourceId,
    path: Option<PathResource>,
    contenttype: Option<material::TextureContentType>,
    tilestyleu: Option<material::TileStyle>,
    tilestylev: Option<material::TileStyle>,
    filter: Option<material::Filter>,
}

impl Texture2DBuilder {
    fn new(id: ResourceId) -> Self {
        Self {
            any_extensions: Default::default(),
            id,
            path: None,
            contenttype: None,
            tilestyleu: None,
            tilestylev: None,
            filter: None,
        }
    }

    /// Sets the path to the texture image file.
    ///
    /// # Errors
    ///
    /// Returns [`PathResourceError`] if the path is not a valid package path.
    pub fn path(&mut self, path: &str) -> Result<&mut Self, PathResourceError> {
        self.path = Some(PathResource::try_from(path)?);
        Ok(self)
    }

    /// Sets the content type of the texture.
    pub fn content_type(&mut self, content_type: material::TextureContentType) -> &mut Self {
        self.contenttype = Some(content_type);
        self
    }

    /// Sets the tile style for the U coordinate.
    pub fn tilestyle_u(&mut self, tilestyle: material::TileStyle) -> &mut Self {
        self.tilestyleu = Some(tilestyle);
        self
    }

    /// Sets the tile style for the V coordinate.
    pub fn tilestyle_v(&mut self, tilestyle: material::TileStyle) -> &mut Self {
        self.tilestylev = Some(tilestyle);
        self
    }

    /// Sets the filter for the texture.
    pub fn filter(&mut self, filter: material::Filter) -> &mut Self {
        self.filter = Some(filter);
        self
    }

    fn build(self) -> Result<material::Texture2D, Texture2DError> {
        Ok(material::Texture2D {
            id: self.id,
            path: self.path.ok_or(Texture2DError::PathNotSet)?,
            contenttype: self.contenttype.ok_or(Texture2DError::ContentTypeNotSet)?,
            tilestyleu: self.tilestyleu,
            tilestylev: self.tilestylev,
            filter: self.filter,
            any_extensions: self.any_extensions,
        })
    }

    foreign_content_accessor!(content any_extensions_mut => any_extensions: AnyAttributeExtensions, "m:texture2d");
}

/// Builder for a texture2d group resource.
pub struct Texture2DGroupBuilder {
    tex2coord_any_extensions: ItemAttributeExtensions,
    any_extensions: AnyAttributeExtensions,
    id: ResourceId,
    texid: Option<ResourceId>,
    tex2coord: Vec<material::Tex2Coord>,
}

impl Texture2DGroupBuilder {
    fn new(id: ResourceId) -> Self {
        Self {
            tex2coord_any_extensions: Default::default(),
            any_extensions: Default::default(),
            id,
            texid: None,
            tex2coord: Vec::new(),
        }
    }

    /// Sets the texture ID for this group.
    pub fn texid(&mut self, texid: ResourceId) -> &mut Self {
        self.texid = Some(texid);
        self
    }

    /// Adds a texture coordinate to the group.
    pub fn add_tex_coord(&mut self, u: f64, v: f64) -> &mut Self {
        self.tex2coord.push(material::Tex2Coord {
            u: u.into(),
            v: v.into(),
        });
        self
    }

    /// Adds multiple texture coordinates to the group.
    pub fn add_tex_coords(&mut self, coords: &[(f64, f64)]) -> &mut Self {
        for &(u, v) in coords {
            self.add_tex_coord(u, v);
        }
        self
    }

    fn build(self) -> Result<material::Texture2DGroup, Texture2DGroupError> {
        Ok(material::Texture2DGroup {
            id: self.id,
            texid: self.texid.ok_or(Texture2DGroupError::TexIdNotSet)?,
            tex2coord: self.tex2coord,
            any_extensions: self.any_extensions,
            tex2coord_any_extensions: self.tex2coord_any_extensions,
        })
    }

    foreign_content_accessor!(content any_extensions_mut => any_extensions: AnyAttributeExtensions, "m:texture2dgroup");

    foreign_content_accessor!(entries tex2coord_any_extensions_mut => tex2coord_any_extensions: ItemAttributeExtensions, "m:tex2coord");
}

/// Builder for composite materials.
pub struct CompositeMaterialsBuilder {
    any_extensions: AnyAttributeExtensions,
    id: ResourceId,
    matid: Option<ResourceId>,
    matindices: Vec<ResourceIndex>,
    composite: Vec<material::Composite>,
}

impl CompositeMaterialsBuilder {
    fn new(id: ResourceId) -> Self {
        Self {
            any_extensions: Default::default(),
            id,
            matid: None,
            matindices: Vec::new(),
            composite: Vec::new(),
        }
    }

    /// Sets the material ID for this composite material.
    pub fn matid(&mut self, matid: ResourceId) -> &mut Self {
        self.matid = Some(matid);
        self
    }

    /// Sets the material indices for this composite material.
    pub fn matindices(&mut self, matindices: &[ResourceIndex]) -> &mut Self {
        self.matindices = matindices.to_vec();
        self
    }

    /// Adds a material index to this composite material.
    pub fn add_matindex(&mut self, matindex: ResourceIndex) -> &mut Self {
        self.matindices.push(matindex);
        self
    }

    /// Adds a composite value set to this composite material.
    pub fn add_composite(&mut self, values: &[f64]) -> &mut Self {
        self.composite.push(material::Composite {
            values: values.iter().copied().map(Into::into).collect(),
        });
        self
    }

    /// Adds multiple composite value sets to this composite material.
    pub fn add_composites(&mut self, values: &[Vec<f64>]) -> &mut Self {
        for composite in values {
            self.add_composite(composite);
        }
        self
    }

    fn build(self) -> Result<material::CompositeMaterials, CompositeMaterialsError> {
        if self.matindices.is_empty() {
            return Err(CompositeMaterialsError::MatIndicesEmpty);
        }
        Ok(material::CompositeMaterials {
            id: self.id,
            matid: self.matid.ok_or(CompositeMaterialsError::MatIdNotSet)?,
            matindices: ResourceIndexCollection::from(self.matindices),
            composite: self.composite,
            any_extensions: self.any_extensions,
        })
    }

    foreign_content_accessor!(content any_extensions_mut => any_extensions: AnyAttributeExtensions, "m:compositematerials");
}

/// Builder for multi-properties.
pub struct MultiPropertiesBuilder {
    multi_any_extensions: ItemAttributeExtensions,
    any_extensions: AnyAttributeExtensions,
    id: ResourceId,
    pids: Vec<ResourceId>,
    blendmethods: Option<StrResource>,
    multi: Vec<material::Multi>,
}

impl MultiPropertiesBuilder {
    fn new(id: ResourceId) -> Self {
        Self {
            multi_any_extensions: Default::default(),
            any_extensions: Default::default(),
            id,
            pids: Vec::new(),
            blendmethods: None,
            multi: Vec::new(),
        }
    }

    /// Sets the property IDs for this multi-property.
    pub fn pids(&mut self, pids: &[ResourceId]) -> &mut Self {
        self.pids = pids.to_vec();
        self
    }

    /// Adds a property ID to this multi-property.
    pub fn add_pid(&mut self, pid: ResourceId) -> &mut Self {
        self.pids.push(pid);
        self
    }

    /// Sets the blend methods for this multi-property.
    pub fn blendmethods(&mut self, methods: &[material::BlendMethod]) -> &mut Self {
        let value = methods
            .iter()
            .map(|method| match method {
                material::BlendMethod::Mix => "mix",
                material::BlendMethod::Multiply => "multiply",
            })
            .collect::<Vec<_>>()
            .join(" ");
        self.blendmethods = Some(StrResource::new(&value));
        self
    }

    /// Sets the raw blend methods string for this multi-property.
    pub fn blendmethods_raw(&mut self, methods: &str) -> &mut Self {
        self.blendmethods = Some(StrResource::new(methods));
        self
    }

    /// Adds a multi-property index set to this multi-property.
    pub fn add_multi(&mut self, pindices: &[ResourceIndex]) -> &mut Self {
        self.multi.push(material::Multi {
            pindices: ResourceIndexCollection::from(pindices.to_vec()),
        });
        self
    }

    fn build(self) -> Result<material::MultiProperties, MultiPropertiesError> {
        if self.pids.is_empty() {
            return Err(MultiPropertiesError::PidsEmpty);
        }
        Ok(material::MultiProperties {
            id: self.id,
            pids: ResourceIdCollection::from(self.pids),
            blendmethods: self.blendmethods,
            multi: self.multi,
            any_extensions: self.any_extensions,
            multi_any_extensions: self.multi_any_extensions,
        })
    }

    foreign_content_accessor!(content any_extensions_mut => any_extensions: AnyAttributeExtensions, "m:multiproperties");

    foreign_content_accessor!(entries multi_any_extensions_mut => multi_any_extensions: ItemAttributeExtensions, "m:multi");
}

/// Builder for base materials.
pub struct BaseMaterialsBuilder {
    any_extensions: AnyAttributeExtensions,
    id: ResourceId,
    bases: Vec<Base>,
}

impl BaseMaterialsBuilder {
    fn new(id: ResourceId) -> Self {
        Self {
            any_extensions: Default::default(),
            id,
            bases: Vec::new(),
        }
    }

    foreign_content_accessor!(content any_extensions_mut => any_extensions: AnyAttributeExtensions, "basematerials");

    foreign_content_accessor!(entry base_any_extensions_mut => bases[]: AnyAttributeExtensions, "base");

    /// Adds a base material with a display color string.
    pub fn add_base(&mut self, name: &str, displaycolor: &str) -> &mut Self {
        self.bases.push(Base {
            name: StrResource::new(name),
            displaycolor: StrResource::new(displaycolor),
            any_extensions: Default::default(),
        });
        self
    }

    /// Adds a base material with a color value.
    pub fn add_base_color(&mut self, name: &str, displaycolor: crate::model::Color) -> &mut Self {
        self.bases.push(Base {
            name: StrResource::new(name),
            displaycolor: StrResource::new(displaycolor.to_hex_compact()),
            any_extensions: Default::default(),
        });
        self
    }

    fn build(self) -> BaseMaterials {
        BaseMaterials {
            id: self.id,
            base: self.bases,
            any_extensions: self.any_extensions,
        }
    }
}

/// Builder for displacement2d resources.
pub struct Displacement2DBuilder {
    any_extensions: AnyAttributeExtensions,
    id: ResourceId,
    path: Option<PathResource>,
    channel: Option<displacement::ChannelName>,
    tilestyleu: Option<displacement::TileStyle>,
    tilestylev: Option<displacement::TileStyle>,
    filter: Option<displacement::Filter>,
}

impl Displacement2DBuilder {
    fn new(id: ResourceId) -> Self {
        Self {
            any_extensions: Default::default(),
            id,
            path: None,
            channel: None,
            tilestyleu: None,
            tilestylev: None,
            filter: None,
        }
    }

    /// Sets the path to the displacement map image file.
    ///
    /// # Errors
    ///
    /// Returns [`PathResourceError`] if the path is not a valid package path.
    pub fn path(&mut self, path: &str) -> Result<&mut Self, PathResourceError> {
        self.path = Some(PathResource::try_from(path)?);
        Ok(self)
    }

    /// Sets the channel name for this displacement map.
    pub fn channel(&mut self, channel: displacement::ChannelName) -> &mut Self {
        self.channel = Some(channel);
        self
    }

    /// Sets the tile style for the U coordinate.
    pub fn tilestyle_u(&mut self, tilestyle: displacement::TileStyle) -> &mut Self {
        self.tilestyleu = Some(tilestyle);
        self
    }

    /// Sets the tile style for the V coordinate.
    pub fn tilestyle_v(&mut self, tilestyle: displacement::TileStyle) -> &mut Self {
        self.tilestylev = Some(tilestyle);
        self
    }

    /// Sets the filter for this displacement map.
    pub fn filter(&mut self, filter: displacement::Filter) -> &mut Self {
        self.filter = Some(filter);
        self
    }

    fn build(self) -> Result<displacement::Displacement2D, Displacement2DError> {
        Ok(displacement::Displacement2D {
            id: self.id,
            path: self.path.ok_or(Displacement2DError::PathNotSet)?,
            channel: self.channel,
            tilestyleu: self.tilestyleu,
            tilestylev: self.tilestylev,
            filter: self.filter,
            any_extensions: self.any_extensions,
        })
    }

    foreign_content_accessor!(content any_extensions_mut => any_extensions: AnyAttributeExtensions, "d:displacement2d");
}

/// Builder for norm vector groups.
pub struct NormVectorGroupBuilder {
    normvector_any_extensions: ItemAttributeExtensions,
    any_extensions: AnyExtensions,
    id: ResourceId,
    vectors: Vec<displacement::NormVector>,
}

impl NormVectorGroupBuilder {
    fn new(id: ResourceId) -> Self {
        Self {
            normvector_any_extensions: Default::default(),
            any_extensions: Default::default(),
            id,
            vectors: Vec::new(),
        }
    }

    /// Adds a normal vector to the group.
    pub fn add_norm_vector(&mut self, x: f64, y: f64, z: f64) -> &mut Self {
        self.vectors.push(displacement::NormVector {
            x: x.into(),
            y: y.into(),
            z: z.into(),
        });
        self
    }

    /// Adds multiple normal vectors to the group.
    pub fn add_norm_vectors(&mut self, vectors: &[[f64; 3]]) -> &mut Self {
        for vector in vectors {
            self.add_norm_vector(vector[0], vector[1], vector[2]);
        }
        self
    }

    fn build(self) -> displacement::NormVectorGroup {
        displacement::NormVectorGroup {
            id: self.id,
            normvector: self.vectors,
            any_extensions: self.any_extensions,
            normvector_any_extensions: self.normvector_any_extensions,
        }
    }

    foreign_content_accessor!(content any_extensions_mut => any_extensions: AnyExtensions, "d:normvectorgroup");

    foreign_content_accessor!(entries normvector_any_extensions_mut => normvector_any_extensions: ItemAttributeExtensions, "d:normvector");
}

/// Builder for displacement 2d groups.
pub struct Disp2DGroupBuilder {
    disp2dcoord_any_extensions: ItemAttributeExtensions,
    any_extensions: AnyExtensions,
    id: ResourceId,
    dispid: Option<ResourceId>,
    nid: Option<ResourceId>,
    height: Option<f64>,
    offset: Option<f64>,
    coords: Vec<displacement::Disp2DCoord>,
}

impl Disp2DGroupBuilder {
    fn new(id: ResourceId) -> Self {
        Self {
            disp2dcoord_any_extensions: Default::default(),
            any_extensions: Default::default(),
            id,
            dispid: None,
            nid: None,
            height: None,
            offset: None,
            coords: Vec::new(),
        }
    }

    /// Sets the displacement map ID for this group.
    pub fn displacement_map_id(&mut self, dispid: ResourceId) -> &mut Self {
        self.dispid = Some(dispid);
        self
    }

    /// Sets the normal vector group ID for this group.
    pub fn norm_vector_group_id(&mut self, nid: ResourceId) -> &mut Self {
        self.nid = Some(nid);
        self
    }

    /// Sets the displacement height for this group.
    pub fn height(&mut self, height: f64) -> &mut Self {
        self.height = Some(height);
        self
    }

    /// Sets the displacement offset for this group.
    pub fn offset(&mut self, offset: f64) -> &mut Self {
        self.offset = Some(offset);
        self
    }

    /// Adds a displacement coordinate to this group.
    pub fn add_coord(&mut self, u: f64, v: f64, n: ResourceIndex, f: Option<f64>) -> &mut Self {
        self.coords.push(displacement::Disp2DCoord {
            u: u.into(),
            v: v.into(),
            n,
            f: f.map(Into::into),
        });
        self
    }

    /// Adds multiple displacement coordinates to this group.
    pub fn add_coords(&mut self, coords: &[(f64, f64, ResourceIndex, Option<f64>)]) -> &mut Self {
        for &(u, v, n, f) in coords {
            self.add_coord(u, v, n, f);
        }
        self
    }

    fn build(self) -> Result<displacement::Disp2DGroup, Disp2DGroupError> {
        Ok(displacement::Disp2DGroup {
            id: self.id,
            dispid: self.dispid.ok_or(Disp2DGroupError::DispIdNotSet)?,
            nid: self.nid.ok_or(Disp2DGroupError::NormVectorGroupIdNotSet)?,
            height: self.height.ok_or(Disp2DGroupError::HeightNotSet)?.into(),
            offset: self.offset.map(Into::into),
            disp2dcoord: self.coords,
            any_extensions: self.any_extensions,
            disp2dcoord_any_extensions: self.disp2dcoord_any_extensions,
        })
    }

    foreign_content_accessor!(content any_extensions_mut => any_extensions: AnyExtensions, "d:disp2dgroup");

    foreign_content_accessor!(entries disp2dcoord_any_extensions_mut => disp2dcoord_any_extensions: ItemAttributeExtensions, "d:disp2dcoord");
}

/// Errors that can occur when SliceStack is built.
#[derive(Debug, Error, Clone, PartialEq)]
pub enum SliceStackBuilderError {
    /// Both Slice and Slice ref is set.
    #[error("Slice stack cannot contain both Slices and SliceRefs")]
    BothSliceAndSliceRefCannotBeSet,

    /// A path passed to a builder method is not a valid package path.
    #[error("Invalid path: {0}")]
    InvalidPath(#[from] PathResourceError),
}

/// Builder for constructing a slice stack with 2D slice data.
///
/// `SliceStackBuilder` allows you to define 2.5D geometry by adding slices
/// at different z-heights. Each slice contains vertices and polygons that
/// define the 2D contours at that layer.
///
/// Slice stacks can be referenced by objects to provide sliced model data
/// alongside or instead of mesh geometry.
///
/// # Examples
///
/// ```rust,ignore
/// use package::builder::{ModelBuilder, Unit};
///
/// let mut builder = ModelBuilder::new(Unit::Millimeter, true);
///
/// // Create a slice stack with two layers
/// let stack_id = builder.add_slice_stack(|stack| {
///     stack.zbottom(0.0);
///     
///     // Add first slice at z=0.1
///     stack.add_slice(|slice| {
///         slice.ztop(0.1);
///         slice.add_vertices(&[
///             (0.0, 0.0),
///             (10.0, 0.0),
///             (10.0, 10.0),
///             (0.0, 10.0),
///         ]);
///         slice.add_polygon(|poly| {
///             poly.start_vertex(0);
///             poly.add_segment(1);
///             poly.add_segment(2);
///             poly.add_segment(3);
///         });
///     });
///     Ok(())
/// })?;
///
/// // Create an object that references the slice stack
/// let obj_id = builder.add_mesh_object(|obj| {
///     obj.name("SlicedObject");
///     obj.slice_stack(stack_id, None, None)?; // slicestack_id, slicepath, meshresolution
///     // ... add mesh data
///     Ok(())
/// }).unwrap();
/// ```
pub struct SliceStackBuilder {
    any_extensions: AnyAttributeExtensions,
    id: SliceStackId,
    zbottom: Option<f64>,
    slices: Vec<slice::Slice>,
    slicerefs: Vec<slice::SliceRef>,
}

impl SliceStackBuilder {
    fn new(id: SliceStackId) -> Self {
        Self {
            any_extensions: Default::default(),
            id,
            zbottom: None,
            slices: Vec::new(),
            slicerefs: Vec::new(),
        }
    }

    /// Set the starting z-level relative to the build platform.
    ///
    /// This allows alignment between mesh vertices and slice data.
    ///
    /// # Parameters
    ///
    /// - `zbottom`: The z-bottom position in model units
    pub fn zbottom(&mut self, zbottom: f64) -> &mut Self {
        self.zbottom = Some(zbottom);
        self
    }

    /// Add a slice (2D layer) to this stack.
    ///
    /// # Parameters
    ///
    /// - `f`: A closure that configures a [`SliceBuilder`]
    pub fn add_slice<F>(&mut self, f: F) -> &mut Self
    where
        F: FnOnce(&mut SliceBuilder),
    {
        let mut builder = SliceBuilder::new();
        f(&mut builder);
        self.slices.push(builder.build());
        self
    }

    /// Add a reference to an external slice stack.
    ///
    /// This is used when slice data is stored in a separate model file.
    ///
    /// # Parameters
    ///
    /// - `slicestackid`: The ID of the slice stack in the external file
    /// - `slicepath`: Path to the model file containing the slice stack
    ///
    /// # Errors
    ///
    /// Returns [`PathResourceError`] if the path is not a valid package path.
    pub fn add_sliceref(
        &mut self,
        slicestackid: ResourceId,
        slicepath: &str,
    ) -> Result<&mut Self, PathResourceError> {
        self.slicerefs.push(slice::SliceRef {
            slicestackid,
            slicepath: PathResource::try_from(slicepath)?,
            any_extensions: Default::default(),
        });
        Ok(self)
    }

    foreign_content_accessor!(entry sliceref_any_extensions_mut => slicerefs[]: AnyAttributeExtensions, "s:sliceref");

    fn build(self) -> Result<slice::SliceStack, SliceStackBuilderError> {
        if !self.slicerefs.is_empty() && !self.slices.is_empty() {
            Err(SliceStackBuilderError::BothSliceAndSliceRefCannotBeSet)
        } else {
            Ok(slice::SliceStack {
                id: self.id.0,
                zbottom: self.zbottom.map(|zbot| zbot.into()),
                slice: self.slices,
                sliceref: self.slicerefs,
                any_extensions: self.any_extensions,
            })
        }
    }

    foreign_content_accessor!(content any_extensions_mut => any_extensions: AnyAttributeExtensions, "s:slicestack");
}

/// Builder for constructing individual 2D slices within a slice stack.
///
/// Each slice represents a horizontal cross-section at a specific z-height.
pub struct SliceBuilder {
    vertex_any_extensions: ItemAttributeExtensions,
    any_extensions: AnyExtensions,
    ztop: Option<f64>,
    vertices: Vec<slice::Vertex>,
    polygons: Vec<slice::Polygon>,
}

impl SliceBuilder {
    fn new() -> Self {
        Self {
            vertex_any_extensions: Default::default(),
            any_extensions: Default::default(),
            ztop: None,
            vertices: Vec::new(),
            polygons: Vec::new(),
        }
    }

    /// Set the z-position of the top of this slice.
    ///
    /// # Parameters
    ///
    /// - `ztop`: The z-top position in model units
    pub fn ztop(&mut self, ztop: f64) -> &mut Self {
        self.ztop = Some(ztop);
        self
    }

    /// Add a 2D vertex to this slice.
    ///
    /// Vertices are referenced by their 0-based index in the order added.
    ///
    /// # Parameters
    ///
    /// - `x`: X coordinate
    /// - `y`: Y coordinate
    pub fn add_vertex(&mut self, x: f64, y: f64) -> &mut Self {
        self.vertices.push(slice::Vertex {
            x: x.into(),
            y: y.into(),
        });
        self
    }

    /// Add multiple vertices from (x, y) tuples.
    ///
    /// # Parameters
    ///
    /// - `vertices`: Slice of (x, y) tuples
    pub fn add_vertices(&mut self, vertices: &[(f64, f64)]) -> &mut Self {
        for &(x, y) in vertices {
            self.vertices.push(slice::Vertex {
                x: x.into(),
                y: y.into(),
            });
        }
        self
    }

    /// Add a polygon to this slice.
    ///
    /// # Parameters
    ///
    /// - `f`: A closure that configures a [`PolygonBuilder`]
    pub fn add_polygon<F>(&mut self, f: F) -> &mut Self
    where
        F: FnOnce(&mut PolygonBuilder),
    {
        let mut builder = PolygonBuilder::new();
        f(&mut builder);
        self.polygons.push(builder.build());
        self
    }

    fn build(self) -> slice::Slice {
        let vertices = if self.vertices.is_empty() {
            None
        } else {
            Some(slice::Vertices {
                vertex: self.vertices,
                vertex_any_extensions: self.vertex_any_extensions,
            })
        };

        slice::Slice {
            ztop: self.ztop.unwrap_or(0.0).into(),
            vertices,
            polygon: self.polygons,
            any_extensions: self.any_extensions,
        }
    }

    foreign_content_accessor!(content any_extensions_mut => any_extensions: AnyExtensions, "s:slice");

    foreign_content_accessor!(entries vertex_any_extensions_mut => vertex_any_extensions: ItemAttributeExtensions, "s:vertex");
}

/// Builder for constructing polygons within a slice.
///
/// Polygons define closed or open contours made of line segments.
pub struct PolygonBuilder {
    segment_any_extensions: ItemAttributeExtensions,
    startv: Option<ResourceIndex>,
    segments: Vec<slice::Segment>,
}

impl PolygonBuilder {
    fn new() -> Self {
        Self {
            segment_any_extensions: Default::default(),
            startv: None,
            segments: Vec::new(),
        }
    }

    /// Set the starting vertex index for this polygon.
    ///
    /// This is the index of the first vertex of the first segment.
    ///
    /// # Parameters
    ///
    /// - `startv`: The starting vertex index
    pub fn start_vertex(&mut self, startv: ResourceIndex) -> &mut Self {
        self.startv = Some(startv);
        self
    }

    /// Add a segment to this polygon.
    ///
    /// Each segment connects from the previous segment's v2 (or startv for
    /// the first segment) to the specified vertex v2.
    ///
    /// # Parameters
    ///
    /// - `v2`: The index of the second vertex of this segment
    pub fn add_segment(&mut self, v2: ResourceIndex) -> &mut Self {
        self.segments.push(slice::Segment {
            v2,
            p1: OptionalResourceIndex::none(),
            p2: OptionalResourceIndex::none(),
            pid: OptionalResourceId::none(),
        });
        self
    }

    /// Add a segment with property indices.
    ///
    /// # Parameters
    ///
    /// - `v2`: The index of the second vertex of this segment
    /// - `p1`: Property index for the first vertex
    /// - `p2`: Property index for the second vertex
    pub fn add_segment_with_properties(
        &mut self,
        v2: ResourceIndex,
        p1: OptionalResourceIndex,
        p2: OptionalResourceIndex,
    ) -> &mut Self {
        self.segments.push(slice::Segment {
            v2,
            p1,
            p2,
            pid: OptionalResourceId::none(),
        });
        self
    }

    /// Add a segment with property indices and property id.
    pub fn add_segment_with_properties_and_pid(
        &mut self,
        v2: ResourceIndex,
        p1: OptionalResourceIndex,
        p2: OptionalResourceIndex,
        pid: OptionalResourceId,
    ) -> &mut Self {
        self.segments.push(slice::Segment { v2, p1, p2, pid });
        self
    }

    fn build(self) -> slice::Polygon {
        slice::Polygon {
            startv: self.startv.unwrap_or(0),
            segment: self.segments,
            segment_any_extensions: self.segment_any_extensions,
        }
    }

    foreign_content_accessor!(entries segment_any_extensions_mut => segment_any_extensions: ItemAttributeExtensions, "s:segment");
}

/// Errors that can occur when building a toolpath resource.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum ToolpathResourceError {
    /// The Production extension is not required: the Toolpath extension requires it, so
    /// [`ModelBuilder::make_production_extension_required`] must be called before a toolpath
    /// resource is added.
    #[error("The Toolpath extension requires the Production extension to be required first")]
    ProductionNotRequired,

    /// The UUID of the toolpath resource is not set.
    #[error("Toolpath resource UUID is not set")]
    UuidNotSet,

    /// The unit factor is not set, or not a positive number.
    #[error("Toolpath resource unit factor must be set to a positive number")]
    InvalidUnitFactor,

    /// Two laser sources have the same index.
    #[error("Duplicate laser source index: {0}")]
    DuplicateLaserIndex(u32),

    /// A laser index (the default laser, a sync group or a profile) names no declared laser
    /// source.
    #[error("Laser index {0} names no declared laser source")]
    UnknownLaserIndex(u32),

    /// Two sync groups have the same id.
    #[error("Duplicate sync group id: {0}")]
    DuplicateSyncGroup(u32),

    /// Two profiles have the same UUID.
    #[error("Duplicate toolpath profile UUID: {0}")]
    DuplicateProfileUuid(String),

    /// A path passed to a builder method is not a valid package path.
    #[error("Invalid path: {0}")]
    InvalidPath(#[from] PathResourceError),
}

/// Builder for a toolpath resource (`<tp:toolpathresource>`, Toolpath extension), created by
/// [`ModelBuilder::add_toolpath_resource`].
///
/// A UUID and a positive unit factor are required. When the resource is built, the laser
/// sources must have unique indices, and the default laser, the sync groups and the profiles
/// may only name declared lasers (when laser sources are declared).
pub struct ToolpathResourceBuilder {
    id: ResourceId,
    uuid: Option<UuidResource>,
    unitfactor: Option<f64>,
    toolpathtype: Option<ToolpathType>,
    lasersources: Option<LaserSources>,
    profiles: Vec<ToolpathProfile>,
    zbottom: Option<u32>,
    layers: Vec<ToolpathLayer>,
    data: Option<ToolpathData>,
    any_extensions: AnyAttributeExtensions,
}

impl ToolpathResourceBuilder {
    fn new(id: ResourceId) -> Self {
        Self {
            id,
            uuid: None,
            unitfactor: None,
            toolpathtype: None,
            lasersources: None,
            profiles: Vec::new(),
            zbottom: None,
            layers: Vec::new(),
            data: None,
            any_extensions: Default::default(),
        }
    }

    /// The id the resource gets in the model.
    pub fn id(&self) -> ResourceId {
        self.id
    }

    /// Sets the globally unique identifier of the resource (required).
    pub fn uuid(&mut self, uuid: &str) -> &mut Self {
        self.uuid = Some(UuidResource::from(uuid));
        self
    }

    /// Sets the factor that scales the integer toolpath coordinates to document units
    /// (required, positive).
    pub fn unit_factor(&mut self, unitfactor: f64) -> &mut Self {
        self.unitfactor = Some(unitfactor);
        self
    }

    /// Sets the kind of toolpath; [`ToolpathType::Planar`] if not set.
    pub fn toolpath_type(&mut self, toolpathtype: ToolpathType) -> &mut Self {
        self.toolpathtype = Some(toolpathtype);
        self
    }

    fn lasersources(&mut self) -> &mut LaserSources {
        self.lasersources.get_or_insert_with(|| LaserSources {
            default_laser: None,
            lasersource: Vec::new(),
            syncgroup: Vec::new(),
        })
    }

    /// Sets the laser used when neither a segment nor its profile selects one.
    pub fn default_laser(&mut self, index: u32) -> &mut Self {
        self.lasersources().default_laser = Some(index);
        self
    }

    /// Adds a laser source with its `index` and `name`; `f` sets its optional field.
    pub fn add_laser_source<F>(&mut self, index: u32, name: &str, f: F) -> &mut Self
    where
        F: FnOnce(&mut LaserSourceBuilder),
    {
        let mut builder = LaserSourceBuilder(LaserSource {
            index,
            name: StrResource::new(name),
            minx: None,
            maxx: None,
            miny: None,
            maxy: None,
            centerx: None,
            centery: None,
            cornerradius: None,
        });
        f(&mut builder);
        self.lasersources().lasersource.push(builder.0);
        self
    }

    /// Adds a sync group `id` of the lasers with the given indices.
    pub fn add_sync_group(&mut self, id: u32, lasers: &[u32]) -> &mut Self {
        self.lasersources().syncgroup.push(SyncGroup {
            id,
            lasers: ResourceIndexCollection::from(lasers.to_vec()),
        });
        self
    }

    /// Adds a process profile with its `uuid` and `name`; `f` sets its process parameters and
    /// modifiers.
    pub fn add_profile<F>(&mut self, uuid: &str, name: &str, f: F) -> &mut Self
    where
        F: FnOnce(&mut ToolpathProfileBuilder),
    {
        let mut builder = ToolpathProfileBuilder(ToolpathProfile {
            uuid: UuidResource::from(uuid),
            name: StrResource::new(name),
            laserpower: None,
            laserspeed: None,
            jumpspeed: None,
            laserfocus: None,
            spotradius: None,
            laserindex: None,
            depositionspeed: None,
            beadwidth: None,
            beadheight: None,
            prewaittime: None,
            postwaittime: None,
            modifier: Vec::new(),
            any_extensions: Default::default(),
        });
        f(&mut builder);
        self.profiles.push(builder.0);
        self
    }

    /// Sets the bottom z of the first layer, in device units.
    pub fn z_bottom(&mut self, zbottom: u32) -> &mut Self {
        self.zbottom = Some(zbottom);
        self
    }

    /// Adds a reference to the layer part at `path`, whose top is at `ztop` (device units).
    /// Layers are executed in the order they are added. Add the layer part itself with
    /// `ThreemfPackageBuilder::add_toolpath_layer`.
    ///
    /// # Errors
    ///
    /// Returns [`ToolpathResourceError::InvalidPath`] if `path` is not a valid package path.
    pub fn add_layer(
        &mut self,
        path: &str,
        ztop: Option<u32>,
    ) -> Result<&mut Self, ToolpathResourceError> {
        self.layers.push(ToolpathLayer {
            ztop,
            path: PathResource::try_from(path)?,
            any_extensions: Default::default(),
        });
        Ok(self)
    }

    foreign_content_accessor!(content any_extensions_mut => any_extensions: AnyAttributeExtensions, "tp:toolpathresource");

    foreign_content_accessor!(entry profile_any_extensions_mut => profiles[]: AnyAttributeExtensions, "tp:toolpathprofile");

    foreign_content_accessor!(entry layer_any_extensions_mut => layers[]: AnyAttributeExtensions, "tp:toolpathlayer");

    /// Direct access to the foreign content of `<tp:toolpathdata>`, the vendor data of the
    /// resource, which is written once it has content.
    ///
    /// Content added here is checked when the model is written. Requires the `any` feature.
    #[cfg(feature = "any")]
    pub fn data_any_extensions_mut(&mut self) -> &mut AnyExtensions {
        &mut self
            .data
            .get_or_insert_with(|| ToolpathData {
                any_extensions: Default::default(),
            })
            .any_extensions
    }

    fn build(self) -> Result<ToolpathResource, ToolpathResourceError> {
        let uuid = self.uuid.ok_or(ToolpathResourceError::UuidNotSet)?;
        let unitfactor = self
            .unitfactor
            .filter(|factor| factor.is_finite() && *factor > 0.0)
            .ok_or(ToolpathResourceError::InvalidUnitFactor)?;

        if let Some(lasers) = &self.lasersources {
            let mut indices: Vec<u32> = Vec::with_capacity(lasers.lasersource.len());
            for laser in &lasers.lasersource {
                if indices.contains(&laser.index) {
                    return Err(ToolpathResourceError::DuplicateLaserIndex(laser.index));
                }
                indices.push(laser.index);
            }
            let named = lasers
                .default_laser
                .into_iter()
                .chain(
                    lasers
                        .syncgroup
                        .iter()
                        .flat_map(|group| group.lasers.iter().copied()),
                )
                .chain(
                    self.profiles
                        .iter()
                        .filter_map(|profile| profile.laserindex),
                );
            for index in named {
                if !indices.contains(&index) {
                    return Err(ToolpathResourceError::UnknownLaserIndex(index));
                }
            }
            let mut groups: Vec<u32> = Vec::with_capacity(lasers.syncgroup.len());
            for group in &lasers.syncgroup {
                if groups.contains(&group.id) {
                    return Err(ToolpathResourceError::DuplicateSyncGroup(group.id));
                }
                groups.push(group.id);
            }
        } else if let Some(index) = self.profiles.iter().find_map(|profile| profile.laserindex) {
            // Without laser sources no laser index is declared.
            return Err(ToolpathResourceError::UnknownLaserIndex(index));
        }

        let mut uuids: Vec<&UuidResource> = Vec::with_capacity(self.profiles.len());
        for profile in &self.profiles {
            if uuids.contains(&&profile.uuid) {
                return Err(ToolpathResourceError::DuplicateProfileUuid(
                    profile.uuid.to_string().unwrap_or_default(),
                ));
            }
            uuids.push(&profile.uuid);
        }

        Ok(ToolpathResource {
            id: self.id,
            uuid,
            unitfactor: unitfactor.into(),
            toolpathtype: self.toolpathtype,
            lasersources: self.lasersources,
            toolpathprofiles: (!self.profiles.is_empty()).then_some(ToolpathProfiles {
                toolpathprofile: self.profiles,
            }),
            toolpathlayers: (!self.layers.is_empty() || self.zbottom.is_some()).then_some(
                ToolpathLayers {
                    zbottom: self.zbottom,
                    toolpathlayer: self.layers,
                },
            ),
            toolpathdata: self.data,
            any_extensions: self.any_extensions,
        })
    }
}

/// Builder for the optional fields of a laser source (`<tp:lasersource>`), used by
/// [`ToolpathResourceBuilder::add_laser_source`]. Values are in device units.
pub struct LaserSourceBuilder(LaserSource);

impl LaserSourceBuilder {
    /// Sets the field of the laser, from (`minx`, `miny`) to (`maxx`, `maxy`).
    pub fn bounds(&mut self, minx: i32, miny: i32, maxx: i32, maxy: i32) -> &mut Self {
        self.0.minx = Some(minx);
        self.0.miny = Some(miny);
        self.0.maxx = Some(maxx);
        self.0.maxy = Some(maxy);
        self
    }

    /// Sets the center of the laser field.
    pub fn center(&mut self, x: i32, y: i32) -> &mut Self {
        self.0.centerx = Some(x);
        self.0.centery = Some(y);
        self
    }

    /// Sets the corner radius of the laser field.
    pub fn corner_radius(&mut self, radius: u32) -> &mut Self {
        self.0.cornerradius = Some(radius);
        self
    }
}

/// Builder for the process parameters and modifiers of a toolpath profile
/// (`<tp:toolpathprofile>`), used by [`ToolpathResourceBuilder::add_profile`]. Speeds are in
/// mm/s, lengths in mm, power in W and wait times in microseconds.
pub struct ToolpathProfileBuilder(ToolpathProfile);

impl ToolpathProfileBuilder {
    /// Sets the laser power, in W.
    pub fn laser_power(&mut self, value: f64) -> &mut Self {
        self.0.laserpower = Some(value.into());
        self
    }

    /// Sets the marking speed, in mm/s.
    pub fn laser_speed(&mut self, value: f64) -> &mut Self {
        self.0.laserspeed = Some(value.into());
        self
    }

    /// Sets the jump speed, in mm/s.
    pub fn jump_speed(&mut self, value: f64) -> &mut Self {
        self.0.jumpspeed = Some(value.into());
        self
    }

    /// Sets the focus offset, in mm.
    pub fn laser_focus(&mut self, value: f64) -> &mut Self {
        self.0.laserfocus = Some(value.into());
        self
    }

    /// Sets the spot radius, in mm.
    pub fn spot_radius(&mut self, value: f64) -> &mut Self {
        self.0.spotradius = Some(value.into());
        self
    }

    /// Sets the laser that marks with this profile.
    pub fn laser_index(&mut self, index: u32) -> &mut Self {
        self.0.laserindex = Some(index);
        self
    }

    /// Sets the deposition speed, in mm/s.
    pub fn deposition_speed(&mut self, value: f64) -> &mut Self {
        self.0.depositionspeed = Some(value.into());
        self
    }

    /// Sets the bead width, in mm.
    pub fn bead_width(&mut self, value: f64) -> &mut Self {
        self.0.beadwidth = Some(value.into());
        self
    }

    /// Sets the bead height, in mm.
    pub fn bead_height(&mut self, value: f64) -> &mut Self {
        self.0.beadheight = Some(value.into());
        self
    }

    /// Sets the wait time before marking, in microseconds.
    pub fn pre_wait_time(&mut self, value: f64) -> &mut Self {
        self.0.prewaittime = Some(value.into());
        self
    }

    /// Sets the wait time after marking, in microseconds.
    pub fn post_wait_time(&mut self, value: f64) -> &mut Self {
        self.0.postwaittime = Some(value.into());
        self
    }

    /// Adds a modifier that scales the profile `attribute` between `minvalue` and `maxvalue`
    /// by the per-point `factor`.
    pub fn add_modifier(
        &mut self,
        attribute: &str,
        modifiertype: ModifierType,
        minvalue: f64,
        maxvalue: f64,
        factor: ModifierFactor,
    ) -> &mut Self {
        self.0.modifier.push(ToolpathProfileModifier {
            attribute: StrResource::new(attribute),
            modifiertype,
            minvalue: minvalue.into(),
            maxvalue: maxvalue.into(),
            factor,
            any_extensions: Default::default(),
        });
        self
    }

    /// Direct access to the foreign attributes of `<tp:toolpathprofile>`, such as
    /// machine-specific process parameters.
    ///
    /// Content added here is checked when the model is written. Requires the `any` feature.
    #[cfg(feature = "any")]
    pub fn any_extensions_mut(&mut self) -> &mut AnyAttributeExtensions {
        &mut self.0.any_extensions
    }

    /// Foreign attributes of the `<tp:modifier>` at `index`, in the order the modifiers were
    /// added, or `None` if there is no such modifier.
    ///
    /// Content added here is checked when the model is written. Requires the `any` feature.
    #[cfg(feature = "any")]
    pub fn modifier_any_extensions_mut(
        &mut self,
        index: usize,
    ) -> Option<&mut AnyAttributeExtensions> {
        self.0
            .modifier
            .get_mut(index)
            .map(|modifier| &mut modifier.any_extensions)
    }
}

/// Errors that can occur when building a toolpath layer part.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum LayerError {
    /// A segment references a part id not added with [`LayerBuilder::add_part`].
    #[error("Unknown part id: {0}")]
    UnknownPart(u32),

    /// A segment references a profile id not added with [`LayerBuilder::add_profile`].
    #[error("Unknown profile id: {0}")]
    UnknownProfile(u32),

    /// The segment type is not allowed for the toolpath type of the layer.
    #[error("A {segment:?} segment is not allowed in a {toolpath:?} toolpath")]
    SegmentTypeNotAllowed {
        /// The type of the segment.
        segment: SegmentType,
        /// The toolpath type of the layer.
        toolpath: ToolpathType,
    },

    /// The segment holds geometry of another kind than its type, such as a hatch line in a loop.
    #[error("A {0:?} segment holds geometry of another kind")]
    WrongGeometry(SegmentType),

    /// The segment has fewer points or lines than its type needs.
    #[error("A {segment:?} segment needs at least {min} entries, but has {count}")]
    TooFewEntries {
        /// The type of the segment.
        segment: SegmentType,
        /// The number of points or lines it has.
        count: usize,
        /// The number its type needs.
        min: usize,
    },

    /// A 6-axis point has a quaternion that cannot be normalized (all zero).
    #[error("A 6-axis point has an all-zero quaternion")]
    InvalidQuaternion,
}

/// Builder for a toolpath layer part ([`Layer`], Toolpath extension).
///
/// Parts and profiles get layer-local ids from [`add_part`](Self::add_part) and
/// [`add_profile`](Self::add_profile); segments must reference ids added before them. Each
/// segment is checked when it is added: its type must be allowed for the toolpath type given to
/// [`new`](Self::new), it may only hold the geometry of its type, and it needs at least 3 points
/// (loop), 2 points (polylines) or 1 line (hatch). Write the layer into a package with
/// `ThreemfPackageBuilder::add_toolpath_layer`.
pub struct LayerBuilder {
    toolpathtype: ToolpathType,
    parts: Vec<LayerPart>,
    profiles: Vec<LayerProfile>,
    data: Option<LayerData>,
    segments: Vec<Segment>,
    segments_any_extensions: AnyAttributeExtensions,
    any_extensions: AnyAttributeExtensions,
}

impl LayerBuilder {
    /// Creates a builder for a layer of a toolpath resource of type `toolpathtype`.
    pub fn new(toolpathtype: ToolpathType) -> Self {
        Self {
            toolpathtype,
            parts: Vec::new(),
            profiles: Vec::new(),
            data: None,
            segments: Vec::new(),
            segments_any_extensions: Default::default(),
            any_extensions: Default::default(),
        }
    }

    /// Adds a reference to the build item with the given UUID and returns its layer-local id.
    pub fn add_part(&mut self, uuid: &str) -> u32 {
        let id = self.parts.len() as u32 + 1;
        self.parts.push(LayerPart {
            id,
            uuid: UuidResource::from(uuid),
        });
        id
    }

    /// Adds a reference to the toolpath profile with the given UUID and returns its layer-local
    /// id.
    pub fn add_profile(&mut self, uuid: &str) -> u32 {
        let id = self.profiles.len() as u32 + 1;
        self.profiles.push(LayerProfile {
            id,
            uuid: UuidResource::from(uuid),
        });
        id
    }

    /// Adds a segment of `segmenttype` marked with the profile `profileid` for the part `partid`;
    /// `f` adds its points or lines and sets its optional attributes.
    ///
    /// # Errors
    ///
    /// Returns [`LayerError`] if an id is unknown, or if the segment type is not allowed for the
    /// toolpath type, holds other geometry or has too few entries.
    pub fn add_segment<F>(
        &mut self,
        segmenttype: SegmentType,
        profileid: u32,
        partid: u32,
        f: F,
    ) -> Result<&mut Self, LayerError>
    where
        F: FnOnce(&mut SegmentBuilder),
    {
        if !self.profiles.iter().any(|profile| profile.id == profileid) {
            return Err(LayerError::UnknownProfile(profileid));
        }
        if !self.parts.iter().any(|part| part.id == partid) {
            return Err(LayerError::UnknownPart(partid));
        }
        let allowed = match segmenttype {
            SegmentType::Loop | SegmentType::Polyline | SegmentType::Hatch => {
                self.toolpathtype == ToolpathType::Planar
            }
            SegmentType::Polyline3d => self.toolpathtype == ToolpathType::ThreeAxis,
            SegmentType::Polyline6d => self.toolpathtype == ToolpathType::SixAxis,
        };
        if !allowed {
            return Err(LayerError::SegmentTypeNotAllowed {
                segment: segmenttype,
                toolpath: self.toolpathtype,
            });
        }

        let mut builder = SegmentBuilder(Segment {
            segmenttype,
            profileid,
            partid,
            laserindex: None,
            lasersync: None,
            timeprediction: None,
            jumpprediction: None,
            tag: None,
            point: Vec::new(),
            point3d: Vec::new(),
            point6d: Vec::new(),
            hatch: Vec::new(),
            point_any_extensions: Default::default(),
            point3d_any_extensions: Default::default(),
            point6d_any_extensions: Default::default(),
            hatch_any_extensions: Default::default(),
            any_extensions: Default::default(),
        });
        f(&mut builder);
        let segment = builder.0;

        let (count, others, min) = match segmenttype {
            SegmentType::Loop => (
                segment.point.len(),
                segment.point3d.len() + segment.point6d.len() + segment.hatch.len(),
                3,
            ),
            SegmentType::Polyline => (
                segment.point.len(),
                segment.point3d.len() + segment.point6d.len() + segment.hatch.len(),
                2,
            ),
            SegmentType::Hatch => (
                segment.hatch.len(),
                segment.point.len() + segment.point3d.len() + segment.point6d.len(),
                1,
            ),
            SegmentType::Polyline3d => (
                segment.point3d.len(),
                segment.point.len() + segment.point6d.len() + segment.hatch.len(),
                2,
            ),
            SegmentType::Polyline6d => (
                segment.point6d.len(),
                segment.point.len() + segment.point3d.len() + segment.hatch.len(),
                2,
            ),
        };
        if others > 0 {
            return Err(LayerError::WrongGeometry(segmenttype));
        }
        if count < min {
            return Err(LayerError::TooFewEntries {
                segment: segmenttype,
                count,
                min,
            });
        }
        let zero = |value: Double| value.value() == 0.0;
        if segment
            .point6d
            .iter()
            .any(|p| zero(p.i) && zero(p.j) && zero(p.k) && zero(p.w))
        {
            return Err(LayerError::InvalidQuaternion);
        }

        self.segments.push(segment);
        Ok(self)
    }

    foreign_content_accessor!(content any_extensions_mut => any_extensions: AnyAttributeExtensions, "layer");

    foreign_content_accessor!(content segments_any_extensions_mut => segments_any_extensions: AnyAttributeExtensions, "segments");

    /// Direct access to the foreign content of `<data>`, the vendor data of the layer, which is
    /// written once it has content.
    ///
    /// Content added here is checked when the layer is written. Requires the `any` feature.
    #[cfg(feature = "any")]
    pub fn data_any_extensions_mut(&mut self) -> &mut AnyExtensions {
        &mut self
            .data
            .get_or_insert_with(|| LayerData {
                any_extensions: Default::default(),
            })
            .any_extensions
    }

    /// Builds the layer.
    pub fn build(self) -> Layer {
        let has_segments = !self.segments.is_empty();
        #[cfg(feature = "any")]
        let has_segments = has_segments || !self.segments_any_extensions.is_empty();
        Layer {
            parts: (!self.parts.is_empty()).then_some(LayerParts { part: self.parts }),
            profiles: (!self.profiles.is_empty()).then_some(LayerProfiles {
                profile: self.profiles,
            }),
            data: self.data,
            segments: has_segments.then_some(Segments {
                segment: self.segments,
                any_extensions: self.segments_any_extensions,
            }),
            any_extensions: self.any_extensions,
        }
    }
}

/// Builder for the geometry and optional attributes of a layer segment, used by
/// [`LayerBuilder::add_segment`]. Coordinates are integer device units.
///
/// Use only the geometry of the segment's type: points for loops and polylines, lines for
/// hatches, 3D points for 3-axis and 6D points for 6-axis polylines.
pub struct SegmentBuilder(Segment);

impl SegmentBuilder {
    /// Sets the laser that marks the segment, overriding the profile's laser.
    pub fn laser_index(&mut self, index: u32) -> &mut Self {
        self.0.laserindex = Some(index);
        self
    }

    /// Sets the sync group whose lasers must finish before the segment starts.
    pub fn laser_sync(&mut self, syncgroup: u32) -> &mut Self {
        self.0.lasersync = Some(syncgroup);
        self
    }

    /// Sets the estimated marking time of the segment, in microseconds.
    pub fn time_prediction(&mut self, microseconds: u32) -> &mut Self {
        self.0.timeprediction = Some(microseconds);
        self
    }

    /// Sets the estimated jump time to the start of the segment, in microseconds.
    pub fn jump_prediction(&mut self, microseconds: u32) -> &mut Self {
        self.0.jumpprediction = Some(microseconds);
        self
    }

    /// Sets the producer-defined grouping or ordering hint.
    pub fn tag(&mut self, tag: u32) -> &mut Self {
        self.0.tag = Some(tag);
        self
    }

    /// Adds a planar point (loops and polylines).
    pub fn point(&mut self, x: i32, y: i32) -> &mut Self {
        self.add_point(Point {
            x,
            y,
            ..Default::default()
        })
    }

    /// Adds a planar point with its tag, modifier factors or `<sub>` points set.
    pub fn add_point(&mut self, point: Point) -> &mut Self {
        self.0.point.push(point);
        self
    }

    /// Adds a hatch line from (`x1`, `y1`) to (`x2`, `y2`) (hatches).
    pub fn hatch(&mut self, x1: i32, y1: i32, x2: i32, y2: i32) -> &mut Self {
        self.add_hatch(Hatch {
            x1,
            y1,
            x2,
            y2,
            ..Default::default()
        })
    }

    /// Adds a hatch line with its tag, modifier factors or `<sub>` points set.
    pub fn add_hatch(&mut self, hatch: Hatch) -> &mut Self {
        self.0.hatch.push(hatch);
        self
    }

    /// Adds a 3D point (3-axis polylines).
    pub fn point3d(&mut self, x: i32, y: i32, z: i32) -> &mut Self {
        self.add_point3d(Point3d {
            x,
            y,
            z,
            ..Default::default()
        })
    }

    /// Adds a 3D point with its tag, modifier factors or `<sub>` points set.
    pub fn add_point3d(&mut self, point: Point3d) -> &mut Self {
        self.0.point3d.push(point);
        self
    }

    /// Adds a 6D point: a position and the tool orientation as a unit quaternion
    /// `[i, j, k, w]` (6-axis polylines).
    pub fn point6d(&mut self, x: i32, y: i32, z: i32, quaternion: [f64; 4]) -> &mut Self {
        let [i, j, k, w] = quaternion;
        self.add_point6d(Point6d {
            x,
            y,
            z,
            i: i.into(),
            j: j.into(),
            k: k.into(),
            w: w.into(),
            ..Default::default()
        })
    }

    /// Adds a 6D point with its tag, modifier factors or `<sub>` points set.
    pub fn add_point6d(&mut self, point: Point6d) -> &mut Self {
        self.0.point6d.push(point);
        self
    }

    /// Adds planar points `[x, y]` (loops and polylines).
    pub fn points(&mut self, points: &[[i32; 2]]) -> &mut Self {
        self.0.point.reserve(points.len());
        for &[x, y] in points {
            self.point(x, y);
        }
        self
    }

    /// Adds planar points from a flat buffer `x0, y0, x1, y1, …`; a trailing incomplete point is
    /// ignored.
    pub fn points_flat(&mut self, coordinates: &[i32]) -> &mut Self {
        self.points(coordinates.as_chunks::<2>().0)
    }

    /// Adds hatch lines `[x1, y1, x2, y2]` (hatches).
    pub fn hatches(&mut self, lines: &[[i32; 4]]) -> &mut Self {
        self.0.hatch.reserve(lines.len());
        for &[x1, y1, x2, y2] in lines {
            self.hatch(x1, y1, x2, y2);
        }
        self
    }

    /// Adds hatch lines from a flat buffer `x1, y1, x2, y2, …`; a trailing incomplete line is
    /// ignored.
    pub fn hatches_flat(&mut self, coordinates: &[i32]) -> &mut Self {
        self.hatches(coordinates.as_chunks::<4>().0)
    }

    /// Adds 3D points `[x, y, z]` (3-axis polylines).
    pub fn points3d(&mut self, points: &[[i32; 3]]) -> &mut Self {
        self.0.point3d.reserve(points.len());
        for &[x, y, z] in points {
            self.point3d(x, y, z);
        }
        self
    }

    /// Adds 3D points from a flat buffer `x0, y0, z0, x1, …`; a trailing incomplete point is
    /// ignored.
    pub fn points3d_flat(&mut self, coordinates: &[i32]) -> &mut Self {
        self.points3d(coordinates.as_chunks::<3>().0)
    }

    /// Adds 6D points as (`[x, y, z]`, `[i, j, k, w]`) pairs (6-axis polylines).
    pub fn points6d(&mut self, points: &[([i32; 3], [f64; 4])]) -> &mut Self {
        self.0.point6d.reserve(points.len());
        for &([x, y, z], quaternion) in points {
            self.point6d(x, y, z, quaternion);
        }
        self
    }

    /// Direct access to the foreign content of `<segment>`: attributes, and child elements such
    /// as the geometry of a binary encoding extension.
    ///
    /// Content added here is checked when the layer is written. Requires the `any` feature.
    #[cfg(feature = "any")]
    pub fn any_extensions_mut(&mut self) -> &mut AnyExtensions {
        &mut self.0.any_extensions
    }

    /// Foreign attributes of the individual points or lines of the segment's geometry, by index
    /// in the order they were added.
    ///
    /// Writing fails if an index is not smaller than the number of entries. Requires the `any`
    /// feature.
    #[cfg(feature = "any")]
    pub fn entry_any_extensions_mut(&mut self) -> &mut ItemAttributeExtensions {
        match self.0.segmenttype {
            SegmentType::Loop | SegmentType::Polyline => &mut self.0.point_any_extensions,
            SegmentType::Hatch => &mut self.0.hatch_any_extensions,
            SegmentType::Polyline3d => &mut self.0.point3d_any_extensions,
            SegmentType::Polyline6d => &mut self.0.point6d_any_extensions,
        }
    }
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;

    #[test]
    fn resource_ids_are_unique_across_resource_types() {
        let mut builder = ModelBuilder::new(Unit::Millimeter, true);
        // The Toolpath extension requires the Production extension.
        builder.make_production_extension_required().unwrap();
        let object = builder
            .add_mesh_object(|obj| {
                obj.uuid("11111111-1111-1111-1111-111111111111")
                    .add_vertex(&[0.0, 0.0, 0.0]);
                Ok(())
            })
            .unwrap();
        let base = builder.add_base_materials(|materials| {
            materials.add_base("red", "#FF0000");
        });
        let colors = builder.add_color_group(|_| {});
        let stack = builder.add_slice_stack(|_| Ok(())).unwrap();
        let toolpath = builder
            .add_toolpath_resource(|tp| {
                tp.uuid("22222222-2222-2222-2222-222222222222")
                    .unit_factor(0.001);
                Ok(())
            })
            .unwrap();

        assert_eq!([object.0, base, colors, stack.0, toolpath], [1, 2, 3, 4, 5]);
    }

    #[test]
    fn ids_set_on_a_builder_move_the_shared_counter_past_them() {
        let mut builder = ModelBuilder::new(Unit::Millimeter, true);
        let stack = builder
            .add_slice_stack_from_builder(SliceStackBuilder::new(SliceStackId(10)))
            .unwrap();
        let colors = builder.add_color_group(|_| {});
        // A lower id set on a builder does not move the counter back.
        builder
            .add_slice_stack_from_builder(SliceStackBuilder::new(SliceStackId(3)))
            .unwrap();
        let base = builder.add_base_materials(|_| {});

        assert_eq!([stack.0, colors, base], [10, 11, 12]);
    }

    #[test]
    fn test_model_builder_basic() {
        let mut builder = ModelBuilder::new(Unit::Millimeter, true);
        builder.unit(Unit::Millimeter);
        builder.add_metadata("Application", Some("Test App"));
        builder.add_build(None).unwrap();

        let cube_id = builder
            .add_mesh_object(|obj| {
                obj.name("Cube");
                obj.object_type(object::ObjectType::Model);
                obj.add_vertex(&[0.0, 0.0, 0.0])
                    .add_vertex(&[10.0, 0.0, 0.0])
                    .add_vertex(&[10.0, 10.0, 0.0])
                    .add_vertex(&[0.0, 10.0, 0.0])
                    .add_triangle(&[0, 1, 2])
                    .add_triangle(&[0, 2, 3]);

                Ok(())
            })
            .unwrap();

        builder.add_build_item(cube_id).unwrap();

        let model = builder.build().unwrap();

        assert_eq!(model.unit, Some(Unit::Millimeter));
        // Not set, so the default.
        assert_eq!(model.lang.as_deref(), Some(ModelBuilder::DEFAULT_LANG));
        assert_eq!(model.metadata.len(), 1);
        assert_eq!(model.metadata[0].name.as_ref(), "Application");
        assert_eq!(model.resources.object.len(), 1);
        assert_eq!(model.resources.object[0].name.as_deref(), Some("Cube"));
        assert_eq!(model.build.item.len(), 1);
        assert_eq!(model.build.item[0].objectid, 1);
    }

    #[test]
    fn test_object_id_assignment() {
        let mut builder = ModelBuilder::new(Unit::Millimeter, false);

        let id1 = builder
            .add_mesh_object(|obj| {
                obj.name("Obj1");
                Ok(())
            })
            .unwrap();
        let id2 = builder
            .add_mesh_object(|obj| {
                obj.name("Obj2");
                Ok(())
            })
            .unwrap();

        assert_eq!(id1.0, 1);
        assert_eq!(id2.0, 2);

        let model = builder.build().unwrap();
        assert_eq!(model.resources.object.len(), 2);
        assert_eq!(model.resources.object[0].id, 1);
        assert_eq!(model.resources.object[1].id, 2);
    }

    #[test]
    fn test_multiple_passes() {
        let mut builder = ModelBuilder::new(Unit::Millimeter, true);

        // First pass
        builder.unit(Unit::Centimeter).lang("de-DE");
        let obj1_id = builder
            .add_mesh_object(|obj| {
                obj.name("First");
                Ok(())
            })
            .unwrap();

        // Second pass
        builder.add_metadata("Pass", Some("Second"));
        let obj2_id = builder
            .add_mesh_object(|obj| {
                obj.name("Second");
                Ok(())
            })
            .unwrap();

        // Third pass
        builder.add_build(None).unwrap();
        builder.add_build_item(obj1_id).unwrap();
        builder.add_build_item(obj2_id).unwrap();

        let model = builder.build().unwrap();
        assert_eq!(model.unit, Some(Unit::Centimeter));
        assert_eq!(model.lang.as_deref(), Some("de-DE"));
        assert_eq!(model.metadata.len(), 1);
        assert_eq!(model.resources.object.len(), 2);
        assert_eq!(model.build.item.len(), 2);
    }

    #[test]
    fn test_error_cases_for_build_in_model() {
        // Test BuildItemNotSet: root model without build
        let mut builder = ModelBuilder::new(Unit::Millimeter, true);
        builder.add_mesh_object(|_obj| Ok(())).unwrap();
        assert!(matches!(builder.build(), Err(ModelError::BuildItemNotSet)));

        // Test BuildOnlyAllowedInRootModel: non-root model with build
        let mut builder = ModelBuilder::new(Unit::Millimeter, false);
        assert!(matches!(
            builder.add_build(None),
            Err(ModelError::BuildOnlyAllowedInRootModel)
        ));
    }

    #[test]
    fn test_production_ext_add_prod_ns_to_required_extensions() {
        let mut builder = ModelBuilder::new(Unit::Millimeter, true);
        builder.make_production_extension_required().unwrap(); //should not return error
        builder
            .add_build(Some(UuidResource::from("build-uuid")))
            .unwrap();
        let obj_id = builder
            .add_mesh_object(|obj| {
                obj.uuid("obj-uuid");
                obj.name("test");

                Ok(())
            })
            .unwrap();
        builder
            .add_build_item_advanced(obj_id, |i| {
                i.uuid("item-uuid");
                Ok(())
            })
            .unwrap();
        let model = builder.build().unwrap();

        assert_eq!(
            model.requiredextensions,
            ThreemfExtensions::new(&[ThreemfNamespace::Prod])
        );
    }

    #[test]
    fn test_production_ext_requires_object_uuid() {
        let mut builder = ModelBuilder::new(Unit::Millimeter, true);
        builder.make_production_extension_required().unwrap(); // should not return error;
        builder
            .add_build(Some(UuidResource::from("build-uuid")))
            .unwrap();
        let obj_id = builder.add_mesh_object(|obj| {
            obj.name("test");
            // no uuid
            Ok(())
        });
        assert!(matches!(obj_id, Err(MeshObjectError::ObjectUuidNotSet)));
    }

    #[test]
    fn test_production_ext_requires_build_uuid() {
        let mut builder = ModelBuilder::new(Unit::Millimeter, true);
        builder.make_production_extension_required().unwrap(); //should not return error
        let result = builder.add_build(None);
        assert!(matches!(
            result,
            Err(ModelError::BuildError(BuildError::BuildUuidNotSet))
        ));
    }

    #[test]
    fn test_production_ext_requires_build_item_uuid() {
        let mut builder = ModelBuilder::new(Unit::Millimeter, true);
        builder.make_production_extension_required().unwrap(); //should not return error
        builder
            .add_build(Some(UuidResource::from("build-uuid")))
            .unwrap();
        let obj_id = builder
            .add_mesh_object(|obj| {
                obj.name("test");
                obj.uuid("some-uuid");
                Ok(())
            })
            .unwrap();

        let err = builder.add_build_item(obj_id);
        assert!(matches!(
            err,
            Err(ModelError::ItemError(ItemError::ItemUuidNotSet))
        ));
    }

    #[test]
    fn test_production_ext_required_for_build_item_path() {
        let mut builder = ModelBuilder::new(Unit::Millimeter, true);
        builder.add_build(None).unwrap();
        let obj_id = builder.add_mesh_object(|_obj| Ok(())).unwrap();
        let result = builder.add_build_item_advanced(obj_id, |i| {
            i.path("some-path")?;
            Ok(())
        });
        assert!(matches!(
            result,
            Err(ModelError::ItemError(
                ItemError::ItemPathSetWithoutProductionExtension
            ))
        ));
    }

    #[test]
    fn test_production_ext_allows_path_on_component_and_build_item() {
        // Test path allowed when production ext enabled
        let mut builder = ModelBuilder::new(Unit::Millimeter, true);
        builder.make_production_extension_required().unwrap(); // should not return error

        let mesh_obj_id = builder
            .add_mesh_object(|obj| {
                obj.uuid("object-uuid");
                Ok(())
            })
            .unwrap();

        if let Err(err) = builder.add_components_object(|obj| {
            obj.uuid("obj-uuid");
            obj.add_component_advanced(mesh_obj_id, |c| {
                c.uuid("comp-uuid").path("comp-path")?;
                Ok(())
            })?;

            Ok(())
        }) {
            panic!("{err:?}");
        }

        builder
            .add_build(Some(UuidResource::from("build-uuid")))
            .unwrap();
        if let Err(err) = builder.add_build_item_advanced(mesh_obj_id, |i| {
            i.uuid("some-uuid").path("some-path")?;
            Ok(())
        }) {
            panic!("{err:?}");
        }
    }

    #[test]
    fn test_custom_extensions() {
        let mut builder = ModelBuilder::new(Unit::Millimeter, true);

        builder.add_required_extension(ThreemfNamespace::Unknown {
            prefix: "test".into(),
            uri: "http://example.com/test".into(),
        });

        builder.add_recommended_extension(ThreemfNamespace::Unknown {
            prefix: "rec".into(),
            uri: "http://example.com/rec".into(),
        });
        builder.add_build(None).unwrap();
        let model = builder.build().unwrap();

        assert_eq!(
            model.requiredextensions,
            ThreemfExtensions::new(&[ThreemfNamespace::Unknown {
                prefix: "test".into(),
                uri: "http://example.com/test".into()
            }])
        );
        assert_eq!(
            model.recommendedextensions,
            ThreemfExtensions::new(&[ThreemfNamespace::Unknown {
                prefix: "rec".into(),
                uri: "http://example.com/rec".into()
            }])
        );
    }

    #[test]
    fn test_material_and_displacement_extensions_from_resources() {
        let mut builder = ModelBuilder::new(Unit::Millimeter, true);
        builder.add_build(None).unwrap();

        builder.add_color_group(|group| {
            group.add_color(crate::model::Color {
                r: 255,
                g: 0,
                b: 0,
                a: 255,
            });
        });

        builder
            .add_displacement2d(|disp| {
                disp.path("/3D/Textures/disp.png")?;
                Ok(())
            })
            .unwrap();

        let model = builder.build().unwrap();

        assert_eq!(
            model.requiredextensions,
            ThreemfExtensions::new(&[ThreemfNamespace::Displacement, ThreemfNamespace::Material,])
        );
    }

    #[test]
    fn test_add_displacement_mesh_object() {
        let mut builder = ModelBuilder::new(Unit::Millimeter, true);
        builder.add_build(None).unwrap();

        let obj_id = builder
            .add_displacement_mesh_object(|obj| {
                obj.add_vertices(&[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]]);
                obj.add_triangle(&[0, 1, 2]);
                Ok(())
            })
            .unwrap();

        builder.add_build_item(obj_id).unwrap();

        let model = builder.build().unwrap();
        let obj = &model.resources.object[0];
        assert!(obj.get_displacement_mesh().is_some());
    }

    #[cfg(all(not(feature = "uuid"), feature = "write"))]
    #[test]
    fn test_build_item_advanced_tests() {
        use crate::model::StrResource;

        let mut builder = ModelBuilder::new(Unit::Millimeter, true);
        let _ = builder.make_production_extension_required();
        let obj_id = builder
            .add_mesh_object(|obj| {
                obj.name("test").uuid("obj-uuid");
                Ok(())
            })
            .unwrap();
        builder
            .add_build(Some(UuidResource::from("build-uuid")))
            .unwrap();

        let transform = [
            1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
        ];
        builder
            .add_build_item_advanced(obj_id, |i| {
                i.transform(&transform)
                    .partnumber("part")
                    .path("/path/path.model")?
                    .uuid("uuid");
                Ok(())
            })
            .unwrap();

        let model = builder.build().unwrap();
        let item = &model.build.item[0];
        assert_eq!(item.objectid, 1);
        assert_eq!(
            item.transform,
            Some(crate::model::domain::transform::Transform::from_column_major_matrix(&transform))
        );
        assert_eq!(item.partnumber, Some(StrResource::new("part")));
        assert_eq!(
            item.path,
            Some(PathResource::try_from("/path/path.model").unwrap())
        );
        assert_eq!(item.uuid, Some(UuidResource::MaybeUuid("uuid".into())));
    }

    #[cfg(all(not(feature = "uuid"), feature = "write"))]
    #[test]
    fn test_object_builder_tests() {
        use crate::model::StrResource;

        let mut builder = ModelBuilder::new(Unit::Millimeter, true);
        let obj_id = builder
            .add_mesh_object(|obj| {
                obj.object_type(crate::model::domain::object::ObjectType::Support);
                obj.name("support obj");
                obj.part_number("part123");
                obj.uuid("obj-uuid");
                Ok(())
            })
            .unwrap();
        builder.add_build(None).unwrap();
        builder.add_build_item(obj_id).unwrap();
        let model = builder.build().unwrap();
        let obj = &model.resources.object[0];
        assert_eq!(
            obj.objecttype,
            Some(crate::model::domain::object::ObjectType::Support)
        );
        assert_eq!(obj.name, Some(StrResource::new("support obj")));
        assert_eq!(obj.partnumber, Some(StrResource::new("part123")));
        assert_eq!(obj.uuid, Some(UuidResource::MaybeUuid("obj-uuid".into())));
    }

    #[test]
    fn test_add_mesh_object() {
        let mut builder = ModelBuilder::new(Unit::Millimeter, true);
        let obj_id = builder
            .add_mesh_object(|obj| {
                obj.add_vertices(&[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]]);
                obj.add_vertices_flat(&[0.0, 0.0, 1.0, 1.0, 1.0, 0.0]);
                obj.add_triangles(&[[0, 1, 2]]);
                obj.add_triangles_flat(&[0, 2, 3, 1, 3, 4]);

                Ok(())
            })
            .unwrap();
        builder.add_build(None).unwrap();
        builder.add_build_item(obj_id).unwrap();
        let model = builder.build().unwrap();
        let mesh = model.resources.object[0].get_mesh().unwrap();
        assert_eq!(mesh.vertices.vertex.len(), 5);
        assert_eq!(mesh.triangles.triangle.len(), 3);
    }

    #[test]
    fn test_add_composed_part_object() {
        let mut builder = ModelBuilder::new(Unit::Millimeter, true);
        let obj1_id = builder
            .add_mesh_object(|obj| {
                obj.name("obj1");

                Ok(())
            })
            .unwrap();
        let obj2_id = builder
            .add_components_object(|obj| {
                obj.add_component(obj1_id);
                Ok(())
            })
            .unwrap();
        builder.add_build(None).unwrap();
        builder.add_build_item(obj2_id).unwrap();
        let model = builder.build().unwrap();
        let obj = &model.resources.object[1];
        assert!(obj.get_components_object().is_some());
        let comp = &obj.get_components_object().unwrap().component[0];
        assert_eq!(comp.objectid, obj1_id.0);
    }

    #[test]
    fn test_add_composed_part_object_errors_without_production_extension() {
        let mut builder = ModelBuilder::new(Unit::Millimeter, true);
        let obj1_id = builder
            .add_mesh_object(|obj| {
                obj.name("obj1");

                Ok(())
            })
            .unwrap();
        let _obj2_id = builder
            .add_components_object(|obj| {
                obj.add_component(obj1_id);
                Ok(())
            })
            .unwrap();

        // Test non-existent object reference
        let result = builder.add_components_object(|obj| {
            obj.add_component(ObjectId(999));
            Ok(())
        });
        assert!(matches!(
            result,
            Err(ComponentsObjectError::ObjectReferenceNotFoundForComponent)
        ));

        // Path set without Production extension
        let result = builder.add_components_object(|obj| {
            obj.add_component_advanced(obj1_id, |c| {
                c.path("some-path")?;
                Ok(())
            })?;

            Ok(())
        });

        assert!(matches!(
            result,
            Err(ComponentsObjectError::PathSetWithoutProductionExtension)
        ));
    }

    #[test]
    fn test_add_composed_part_object_errors_with_production_extension() {
        let mut builder = ModelBuilder::new(Unit::Millimeter, true);
        builder.make_production_extension_required().unwrap(); // dont expect to return error;
        let obj1_id = builder
            .add_mesh_object(|obj| {
                obj.name("obj1");
                obj.uuid("some-mesh-uuid");

                Ok(())
            })
            .unwrap();

        //Test missing Object Uuid
        let result = builder.add_components_object(|obj| {
            obj.add_component_advanced(obj1_id, |c| {
                c.uuid("some-component-uuid").path("some-component-path")?;
                Ok(())
            })?;
            Ok(())
        });

        assert!(matches!(
            result,
            Err(ComponentsObjectError::ObjectUuidNotSet)
        ));

        //Test missing Component Uuid
        let result = builder.add_components_object(|obj| {
            obj.uuid("some-obj-uuid");
            obj.add_component_advanced(obj1_id, |c| {
                c.path("some-component-path")?;
                Ok(())
            })?;
            Ok(())
        });

        assert!(matches!(
            result,
            Err(ComponentsObjectError::ComponentUuidNotSet)
        ));
    }

    #[test]
    fn test_root_nonroot_tests() {
        // Non-root cannot have build
        let mut builder = ModelBuilder::new(Unit::Millimeter, false);
        assert!(matches!(
            builder.add_build(None),
            Err(ModelError::BuildOnlyAllowedInRootModel)
        ));

        // Root requires build
        let mut builder = ModelBuilder::new(Unit::Millimeter, true);
        builder.add_mesh_object(|_obj| Ok(())).unwrap();
        assert!(matches!(builder.build(), Err(ModelError::BuildItemNotSet)));

        // make_root(false) allows no build
        let mut builder = ModelBuilder::new(Unit::Millimeter, true);
        builder.make_root(false);
        builder.add_mesh_object(|_obj| Ok(())).unwrap();
        let model = builder.build().unwrap();
        assert!(model.build.item.is_empty());
    }

    #[test]
    fn test_metadata_tests() {
        let mut builder = ModelBuilder::new(Unit::Millimeter, true);
        builder.add_metadata("key1", Some("value1"));
        builder.add_metadata("key2", None);
        builder.add_metadata("key3", Some("value3"));
        builder.add_build(None).unwrap();
        let model = builder.build().unwrap();
        assert_eq!(model.metadata.len(), 3);
        assert_eq!(model.metadata[0].name.as_ref(), "key1");
        assert_eq!(model.metadata[0].value.as_deref(), Some("value1"));
        assert_eq!(model.metadata[1].name.as_ref(), "key2");
        assert_eq!(model.metadata[1].value, None);
        assert_eq!(model.metadata[2].name.as_ref(), "key3");
        assert_eq!(model.metadata[2].value.as_deref(), Some("value3"));
    }

    #[test]
    fn test_triangle_sets_builder() {
        let mut builder = ModelBuilder::new(Unit::Millimeter, true);
        let obj_id = builder
            .add_mesh_object(|obj| {
                obj.add_vertices(&[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]]);
                obj.add_triangles(&[[0, 1, 2]]);
                obj.add_triangle_sets(|ts| {
                    ts.add_set("Set1", "id1", &[0], &[(1, 5)]);
                    ts.add_set("Set2", "id2", &[], &[(10, 20), (30, 40)]);
                });
                Ok(())
            })
            .unwrap();
        builder.add_build(None).unwrap();
        builder.add_build_item(obj_id).unwrap();
        let model = builder.build().unwrap();
        let mesh = model.resources.object[0].get_mesh().unwrap();
        assert!(mesh.trianglesets.is_some());
        let sets = &mesh.trianglesets.as_ref().unwrap().trianglesets;
        assert_eq!(sets.len(), 2);
        assert_eq!(sets[0].name.as_ref(), "Set1");
        assert_eq!(sets[0].identifier.as_ref(), "id1");
        assert_eq!(sets[0].triangle_ref.len(), 1);
        assert_eq!(sets[0].triangle_ref[0].index, 0);
        assert_eq!(sets[0].triangle_refrange.len(), 1);
        assert_eq!(sets[0].triangle_refrange[0].startindex, 1);
        assert_eq!(sets[0].triangle_refrange[0].endindex, 5);
        assert_eq!(sets[1].name.as_ref(), "Set2");
        assert_eq!(sets[1].identifier.as_ref(), "id2");
        assert_eq!(sets[1].triangle_ref.len(), 0);
        assert_eq!(sets[1].triangle_refrange.len(), 2);

        //check if Triangle set is in recommended extensions
        assert_eq!(
            model.recommendedextensions,
            ThreemfExtensions::new(&[ThreemfNamespace::CoreTriangleSet])
        );
    }

    #[test]
    fn test_object_id_tests() {
        let id: ObjectId = 42.into();
        assert_eq!(id.0, 42);
    }

    // ========== BeamBuilder Tests ==========

    #[test]
    fn test_beam_builder_basic() {
        let beam = BeamBuilder::new(0, 1).build();

        assert_eq!(beam.v1, 0);
        assert_eq!(beam.v2, 1);
        assert_eq!(beam.r1, None);
        assert_eq!(beam.r2, None);
        assert_eq!(beam.p1, OptionalResourceIndex::none());
        assert_eq!(beam.p2, OptionalResourceIndex::none());
        assert_eq!(beam.pid, OptionalResourceId::none());
        assert_eq!(beam.cap1, None);
        assert_eq!(beam.cap2, None);
    }

    #[test]
    fn test_beam_builder_with_all_options() {
        let beam = BeamBuilder::new(0, 1)
            .radius_1(1.5)
            .radius_2(2.0)
            .pindex_1(OptionalResourceIndex::new(10))
            .pindex_2(OptionalResourceIndex::new(20))
            .pid(5)
            .cap_1(beamlattice::CapMode::Hemisphere)
            .cap_2(beamlattice::CapMode::Butt)
            .build();

        assert_eq!(beam.v1, 0);
        assert_eq!(beam.v2, 1);
        assert_eq!(beam.r1, Some(Double::new(1.5)));
        assert_eq!(beam.r2, Some(Double::new(2.0)));
        assert_eq!(beam.p1, OptionalResourceIndex::new(10));
        assert_eq!(beam.p2, OptionalResourceIndex::new(20));
        assert_eq!(beam.pid, OptionalResourceId::new(5));
        assert_eq!(beam.cap1, Some(beamlattice::CapMode::Hemisphere));
        assert_eq!(beam.cap2, Some(beamlattice::CapMode::Butt));
    }

    // ========== BallBuilder Tests ==========

    #[test]
    fn test_ball_builder_basic() {
        let ball = BallBuilder::new(5).build();

        assert_eq!(ball.vindex, 5);
        assert_eq!(ball.r, None);
        assert_eq!(ball.p, OptionalResourceIndex::none());
        assert_eq!(ball.pid, OptionalResourceId::none());
    }

    #[test]
    fn test_ball_builder_with_options() {
        let ball = BallBuilder::new(5)
            .radius(0.75)
            .pindex(OptionalResourceIndex::new(15))
            .pid(3)
            .build();

        assert_eq!(ball.vindex, 5);
        assert_eq!(ball.r, Some(Double::new(0.75)));
        assert_eq!(ball.p, OptionalResourceIndex::new(15));
        assert_eq!(ball.pid, OptionalResourceId::new(3));
    }

    // ========== BeamSetBuilder Tests ==========

    #[test]
    fn test_beamset_builder() {
        let mut builder = BeamSetBuilder::new();
        builder
            .name("Test Set")
            .identifier("test-set-001")
            .add_beam_refs(&[0, 1, 2, 3])
            .add_ball_ref(0)
            .add_ball_ref(1);

        let beamset = builder.build();

        assert_eq!(beamset.name, Some("Test Set".into()));
        assert_eq!(beamset.identifier, Some("test-set-001".into()));
        assert_eq!(beamset.refs.len(), 4);
        assert_eq!(beamset.refs[0].index, 0);
        assert_eq!(beamset.refs[3].index, 3);
        assert_eq!(beamset.ballref.len(), 2);
        assert_eq!(beamset.ballref[0].index, 0);
        assert_eq!(beamset.ballref[1].index, 1);
    }

    // ========== BeamLatticeBuilder Tests ==========

    #[test]
    fn test_beam_lattice_builder_minimal() {
        let mut builder = BeamLatticeBuilder::new();
        builder.add_beam(0, 1);

        let beamlattice = builder.build();

        // Should use default values
        assert_eq!(beamlattice.minlength, Double::new(0.0001));
        assert_eq!(beamlattice.radius, Double::new(0.0001));
        assert_eq!(beamlattice.beams.beam.len(), 1);
        assert_eq!(beamlattice.beams.beam[0].v1, 0);
        assert_eq!(beamlattice.beams.beam[0].v2, 1);
        assert_eq!(beamlattice.balls, None);
        assert_eq!(beamlattice.beamsets, None);
    }

    #[test]
    fn test_beam_lattice_default_values() {
        let mut builder = BeamLatticeBuilder::new();
        // Don't set minlength or radius
        builder.add_beam(0, 1);

        let beamlattice = builder.build();

        assert_eq!(beamlattice.minlength, Double::new(0.0001));
        assert_eq!(beamlattice.radius, Double::new(0.0001));
    }

    #[test]
    fn test_beam_lattice_builder_with_custom_values() {
        let mut builder = BeamLatticeBuilder::new();
        builder
            .minlength(0.001)
            .radius(1.0)
            .add_beam(0, 1)
            .add_beam(1, 2);

        let beamlattice = builder.build();

        assert_eq!(beamlattice.minlength, Double::new(0.001));
        assert_eq!(beamlattice.radius, Double::new(1.0));
        assert_eq!(beamlattice.beams.beam.len(), 2);
    }

    #[test]
    fn test_beam_lattice_builder_with_balls() {
        let mut builder = BeamLatticeBuilder::new();
        builder
            .minlength(0.001)
            .radius(1.0)
            .ballmode(beamlattice::BallMode::Mixed)
            .ballradius(0.5)
            .add_beam(0, 1)
            .add_ball(0)
            .add_ball_advanced(1, |b| b.radius(0.75));

        let beamlattice = builder.build();

        assert_eq!(beamlattice.ballmode, Some(beamlattice::BallMode::Mixed));
        assert_eq!(beamlattice.ballradius, Some(Double::new(0.5)));
        assert!(beamlattice.balls.is_some());

        let balls = beamlattice.balls.as_ref().unwrap();
        assert_eq!(balls.ball.len(), 2);
        assert_eq!(balls.ball[0].vindex, 0);
        assert_eq!(balls.ball[0].r, None); // Uses default
        assert_eq!(balls.ball[1].vindex, 1);
        assert_eq!(balls.ball[1].r, Some(Double::new(0.75))); // Custom radius
    }

    #[test]
    fn test_beam_lattice_builder_with_all_features() {
        let clip_mesh_id = ObjectId(10);
        let repr_mesh_id = ObjectId(20);

        let mut builder = BeamLatticeBuilder::new();
        builder
            .minlength(0.002)
            .radius(2.0)
            .ballmode(beamlattice::BallMode::All)
            .ballradius(1.0)
            .clippingmode(beamlattice::ClippingMode::Inside)
            .clippingmesh(clip_mesh_id)
            .representationmesh(repr_mesh_id)
            .pid(5)
            .pindex(10)
            .cap(beamlattice::CapMode::Sphere)
            .add_beam(0, 1);

        let beamlattice = builder.build();

        assert_eq!(beamlattice.minlength, Double::new(0.002));
        assert_eq!(beamlattice.radius, Double::new(2.0));
        assert_eq!(beamlattice.ballmode, Some(beamlattice::BallMode::All));
        assert_eq!(beamlattice.ballradius, Some(Double::new(1.0)));
        assert_eq!(
            beamlattice.clippingmode,
            Some(beamlattice::ClippingMode::Inside)
        );
        assert_eq!(beamlattice.clippingmesh, OptionalResourceId::new(10));
        assert_eq!(beamlattice.representationmesh, OptionalResourceId::new(20));
        assert_eq!(beamlattice.pid, OptionalResourceId::new(5));
        assert_eq!(beamlattice.pindex, OptionalResourceIndex::new(10));
        assert_eq!(beamlattice.cap, Some(beamlattice::CapMode::Sphere));
    }

    #[test]
    fn test_beam_lattice_add_beams_bulk() {
        let mut builder = BeamLatticeBuilder::new();
        builder
            .radius(1.0)
            .add_beams(&[(0, 1), (1, 2), (2, 3), (3, 0)]);

        let beamlattice = builder.build();

        assert_eq!(beamlattice.beams.beam.len(), 4);
        assert_eq!(beamlattice.beams.beam[0].v1, 0);
        assert_eq!(beamlattice.beams.beam[0].v2, 1);
        assert_eq!(beamlattice.beams.beam[3].v1, 3);
        assert_eq!(beamlattice.beams.beam[3].v2, 0);
    }

    #[test]
    fn test_beam_lattice_add_balls_bulk() {
        let mut builder = BeamLatticeBuilder::new();
        builder
            .radius(1.0)
            .ballmode(beamlattice::BallMode::Mixed)
            .ballradius(0.5)
            .add_beam(0, 1)
            .add_balls(&[0, 1, 2, 3]);

        let beamlattice = builder.build();

        assert!(beamlattice.balls.is_some());
        let balls = beamlattice.balls.as_ref().unwrap();
        assert_eq!(balls.ball.len(), 4);
        assert_eq!(balls.ball[0].vindex, 0);
        assert_eq!(balls.ball[3].vindex, 3);
    }

    #[test]
    fn test_beam_lattice_with_multiple_beamsets() {
        let mut builder = BeamLatticeBuilder::new();
        builder
            .radius(1.0)
            .add_beams(&[(0, 1), (1, 2), (2, 3), (3, 0)])
            .add_beamset(|bs| {
                bs.name("Bottom")
                    .identifier("bottom-001")
                    .add_beam_refs(&[0, 1]);
            })
            .add_beamset(|bs| {
                bs.name("Top").identifier("top-001").add_beam_refs(&[2, 3]);
            });

        let beamlattice = builder.build();

        assert!(beamlattice.beamsets.is_some());
        let beamsets = beamlattice.beamsets.as_ref().unwrap();
        assert_eq!(beamsets.beamset.len(), 2);
        assert_eq!(beamsets.beamset[0].name, Some("Bottom".into()));
        assert_eq!(beamsets.beamset[0].refs.len(), 2);
        assert_eq!(beamsets.beamset[1].name, Some("Top".into()));
        assert_eq!(beamsets.beamset[1].refs.len(), 2);
    }

    #[test]
    fn test_mesh_with_beam_lattice() {
        let mut mesh_builder = MeshBuilder::new();
        mesh_builder
            .add_vertices(&[[0.0, 0.0, 0.0], [10.0, 0.0, 0.0], [10.0, 10.0, 0.0]])
            .add_beam_lattice(|bl| {
                bl.minlength(0.001)
                    .radius(1.0)
                    .add_beam(0, 1)
                    .add_beam(1, 2);
            });

        let mesh = mesh_builder.build_mesh().unwrap();

        assert_eq!(mesh.vertices.vertex.len(), 3);
        assert!(mesh.beamlattice.is_some());

        let bl = mesh.beamlattice.as_ref().unwrap();
        assert_eq!(bl.minlength, Double::new(0.001));
        assert_eq!(bl.radius, Double::new(1.0));
        assert_eq!(bl.beams.beam.len(), 2);
    }

    #[test]
    fn test_model_with_beam_lattice() {
        let mut builder = ModelBuilder::new(Unit::Millimeter, true);

        let obj_id = builder
            .add_mesh_object(|obj| {
                obj.name("Lattice");
                obj.add_vertices(&[
                    [0.0, 0.0, 0.0],
                    [10.0, 0.0, 0.0],
                    [10.0, 10.0, 0.0],
                    [0.0, 10.0, 0.0],
                ])
                .add_beam_lattice(|bl| {
                    bl.minlength(0.001)
                        .radius(1.0)
                        .cap(beamlattice::CapMode::Sphere)
                        .add_beams(&[(0, 1), (1, 2), (2, 3), (3, 0)]);
                });
                Ok(())
            })
            .unwrap();

        builder.add_build(None).unwrap();
        builder.add_build_item(obj_id).unwrap();

        let model = builder.build().unwrap();

        assert_eq!(model.resources.object.len(), 1);
        let obj = &model.resources.object[0];
        assert!(obj.get_mesh().is_some());

        let mesh = obj.get_mesh().unwrap();
        assert!(mesh.beamlattice.is_some());

        assert_eq!(
            model.requiredextensions,
            ThreemfExtensions::new(&[ThreemfNamespace::BeamLattice,])
        );
    }

    #[test]
    fn test_model_with_beam_lattice_and_balls() {
        let mut builder = ModelBuilder::new(Unit::Millimeter, true);

        let obj_id = builder
            .add_mesh_object(|obj| {
                obj.name("Lattice with Balls");
                obj.add_vertices(&[[0.0, 0.0, 0.0], [10.0, 0.0, 0.0], [10.0, 10.0, 0.0]])
                    .add_beam_lattice(|bl| {
                        bl.minlength(0.001)
                            .radius(1.0)
                            .ballmode(beamlattice::BallMode::Mixed)
                            .ballradius(0.5)
                            .add_beams(&[(0, 1), (1, 2)])
                            .add_balls(&[0, 2]);
                    });
                Ok(())
            })
            .unwrap();

        builder.add_build(None).unwrap();
        builder.add_build_item(obj_id).unwrap();

        let model = builder.build().unwrap();
        let mesh = model.resources.object[0].get_mesh().unwrap();
        let bl = mesh.beamlattice.as_ref().unwrap();
        assert!(bl.balls.is_some());

        assert_eq!(
            model.requiredextensions,
            ThreemfExtensions::new(&[
                ThreemfNamespace::BeamLatticeBalls,
                ThreemfNamespace::BeamLattice,
            ])
        )
    }
    #[test]
    fn invalid_paths_return_errors_instead_of_panicking() {
        let mut builder = ModelBuilder::new(Unit::Millimeter, true);

        let mesh = builder.add_mesh_object(|obj| {
            obj.thumbnail("")?;
            Ok(())
        });
        assert!(matches!(mesh, Err(MeshObjectError::InvalidPath(_))));

        let mesh = builder.add_mesh_object(|obj| {
            obj.slice_stack(SliceStackId(1), Some(""), None)?;
            Ok(())
        });
        assert!(matches!(mesh, Err(MeshObjectError::InvalidPath(_))));

        let texture = builder.add_texture2d(|texture| {
            texture.path("")?;
            Ok(())
        });
        assert!(matches!(texture, Err(Texture2DError::InvalidPath(_))));

        let displacement = builder.add_displacement2d(|displacement| {
            displacement.path("")?;
            Ok(())
        });
        assert!(matches!(
            displacement,
            Err(Displacement2DError::InvalidPath(_))
        ));

        let stack = builder.add_slice_stack(|stack| {
            stack.add_sliceref(1, "")?;
            Ok(())
        });
        assert!(matches!(stack, Err(SliceStackBuilderError::InvalidPath(_))));

        let boolean = builder.add_booleanshape_object(|obj| {
            obj.base_path("")?;
            Ok(())
        });
        assert!(matches!(boolean, Err(BooleanShapeError::InvalidPath(_))));

        let components = builder.add_components_object(|obj| {
            obj.add_component_advanced(ObjectId(1), |component| {
                component.path("")?;
                Ok(())
            })?;
            Ok(())
        });
        assert!(matches!(
            components,
            Err(ComponentsObjectError::InvalidPath(_))
        ));
    }
    #[cfg(all(feature = "read", feature = "write"))]
    #[test]
    fn metadata_on_objects_and_items_roundtrips() {
        use crate::model::query::{get_items_from_model, get_mesh_objects_from_model};

        let mut builder = ModelBuilder::new(Unit::Millimeter, true);
        let object_id = builder
            .add_mesh_object(|obj| {
                obj.add_metadata("Title", Some("Cube"))
                    .add_metadata("Empty", None);
                obj.add_vertices(&[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]])
                    .add_triangle(&[0, 1, 2]);
                Ok(())
            })
            .unwrap();
        builder.add_build(None).unwrap();
        builder
            .add_build_item_advanced(object_id, |item| {
                item.add_metadata("Batch", Some("42"));
                Ok(())
            })
            .unwrap();
        builder.add_build_item(object_id).unwrap();
        let model = builder.build().unwrap();

        let xml = instant_xml::to_string(&model).unwrap();
        let group = xml.find("<metadatagroup").expect("object metadata group");
        assert!(
            group < xml.find("<mesh").unwrap(),
            "metadatagroup must precede the shape"
        );
        assert!(
            xml.contains(r#"<item objectid="1" />"#),
            "item without metadata stays self-closing"
        );

        let read = instant_xml::from_str::<Model>(&xml).unwrap();
        assert_eq!(read, model);

        let object = get_mesh_objects_from_model(&read).next().unwrap();
        let entries = object
            .metadata_iter()
            .map(|m| (m.name().to_owned(), m.value().map(str::to_owned)))
            .collect::<Vec<_>>();
        assert_eq!(
            entries,
            [
                ("Title".to_owned(), Some("Cube".to_owned())),
                ("Empty".to_owned(), None)
            ]
        );

        let items = get_items_from_model(&read).collect::<Vec<_>>();
        assert_eq!(items[0].metadata_count(), 1);
        assert_eq!(items[0].metadata_iter().next().unwrap().value(), Some("42"));
        assert_eq!(items[1].metadata_count(), 0);
    }
}
