#[cfg(feature = "write")]
use instant_xml::ToXml;

#[cfg(feature = "read")]
use instant_xml::FromXml;

use crate::{
    model::{
        StrResource,
        domain::{
            any_extensions::AnyExtensions, build::Build, metadata::Metadata, resources::Resources,
        },
    },
    threemf_namespaces::ThreemfNamespace,
};

#[cfg(feature = "write")]
use crate::model::domain::namespaces::declare_unknown_namespaces;
#[cfg(any(feature = "read", feature = "write", feature = "any"))]
use crate::model::domain::xml::xml_struct;
#[cfg(feature = "write")]
use crate::threemf_namespaces::known_extension_prefixes;
#[cfg(any(feature = "read", feature = "write"))]
use crate::threemf_namespaces::{CORE_NS, XML_NS};

/// Represents a 3MF model, the root element containing resources and build configuration.
///
/// A model defines the 3D objects, materials, and build instructions for a 3MF package.
/// It serves as the primary container for all 3MF data structures.
#[derive(Debug, Clone, PartialEq)]
pub struct Model {
    /// Measurement unit for the model.
    pub unit: Option<Unit>,

    /// Language of the model's text content (`xml:lang`), such as `en-US`.
    pub lang: Option<StrResource>,

    /// Required extension namespaces for this model.
    pub requiredextensions: ThreemfExtensions,

    /// Recommended extension namespaces for this model.
    pub recommendedextensions: ThreemfExtensions,

    /// Metadata entries associated with the model.
    pub metadata: Vec<Metadata>,

    /// Resources available in this model.
    pub resources: Resources,

    /// Build configuration specifying which objects to print.
    pub build: Build,

    /// Foreign attributes and trailing child elements of the model (`xs:anyAttribute` /
    /// `xs:any`).
    ///
    /// Only populated with the `any` feature.
    pub any_extensions: AnyExtensions,
}

#[cfg(any(feature = "read", feature = "write", feature = "any"))]
xml_struct! {
    Model {
        tag: "model",
        ns: CORE_NS,
        prefixes: known_extension_prefixes(),
        attributes: {
            lang: Option<StrResource> => (XML_NS),
            unit: Option<Unit>,
            requiredextensions: ThreemfExtensions,
            recommendedextensions: ThreemfExtensions,
        },
        elements: {
            metadata: Vec<Metadata>,
            resources: Resources,
            build: Build,
        },
        any: AnyExtensions,
        document_root: {
            namespaces: Model::used_namespaces,
            start_hook: declare_unknown_namespaces,
        },
    }
}

#[cfg(feature = "any-unbounded-read")]
impl Model {
    /// The namespaces of the unknown content kept read-only with the `any-unbounded-read`
    /// feature, which writing this model drops (see
    /// [`UnboundedContent`](crate::model::domain::any_extensions::UnboundedContent)); `""` for
    /// content without namespace. Empty if writing keeps everything that was read.
    pub fn unwritten_content(&self) -> crate::model::domain::skipped::SkippedContent {
        use crate::model::domain::any::namespaces::{ForeignContent, NamespaceCollector};

        let mut collector = NamespaceCollector::unwritten();
        self.collect_namespaces(&mut collector);
        crate::model::domain::skipped::SkippedContent::from_namespaces(collector.into_uris())
    }
}

/// Model measurement unit, default is millimeter
#[cfg_attr(feature = "read", derive(FromXml))]
#[cfg_attr(feature = "write", derive(ToXml))]
#[derive(Default, Debug, Clone, PartialEq, Eq)]
#[cfg_attr(
    any(feature = "write", feature = "read"),
    xml(scalar, rename_all = "lowercase")
)]
pub enum Unit {
    /// One millionth of a meter.
    Micron,
    /// One thousandth of a meter.
    #[default]
    Millimeter,
    /// One hundredth of a meter.
    Centimeter,
    /// Imperial unit equal to 25.4 millimeters.
    Inch,
    /// Imperial unit equal to 304.8 millimeters.
    Foot,
    /// SI base unit of length.
    Meter,
}

impl From<String> for Unit {
    fn from(value: String) -> Self {
        match value.to_ascii_lowercase().as_str() {
            "micron" => Unit::Micron,
            "millimeter" => Unit::Millimeter,
            "centimeter" => Unit::Centimeter,
            "inch" => Unit::Inch,
            "foot" => Unit::Foot,
            "meter" => Unit::Meter,
            _ => Unit::Millimeter,
        }
    }
}

/// A collection of [`ThreemfNamespace`] specified in the 3mf model file
/// Only Extension namespaces are allowed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ThreemfExtensions(pub(crate) Vec<ThreemfNamespace>);

impl ThreemfExtensions {
    /// Creates a new [ThreemfExtensions] collection without duplicate
    /// extensions and without [`ThreemfNamespace::Core`] included
    pub fn new(extensions: &[ThreemfNamespace]) -> Self {
        let mut ordered = extensions
            .iter()
            .filter(|ext| **ext != ThreemfNamespace::Core)
            .cloned()
            .collect::<Vec<_>>();
        ordered.sort();
        ordered.dedup();
        Self(ordered)
    }

    /// Creates a new [ThreemfExtensions] collection without duplicate
    /// extensions and without [`ThreemfNamespace::Core`] included
    pub fn new_from_iter<'a>(extensions: impl IntoIterator<Item = &'a ThreemfNamespace>) -> Self {
        let mut ordered = extensions
            .into_iter()
            .filter(|ext| **ext != ThreemfNamespace::Core)
            .cloned()
            .collect::<Vec<_>>();
        ordered.sort();
        ordered.dedup();
        Self(ordered)
    }

    /// Returns a slice of the collection
    pub fn get(&self) -> &[ThreemfNamespace] {
        &self.0
    }
}

#[cfg(feature = "write")]
impl ToXml for ThreemfExtensions {
    fn serialize<W: std::fmt::Write + ?Sized>(
        &self,
        field: Option<instant_xml::Id<'_>>,
        serializer: &mut instant_xml::Serializer<W>,
    ) -> Result<(), instant_xml::Error> {
        let prefix = match field {
            Some(id) => {
                let prefix =
                    serializer.write_start(id.name, id.ns, None::<instant_xml::ser::Context<0>>)?;
                serializer.end_start()?;
                Some((prefix, id.name))
            }
            None => None,
        };

        let mut iter = self
            .0
            .iter()
            .map(|ns| {
                ns.prefix()
                    .expect("3mf Extensions collection should be specified with valid prefix")
            })
            .peekable();
        while let Some(prefix) = iter.next() {
            serializer.write_str(prefix)?;
            if iter.peek().is_some() {
                serializer.write_str(" ")?;
            }
        }

        if let Some((prefix, _)) = prefix {
            serializer.write_close(prefix)?;
        }

        Ok(())
    }

    fn present(&self) -> bool {
        !self.0.is_empty()
    }
}

#[cfg(feature = "read")]
impl<'xml> FromXml<'xml> for ThreemfExtensions {
    fn matches(id: instant_xml::Id<'_>, field: Option<instant_xml::Id<'_>>) -> bool {
        match field {
            Some(field) => id == field,
            None => false,
        }
    }

    fn deserialize<'cx>(
        into: &mut Self::Accumulator,
        _field: &'static str,
        deserializer: &mut instant_xml::Deserializer<'cx, 'xml>,
    ) -> Result<(), instant_xml::Error> {
        if let Some(value) = deserializer.take_str()? {
            let mut ns_collection = vec![];
            for prefix in value.split_whitespace() {
                if let Some(uri) = deserializer.namespace(prefix)
                    && let Some(ns) = ThreemfNamespace::try_from_uri(uri, Some(prefix))
                {
                    ns_collection.push(ns);
                }
            }
            *into = Self(ns_collection);
        } else {
            *into = Self(vec![]);
        }

        Ok(())
    }

    type Accumulator = Self;

    const KIND: instant_xml::Kind = instant_xml::Kind::Scalar;
}

#[cfg(feature = "read")]
impl instant_xml::Accumulate<ThreemfExtensions> for ThreemfExtensions {
    fn try_done(self, _: &'static str) -> Result<ThreemfExtensions, instant_xml::Error> {
        Ok(self)
    }
}

impl From<String> for ThreemfExtensions {
    fn from(value: String) -> Self {
        let mut ns_collection = vec![];
        for prefix in value.split_whitespace() {
            if let Some(ns) = ThreemfNamespace::try_from_prefix(prefix, None) {
                ns_collection.push(ns);
            }
        }

        Self(ns_collection)
    }
}

#[cfg(feature = "write")]
#[cfg(test)]
mod write_tests {
    use instant_xml::{ToXml, to_string};
    use pretty_assertions::assert_eq;

    use crate::{
        model::{
            Color, OptionalResourceId, OptionalResourceIndex, PathResource,
            domain::{
                build::{Build, Item},
                material::{ColorElement, ColorGroup, Texture2D, TextureContentType},
                metadata::Metadata,
                model::ThreemfExtensions,
                object::{Object, ObjectType},
                resources::Resources,
            },
        },
        threemf_namespaces::{CORE_NS, MATERIAL_NS, MATERIAL_PREFIX},
    };

    use super::{Model, Unit};

    #[test]
    pub fn toxml_simple_model_test() {
        // Only the namespaces the model uses are declared.
        let xml_string = format!(
            r#"<model xmlns="{}" unit="millimeter"><metadata name="Trial Metadata" /><resources><object id="346" type="model" name="test part"></object></resources><build><item objectid="346" /></build></model>"#,
            CORE_NS,
        );
        let model = Model {
            lang: None,
            unit: Some(Unit::Millimeter),
            requiredextensions: ThreemfExtensions::default(),
            recommendedextensions: ThreemfExtensions::default(),
            metadata: vec![Metadata {
                name: "Trial Metadata".into(),
                namespace: None,
                preserve: None,
                value: None,
                any_extensions: Default::default(),
            }],
            resources: Resources {
                basematerials: vec![],
                slicestack: vec![],
                object: vec![Object {
                    id: 346,
                    objecttype: Some(ObjectType::Model),
                    thumbnail: None,
                    partnumber: None,
                    name: Some("test part".into()),
                    pid: OptionalResourceId::none(),
                    pindex: OptionalResourceIndex::none(),
                    uuid: None,
                    kind: None,
                    slicestackid: OptionalResourceId::none(),
                    slicepath: None,
                    meshresolution: None,
                    any_extensions: Default::default(),
                    metadatagroup: Default::default(),
                }],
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
                item: vec![Item {
                    objectid: 346,
                    transform: None,
                    partnumber: None,
                    path: None,
                    uuid: None,
                    ..Default::default()
                }],
                any_extensions: Default::default(),
            },
            any_extensions: Default::default(),
        };
        let model_string = to_string(&model).unwrap();

        assert_eq!(model_string, xml_string);
    }

    #[test]
    pub fn toxml_model_lang_test() {
        // `xml:lang` needs no namespace declaration and is written before `unit`.
        let xml_string = format!(
            r#"<model xmlns="{CORE_NS}" xml:lang="en-US" unit="millimeter"><resources></resources><build></build></model>"#,
        );
        let model = Model {
            unit: Some(Unit::Millimeter),
            lang: Some("en-US".into()),
            requiredextensions: ThreemfExtensions::default(),
            recommendedextensions: ThreemfExtensions::default(),
            metadata: vec![],
            resources: Resources::default(),
            build: Build::default(),
            any_extensions: Default::default(),
        };

        assert_eq!(to_string(&model).unwrap(), xml_string);
    }

    #[derive(Debug, ToXml, PartialEq, Eq)]
    struct UnitsType {
        unit: Vec<Unit>,
    }

    #[test]
    pub fn toxml_units_test() {
        let xml_string = "<UnitsType><unit>micron</unit><unit>millimeter</unit><unit>centimeter</unit><unit>inch</unit><unit>foot</unit><unit>meter</unit></UnitsType>";
        let unitsvector = UnitsType {
            unit: vec![
                Unit::Micron,
                Unit::Millimeter,
                Unit::Centimeter,
                Unit::Inch,
                Unit::Foot,
                Unit::Meter,
            ],
        };
        let unitsvector_string = to_string(&unitsvector).unwrap();

        assert_eq!(unitsvector_string, xml_string);
    }

    #[test]
    pub fn toxml_model_with_material_resources_test() {
        // Only the namespaces the model uses are declared: core and material.
        let xml_string = format!(
            r##"<model xmlns="{}" xmlns:{}="{}" unit="millimeter"><resources><{}:colorgroup id="1"><{}:color color="#FF0000FF" /></{}:colorgroup><{}:texture2d id="2" path="/3D/texture.png" contenttype="image/png" /></resources><build></build></model>"##,
            CORE_NS,
            MATERIAL_PREFIX,
            MATERIAL_NS,
            MATERIAL_PREFIX,
            MATERIAL_PREFIX,
            MATERIAL_PREFIX,
            MATERIAL_PREFIX,
        );
        let model = Model {
            lang: None,
            unit: Some(Unit::Millimeter),
            requiredextensions: ThreemfExtensions::default(),
            recommendedextensions: ThreemfExtensions::default(),
            metadata: vec![],
            resources: Resources {
                basematerials: vec![],
                slicestack: vec![],
                object: vec![],
                colorgroup: vec![ColorGroup {
                    id: 1,
                    color: vec![ColorElement {
                        color: Color::from_hex("#FF0000").unwrap(),
                    }],
                    any_extensions: Default::default(),
                }],
                texture2dgroup: Vec::new(),
                compositematerials: Vec::new(),
                multiproperties: Vec::new(),
                texture2d: vec![Texture2D {
                    id: 2,
                    path: PathResource::try_from("/3D/texture.png").unwrap(),
                    contenttype: TextureContentType::Png,
                    tilestyleu: None,
                    tilestylev: None,
                    filter: None,
                    any_extensions: Default::default(),
                }],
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
        };
        let model_string = to_string(&model).unwrap();

        assert_eq!(model_string, xml_string);
    }
}

#[cfg(feature = "read")]
#[cfg(test)]
mod memory_optimized_read_tests {
    use instant_xml::FromXml;
    use instant_xml::from_str;
    use pretty_assertions::assert_eq;

    use crate::{
        model::domain::{
            build::{Build, Item},
            component::{Component, Components},
            material::{ColorElement, ColorGroup, Texture2D, TextureContentType},
            metadata::Metadata,
            model::ThreemfExtensions,
            object::{Object, ObjectKind, ObjectType},
            resources::Resources,
        },
        model::{Color, OptionalResourceId, OptionalResourceIndex, PathResource, UuidResource},
        threemf_namespaces::{CORE_NS, MATERIAL_NS, MATERIAL_PREFIX, PROD_NS},
    };

    use super::{Model, Unit};

    #[test]
    pub fn fromxml_simple_model_test() {
        let xml_string = format!(
            r#"<model xmlns="{}"><metadata name="Trial Metadata" /><resources><object id="346" type="model" name="test part"></object></resources><build><item objectid="346" /></build></model>"#,
            CORE_NS
        );

        let model = from_str::<Model>(&xml_string).unwrap();

        assert_eq!(
            model,
            Model {
                lang: None,
                unit: None, //ToDo: Set the default value when unit is not supplied.
                requiredextensions: ThreemfExtensions::default(),
                recommendedextensions: ThreemfExtensions::default(),
                metadata: vec![Metadata {
                    name: "Trial Metadata".into(),
                    namespace: None,
                    preserve: None,
                    value: None,
                    any_extensions: Default::default(),
                }],
                resources: Resources {
                    basematerials: vec![],
                    slicestack: vec![],
                    object: vec![Object {
                        id: 346,
                        objecttype: Some(ObjectType::Model),
                        thumbnail: None,
                        partnumber: None,
                        name: Some("test part".into()),
                        pid: OptionalResourceId::none(),
                        pindex: OptionalResourceIndex::none(),
                        uuid: None,
                        slicestackid: OptionalResourceId::none(),
                        slicepath: None,
                        meshresolution: None,
                        kind: None,
                        any_extensions: Default::default(),
                        metadatagroup: Default::default(),
                    }],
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
                    item: vec![Item {
                        objectid: 346,
                        transform: None,
                        partnumber: None,
                        path: None,
                        uuid: None,
                        ..Default::default()
                    }],
                    any_extensions: Default::default(),
                },
                any_extensions: Default::default(),
            }
        );
    }

    #[test]
    pub fn fromxml_production_model_test() {
        const CUSTOM_PROD_PREFIX: &str = "custom";
        let xml_string = format!(
            r#"<model xmlns="{}" xmlns:{}="{}" xml:lang="en-us" unit="millimeter"><metadata name="Trial Metadata" /><resources><object id="346" type="model" name="test part" {}:UUID="someObjectUUID"><components><component objectid="1" {}:path="//somePath//Component" {}:UUID="someComponentUUID" /></components></object></resources><build {}:UUID="someBuildUUID"><item objectid="346" {}:UUID="someItemUUID"/></build></model>"#,
            CORE_NS,
            CUSTOM_PROD_PREFIX,
            PROD_NS,
            CUSTOM_PROD_PREFIX,
            CUSTOM_PROD_PREFIX,
            CUSTOM_PROD_PREFIX,
            CUSTOM_PROD_PREFIX,
            CUSTOM_PROD_PREFIX,
        );
        let model = from_str::<Model>(&xml_string).unwrap();

        assert_eq!(
            model,
            Model {
                // xmlns: None,
                unit: Some(Unit::Millimeter),
                // `xml:lang` is a field of the model, read with and without the `any` feature.
                lang: Some("en-us".into()),
                requiredextensions: ThreemfExtensions::default(),
                recommendedextensions: ThreemfExtensions::default(),
                metadata: vec![Metadata {
                    name: "Trial Metadata".into(),
                    namespace: None,
                    preserve: None,
                    value: None,
                    any_extensions: Default::default(),
                }],
                resources: Resources {
                    basematerials: vec![],
                    slicestack: vec![],
                    object: vec![Object {
                        id: 346,
                        objecttype: Some(ObjectType::Model),
                        thumbnail: None,
                        partnumber: None,
                        name: Some("test part".into()),
                        pid: OptionalResourceId::none(),
                        pindex: OptionalResourceIndex::none(),
                        uuid: Some(UuidResource::from("someObjectUUID")),
                        kind: Some(ObjectKind::Components(Components {
                            component: vec![Component {
                                objectid: 1,
                                transform: None,
                                path: Some(
                                    PathResource::try_from("//somePath//Component").unwrap()
                                ),
                                uuid: Some(UuidResource::from("someComponentUUID")),
                                any_extensions: Default::default(),
                            }],
                            any_extensions: Default::default(),
                        })),
                        slicestackid: OptionalResourceId::none(),
                        slicepath: None,
                        meshresolution: None,
                        any_extensions: Default::default(),
                        metadatagroup: Default::default(),
                    }],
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
                    uuid: Some(UuidResource::from("someBuildUUID")),
                    toolpathid: Default::default(),
                    item: vec![Item {
                        objectid: 346,
                        transform: None,
                        partnumber: None,
                        path: None,
                        uuid: Some(UuidResource::from("someItemUUID")),
                        ..Default::default()
                    }],
                    any_extensions: Default::default(),
                },
                any_extensions: Default::default(),
            }
        );
    }

    #[derive(FromXml, Debug, PartialEq, Eq)]
    struct UnitsType {
        unit: Vec<Unit>,
        #[xml(rename = "attr", attribute)]
        attribute: Option<Unit>,
    }

    #[test]
    pub fn fromxml_units_test() {
        let xml_string = r#"<UnitsType attr="inch"><unit>micron</unit><unit>millimeter</unit><unit>centimeter</unit><unit>inch</unit><unit>foot</unit><unit>meter</unit></UnitsType>"#;
        let unitsvector = from_str::<UnitsType>(xml_string).unwrap();

        assert_eq!(
            unitsvector,
            UnitsType {
                attribute: Some(Unit::Inch),
                unit: vec![
                    Unit::Micron,
                    Unit::Millimeter,
                    Unit::Centimeter,
                    Unit::Inch,
                    Unit::Foot,
                    Unit::Meter,
                ],
            }
        );
    }

    #[test]
    pub fn fromxml_model_with_material_resources_test() {
        let xml_string = format!(
            r##"<model xmlns="{}" xmlns:{}="{}" unit="millimeter"><resources><{}:colorgroup id="1"><{}:color color="#FF0000" /></{}:colorgroup><{}:texture2d id="2" path="/3D/texture.png" contenttype="image/png" /></resources><build></build></model>"##,
            CORE_NS,
            MATERIAL_PREFIX,
            MATERIAL_NS,
            MATERIAL_PREFIX,
            MATERIAL_PREFIX,
            MATERIAL_PREFIX,
            MATERIAL_PREFIX
        );
        let model = from_str::<Model>(&xml_string).unwrap();

        assert_eq!(
            model,
            Model {
                lang: None,
                unit: Some(Unit::Millimeter),
                requiredextensions: ThreemfExtensions::default(),
                recommendedextensions: ThreemfExtensions::default(),
                metadata: vec![],
                resources: Resources {
                    basematerials: vec![],
                    slicestack: vec![],
                    object: vec![],
                    colorgroup: vec![ColorGroup {
                        id: 1,
                        color: vec![ColorElement {
                            color: Color::from_hex("#FF0000").unwrap()
                        }],
                        any_extensions: Default::default(),
                    }],
                    texture2dgroup: Vec::new(),
                    compositematerials: Vec::new(),
                    multiproperties: Vec::new(),
                    texture2d: vec![Texture2D {
                        id: 2,
                        path: PathResource::try_from("/3D/texture.png").unwrap(),
                        contenttype: TextureContentType::Png,
                        tilestyleu: None,
                        tilestylev: None,
                        filter: None,
                        any_extensions: Default::default(),
                    }],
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
            }
        );
    }
}

#[cfg(test)]
mod from_string_tests {
    use crate::threemf_namespaces::ThreemfNamespace;

    use super::{ThreemfExtensions, Unit};

    #[test]
    fn unit_from_string() {
        assert_eq!(Unit::from("millimeter".to_string()), Unit::Millimeter);
        assert_eq!(Unit::from("MILLIMETER".to_string()), Unit::Millimeter);
        assert_eq!(Unit::from("micron".to_string()), Unit::Micron);
        assert_eq!(Unit::from("centimeter".to_string()), Unit::Centimeter);
        assert_eq!(Unit::from("inch".to_string()), Unit::Inch);
        assert_eq!(Unit::from("foot".to_string()), Unit::Foot);
        assert_eq!(Unit::from("meter".to_string()), Unit::Meter);
        assert_eq!(Unit::from("unknown".to_string()), Unit::Millimeter);
    }

    #[test]
    fn threemf_extensions_new_from_iter() {
        let ext = ThreemfExtensions::new_from_iter(&[
            ThreemfNamespace::Core,
            ThreemfNamespace::Slice,
            ThreemfNamespace::Slice,
        ]);
        assert_eq!(ext.get(), &[ThreemfNamespace::Slice]);
    }

    #[test]
    fn threemf_extensions_get() {
        let ext = ThreemfExtensions::new(&[ThreemfNamespace::Material]);
        assert_eq!(ext.get(), &[ThreemfNamespace::Material]);
    }

    #[test]
    fn threemf_extensions_from_string() {
        let ext = ThreemfExtensions::from("b b2 s".to_string());
        assert_eq!(
            ext.get(),
            &[
                ThreemfNamespace::BeamLattice,
                ThreemfNamespace::BeamLatticeBalls,
                ThreemfNamespace::Slice,
            ]
        );
    }
}
