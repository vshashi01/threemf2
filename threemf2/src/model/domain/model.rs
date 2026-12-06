#[cfg(feature = "write")]
use instant_xml::ToXml;

#[cfg(feature = "read")]
use instant_xml::FromXml;

use crate::{
    model::{
        StrResource,
        domain::{
            any_extensions::AnyExtensions, build::Build, metadata::Metadata, object::ObjectKind,
            resources::Resources,
        },
    },
    threemf_namespaces::ThreemfNamespace,
};

#[cfg(any(feature = "read", feature = "write"))]
use crate::model::domain::xml_struct::xml_struct;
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

#[cfg(any(feature = "read", feature = "write"))]
xml_struct! {
    Model {
        tag: "model",
        ns: CORE_NS,
        prefixes: known_extension_prefixes(),
        force_prefix: false,
        attributes: {
            lang: Option<StrResource> => (XML_NS, "lang"),
            unit: Option<Unit> => ("", "unit"),
            requiredextensions: ThreemfExtensions => ("", "requiredextensions"),
            recommendedextensions: ThreemfExtensions => ("", "recommendedextensions"),
        },
        elements: {
            metadata: Vec<Metadata> => (CORE_NS, "metadata"),
            resources: Resources => (CORE_NS, "resources"),
            build: Build => (CORE_NS, "build"),
        },
        any: any_extensions: AnyExtensions,
        document_namespaces: Model::used_namespaces,
        start_hook: declare_unknown_namespaces,
    }
}

/// Declares the namespaces of unknown extensions listed in `requiredextensions` and
/// `recommendedextensions`, which the static namespace context of [`Model`] cannot know.
#[cfg(feature = "write")]
fn declare_unknown_namespaces<W: std::fmt::Write + ?Sized>(
    model: &Model,
    serializer: &mut instant_xml::Serializer<W>,
) -> Result<Vec<(String, String)>, instant_xml::Error> {
    let mut declared: Vec<(String, String)> = Vec::new();
    let extensions = model
        .requiredextensions
        .get()
        .iter()
        .chain(model.recommendedextensions.get());
    for extension in extensions {
        if let ThreemfNamespace::Unknown { prefix, uri } = extension
            && !uri.is_empty()
            && !declared.iter().any(|(p, _)| p == &**prefix)
        {
            serializer.write_attr(&format!("xmlns:{prefix}"), "", &**uri)?;
            declared.push((prefix.to_string(), uri.to_string()));
        }
    }
    Ok(declared)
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
pub struct ThreemfExtensions(Vec<ThreemfNamespace>);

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

impl Model {
    /// Returns the list of namespaces used by this model.
    pub fn used_namespaces(&self) -> Vec<ThreemfNamespace> {
        let mut used = vec![ThreemfNamespace::Core];
        used.reserve_exact(10);

        if self.uses_prod_ns() {
            used.push(ThreemfNamespace::Prod);
        }

        if self.uses_beamlattice_ns() {
            used.push(ThreemfNamespace::BeamLattice);

            if self.uses_beamlattice_balls_ns() {
                used.push(ThreemfNamespace::BeamLatticeBalls);
            }
        }

        if self.uses_triangleset_ns() {
            used.push(ThreemfNamespace::CoreTriangleSet);
        }

        if self.uses_boolean_ns() {
            used.push(ThreemfNamespace::Boolean);
        }

        if self.uses_slice_ns() {
            used.push(ThreemfNamespace::Slice);
        }

        if self.uses_material_ns() {
            used.push(ThreemfNamespace::Material);
        }

        if self.uses_displacement_ns() {
            used.push(ThreemfNamespace::Displacement);
        }

        // A prefix listed in `requiredextensions` or `recommendedextensions` must be declared.
        for ns in self.listed_extensions() {
            if !used.contains(ns) {
                used.push(ns.clone());
            }
        }

        #[cfg(feature = "any")]
        for ns in self.used_extension_namespaces() {
            if !used.contains(&ns) {
                used.push(ns);
            }
        }

        used
    }

    /// Returns the 3MF namespaces known to this library that are used by the foreign content
    /// (`xs:any` / `xs:anyAttribute`) anywhere in the model, including nested foreign elements and
    /// foreign object shapes.
    ///
    /// Foreign content in another namespace declares that namespace itself when written, so only
    /// these namespaces have to be declared on `<model>`.
    #[cfg(feature = "any")]
    fn used_extension_namespaces(&self) -> Vec<ThreemfNamespace> {
        let mut collector = foreign_namespaces::Collector::default();
        collector.model(self);
        collector.into_namespaces()
    }

    fn uses_prod_ns(&self) -> bool {
        if self.build.uuid.is_some() {
            return true;
        }

        for item in &self.build.item {
            if item.path.is_some() || item.uuid.is_some() {
                return true;
            }
        }

        for obj in &self.resources.object {
            if obj.uuid.is_some() {
                return true;
            }

            if let Some(kind) = &obj.kind
                && let ObjectKind::Components(comps) = kind
            {
                for comp in &comps.component {
                    if comp.path.is_some() || comp.uuid.is_some() {
                        return true;
                    }
                }
            }
        }

        false
    }

    fn uses_beamlattice_ns(&self) -> bool {
        for obj in &self.resources.object {
            if let Some(kind) = &obj.kind {
                if let ObjectKind::Mesh(mesh) = kind
                    && mesh.beamlattice.is_some()
                {
                    return true;
                } else if let ObjectKind::DisplacementMesh(mesh) = kind
                    && mesh.beamlattice.is_some()
                {
                    return true;
                }
            }
        }

        false
    }

    fn uses_beamlattice_balls_ns(&self) -> bool {
        for obj in &self.resources.object {
            if let Some(kind) = &obj.kind {
                if let ObjectKind::Mesh(mesh) = kind
                    && let Some(beam_lattice) = &mesh.beamlattice
                    && (beam_lattice.balls.is_some()
                        || beam_lattice.ballmode.is_some()
                        || beam_lattice.ballradius.is_some())
                {
                    return true;
                } else if let ObjectKind::DisplacementMesh(mesh) = kind
                    && let Some(beam_lattice) = &mesh.beamlattice
                    && (beam_lattice.balls.is_some()
                        || beam_lattice.ballmode.is_some()
                        || beam_lattice.ballradius.is_some())
                {
                    return true;
                }
            }
        }

        false
    }

    fn uses_triangleset_ns(&self) -> bool {
        for obj in &self.resources.object {
            if let Some(kind) = &obj.kind {
                if let ObjectKind::Mesh(mesh) = kind
                    && mesh.trianglesets.is_some()
                {
                    return true;
                } else if let ObjectKind::DisplacementMesh(mesh) = kind
                    && mesh.trianglesets.is_some()
                {
                    return true;
                }
            }
        }

        false
    }

    fn uses_boolean_ns(&self) -> bool {
        for obj in &self.resources.object {
            if let Some(kind) = &obj.kind
                && let ObjectKind::BooleanShape(_) = kind
            {
                return true;
            }
        }

        false
    }

    fn uses_slice_ns(&self) -> bool {
        !self.resources.slicestack.is_empty()
            || self.resources.object.iter().any(|o| {
                o.slicestackid.is_some() || o.slicepath.is_some() || o.meshresolution.is_some()
            })
    }

    fn uses_material_ns(&self) -> bool {
        !self.resources.colorgroup.is_empty()
            || !self.resources.texture2dgroup.is_empty()
            || !self.resources.compositematerials.is_empty()
            || !self.resources.multiproperties.is_empty()
            || !self.resources.texture2d.is_empty()
    }

    fn uses_displacement_ns(&self) -> bool {
        !self.resources.displacement2d.is_empty()
            || !self.resources.normvectorgroup.is_empty()
            || !self.resources.disp2dgroup.is_empty()
            || self.resources.object.iter().any(|o| {
                if let Some(kind) = &o.kind
                    && let ObjectKind::DisplacementMesh(_) = kind
                {
                    true
                } else {
                    false
                }
            })
    }

    fn listed_extensions(&self) -> impl Iterator<Item = &ThreemfNamespace> {
        self.requiredextensions
            .0
            .iter()
            .chain(self.recommendedextensions.0.iter())
    }
}

/// Walk over all foreign content of a model, collecting the namespaces it uses.
#[cfg(feature = "any")]
mod foreign_namespaces {
    use std::collections::HashSet;

    use crate::{
        model::domain::{
            any::{AnyAttributes, AnyElement},
            any_extensions::{AnySlot, ItemTable},
            beamlattice::BeamLattice,
            build::Build,
            component::Components,
            displacement::DisplacementMesh,
            mesh::Mesh,
            metadata::{Metadata, MetadataGroup},
            object::{Object, ObjectKind},
            resources::Resources,
            slice::SliceStack,
            triangle_set::TriangleSets,
        },
        threemf_namespaces::ThreemfNamespace,
    };

    use super::Model;

    /// Namespace URIs seen in foreign content, borrowed from the model.
    #[derive(Default)]
    pub(super) struct Collector<'a> {
        uris: HashSet<&'a str>,
    }

    impl<'a> Collector<'a> {
        /// The collected namespaces that are 3MF namespaces known to this library.
        pub(super) fn into_namespaces(self) -> Vec<ThreemfNamespace> {
            let mut namespaces: Vec<_> = self
                .uris
                .into_iter()
                .filter_map(|uri| ThreemfNamespace::try_from_uri(uri, None))
                .collect();
            // Deterministic order for callers that compare lists.
            namespaces.sort_by(|a, b| a.uri().cmp(b.uri()));
            namespaces
        }

        fn attributes(&mut self, attributes: &'a AnyAttributes) {
            self.uris.extend(
                attributes
                    .iter()
                    .map(|a| a.ns())
                    .filter(|ns| !ns.is_empty()),
            );
        }

        fn element(&mut self, element: &'a AnyElement) {
            if !element.ns().is_empty() {
                self.uris.insert(element.ns());
            }
            self.uris.extend(
                element
                    .attributes()
                    .iter()
                    .map(|a| a.ns())
                    .filter(|ns| !ns.is_empty()),
            );
            for child in element.child_elements() {
                self.element(child);
            }
        }

        fn elements(&mut self, elements: &'a [AnyElement]) {
            for element in elements {
                self.element(element);
            }
        }

        fn slot(&mut self, slot: &'a impl AnySlot) {
            self.attributes(slot.slot_attributes());
            self.elements(slot.slot_elements());
        }

        fn table(&mut self, table: &'a impl ItemTable) {
            for (_, attributes, elements) in table.entry_parts() {
                self.attributes(attributes);
                self.elements(elements);
            }
        }

        pub(super) fn model(&mut self, model: &'a Model) {
            self.slot(&model.any_extensions);
            self.metadata(&model.metadata);
            self.resources(&model.resources);
            self.build(&model.build);
        }

        fn metadata(&mut self, metadata: &'a [Metadata]) {
            for entry in metadata {
                self.slot(&entry.any_extensions);
            }
        }

        fn metadata_group(&mut self, group: &'a Option<MetadataGroup>) {
            if let Some(group) = group {
                self.slot(&group.any_extensions);
                self.metadata(&group.metadata);
            }
        }

        fn resources(&mut self, resources: &'a Resources) {
            self.slot(&resources.any_extensions);
            for object in &resources.object {
                self.object(object);
            }
            for group in &resources.basematerials {
                self.slot(&group.any_extensions);
                for base in &group.base {
                    self.slot(&base.any_extensions);
                }
            }
            for stack in &resources.slicestack {
                self.slice_stack(stack);
            }
            for group in &resources.colorgroup {
                self.slot(&group.any_extensions);
            }
            for group in &resources.texture2dgroup {
                self.slot(&group.any_extensions);
                self.table(&group.tex2coord_any_extensions);
            }
            for group in &resources.compositematerials {
                self.slot(&group.any_extensions);
            }
            for group in &resources.multiproperties {
                self.slot(&group.any_extensions);
                self.table(&group.multi_any_extensions);
            }
            for texture in &resources.texture2d {
                self.slot(&texture.any_extensions);
            }
            for texture in &resources.displacement2d {
                self.slot(&texture.any_extensions);
            }
            for group in &resources.normvectorgroup {
                self.slot(&group.any_extensions);
                self.table(&group.normvector_any_extensions);
            }
            for group in &resources.disp2dgroup {
                self.slot(&group.any_extensions);
                self.table(&group.disp2dcoord_any_extensions);
            }
        }

        fn object(&mut self, object: &'a Object) {
            self.slot(&object.any_extensions);
            self.metadata_group(&object.metadatagroup);
            match &object.kind {
                Some(ObjectKind::Mesh(mesh)) => self.mesh(mesh),
                Some(ObjectKind::Components(components)) => self.components(components),
                Some(ObjectKind::BooleanShape(shape)) => {
                    self.slot(&shape.any_extensions);
                    for boolean in &shape.booleans {
                        self.slot(&boolean.any_extensions);
                    }
                }
                Some(ObjectKind::DisplacementMesh(mesh)) => self.displacement_mesh(mesh),
                Some(ObjectKind::Any(element)) => self.element(element),
                None => {}
            }
        }

        fn mesh(&mut self, mesh: &'a Mesh) {
            self.slot(&mesh.any_extensions);
            self.slot(&mesh.vertices.any_extensions);
            self.table(&mesh.vertices.vertex_any_extensions);
            self.slot(&mesh.triangles.any_extensions);
            self.table(&mesh.triangles.triangle_any_extensions);
            self.triangle_sets(&mesh.trianglesets);
            self.beam_lattice(&mesh.beamlattice);
        }

        fn displacement_mesh(&mut self, mesh: &'a DisplacementMesh) {
            self.slot(&mesh.any_extensions);
            self.slot(&mesh.vertices.any_extensions);
            self.slot(&mesh.triangles.any_extensions);
            self.triangle_sets(&mesh.trianglesets);
            self.beam_lattice(&mesh.beamlattice);
        }

        fn components(&mut self, components: &'a Components) {
            self.slot(&components.any_extensions);
            for component in &components.component {
                self.slot(&component.any_extensions);
            }
        }

        fn triangle_sets(&mut self, sets: &'a Option<TriangleSets>) {
            let Some(sets) = sets else { return };
            self.slot(&sets.any_extensions);
            for set in &sets.trianglesets {
                self.slot(&set.any_extensions);
                self.table(&set.triangle_ref_any_extensions);
                self.table(&set.triangle_refrange_any_extensions);
            }
        }

        fn beam_lattice(&mut self, lattice: &'a Option<BeamLattice>) {
            let Some(lattice) = lattice else { return };
            self.slot(&lattice.any_extensions);
            self.slot(&lattice.beams.any_extensions);
            self.table(&lattice.beams.beam_any_extensions);
            if let Some(balls) = &lattice.balls {
                self.slot(&balls.any_extensions);
                self.table(&balls.ball_any_extensions);
            }
            if let Some(beamsets) = &lattice.beamsets {
                self.slot(&beamsets.any_extensions);
                for set in &beamsets.beamset {
                    self.slot(&set.any_extensions);
                    self.table(&set.refs_any_extensions);
                    self.table(&set.ballref_any_extensions);
                }
            }
        }

        fn slice_stack(&mut self, stack: &'a SliceStack) {
            self.slot(&stack.any_extensions);
            for slice_ref in &stack.sliceref {
                self.slot(&slice_ref.any_extensions);
            }
            for slice in &stack.slice {
                self.slot(&slice.any_extensions);
                if let Some(vertices) = &slice.vertices {
                    self.table(&vertices.vertex_any_extensions);
                }
                for polygon in &slice.polygon {
                    self.table(&polygon.segment_any_extensions);
                }
            }
        }

        fn build(&mut self, build: &'a Build) {
            self.slot(&build.any_extensions);
            for item in &build.item {
                self.slot(&item.any_extensions);
                self.metadata_group(&item.metadatagroup);
            }
        }
    }
}

#[cfg(feature = "write")]
#[cfg(test)]
mod write_tests {
    use instant_xml::{ToXml, to_string};
    use pretty_assertions::assert_eq;

    use crate::{
        model::{
            Color, Double, OptionalResourceId, OptionalResourceIndex, PathResource,
            ResourceIdCollection, ResourceIndexCollection, UuidResource,
            domain::{
                beamlattice::{self},
                boolean,
                build::{Build, Item},
                displacement::Displacement2D,
                material::{
                    ColorElement, ColorGroup, Composite, CompositeMaterials, Filter, Multi,
                    MultiProperties, Tex2Coord, Texture2D, Texture2DGroup, TextureContentType,
                    TileStyle,
                },
                mesh::{Mesh, Triangles, Vertices},
                metadata::Metadata,
                model::ThreemfExtensions,
                object::{Object, ObjectKind, ObjectType},
                resources::Resources,
                slice::{self},
                triangle_set,
            },
        },
        threemf_namespaces::{CORE_NS, MATERIAL_NS, MATERIAL_PREFIX, ThreemfNamespace},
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
                any_extensions: Default::default(),
            },
            build: Build {
                uuid: None,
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
    fn test_used_namespaces_simple_model() {
        let model = Model {
            lang: None,
            unit: Some(Unit::Millimeter),
            requiredextensions: ThreemfExtensions::default(),
            recommendedextensions: ThreemfExtensions::default(),
            metadata: vec![],
            resources: Resources {
                object: vec![Object {
                    id: 1,
                    objecttype: Some(ObjectType::Model),
                    thumbnail: None,
                    partnumber: None,
                    name: None,
                    pid: OptionalResourceId::none(),
                    pindex: OptionalResourceIndex::none(),
                    uuid: None,
                    kind: Some(ObjectKind::Mesh(Mesh {
                        vertices: Vertices {
                            vertex: vec![],
                            any_extensions: Default::default(),
                            vertex_any_extensions: Default::default(),
                        },
                        triangles: Triangles {
                            triangle: vec![],
                            any_extensions: Default::default(),
                            triangle_any_extensions: Default::default(),
                        },
                        trianglesets: None,
                        beamlattice: None,
                        any_extensions: Default::default(),
                    })),
                    slicestackid: OptionalResourceId::none(),
                    slicepath: None,
                    meshresolution: None,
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
                any_extensions: Default::default(),
            },
            build: Build {
                uuid: None,
                item: vec![Item {
                    objectid: 1,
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

        let namespaces = model.used_namespaces();
        assert_eq!(namespaces, vec![ThreemfNamespace::Core]);
    }

    #[test]
    fn test_used_namespaces_with_prod() {
        let model = Model {
            lang: None,
            unit: Some(Unit::Millimeter),
            requiredextensions: ThreemfExtensions::default(),
            recommendedextensions: ThreemfExtensions::default(),
            metadata: vec![],
            resources: Resources {
                basematerials: vec![],
                slicestack: vec![],
                object: vec![Object {
                    id: 1,
                    objecttype: Some(ObjectType::Model),
                    thumbnail: None,
                    partnumber: None,
                    name: None,
                    pid: OptionalResourceId::none(),
                    pindex: OptionalResourceIndex::none(),
                    uuid: Some(UuidResource::from("test-uuid")),
                    kind: Some(ObjectKind::Mesh(Mesh {
                        vertices: Vertices {
                            vertex: vec![],
                            any_extensions: Default::default(),
                            vertex_any_extensions: Default::default(),
                        },
                        triangles: Triangles {
                            triangle: vec![],
                            any_extensions: Default::default(),
                            triangle_any_extensions: Default::default(),
                        },
                        trianglesets: None,
                        beamlattice: None,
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
                any_extensions: Default::default(),
            },
            build: Build {
                uuid: None,
                item: vec![Item {
                    objectid: 1,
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

        let namespaces = model.used_namespaces();
        assert_eq!(
            namespaces,
            vec![ThreemfNamespace::Core, ThreemfNamespace::Prod]
        );
    }

    #[test]
    fn test_used_namespaces_with_beamlattice() {
        let model = Model {
            lang: None,
            unit: Some(Unit::Millimeter),
            requiredextensions: ThreemfExtensions::default(),
            recommendedextensions: ThreemfExtensions::default(),
            metadata: vec![],
            resources: Resources {
                basematerials: vec![],
                slicestack: vec![],
                object: vec![Object {
                    id: 1,
                    objecttype: Some(ObjectType::Model),
                    thumbnail: None,
                    partnumber: None,
                    name: None,
                    pid: OptionalResourceId::none(),
                    pindex: OptionalResourceIndex::none(),
                    uuid: None,
                    kind: Some(ObjectKind::Mesh(Mesh {
                        vertices: Vertices {
                            vertex: vec![],
                            any_extensions: Default::default(),
                            vertex_any_extensions: Default::default(),
                        },
                        triangles: Triangles {
                            triangle: vec![],
                            any_extensions: Default::default(),
                            triangle_any_extensions: Default::default(),
                        },
                        trianglesets: None,
                        beamlattice: Some(beamlattice::BeamLattice {
                            minlength: 0.1,
                            radius: 0.05,
                            ballmode: None,
                            ballradius: None,
                            clippingmode: None,
                            clippingmesh: OptionalResourceId::none(),
                            representationmesh: OptionalResourceId::none(),
                            pid: OptionalResourceId::none(),
                            pindex: OptionalResourceIndex::none(),
                            cap: None,
                            beams: beamlattice::Beams {
                                beam: vec![],
                                any_extensions: Default::default(),
                                beam_any_extensions: Default::default(),
                            },
                            balls: None,
                            beamsets: None,
                            any_extensions: Default::default(),
                        }),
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
                any_extensions: Default::default(),
            },
            build: Build {
                uuid: None,
                item: vec![Item {
                    objectid: 1,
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

        let namespaces = model.used_namespaces();
        assert_eq!(
            namespaces,
            vec![ThreemfNamespace::Core, ThreemfNamespace::BeamLattice]
        );
    }

    #[test]
    fn test_used_namespaces_with_beamlattice_balls() {
        let model = Model {
            lang: None,
            unit: Some(Unit::Millimeter),
            requiredextensions: ThreemfExtensions::default(),
            recommendedextensions: ThreemfExtensions::default(),
            metadata: vec![],
            resources: Resources {
                basematerials: vec![],
                slicestack: vec![],
                object: vec![Object {
                    id: 1,
                    objecttype: Some(ObjectType::Model),
                    thumbnail: None,
                    partnumber: None,
                    name: None,
                    pid: OptionalResourceId::none(),
                    pindex: OptionalResourceIndex::none(),
                    uuid: None,
                    kind: Some(ObjectKind::Mesh(Mesh {
                        vertices: Vertices {
                            vertex: vec![],
                            any_extensions: Default::default(),
                            vertex_any_extensions: Default::default(),
                        },
                        triangles: Triangles {
                            triangle: vec![],
                            any_extensions: Default::default(),
                            triangle_any_extensions: Default::default(),
                        },
                        trianglesets: None,
                        beamlattice: Some(beamlattice::BeamLattice {
                            minlength: 0.1,
                            radius: 0.05,
                            ballmode: Some(beamlattice::BallMode::Mixed),
                            ballradius: Some(1.0),
                            clippingmode: None,
                            clippingmesh: OptionalResourceId::none(),
                            representationmesh: OptionalResourceId::none(),
                            pid: OptionalResourceId::none(),
                            pindex: OptionalResourceIndex::none(),
                            cap: None,
                            beams: beamlattice::Beams {
                                beam: vec![],
                                any_extensions: Default::default(),
                                beam_any_extensions: Default::default(),
                            },
                            balls: Some(beamlattice::Balls {
                                ball: vec![],
                                any_extensions: Default::default(),
                                ball_any_extensions: Default::default(),
                            }),
                            beamsets: None,
                            any_extensions: Default::default(),
                        }),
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
                any_extensions: Default::default(),
            },
            build: Build {
                uuid: None,
                item: vec![Item {
                    objectid: 1,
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

        let namespaces = model.used_namespaces();
        assert_eq!(
            namespaces,
            vec![
                ThreemfNamespace::Core,
                ThreemfNamespace::BeamLattice,
                ThreemfNamespace::BeamLatticeBalls
            ]
        );
    }

    #[test]
    fn test_used_namespaces_with_trianglesets() {
        let model = Model {
            lang: None,
            unit: Some(Unit::Millimeter),
            requiredextensions: ThreemfExtensions::default(),
            recommendedextensions: ThreemfExtensions::default(),
            metadata: vec![],
            resources: Resources {
                basematerials: vec![],
                slicestack: vec![],
                object: vec![Object {
                    id: 1,
                    objecttype: Some(ObjectType::Model),
                    thumbnail: None,
                    partnumber: None,
                    name: None,
                    pid: OptionalResourceId::none(),
                    pindex: OptionalResourceIndex::none(),
                    uuid: None,
                    kind: Some(ObjectKind::Mesh(Mesh {
                        vertices: Vertices {
                            vertex: vec![],
                            any_extensions: Default::default(),
                            vertex_any_extensions: Default::default(),
                        },
                        triangles: Triangles {
                            triangle: vec![],
                            any_extensions: Default::default(),
                            triangle_any_extensions: Default::default(),
                        },
                        trianglesets: Some(triangle_set::TriangleSets {
                            trianglesets: vec![],
                            any_extensions: Default::default(),
                        }),
                        beamlattice: None,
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
                any_extensions: Default::default(),
            },
            build: Build {
                uuid: None,
                item: vec![Item {
                    objectid: 1,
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

        let namespaces = model.used_namespaces();
        assert_eq!(
            namespaces,
            vec![ThreemfNamespace::Core, ThreemfNamespace::CoreTriangleSet]
        );
    }

    #[test]
    fn test_used_namespaces_with_boolean_object() {
        let model = Model {
            lang: None,
            unit: Some(Unit::Millimeter),
            requiredextensions: ThreemfExtensions::default(),
            recommendedextensions: ThreemfExtensions::default(),
            metadata: vec![],
            resources: Resources {
                object: vec![Object {
                    id: 1,
                    objecttype: Some(ObjectType::Model),
                    thumbnail: None,
                    partnumber: None,
                    name: None,
                    pid: OptionalResourceId::none(),
                    pindex: OptionalResourceIndex::none(),
                    uuid: None,
                    kind: Some(ObjectKind::BooleanShape(boolean::BooleanShape {
                        objectid: 1,
                        operation: boolean::BooleanOperation::Intersection,
                        transform: None,
                        path: None,
                        booleans: vec![],
                        any_extensions: Default::default(),
                    })),
                    slicestackid: OptionalResourceId::none(),
                    slicepath: None,
                    meshresolution: None,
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
                any_extensions: Default::default(),
            },
            build: Build {
                uuid: None,
                item: vec![Item {
                    objectid: 1,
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

        let namespaces = model.used_namespaces();
        assert_eq!(
            namespaces,
            vec![ThreemfNamespace::Core, ThreemfNamespace::Boolean]
        );
    }

    #[test]
    fn test_used_namespaces_with_slices() {
        let model = Model {
            lang: None,
            unit: Some(Unit::Millimeter),
            requiredextensions: ThreemfExtensions::default(),
            recommendedextensions: ThreemfExtensions::default(),
            metadata: vec![],
            resources: Resources {
                object: vec![],
                basematerials: vec![],
                slicestack: vec![slice::SliceStack {
                    id: 1,
                    zbottom: Some(0.0.into()),
                    sliceref: vec![],
                    slice: vec![slice::Slice {
                        ztop: 1.0.into(),
                        vertices: Some(slice::Vertices {
                            vertex: vec![],
                            vertex_any_extensions: Default::default(),
                        }),
                        polygon: vec![slice::Polygon {
                            startv: 0,
                            segment: vec![slice::Segment {
                                v2: 1,
                                p1: OptionalResourceIndex::none(),
                                p2: OptionalResourceIndex::none(),
                                pid: OptionalResourceId::none(),
                            }],
                            segment_any_extensions: Default::default(),
                        }],
                        any_extensions: Default::default(),
                    }],
                    any_extensions: Default::default(),
                }],
                colorgroup: Vec::new(),
                texture2dgroup: Vec::new(),
                compositematerials: Vec::new(),
                multiproperties: Vec::new(),
                texture2d: Vec::new(),
                displacement2d: Vec::new(),
                normvectorgroup: Vec::new(),
                disp2dgroup: Vec::new(),
                any_extensions: Default::default(),
            },
            build: Build {
                uuid: None,
                item: vec![],
                any_extensions: Default::default(),
            },
            any_extensions: Default::default(),
        };

        let namespaces = model.used_namespaces();
        assert_eq!(
            namespaces,
            vec![ThreemfNamespace::Core, ThreemfNamespace::Slice]
        );
    }

    #[test]
    fn test_used_namespaces_multiple_extensions() {
        let model = Model {
            lang: None,
            unit: Some(Unit::Millimeter),
            requiredextensions: ThreemfExtensions::default(),
            recommendedextensions: ThreemfExtensions::default(),
            metadata: vec![],
            resources: Resources {
                basematerials: vec![],
                slicestack: vec![],
                object: vec![
                    Object {
                        id: 1,
                        objecttype: Some(ObjectType::Model),
                        thumbnail: None,
                        partnumber: None,
                        name: None,
                        pid: OptionalResourceId::none(),
                        pindex: OptionalResourceIndex::none(),
                        uuid: Some(UuidResource::from("test-uuid")),
                        kind: Some(ObjectKind::Mesh(Mesh {
                            vertices: Vertices {
                                vertex: vec![],
                                any_extensions: Default::default(),
                                vertex_any_extensions: Default::default(),
                            },
                            triangles: Triangles {
                                triangle: vec![],
                                any_extensions: Default::default(),
                                triangle_any_extensions: Default::default(),
                            },
                            trianglesets: Some(triangle_set::TriangleSets {
                                trianglesets: vec![],
                                any_extensions: Default::default(),
                            }),
                            beamlattice: Some(beamlattice::BeamLattice {
                                minlength: 0.1,
                                radius: 0.05,
                                ballmode: Some(beamlattice::BallMode::None),
                                ballradius: None,
                                clippingmode: None,
                                clippingmesh: OptionalResourceId::none(),
                                representationmesh: OptionalResourceId::none(),
                                pid: OptionalResourceId::none(),
                                pindex: OptionalResourceIndex::none(),
                                cap: None,
                                beams: beamlattice::Beams {
                                    beam: vec![],
                                    any_extensions: Default::default(),
                                    beam_any_extensions: Default::default(),
                                },
                                balls: None,
                                beamsets: None,
                                any_extensions: Default::default(),
                            }),
                            any_extensions: Default::default(),
                        })),
                        slicestackid: OptionalResourceId::new(236),
                        slicepath: Some(PathResource::try_from("/2D/stack_model.model").unwrap()),
                        meshresolution: Some(slice::MeshResolution::LowRes),
                        any_extensions: Default::default(),
                        metadatagroup: Default::default(),
                    },
                    Object {
                        id: 2,
                        objecttype: None,
                        thumbnail: None,
                        partnumber: None,
                        name: None,
                        pid: OptionalResourceId::none(),
                        pindex: OptionalResourceIndex::none(),
                        uuid: Some(UuidResource::from("test-uuid-boolean")),
                        slicestackid: OptionalResourceId::none(),
                        slicepath: None,
                        meshresolution: None,
                        kind: Some(ObjectKind::BooleanShape(boolean::BooleanShape {
                            objectid: 2,
                            operation: boolean::BooleanOperation::Difference,
                            transform: None,
                            path: None,
                            booleans: vec![],
                            any_extensions: Default::default(),
                        })),
                        any_extensions: Default::default(),
                        metadatagroup: Default::default(),
                    },
                ],
                colorgroup: Vec::new(),
                texture2dgroup: Vec::new(),
                compositematerials: Vec::new(),
                multiproperties: Vec::new(),
                texture2d: Vec::new(),
                displacement2d: Vec::new(),
                normvectorgroup: Vec::new(),
                disp2dgroup: Vec::new(),
                any_extensions: Default::default(),
            },
            build: Build {
                uuid: None,
                item: vec![Item {
                    objectid: 1,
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

        let namespaces = model.used_namespaces();
        assert_eq!(
            namespaces,
            [
                ThreemfNamespace::Core,
                ThreemfNamespace::Prod,
                ThreemfNamespace::BeamLattice,
                ThreemfNamespace::BeamLatticeBalls,
                ThreemfNamespace::CoreTriangleSet,
                ThreemfNamespace::Boolean,
                ThreemfNamespace::Slice,
            ]
        );
    }

    #[test]
    fn test_used_namespaces_with_material() {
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
                texture2dgroup: vec![Texture2DGroup {
                    id: 2,
                    texid: 1,
                    tex2coord: vec![Tex2Coord {
                        u: 0.0.into(),
                        v: 0.0.into(),
                    }],
                    any_extensions: Default::default(),
                    tex2coord_any_extensions: Default::default(),
                }],
                compositematerials: vec![CompositeMaterials {
                    id: 3,
                    matid: 10,
                    matindices: ResourceIndexCollection::from(vec![0, 1]),
                    composite: vec![Composite {
                        values: vec![Double::new(1.0), Double::new(0.0)],
                    }],
                    any_extensions: Default::default(),
                }],
                multiproperties: vec![MultiProperties {
                    id: 4,
                    pids: ResourceIdCollection::from(vec![10, 20]),
                    blendmethods: Some("mix".into()),
                    multi: vec![Multi {
                        pindices: ResourceIndexCollection::from(vec![0, 0]),
                    }],
                    any_extensions: Default::default(),
                    multi_any_extensions: Default::default(),
                }],
                texture2d: vec![Texture2D {
                    id: 5,
                    path: PathResource::try_from("/3D/texture.png").unwrap(),
                    contenttype: TextureContentType::Png,
                    tilestyleu: Some(TileStyle::Wrap),
                    tilestylev: Some(TileStyle::Mirror),
                    filter: Some(Filter::Linear),
                    any_extensions: Default::default(),
                }],
                displacement2d: Vec::new(),
                normvectorgroup: Vec::new(),
                disp2dgroup: Vec::new(),
                any_extensions: Default::default(),
            },
            build: Build {
                uuid: None,
                item: vec![],
                any_extensions: Default::default(),
            },
            any_extensions: Default::default(),
        };

        let namespaces = model.used_namespaces();
        assert_eq!(
            namespaces,
            vec![ThreemfNamespace::Core, ThreemfNamespace::Material]
        );
    }

    #[test]
    fn test_used_namespaces_with_displacement() {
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
                colorgroup: vec![],
                texture2dgroup: vec![],
                compositematerials: vec![],
                multiproperties: vec![],
                texture2d: vec![],
                displacement2d: vec![Displacement2D {
                    id: 10,
                    path: PathResource::try_from("/3D/Textures/disp.png").unwrap(),
                    channel: None,
                    tilestyleu: None,
                    tilestylev: None,
                    filter: None,
                    any_extensions: Default::default(),
                }],
                normvectorgroup: vec![],
                disp2dgroup: vec![],
                any_extensions: Default::default(),
            },
            build: Build {
                uuid: None,
                item: vec![],
                any_extensions: Default::default(),
            },
            any_extensions: Default::default(),
        };

        let namespaces = model.used_namespaces();
        assert_eq!(
            namespaces,
            vec![ThreemfNamespace::Core, ThreemfNamespace::Displacement]
        );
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
                any_extensions: Default::default(),
            },
            build: Build {
                uuid: None,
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
                    any_extensions: Default::default(),
                },
                build: Build {
                    uuid: None,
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
                    any_extensions: Default::default(),
                },
                build: Build {
                    uuid: Some(UuidResource::from("someBuildUUID")),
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
                    any_extensions: Default::default(),
                },
                build: Build {
                    uuid: None,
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
