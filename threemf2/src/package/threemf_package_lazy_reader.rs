use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::io::{Read, Seek};

use once_cell::unsync::OnceCell;
use zip::ZipArchive;

use crate::model::PathResource;
use crate::model::domain::model::Model;
use crate::model::domain::skipped::SkippedContent;
use crate::package::{
    ReadBudget, ReadLimits,
    domain::{
        content_types::{ContentTypes, DefaultContentTypeEnum},
        relationship::{RelationshipType, Relationships},
        thumbnail_handle::{ImageFormat, ThumbnailHandle},
        zip_utils::{self, XmlDeserializer},
    },
    error::Error,
};

/// Cache policy for lazy-loaded data.
///
/// Under both policies, the root model is kept once read, because
/// [ThreemfPackageLazyReader::root_model] returns a reference to it, and so is the report of the
/// foreign content dropped while reading each model
/// ([ThreemfPackageLazyReader::skipped_content]). Toolpath layers are never kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CachePolicy {
    /// Keep the sub-models, thumbnails and unknown parts after they are first read (best when
    /// data is accessed several times). What is kept counts against
    /// [ReadLimits::max_package_size].
    CacheAll,
    /// Read the sub-models, thumbnails and unknown parts from the archive on every access and drop
    /// them after the closure returns (best for memory-constrained environments and read-once
    /// patterns). Each read only counts against [ReadLimits::max_part_size].
    #[default]
    NoCache,
}

/// Represents a 3mf package with lazy loading.
/// Unlike [`ThreemfPackage`](crate::package::ThreemfPackage), this struct only parses metadata upfront
/// (content types and relationships), and loads models, thumbnails, and other data on-demand.
///
/// This is ideal for memory-constrained environments or when you need to inspect package contents
/// without loading all data.
///
pub struct ThreemfPackageLazyReader<R: Read + Seek> {
    archive: RefCell<ZipArchive<R>>,
    deserializer: XmlDeserializer,
    cache_policy: CachePolicy,
    limits: ReadLimits,
    // what is left of the package limit; the files that are kept count against it
    package_left: Cell<u64>,

    // always eagerly loaded
    content_types: ContentTypes,
    relationships: HashMap<PathResource, Relationships>,
    root_model_path: PathResource,

    // always cached on first access
    root_model: OnceCell<Model>,

    // cached based on cachepolicy
    sub_models: RefCell<HashMap<PathResource, Model>>,
    thumbnails: RefCell<HashMap<PathResource, ThumbnailHandle>>,
    unknown_parts: RefCell<HashMap<PathResource, Vec<u8>>>,

    // the files that are not package parts, found when opening; their bytes are cached based on
    // the cache policy
    #[cfg(feature = "package-any")]
    unknown_unrelated_part_paths: Vec<PathResource>,
    #[cfg(feature = "package-any")]
    unknown_unrelated_parts: RefCell<HashMap<PathResource, Vec<u8>>>,

    // kept for every model read, whatever the cache policy
    skipped_content: RefCell<HashMap<PathResource, SkippedContent>>,
}

impl<R: Read + Seek> ThreemfPackageLazyReader<R> {
    /// Reads from a Reader
    pub fn from_reader(reader: R, cache_policy: CachePolicy) -> Result<Self, Error> {
        Self::from_reader_with_limits(reader, cache_policy, ReadLimits::default())
    }

    /// Reads from a Reader like [Self::from_reader], unpacking no more than `limits` allow.
    ///
    /// `max_part_size` applies to each file read. `max_package_size` applies to everything the
    /// reader keeps over its whole life: what it reads when opening the package
    /// (`[Content_Types].xml` and the relationships files) and each file it keeps afterwards
    /// (models, thumbnails, unknown parts, and with [CachePolicy::CacheAll] the files that are not
    /// package parts). Reads that are not kept, such as [Self::with_model_xml] or
    /// [Self::toolpath_layer], only count against `max_part_size`. Returns [Error::ReadLimitExceeded] when a limit is passed.
    /// [Self::from_reader] uses [ReadLimits::default].
    pub fn from_reader_with_limits(
        reader: R,
        cache_policy: CachePolicy,
        limits: ReadLimits,
    ) -> Result<Self, Error> {
        let mut budget = ReadBudget::new(limits);
        let deserializer = XmlDeserializer::MemoryOptimized;
        let (mut zip, content_types, _, root_rels_filename) =
            zip_utils::setup_archive_and_content_types(reader, deserializer, &mut budget)?;

        let rels_ext = {
            let rels_content = content_types
                .defaults
                .iter()
                .find(|t| t.content_type == DefaultContentTypeEnum::Relationship);

            match rels_content {
                Some(rels) => &rels.extension,
                None => "rels",
            }
        };

        let mut relationships = HashMap::new();
        let root_rels: Relationships = zip_utils::relationships_from_zip_by_name(
            &mut zip,
            &root_rels_filename,
            &deserializer,
            &mut budget,
        )?;

        let root_model_path = root_rels
            .relationships
            .iter()
            .find(|rels| rels.relationship_type == RelationshipType::Model)
            .map(|rel| rel.target.clone())
            .ok_or_else(|| Error::ReadError("Root model relationship not found".to_owned()))?;

        relationships.insert(root_rels_filename.to_owned(), root_rels);

        let rel_files = zip_utils::discover_relationship_files(
            &mut zip,
            rels_ext,
            root_rels_filename.as_str(),
        )?;
        for rel_file_path in rel_files {
            let rels = zip_utils::relationships_from_zip_by_name(
                &mut zip,
                &rel_file_path,
                &deserializer,
                &mut budget,
            )?;
            relationships.insert(rel_file_path, rels);
        }

        #[cfg(feature = "package-any")]
        let unknown_unrelated_part_paths = zip_utils::unrelated_part_paths(
            &mut zip,
            rels_ext,
            &root_rels_filename,
            &relationships,
            &deserializer,
            &mut budget,
        )?;

        Ok(Self {
            archive: RefCell::new(zip),
            deserializer,
            cache_policy,
            limits,
            package_left: Cell::new(budget.package_left()),
            content_types,
            relationships,
            root_model_path,
            root_model: OnceCell::new(),
            sub_models: RefCell::new(HashMap::new()),
            thumbnails: RefCell::new(HashMap::new()),
            unknown_parts: RefCell::new(HashMap::new()),
            #[cfg(feature = "package-any")]
            unknown_unrelated_part_paths,
            #[cfg(feature = "package-any")]
            unknown_unrelated_parts: RefCell::new(HashMap::new()),
            skipped_content: RefCell::new(HashMap::new()),
        })
    }

    /// Returns the content types of the package.
    pub fn content_types(&self) -> &ContentTypes {
        &self.content_types
    }

    /// Returns the relationships map of the package.
    pub fn relationships(&self) -> &HashMap<PathResource, Relationships> {
        &self.relationships
    }

    /// Returns the path to the root model.
    pub fn root_model_path(&self) -> &PathResource {
        &self.root_model_path
    }

    /// The targets of the relationships whose type matches `kind`, each listed once, in the order
    /// they are first found.
    fn relationship_targets(
        &self,
        kind: fn(&RelationshipType) -> bool,
    ) -> impl Iterator<Item = &PathResource> {
        let mut seen = HashSet::new();
        self.relationships
            .values()
            .flat_map(|r| &r.relationships)
            .filter(move |rel| kind(&rel.relationship_type))
            .map(|rel| &rel.target)
            .filter(move |target| seen.insert(*target))
    }

    /// Returns an iterator over all model paths in the package, each listed once.
    pub fn model_paths(&self) -> impl Iterator<Item = &PathResource> {
        self.relationship_targets(|kind| matches!(kind, RelationshipType::Model))
    }

    /// Returns an iterator over all thumbnail paths in the package, each listed once.
    pub fn thumbnail_paths(&self) -> impl Iterator<Item = &PathResource> {
        self.relationship_targets(|kind| matches!(kind, RelationshipType::Thumbnail))
    }

    /// Returns an iterator over all unknown part paths in the package, each listed once.
    ///
    /// Only files that a relationship points to are listed; the other files of the archive are
    /// listed by `unknown_unrelated_part_paths` with the `package-any` feature (see
    /// [ThreemfPackage::unknown_parts](crate::package::ThreemfPackage::unknown_parts)).
    pub fn unknown_part_paths(&self) -> impl Iterator<Item = &str> {
        self.relationship_targets(|kind| matches!(kind, RelationshipType::Unknown(_)))
            .map(PathResource::as_str)
    }

    /// Returns the root model, loading it lazily if needed.
    pub fn root_model(&self) -> Result<&Model, Error> {
        self.root_model
            .get_or_try_init(|| self.load_model_from_archive(&self.root_model_path, true))
    }

    /// Executes a function against a model loaded lazily from the given path.
    pub fn with_model<F, T>(&self, path: &PathResource, f: F) -> Result<T, Error>
    where
        F: FnOnce(&Model) -> T,
    {
        if path == &self.root_model_path {
            let model = self.root_model()?;
            return Ok(f(model));
        }

        let is_model = self
            .relationships
            .values()
            .flat_map(|r| &r.relationships)
            .any(|rel| {
                &rel.target == path && matches!(rel.relationship_type, RelationshipType::Model)
            });

        if !is_model {
            return Err(Error::ResourceNotFound(path.to_string()));
        }

        match self.cache_policy {
            CachePolicy::NoCache => {
                // Read the model, call `f` and drop it.
                let model = self.load_model_from_archive(path, false)?;
                Ok(f(&model))
            }
            CachePolicy::CacheAll => {
                // Check cache first
                if self.sub_models.borrow().contains_key(path) {
                    let cache = self.sub_models.borrow();
                    let model = cache.get(path).unwrap();
                    Ok(f(model))
                } else {
                    // Load and cache
                    let model = self.load_model_from_archive(path, true)?;
                    self.sub_models.borrow_mut().insert(path.clone(), model);
                    let cache = self.sub_models.borrow();
                    let model = cache.get(path).unwrap();
                    Ok(f(model))
                }
            }
        }
    }

    /// Returns the foreign content dropped while reading the model at the given path, reading
    /// the model first if it was not read yet. The report is kept after the first read, so with
    /// [CachePolicy::NoCache] asking again does not read the model again.
    ///
    /// Without the `any` feature all foreign content (`xs:any` / `xs:anyAttribute`) is dropped;
    /// with it, only content the 3MF types have no place for.
    pub fn skipped_content(&self, path: &PathResource) -> Result<SkippedContent, Error> {
        if let Some(skipped) = self.skipped_content.borrow().get(path) {
            return Ok(skipped.clone());
        }
        self.with_model(path, |_| ())?;
        Ok(self
            .skipped_content
            .borrow()
            .get(path)
            .cloned()
            .unwrap_or_default())
    }

    /// Executes a function against a thumbnail loaded lazily from the given path.
    pub fn with_thumbnail<F, T>(&self, path: &PathResource, f: F) -> Result<T, Error>
    where
        F: FnOnce(&ThumbnailHandle) -> T,
    {
        // Check if it's a valid thumbnail path
        let is_thumbnail = self
            .relationships
            .values()
            .flat_map(|r| &r.relationships)
            .any(|rel| {
                &rel.target == path && matches!(rel.relationship_type, RelationshipType::Thumbnail)
            });

        if !is_thumbnail {
            return Err(Error::ResourceNotFound(path.to_string()));
        }

        if self.cache_policy == CachePolicy::NoCache {
            let image = self.load_thumbnail_from_archive(path, false)?;
            return Ok(f(&image));
        }

        if self.thumbnails.borrow().contains_key(path) {
            let cache = self.thumbnails.borrow();
            let image = cache.get(path).unwrap();
            Ok(f(image))
        } else {
            let image = self.load_thumbnail_from_archive(path, true)?;
            self.thumbnails.borrow_mut().insert(path.clone(), image);
            let cache = self.thumbnails.borrow();
            let image = cache.get(path).unwrap();
            Ok(f(image))
        }
    }

    /// Returns the paths of the toolpath layer parts: the targets of the toolpath layer
    /// relationships, each listed once (see
    /// [ThreemfPackage::toolpath_layers](crate::package::ThreemfPackage::toolpath_layers)).
    pub fn toolpath_layer_paths(&self) -> impl Iterator<Item = &str> {
        self.relationship_targets(|kind| matches!(kind, RelationshipType::ToolpathLayer))
            .map(PathResource::as_str)
    }

    /// Reads the toolpath layer part at `path` from the archive. `path` is the
    /// [`path`](crate::model::domain::toolpath::ToolpathLayer::path) of a toolpath layer. Returns
    /// the layer with the foreign content dropped while reading it.
    ///
    /// Layers are parsed into owned values, so neither the bytes nor the layer are cached: read
    /// each layer once, when it is needed.
    pub fn toolpath_layer(
        &self,
        path: &PathResource,
    ) -> Result<(crate::model::domain::toolpath_layer::Layer, SkippedContent), Error> {
        use crate::model::domain::toolpath_layer::Layer;

        if !self
            .toolpath_layer_paths()
            .any(|target| target == path.as_str())
        {
            return Err(Error::ResourceNotFound(path.to_string()));
        }
        let bytes = self.load_unknown_part_from_archive(path, false)?;
        Ok(Layer::from_xml_bytes(&bytes)?)
    }

    /// Get an unknown part by path (lazy loaded, cached based on policy)
    ///
    /// Returns `None` if no unknown part exists at the given path.
    pub fn with_unknown_part<F, T>(&self, path: &PathResource, f: F) -> Result<T, Error>
    where
        F: FnOnce(&[u8]) -> T,
    {
        // Check if it's a valid unknown part path
        let is_unknown = self
            .relationships
            .values()
            .flat_map(|r| &r.relationships)
            .any(|rel| {
                &rel.target == path && matches!(rel.relationship_type, RelationshipType::Unknown(_))
            });

        if !is_unknown {
            return Err(Error::ResourceNotFound(path.to_string()));
        }

        if self.cache_policy == CachePolicy::NoCache {
            let bytes = self.load_unknown_part_from_archive(path, false)?;
            return Ok(f(&bytes));
        }

        if self.unknown_parts.borrow().contains_key(path) {
            let cache = self.unknown_parts.borrow();
            let bytes = cache.get(path).unwrap();
            Ok(f(bytes))
        } else {
            // Load and cache
            let bytes = self.load_unknown_part_from_archive(path, true)?;
            self.unknown_parts.borrow_mut().insert(path.clone(), bytes);
            let cache = self.unknown_parts.borrow();
            let bytes = cache.get(path).unwrap();
            Ok(f(bytes))
        }
    }

    /// Returns an iterator over the paths of the files in the archive that are not package parts:
    /// neither `[Content_Types].xml`, a relationships file nor the target of a relationship. See
    /// [ThreemfPackage::unknown_unrelated_parts](crate::package::ThreemfPackage::unknown_unrelated_parts).
    #[cfg(feature = "package-any")]
    pub fn unknown_unrelated_part_paths(&self) -> impl Iterator<Item = &PathResource> {
        self.unknown_unrelated_part_paths.iter()
    }

    /// Calls `f` with the bytes of the file at `path` that is not a package part (see
    /// [Self::unknown_unrelated_part_paths]), read from the archive and cached based on the
    /// cache policy.
    ///
    /// Returns [`Error::ResourceNotFound`] if there is no such file.
    #[cfg(feature = "package-any")]
    pub fn with_unknown_unrelated_part<F, T>(&self, path: &PathResource, f: F) -> Result<T, Error>
    where
        F: FnOnce(&[u8]) -> T,
    {
        if !self.unknown_unrelated_part_paths.contains(path) {
            return Err(Error::ResourceNotFound(path.to_string()));
        }
        if let Some(bytes) = self.unknown_unrelated_parts.borrow().get(path) {
            return Ok(f(bytes));
        }
        let kept = self.cache_policy == CachePolicy::CacheAll;
        let mut budget = if kept {
            self.kept_budget()
        } else {
            self.part_budget()
        };
        let bytes = zip_utils::read_bytes(&mut self.archive.borrow_mut(), path, &mut budget)?;
        let result = f(&bytes);
        if kept {
            self.keep(budget);
            self.unknown_unrelated_parts
                .borrow_mut()
                .insert(path.clone(), bytes);
        }
        Ok(result)
    }

    /// Access raw XML content of a model by path (pull-based, reads from ZIP each time)
    ///
    /// Returns an error if no model exists at the given path.
    pub fn with_model_xml<F, T>(&self, path: &PathResource, f: F) -> Result<T, Error>
    where
        F: FnOnce(&str) -> T,
    {
        // Validate path exists and is a model relationship
        let is_model = self
            .relationships
            .values()
            .flat_map(|r| &r.relationships)
            .any(|rel| {
                &rel.target == path && matches!(rel.relationship_type, RelationshipType::Model)
            });

        if !is_model {
            return Err(Error::ResourceNotFound(format!("Model at path: {}", path)));
        }

        // Read XML directly from ZIP archive
        let mut archive = self.archive.borrow_mut();
        let mut file = archive.by_name(path.as_str_without_leading_slash())?;
        let xml_string = zip_utils::read_zipfile_to_string(&mut file, &mut self.part_budget())?;

        Ok(f(&xml_string))
    }

    /// Access raw XML content of relationships by path (pull-based, reads from ZIP each time)
    ///
    /// Returns an error if no relationships file exists at the given path.
    pub fn with_relationships_xml<F, T>(&self, path: &PathResource, f: F) -> Result<T, Error>
    where
        F: FnOnce(&str) -> T,
    {
        // Check if relationships file exists
        if !self.relationships.contains_key(path) {
            return Err(Error::ResourceNotFound(format!(
                "Relationships file at path: {}",
                path
            )));
        }

        // Read relationships XML directly from ZIP
        let mut archive = self.archive.borrow_mut();
        let mut file = archive.by_name(path.as_str_without_leading_slash())?;
        let xml_string = zip_utils::read_zipfile_to_string(&mut file, &mut self.part_budget())?;

        Ok(f(&xml_string))
    }

    /// Access raw XML content of content types (pull-based, reads from ZIP each time)
    pub fn with_content_types_xml<F, T>(&self, f: F) -> Result<T, Error>
    where
        F: FnOnce(&str) -> T,
    {
        // Read content types XML directly from ZIP
        let mut archive = self.archive.borrow_mut();
        let mut file = archive.by_name("[Content_Types].xml")?;
        let xml_string = zip_utils::read_zipfile_to_string(&mut file, &mut self.part_budget())?;

        Ok(f(&xml_string))
    }

    /// The budget for reading one file that is not kept: only the file limit applies.
    fn part_budget(&self) -> ReadBudget {
        ReadBudget::per_part(self.limits)
    }

    /// The budget for reading one file that is kept: it also counts against what is left of the
    /// package limit, once [Self::keep] is called with it.
    fn kept_budget(&self) -> ReadBudget {
        ReadBudget::with_package_left(self.limits, self.package_left.get())
    }

    /// The budget for reading one file: [Self::kept_budget] if it is kept, else [Self::part_budget].
    fn budget(&self, kept: bool) -> ReadBudget {
        if kept {
            self.kept_budget()
        } else {
            self.part_budget()
        }
    }

    /// Counts the bytes read with `budget` against the package limit.
    fn keep(&self, budget: ReadBudget) {
        self.package_left.set(budget.package_left());
    }

    /// Reads the model at `path`; `kept` says whether the model is kept, so that its bytes count
    /// against the package limit. The foreign content dropped while reading it is always kept.
    fn load_model_from_archive(&self, path: &PathResource, kept: bool) -> Result<Model, Error> {
        let mut archive = self.archive.borrow_mut();
        let mut file = archive.by_name(path.as_str_without_leading_slash())?;
        let mut budget = self.budget(kept);
        let model_string = zip_utils::read_zipfile_to_string(&mut file, &mut budget)?;
        let (model, skipped) = self.deserializer.deserialize_model(&model_string)?;
        if kept {
            self.keep(budget);
        }
        self.skipped_content
            .borrow_mut()
            .insert(path.clone(), skipped);
        Ok(model)
    }

    /// Reads the thumbnail at `path`; `kept` says whether it is kept, so that its bytes count
    /// against the package limit.
    fn load_thumbnail_from_archive(
        &self,
        path: &PathResource,
        kept: bool,
    ) -> Result<ThumbnailHandle, Error> {
        let mut archive = self.archive.borrow_mut();
        let mut file = archive.by_name(path.as_str_without_leading_slash())?;
        let mut budget = self.budget(kept);
        let bytes = zip_utils::read_zipfile_to_bytes(&mut file, &mut budget)?;

        let format = {
            if let Some(filepath) = file.enclosed_name()
                && let Some(os_ext) = filepath.extension()
                && let Some(ext) = os_ext.to_str()
            {
                ImageFormat::from_ext(ext)
            } else {
                return Err(Error::ThumbnailError(format!(
                    "Referenced thumbnail path: {path} is not a valid archive path to thumbnail data"
                )));
            }
        };

        if kept {
            self.keep(budget);
        }
        let thumbnail_rep = ThumbnailHandle {
            data: bytes,
            format,
        };
        Ok(thumbnail_rep)
    }

    /// Reads the file at `path`; `kept` says whether its bytes are kept, so that they count
    /// against the package limit.
    fn load_unknown_part_from_archive(
        &self,
        path: &PathResource,
        kept: bool,
    ) -> Result<Vec<u8>, Error> {
        let mut archive = self.archive.borrow_mut();
        let mut file = archive.by_name(path.as_str_without_leading_slash())?;
        if !kept {
            return zip_utils::read_zipfile_to_bytes(&mut file, &mut self.part_budget());
        }
        let mut budget = self.kept_budget();
        let bytes = zip_utils::read_zipfile_to_bytes(&mut file, &mut budget)?;
        self.keep(budget);
        Ok(bytes)
    }
}

#[cfg(feature = "package-read")]
impl<R: Read + Seek> ThreemfPackageLazyReader<R> {
    /// Create a pull-based package with memory-optimized deserialization
    ///
    /// * `reader` - A readable and seekable source (e.g., `File`)
    /// * `cache_policy` - Whether to cache loaded data (`CachePolicy::NoCache` is default)
    #[deprecated(since = "0.5.0", note = "Use the equivalent `from_reader` instead")]
    pub fn from_reader_with_memory_optimized_deserializer(
        reader: R,
        cache_policy: CachePolicy,
    ) -> Result<Self, Error> {
        Self::from_reader(reader, cache_policy)
    }
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use std::fs::File;
    use std::path::PathBuf;

    use super::*;

    #[cfg(feature = "package-read")]
    #[test]
    fn test_pull_based_root_model_lazy_load() {
        let path =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/mesh-composedpart.3mf");
        let reader = File::open(path).unwrap();

        let package = ThreemfPackageLazyReader::from_reader(reader, CachePolicy::NoCache).unwrap();

        assert_eq!(package.relationships().len(), 1);
        assert!(package.root_model_path().as_str().contains("3dmodel.model"));

        let paths: Vec<_> = package.model_paths().collect();
        assert!(!paths.is_empty());

        let root_model = package.root_model().unwrap();
        assert_eq!(root_model.build.item.len(), 2);
        assert_eq!(root_model.used_namespaces().len(), 3);
    }

    #[cfg(feature = "package-read")]
    #[test]
    fn test_pull_based_with_sub_models() {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/P_XPX_0702_02.3mf");
        let reader = File::open(path).unwrap();

        let package = ThreemfPackageLazyReader::from_reader(reader, CachePolicy::CacheAll).unwrap();

        assert_eq!(package.content_types().defaults.len(), 3);
        assert_eq!(package.relationships().len(), 2);

        let model_paths: Vec<_> = package.model_paths().collect();
        assert!(model_paths.len() >= 2); // root + at least one sub-model

        let root_model = package.root_model().unwrap();
        assert!(!root_model.resources.object.is_empty());
        assert_eq!(root_model.used_namespaces().len(), 2);

        let sub_model_path = PathResource::new("/3D/midway.model", true).unwrap();
        let exists = package.with_model(&sub_model_path, |_| true);
        assert!(exists.is_ok());

        let sub_model_path = PathResource::new("/SomeThing/ThatDoesNotExist.model", true).unwrap();
        let exists = package.with_model(&sub_model_path, |_| true);
        assert!(exists.is_err());
    }

    #[cfg(feature = "package-read")]
    #[test]
    fn test_pull_based_thumbnails() {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/P_XPX_0702_02.3mf");
        let reader = File::open(path).unwrap();

        let package = ThreemfPackageLazyReader::from_reader(reader, CachePolicy::NoCache).unwrap();

        let thumbnail_paths: Vec<_> = package.thumbnail_paths().collect();
        assert!(!thumbnail_paths.is_empty());

        let thumbnail_path = thumbnail_paths[0];
        package
            .with_thumbnail(thumbnail_path, |rep| {
                assert_eq!(rep.data.len(), 8571);
                assert_eq!(rep.format, ImageFormat::Png);
            })
            .unwrap();
    }
}
