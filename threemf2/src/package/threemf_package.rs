use zip::ZipWriter;
use zip::write::SimpleFileOptions;

#[cfg(feature = "package-write")]
use instant_xml::ToXml;

use crate::{
    model::{
        PathResource,
        domain::{model::Model, skipped::SkippedContent},
    },
    package::Error,
    package::domain::{
        content_types::{ContentTypes, DefaultContentTypeEnum},
        relationship::{RelationshipType, Relationships},
        thumbnail_handle::ThumbnailHandle,
    },
};

#[cfg(feature = "package-read")]
use crate::package::{ReadBudget, ReadLimits};
#[cfg(feature = "package-read")]
use crate::{package::domain::zip_utils::XmlDeserializer, threemf_namespaces::ThreemfNamespace};

use std::collections::HashMap;
use std::io::{self, Read, Seek, Write};

/// Represents a 3mf package, the nested folder structure of the parts
/// in the 3mf package will be flattened into respective dictionaries with
/// the key being the path of the part in the archive package.
#[derive(Debug, Clone)]
pub struct ThreemfPackage {
    /// The root model of the 3mf package.
    /// Expected to always exist and be a valid model with a [Build](crate::model::domain::build::Build) object.
    pub root: Model,

    /// The sub models contained in the file. Usually this is to represent the [Object](crate::model::domain::object::Object)
    /// that are to be referenced in the [root](ThreemfPackage::root) model part.
    /// The key is the path of the model in the archive package.
    pub sub_models: HashMap<PathResource, Model>,

    /// The thumbnails contained in the file.
    /// The key is the path of the thumbnail in the archive package.
    /// The thumbnail paths defined in the [Model](crate::model::domain::model::Model) object should match the keys in this dictionary.
    pub thumbnails: HashMap<PathResource, ThumbnailHandle>,

    /// Bytes of additional data found through Unknown relationship
    /// The key is the path of the part in the archive package.
    ///
    /// Only files that a relationship points to are listed here. The other files of the archive,
    /// such as the `Metadata/Slic3r_PE.config` that PrusaSlicer writes without a relationship, are
    /// in `unknown_unrelated_parts` with the `package-any` feature.
    pub unknown_parts: HashMap<PathResource, Vec<u8>>,

    /// Bytes of the toolpath layer parts (Toolpath extension), the targets of the toolpath layer
    /// relationships of the model parts. The key is the path of the part in the archive package.
    ///
    /// The parts are kept as they are; read one with
    /// [Layer::from_xml_bytes](crate::model::domain::toolpath_layer::Layer::from_xml_bytes) or
    /// [query::get_toolpath_layer](crate::package::query::get_toolpath_layer). All layers are read
    /// with the package; for large toolpath packages,
    /// `ThreemfPackageLazyReader::toolpath_layer` (with the `package-lazy-read` feature)
    /// reads one layer at a time, only when asked, and does not cache it.
    pub toolpath_layers: HashMap<PathResource, Vec<u8>>,

    /// Bytes of the files in the archive that are not package parts: neither
    /// `[Content_Types].xml`, a relationships file nor the target of a relationship, such as the
    /// `Metadata/Slic3r_PE.config` that PrusaSlicer writes without a relationship.
    /// The key is the path of the file in the archive.
    ///
    /// The files are kept as they are, with whatever content type `[Content_Types].xml` gives
    /// them. Writing fails if a path is also written as a part or relationships file. Requires
    /// the `package-any` feature.
    #[cfg(feature = "package-any")]
    pub unknown_unrelated_parts: HashMap<PathResource, Vec<u8>>,

    /// The relationships between the different parts in the 3mf package.
    /// The key is the path of the relationship file in the archive package.
    /// Always expected to have at least 1 relationship file,
    /// the root relationship file placed within "_rels" folder at the root of the package
    pub relationships: HashMap<PathResource, Relationships>,

    /// A summary of all Default Content Types that exists in the current 3mf package.
    /// The reader/writer will still read and write data not currently known to library as
    /// unknown data.
    /// The extensions defined in the [ContentTypes.xml]
    ///  file should match the extensions of the parts in the package.
    pub content_types: ContentTypes,

    /// The foreign content dropped while reading the model parts, keyed by the path of the part
    /// in the archive package, the root model included. Only parts that dropped content have an
    /// entry, so an empty map means nothing was lost.
    ///
    /// Without the `any` feature all foreign content (`xs:any` / `xs:anyAttribute`) is dropped;
    /// with it, only content the 3MF types have no place for. See
    /// [SkippedContent](crate::model::domain::skipped::SkippedContent).
    ///
    /// Filled when reading; ignored when writing and when comparing packages.
    pub skipped_content: HashMap<PathResource, SkippedContent>,
}

impl ThreemfPackage {
    /// Creates a new 3MF package from its constituent parts.
    pub fn new(
        root: Model,
        sub_models: HashMap<PathResource, Model>,
        thumbnails: HashMap<PathResource, ThumbnailHandle>,
        unknown_parts: HashMap<PathResource, Vec<u8>>,
        relationships: HashMap<PathResource, Relationships>,
        content_types: ContentTypes,
    ) -> Self {
        Self {
            root,
            sub_models,
            thumbnails,
            unknown_parts,
            toolpath_layers: HashMap::new(),
            #[cfg(feature = "package-any")]
            unknown_unrelated_parts: HashMap::new(),
            relationships,
            content_types,
            skipped_content: HashMap::new(),
        }
    }
}

#[cfg(feature = "package-write")]
impl ThreemfPackage {
    /// Writes the 3mf package to a [`io::Write`].
    /// Expects a well formed [ThreemfPackage] object to write the package.
    /// A well formed packaged requires atleast 1 root model and 1 relationship file along with the content types.
    pub fn write<W: Write + Seek>(&self, threemf_archive: W) -> Result<(), Error> {
        let mut zip = ZipWriter::new(threemf_archive);

        Self::archive_write_xml_with_header(&mut zip, "[Content_Types].xml", &self.content_types)?;

        for (path, relationships) in &self.relationships {
            Self::archive_write_xml_with_header(
                &mut zip,
                path.as_str_without_leading_slash(),
                &relationships,
            )?;

            for relationship in &relationships.relationships {
                let filename = relationship.target.as_str_without_leading_slash();
                match relationship.relationship_type {
                    RelationshipType::Model => {
                        let model = if path.as_str() == "/_rels/.rels" {
                            &self.root
                        } else if let Some(model) = self.sub_models.get(&relationship.target) {
                            model
                        } else {
                            return Err(Error::WriteError(format!(
                                "No model found for relationship target {}",
                                relationship.target
                            )));
                        };
                        Self::archive_write_xml_with_header(&mut zip, filename, model)?;
                    }
                    RelationshipType::Thumbnail => {
                        if let Some(image) = self.thumbnails.get(&relationship.target) {
                            zip.start_file(filename, SimpleFileOptions::default())?;
                            zip.write_all(&image.data)?;
                        } else {
                            return Err(Error::WriteError(format!(
                                "No thumbnail image found for relationship target {}",
                                relationship.target
                            )));
                        }
                    }
                    RelationshipType::ToolpathLayer => {
                        if let Some(bytes) = self.toolpath_layers.get(&relationship.target) {
                            zip.start_file(filename, SimpleFileOptions::default())?;
                            zip.write_all(bytes)?;
                        } else {
                            return Err(Error::WriteError(format!(
                                "No toolpath layer found for relationship target {}",
                                relationship.target
                            )));
                        }
                    }
                    RelationshipType::Unknown(_) => {
                        if let Some(bytes) = self.unknown_parts.get(&relationship.target) {
                            zip.start_file(filename, SimpleFileOptions::default())?;
                            zip.write_all(bytes)?;
                        } else {
                            return Err(Error::WriteError(format!(
                                "No data found for relationship target {}",
                                relationship.target
                            )));
                        }
                    }
                }
            }
        }
        #[cfg(feature = "package-any")]
        self.write_unknown_unrelated_parts(&mut zip)?;
        zip.finish()?;
        Ok(())
    }

    /// Writes the files that are not package parts, after checking that none of them is also
    /// written as `[Content_Types].xml`, a relationships file or a relationship target.
    #[cfg(feature = "package-any")]
    fn write_unknown_unrelated_parts<W: Write + Seek>(
        &self,
        zip: &mut ZipWriter<W>,
    ) -> Result<(), Error> {
        let mut written = std::collections::HashSet::from(["[Content_Types].xml"]);
        for (path, relationships) in &self.relationships {
            written.insert(path.as_str_without_leading_slash());
            for relationship in &relationships.relationships {
                written.insert(relationship.target.as_str_without_leading_slash());
            }
        }

        let mut parts: Vec<_> = self.unknown_unrelated_parts.iter().collect();
        parts.sort_by(|(a, _), (b, _)| a.as_str().cmp(b.as_str()));
        for (path, bytes) in parts {
            let filename = path.as_str_without_leading_slash();
            if written.contains(filename) {
                return Err(Error::WriteError(format!(
                    "Unrelated part {path} is also written as a package part"
                )));
            }
            zip.start_file(filename, SimpleFileOptions::default())?;
            zip.write_all(bytes)?;
        }
        Ok(())
    }

    fn archive_write_xml_with_header<W: Write + Seek, T: ToXml + ?Sized>(
        archive: &mut ZipWriter<W>,
        filename: &str,
        content: &T,
    ) -> Result<(), Error> {
        use instant_xml::to_string;

        const XML_HEADER: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="no"?>"#;

        let mut content_string = to_string(&content)?;

        content_string.insert_str(0, XML_HEADER);

        archive.start_file(filename, SimpleFileOptions::default())?;
        archive.write_all(content_string.as_bytes())?;
        Ok(())
    }
}

#[cfg(feature = "package-read")]
impl ThreemfPackage {
    /// Reads a 3MF package using the memory-optimized XML deserializer.
    #[cfg(feature = "package-read")]
    #[deprecated(
        since = "0.5.0",
        note = "This function is now deprecated use `from_reader` directly"
    )]
    pub fn from_reader_with_memory_optimized_deserializer<R: Read + io::Seek>(
        reader: R,
        process_sub_models: bool,
    ) -> Result<Self, Error> {
        Self::from_reader(reader, process_sub_models)
    }

    /// Reads a 3mf package from a type [Read] + [io::Seek].
    /// Expected to deal with nested parts of the 3mf package and flatten them into the respective dictionaries.
    /// Only If [process_sub_models] is set to true, it will process the sub models and thumbnails associated with the sub models in the package.
    /// Will return an error if the package is not a valid 3mf package or if the package contains unsupported content types.
    pub fn from_reader<R: Read + io::Seek>(
        reader: R,
        process_sub_models: bool,
    ) -> Result<Self, Error> {
        Self::from_reader_with_limits(reader, process_sub_models, ReadLimits::default())
    }

    /// Reads a 3mf package like [Self::from_reader], unpacking no more than `limits` allow.
    ///
    /// Returns [Error::ReadLimitExceeded] when a file or the whole package unpacks to more bytes
    /// than allowed. [Self::from_reader] uses [ReadLimits::default].
    pub fn from_reader_with_limits<R: Read + io::Seek>(
        reader: R,
        process_sub_models: bool,
        limits: ReadLimits,
    ) -> Result<Self, Error> {
        use crate::package::domain::zip_utils;

        let mut budget = ReadBudget::new(limits);
        let (mut zip, content_types, _, root_rels_filename) =
            zip_utils::setup_archive_and_content_types(
                reader,
                XmlDeserializer::MemoryOptimized,
                &mut budget,
            )?;
        //println!("{:?}", zip.file_names().collect::<Vec<_>>());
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

        let mut relationships = HashMap::<PathResource, Relationships>::new();

        let root_rels: Relationships = zip_utils::relationships_from_zip_by_name(
            &mut zip,
            &root_rels_filename,
            &XmlDeserializer::MemoryOptimized,
            &mut budget,
        )?;

        let root_model_rel = root_rels
            .relationships
            .iter()
            .find(|rels| rels.relationship_type == RelationshipType::Model);

        let root_model_path = match root_model_rel {
            Some(rel) => rel.target.clone(),
            None => {
                return Err(Error::ReadError(
                    "Root model relationship not found".to_owned(),
                ));
            }
        };

        relationships.insert(root_rels_filename.clone(), root_rels.clone());

        if process_sub_models {
            let rel_files = zip_utils::discover_relationship_files(
                &mut zip,
                rels_ext,
                root_rels_filename.as_str(),
            )?;
            for rel_file_path in rel_files {
                let rels = zip_utils::relationships_from_zip_by_name(
                    &mut zip,
                    &rel_file_path,
                    &XmlDeserializer::MemoryOptimized,
                    &mut budget,
                )?;
                relationships.insert(rel_file_path, rels);
            }
        }

        #[cfg(feature = "package-any")]
        let unknown_unrelated_parts = {
            let paths = zip_utils::unrelated_part_paths(
                &mut zip,
                rels_ext,
                &root_rels_filename,
                &relationships,
                &XmlDeserializer::MemoryOptimized,
                &mut budget,
            )?;
            let mut parts = HashMap::with_capacity(paths.len());
            for path in paths {
                let bytes = zip_utils::read_bytes(&mut zip, &path, &mut budget)?;
                parts.insert(path, bytes);
            }
            parts
        };

        let mut processor = processor::ThreemfPackageProcessor::new(content_types, relationships);

        processor.process_relationships(
            &mut zip,
            &XmlDeserializer::MemoryOptimized,
            &root_model_path,
            &mut budget,
        )?;

        #[allow(unused_mut)]
        let mut package = processor.into_threemf_package();
        #[cfg(feature = "package-any")]
        {
            package.unknown_unrelated_parts = unknown_unrelated_parts;
        }
        Ok(package)
    }

    /// Returns the namespaces used by a specific model in the package.
    /// If path is None or not found, returns the root model namespaces.
    pub fn get_namespaces_on_model(
        &self,
        model_path: Option<&str>,
    ) -> Option<Vec<ThreemfNamespace>> {
        match model_path {
            Some(sub_model_path) => match PathResource::new(sub_model_path, true) {
                Ok(path) => self
                    .sub_models
                    .get(&path)
                    .map(|sub_model| sub_model.used_namespaces()),
                Err(_) => None,
            },
            None => Some(self.root.used_namespaces()),
        }
    }
}

impl PartialEq for ThreemfPackage {
    fn eq(&self, other: &Self) -> bool {
        let equal = self.root == other.root
            && self.sub_models == other.sub_models
            && self.thumbnails == other.thumbnails
            && self.unknown_parts == other.unknown_parts
            && self.toolpath_layers == other.toolpath_layers
            && self.relationships == other.relationships
            && self.content_types == other.content_types;
        //skip namespaces comparison altogether
        #[cfg(feature = "package-any")]
        let equal = equal && self.unknown_unrelated_parts == other.unknown_unrelated_parts;
        equal
    }
}

#[cfg(feature = "package-read")]
mod processor {
    use zip::ZipArchive;

    use crate::{
        model::{
            PathResource,
            domain::{model::Model, skipped::SkippedContent},
        },
        package::{
            Error, ReadBudget, ThreemfPackage,
            domain::{
                content_types::ContentTypes,
                relationship::{RelationshipType, Relationships},
                thumbnail_handle::{ImageFormat, ThumbnailHandle},
                zip_utils::{self, XmlDeserializer},
            },
        },
    };

    use std::{
        collections::{HashMap, HashSet},
        io::{Read, Seek},
    };
    /// Temporary processor for building ThreemfPackage
    pub(crate) struct ThreemfPackageProcessor {
        root: Option<Model>,
        sub_models: HashMap<PathResource, Model>,
        thumbnails: HashMap<PathResource, ThumbnailHandle>,
        unknown_parts: HashMap<PathResource, Vec<u8>>,
        toolpath_layers: HashMap<PathResource, Vec<u8>>,
        relationships: HashMap<PathResource, Relationships>,
        content_types: ContentTypes,
        skipped_content: HashMap<PathResource, SkippedContent>,
        // namespaces_map: HashMap<String, Vec<XmlNamespace>>,
    }

    impl ThreemfPackageProcessor {
        pub(crate) fn new(
            content_types: ContentTypes,
            relationships: HashMap<PathResource, Relationships>,
        ) -> Self {
            Self {
                root: None,
                sub_models: HashMap::new(),
                thumbnails: HashMap::new(),
                unknown_parts: HashMap::new(),
                toolpath_layers: HashMap::new(),
                relationships,
                content_types,
                skipped_content: HashMap::new(),
                // namespaces_map: HashMap::new(),
            }
        }

        pub(crate) fn into_threemf_package(self) -> ThreemfPackage {
            let mut package = ThreemfPackage::new(
                self.root.expect("Root model should be set"),
                self.sub_models,
                self.thumbnails,
                self.unknown_parts,
                self.relationships,
                self.content_types,
            );
            package.skipped_content = self.skipped_content;
            package.toolpath_layers = self.toolpath_layers;
            package
        }

        pub(crate) fn process_relationships<R: Read + Seek>(
            &mut self,
            zip: &mut ZipArchive<R>,
            deserializer: &XmlDeserializer,
            root_model_path: &PathResource,
            budget: &mut ReadBudget,
        ) -> Result<(), Error> {
            // A part listed several times under the same relationship type is read once: the
            // repeats would only replace the result with an identical one.
            let mut read = HashSet::new();
            for rels in self.relationships.values() {
                for rel in &rels.relationships {
                    if !read.insert((&rel.target, &rel.relationship_type)) {
                        continue;
                    }
                    let path = rel.target.as_str_without_leading_slash();
                    let zip_file = zip.by_name(path);

                    match zip_file {
                        Ok(mut file) => {
                            if file.is_dir() {
                                return Err(Error::ReadError(format!(
                                    r#"Found a folder "{:?}" instead of a file"#,
                                    file.enclosed_name()
                                )));
                            }

                            match rel.relationship_type {
                                RelationshipType::Thumbnail => {
                                    let bytes =
                                        zip_utils::read_zipfile_to_bytes(&mut file, budget)?;

                                    let format = {
                                        if let Some(filepath) = file.enclosed_name()
                                            && let Some(os_ext) = filepath.extension()
                                            && let Some(ext) = os_ext.to_str()
                                        {
                                            ImageFormat::from_ext(ext)
                                        } else {
                                            return Err(Error::ThumbnailError(format!(
                                                "Referenced thumbnail path: {path:?} is not a valid archive path to thumbnail data"
                                            )));
                                        }
                                    };

                                    let thumbnail_rep = ThumbnailHandle {
                                        data: bytes,
                                        format,
                                    };
                                    self.thumbnails.insert(rel.target.clone(), thumbnail_rep);
                                }
                                RelationshipType::Model => {
                                    let is_root = &rel.target == root_model_path;
                                    let model_string =
                                        zip_utils::read_zipfile_to_string(&mut file, budget)?;
                                    let (model, skipped) =
                                        deserializer.deserialize_model(&model_string)?;
                                    if !skipped.is_empty() {
                                        self.skipped_content.insert(rel.target.clone(), skipped);
                                    }
                                    if is_root {
                                        self.root = Some(model);
                                    } else {
                                        self.sub_models.insert(rel.target.clone(), model);
                                    }
                                }
                                RelationshipType::ToolpathLayer => {
                                    let bytes =
                                        zip_utils::read_zipfile_to_bytes(&mut file, budget)?;
                                    self.toolpath_layers.insert(rel.target.clone(), bytes);
                                }
                                RelationshipType::Unknown(_) => {
                                    let bytes =
                                        zip_utils::read_zipfile_to_bytes(&mut file, budget)?;

                                    self.unknown_parts.insert(rel.target.clone(), bytes);
                                }
                            }
                        }
                        Err(err) => return Err(Error::Zip(err)),
                    }
                }
            }
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use crate::{
        model::PathResource,
        model::domain::{
            build::Build,
            model::{self, Model},
            object::{Object, ObjectType},
            resources::Resources,
        },
        package::domain::{content_types::*, relationship::*},
    };

    use super::ThreemfPackage;

    use std::fs::File;
    use std::path::PathBuf;
    use std::{collections::HashMap, io::Cursor};

    #[cfg(feature = "package-read")]
    #[test]
    pub fn from_reader_root_model_with_memory_optimized_read_test() {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/P_XPX_0702_02.3mf");
        let reader = File::open(path).unwrap();

        let result = ThreemfPackage::from_reader(reader, true);
        // println!("{:?}", result);

        match result {
            Ok(threemf) => {
                assert_eq!(threemf.content_types.defaults.len(), 3);
                assert_eq!(threemf.sub_models.len(), 1);
                assert_eq!(threemf.thumbnails.len(), 1);
                assert_eq!(threemf.relationships.len(), 2);

                assert!(
                    threemf
                        .sub_models
                        .contains_key(&PathResource::new("/3D/midway.model", true).unwrap())
                );

                assert!(
                    threemf
                        .relationships
                        .contains_key(&PathResource::new("_rels/.rels", true).unwrap())
                );
                assert!(threemf.relationships.contains_key(
                    &PathResource::new("/3D/_rels/3dmodel.model.rels", true).unwrap()
                ));
                assert!(threemf.thumbnails.contains_key(
                    &PathResource::new("/Thumbnails/P_XPX_0702_02.png", true).unwrap()
                ))
            }
            Err(err) => panic!("{:?}", err),
        }
    }

    #[cfg(feature = "package-write")]
    #[test]
    pub fn write_root_model_test() {
        let bytes = {
            use crate::model::{
                OptionalResourceId, OptionalResourceIndex, PathResource, UuidResource,
                domain::model::ThreemfExtensions,
            };

            let bytes = Vec::<u8>::new();
            let mut writer = Cursor::new(bytes);
            let threemf = ThreemfPackage::new(
                Model {
                    lang: None,
                    unit: Some(model::Unit::Centimeter),
                    requiredextensions: ThreemfExtensions::default(),
                    recommendedextensions: ThreemfExtensions::default(),
                    metadata: vec![],
                    resources: Resources {
                        object: vec![Object {
                            id: 1,
                            objecttype: Some(ObjectType::Model),
                            thumbnail: None,
                            partnumber: None,
                            name: Some("Some object".into()),
                            pid: OptionalResourceId::none(),
                            pindex: OptionalResourceIndex::none(),
                            uuid: Some(UuidResource::from("uuid")),
                            slicestackid: OptionalResourceId::none(),
                            slicepath: None,
                            meshresolution: None,
                            kind: None,
                            any_extensions: Default::default(),
                            metadatagroup: Default::default(),
                        }],
                        basematerials: vec![],
                        slicestack: vec![],
                        colorgroup: Vec::new(),
                        texture2dgroup: Vec::new(),
                        compositematerials: Vec::new(),
                        multiproperties: Vec::new(),
                        texture2d: Vec::new(),
                        displacement2d: Vec::new(),
                        normvectorgroup: Vec::new(),
                        disp2dgroup: Vec::new(),
                        toolpathresource: Default::default(),
                        any_extensions: Default::default(),
                    },
                    build: Build {
                        uuid: None,
                        toolpathid: Default::default(),
                        item: vec![],
                        any_extensions: Default::default(),
                    },
                    any_extensions: Default::default(),
                },
                HashMap::new(),
                HashMap::new(),
                HashMap::new(),
                HashMap::from([(
                    PathResource::new("_rels/.rels", true).unwrap(),
                    Relationships {
                        relationships: vec![Relationship {
                            id: "rel0".into(),
                            target: PathResource::new("3D/3Dmodel.model", true).unwrap(),
                            relationship_type: RelationshipType::Model,
                        }],
                    },
                )]),
                ContentTypes {
                    defaults: vec![
                        DefaultContentTypes {
                            extension: "rels".into(),
                            content_type: DefaultContentTypeEnum::Relationship,
                        },
                        DefaultContentTypes {
                            extension: "model".into(),
                            content_type: DefaultContentTypeEnum::Model,
                        },
                    ],
                },
            );
            println!("{threemf:?}");
            threemf.write(&mut writer).unwrap();
            writer
        };

        // usually breaks due to additional namespace declaration that arent filtered out
        assert_eq!(bytes.into_inner().len(), 945);
    }

    #[cfg(all(feature = "package-read", feature = "package-write"))]
    #[test]
    pub fn io_unknown_content_test() {
        use crate::model::{StrResource, domain::model::ThreemfExtensions};

        let test_file_bytes = include_bytes!("../../tests/data/test.txt");
        let mut writer = Cursor::new(Vec::<u8>::new());
        let unknown_target = PathResource::new("/Metadata/test.txt", true).unwrap();

        let package = ThreemfPackage::new(
            Model {
                lang: None,
                unit: Some(model::Unit::Millimeter),
                requiredextensions: ThreemfExtensions::default(),
                recommendedextensions: ThreemfExtensions::default(),
                metadata: vec![],
                resources: Resources {
                    object: vec![],
                    basematerials: vec![],
                    slicestack: vec![],
                    colorgroup: Vec::new(),
                    texture2dgroup: Vec::new(),
                    compositematerials: Vec::new(),
                    multiproperties: Vec::new(),
                    texture2d: Vec::new(),
                    displacement2d: Vec::new(),
                    normvectorgroup: Vec::new(),
                    disp2dgroup: Vec::new(),
                    toolpathresource: Default::default(),
                    any_extensions: Default::default(),
                },
                build: Build {
                    uuid: None,
                    toolpathid: Default::default(),
                    item: vec![],
                    any_extensions: Default::default(),
                },
                any_extensions: Default::default(),
            },
            HashMap::new(),
            HashMap::new(),
            HashMap::from([(unknown_target.clone(), test_file_bytes.into())]),
            HashMap::from([(
                PathResource::new("_rels/.rels", true).unwrap(),
                Relationships {
                    relationships: vec![
                        Relationship {
                            id: "rel0".into(),
                            target: PathResource::new("3D/3Dmodel.model", true).unwrap(),
                            relationship_type: RelationshipType::Model,
                        },
                        Relationship {
                            id: "rel1".into(),
                            target: unknown_target.clone(),
                            relationship_type: RelationshipType::Unknown("Metadata/text".into()),
                        },
                    ],
                },
            )]),
            ContentTypes {
                defaults: vec![
                    DefaultContentTypes {
                        content_type: DefaultContentTypeEnum::Relationship,
                        extension: "rels".into(),
                    },
                    DefaultContentTypes {
                        content_type: DefaultContentTypeEnum::Unknown(StrResource::from(
                            "Metadata/text",
                        )),
                        extension: "txt".into(),
                    },
                    DefaultContentTypes {
                        extension: "model".into(),
                        content_type: DefaultContentTypeEnum::Model,
                    },
                ],
            },
        );

        let write_result = package.write(&mut writer);
        assert!(write_result.is_ok());

        let read_result = ThreemfPackage::from_reader(writer, false);

        match read_result {
            Ok(package) => {
                assert!(package.unknown_parts.contains_key(&unknown_target));
                let read_unknown_bytes = package.unknown_parts.get(&unknown_target).unwrap();
                assert_eq!(read_unknown_bytes, test_file_bytes);
            }
            Err(_) => panic!("io unknown content test failed"),
        }
    }

    #[cfg(all(feature = "package-read", feature = "package-write"))]
    #[test]
    pub fn io_thumbnail_content_test() {
        use crate::{
            model::domain::model::ThreemfExtensions,
            package::domain::thumbnail_handle::{ImageFormat, ThumbnailHandle},
        };

        let test_file_bytes = include_bytes!("../../tests/data/test_thumbnail.png");
        let thumbnail_rep = ThumbnailHandle {
            data: test_file_bytes.to_vec(),
            format: ImageFormat::Png,
        };

        let mut writer = Cursor::new(Vec::<u8>::new());
        let thumbnail_target = PathResource::new("/Thumbnails/test_thumbnail.png", true).unwrap();

        let package = ThreemfPackage::new(
            Model {
                lang: None,
                unit: Some(model::Unit::Millimeter),
                requiredextensions: ThreemfExtensions::default(),
                recommendedextensions: ThreemfExtensions::default(),
                metadata: vec![],
                resources: Resources {
                    object: vec![],
                    basematerials: vec![],
                    slicestack: vec![],
                    colorgroup: Vec::new(),
                    texture2dgroup: Vec::new(),
                    compositematerials: Vec::new(),
                    multiproperties: Vec::new(),
                    texture2d: Vec::new(),
                    displacement2d: Vec::new(),
                    normvectorgroup: Vec::new(),
                    disp2dgroup: Vec::new(),
                    toolpathresource: Default::default(),
                    any_extensions: Default::default(),
                },
                build: Build {
                    uuid: None,
                    toolpathid: Default::default(),
                    item: vec![],
                    any_extensions: Default::default(),
                },
                any_extensions: Default::default(),
            },
            HashMap::new(),
            HashMap::from([(thumbnail_target.to_owned(), thumbnail_rep)]),
            HashMap::new(),
            HashMap::from([(
                PathResource::new("_rels/.rels", true).unwrap(),
                Relationships {
                    relationships: vec![
                        Relationship {
                            id: "rel0".into(),
                            target: PathResource::new("3D/3Dmodel.model", true).unwrap(),
                            relationship_type: RelationshipType::Model,
                        },
                        Relationship {
                            id: "rel0x".into(),
                            target: thumbnail_target.clone(),
                            relationship_type: RelationshipType::Thumbnail,
                        },
                    ],
                },
            )]),
            ContentTypes {
                defaults: vec![
                    DefaultContentTypes {
                        content_type: DefaultContentTypeEnum::Relationship,
                        extension: "rels".into(),
                    },
                    DefaultContentTypes {
                        content_type: DefaultContentTypeEnum::ImagePng,
                        extension: "png".into(),
                    },
                    DefaultContentTypes {
                        extension: "model".into(),
                        content_type: DefaultContentTypeEnum::Model,
                    },
                ],
            },
        );

        let write_result = package.write(&mut writer);
        assert!(write_result.is_ok());

        let read_result = ThreemfPackage::from_reader(writer, false);

        match read_result {
            Ok(package) => {
                use crate::package::domain::thumbnail_handle::ImageFormat;

                assert!(package.thumbnails.contains_key(&thumbnail_target));
                let thumbnail_rep = package.thumbnails.get(&thumbnail_target).unwrap();
                assert_eq!(thumbnail_rep.data.len(), 8571);
                assert_eq!(thumbnail_rep.format, ImageFormat::Png);
            }
            Err(_) => panic!("io thumbnail test failed"),
        }
    }

    #[cfg(feature = "package-read")]
    #[test]
    fn i_root_namespaces_tracking_test() {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/data/mgx-core-prod-beamlattice-material-displacement-mesh.3mf");
        let reader = File::open(path).unwrap();

        let result = ThreemfPackage::from_reader(reader, true);
        match result {
            Ok(threemf) => {
                use crate::threemf_namespaces::ThreemfNamespace;

                let root_namespaces = threemf.get_namespaces_on_model(None).unwrap();
                assert_eq!(
                    root_namespaces,
                    [
                        ThreemfNamespace::Core,
                        ThreemfNamespace::Prod,
                        ThreemfNamespace::BeamLattice,
                        ThreemfNamespace::Material,
                        ThreemfNamespace::Displacement
                    ]
                );
            }
            Err(err) => panic!("{:?}", err),
        }
    }

    #[cfg(feature = "package-read")]
    #[test]
    fn i_submodel_namespaces_tracking_test() {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/data/mesh-composedpart-beamlattice-separate-model-files.3mf");
        let reader = File::open(path).unwrap();

        let result = ThreemfPackage::from_reader(reader, true);
        match result {
            Ok(threemf) => {
                use crate::threemf_namespaces::ThreemfNamespace;

                let root_namespaces = threemf
                    .get_namespaces_on_model(Some("/3D/Objects/Object(3).model"))
                    .unwrap();
                assert_eq!(
                    root_namespaces,
                    [
                        ThreemfNamespace::Core,
                        ThreemfNamespace::Prod,
                        ThreemfNamespace::BeamLattice,
                        ThreemfNamespace::Material
                    ]
                );
            }
            Err(err) => panic!("{:?}", err),
        }
    }

    #[cfg(feature = "package-read")]
    #[test]
    fn test_boolean_operations_namespace_tracking() {
        use crate::threemf_namespaces::BOOLEAN_NS;

        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/data/mesh-booleans-operations-material.3mf");
        let reader = File::open(path).unwrap();

        let result = ThreemfPackage::from_reader(reader, true);
        match result {
            Ok(threemf) => {
                use crate::threemf_namespaces::ThreemfNamespace;

                let root_namespaces = threemf.get_namespaces_on_model(None).unwrap();

                // Verify that Boolean Operations namespace is tracked
                assert!(
                    root_namespaces
                        .iter()
                        .any(|ns| matches!(ns, ThreemfNamespace::Boolean)),
                    "Boolean Operations namespace ({})",
                    BOOLEAN_NS
                );
            }
            Err(err) => panic!("{:?}", err),
        }
    }
}
