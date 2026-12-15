//! The namespaces of the document being written: which ones `<model>` declares, and how the
//! nested elements and foreign content written below it reuse those declarations.
//!
//! - [`Model::used_namespaces`] lists the namespaces `<model>` declares: core, the 3MF extensions
//!   the model uses (one `uses_*` check each), the extensions listed in `requiredextensions` /
//!   `recommendedextensions`, and, with the `any` feature, the known 3MF namespaces used by
//!   foreign content (found by the `ForeignContent` walk in `any::namespaces`).
//! - `declare_unknown_namespaces` declares the namespaces of unknown listed extensions and of
//!   prefixed metadata names (`vendor:Name`), which the static namespace context of [`Model`]
//!   cannot know.
//!
//! # Document scopes
//!
//! Each element is written by its own `ToXml` call; the calls only share the serializer, and the
//! serializer only holds `&'static` prefixes. While `<model>` is being written, two thread-local
//! scopes carry what it declared down to the nested elements:
//!
//! - [`DocumentScope`]: marks that a document is being written. `<model>` declares the namespaces
//!   it uses, and [`prefix_context`] leaves the `prefixes` of the elements below it undeclared:
//!   the used namespaces are already in scope and the others are not needed.
//! - [`DocumentPrefixes`] (`any` feature): the unknown extensions declared on `<model>`, so that
//!   foreign content in their namespaces reuses the prefix instead of declaring it again.
//!
//! Both are entered by the root element only (`document_root` of
//! `xml_struct!`) and restored when their guards are dropped.

use crate::{
    model::domain::{model::Model, object::ObjectKind},
    threemf_namespaces::ThreemfNamespace,
};

// --- Namespaces declared on <model> ---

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

        if self.uses_toolpath_ns() {
            used.push(ThreemfNamespace::Toolpath);
        }

        // A prefix listed in `requiredextensions` or `recommendedextensions` must be declared.
        for ns in self.listed_extensions() {
            if !used.contains(ns) {
                used.push(ns.clone());
            }
        }

        // A metadata name with the prefix of a known extension, such as `p:Name` in the
        // production namespace. Other prefixes are declared by `declare_unknown_namespaces`.
        for (prefix, uri) in self.metadata_declarations() {
            if let Some(known) = ThreemfNamespace::try_from_uri(uri, None)
                && known.prefix() == Some(prefix)
                && !used.contains(&known)
            {
                used.push(known);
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
        use crate::model::domain::any::namespaces::{ForeignContent, NamespaceCollector};

        let mut collector = NamespaceCollector::default();
        self.collect_namespaces(&mut collector);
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

    fn uses_toolpath_ns(&self) -> bool {
        !self.resources.toolpathresource.is_empty() || self.build.toolpathid.is_some()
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
            .get()
            .iter()
            .chain(self.recommendedextensions.get())
    }

    /// The `(prefix, namespace)` pairs of the prefixed metadata names in the model, the
    /// metadata groups of objects and build items included. The core specification requires
    /// them to be declared on `<model>`.
    fn metadata_declarations(&self) -> impl Iterator<Item = (&str, &str)> {
        let groups = self
            .resources
            .object
            .iter()
            .filter_map(|object| object.metadatagroup.as_ref())
            .chain(
                self.build
                    .item
                    .iter()
                    .filter_map(|item| item.metadatagroup.as_ref()),
            )
            .flat_map(|group| &group.metadata);
        self.metadata
            .iter()
            .chain(groups)
            .filter_map(|metadata| metadata.declaration())
    }
}

/// Declares on `<model>` the namespaces the static namespace context of [`Model`] cannot know:
/// those of unknown extensions listed in `requiredextensions` and `recommendedextensions`, and
/// those of prefixed metadata names.
///
/// Returns an error if a metadata name's prefix is bound to another namespace by a listed
/// extension, another metadata name or a 3MF extension known to this library, since one prefix
/// cannot be declared twice on the same element.
#[cfg(feature = "write")]
pub(crate) fn declare_unknown_namespaces<W: std::fmt::Write + ?Sized>(
    model: &Model,
    serializer: &mut instant_xml::Serializer<W>,
) -> Result<Vec<(String, String)>, instant_xml::Error> {
    use crate::threemf_namespaces::KNOWN_EXTENSIONS;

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

    for (prefix, uri) in model.metadata_declarations() {
        // Already bound: by an earlier declaration here, or by `<model>`'s own context for a
        // known extension (see `Model::used_namespaces`).
        let bound = declared
            .iter()
            .find(|(p, _)| p == prefix)
            .map(|(_, u)| u.as_str())
            .or_else(|| {
                KNOWN_EXTENSIONS
                    .iter()
                    .find(|known| known.prefix() == Some(prefix))
                    .map(ThreemfNamespace::uri)
            });
        match bound {
            Some(bound) if bound == uri => {}
            Some(bound) => {
                return Err(instant_xml::Error::Other(format!(
                    r#"metadata prefix "{prefix}" is bound to "{uri}", but also to "{bound}""#
                )));
            }
            None => {
                serializer.write_attr(&format!("xmlns:{prefix}"), "", uri)?;
                declared.push((prefix.to_owned(), uri.to_owned()));
            }
        }
    }
    Ok(declared)
}

// --- Document scopes ---

/// Builds the start tag context of an element with default namespace `ns` that declares
/// `prefixes`. Blank entries are skipped by the serializer.
///
/// - The root element of a document passes the namespaces it uses as `document`, and declares
///   only those.
/// - Inside a document, an element declares nothing: the namespaces the document uses are already
///   in scope, and the others are not needed.
/// - Written on its own, an element declares all of its `prefixes`.
#[cfg(feature = "write")]
pub(crate) fn prefix_context<const N: usize>(
    ns: &'static str,
    force_prefix: bool,
    prefixes: [(&'static str, &'static str); N],
    document: Option<&[ThreemfNamespace]>,
) -> instant_xml::ser::Context<N> {
    let inside_document = DocumentScope::is_inside();
    let mut context = instant_xml::ser::Context::<N>::default();
    context.default_ns = ns;
    context.force_prefix = force_prefix;
    context.prefixes = prefixes.map(|(prefix, ns)| {
        let declare = match document {
            Some(used) => used.iter().any(|u| u.uri() == ns),
            None => !inside_document,
        };
        match declare {
            true => instant_xml::ser::Prefix { prefix, ns },
            false => instant_xml::ser::Prefix::default(),
        }
    });
    context
}

#[cfg(feature = "write")]
thread_local! {
    static INSIDE_DOCUMENT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Marks that a document (model) is being written.
///
/// Nested elements are written by separate `ToXml` calls that only share the serializer, and the
/// serializer cannot tell an element below `<model>` from one written on its own. The root
/// element enters this scope for the duration of its write, so that the elements below it leave
/// their `prefixes` undeclared (see [`prefix_context`]).
#[cfg(feature = "write")]
pub(crate) struct DocumentScope {
    previous: bool,
}

#[cfg(feature = "write")]
impl DocumentScope {
    /// Marks a document as being written until the returned guard is dropped.
    pub(crate) fn enter() -> Self {
        let previous = INSIDE_DOCUMENT.with(|d| d.replace(true));
        Self { previous }
    }

    /// Returns `true` if a document is being written.
    pub(crate) fn is_inside() -> bool {
        INSIDE_DOCUMENT.with(|d| d.get())
    }
}

#[cfg(feature = "write")]
impl Drop for DocumentScope {
    fn drop(&mut self) {
        INSIDE_DOCUMENT.with(|d| d.set(self.previous));
    }
}

#[cfg(all(feature = "any", feature = "write"))]
thread_local! {
    static DOCUMENT_PREFIXES: std::cell::RefCell<Vec<(String, String)>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// `(prefix, namespace)` pairs declared on the root element of the document being written,
/// such as the unknown extensions declared on `<model>`.
///
/// Nested elements are written by separate `ToXml` calls that only share the serializer, and
/// the serializer cannot hold prefixes that are not `'static`. These declarations are kept
/// here for the duration of the root element's write so that foreign content anywhere in the
/// document reuses them instead of declaring the namespace again.
#[cfg(all(feature = "any", feature = "write"))]
pub(crate) struct DocumentPrefixes {
    previous: Vec<(String, String)>,
}

#[cfg(all(feature = "any", feature = "write"))]
impl DocumentPrefixes {
    /// Makes `declared` visible to foreign content until the returned guard is dropped.
    pub(crate) fn enter(declared: &[(String, String)]) -> Self {
        let previous = DOCUMENT_PREFIXES.with(|p| p.replace(declared.to_vec()));
        Self { previous }
    }

    pub(crate) fn prefix_for(ns: &str) -> Option<String> {
        DOCUMENT_PREFIXES.with(|p| {
            p.borrow()
                .iter()
                .find(|(_, uri)| uri == ns)
                .map(|(prefix, _)| prefix.clone())
        })
    }

    pub(crate) fn is_declared(prefix: &str) -> bool {
        DOCUMENT_PREFIXES.with(|p| p.borrow().iter().any(|(q, _)| q == prefix))
    }
}

#[cfg(all(feature = "any", feature = "write"))]
impl Drop for DocumentPrefixes {
    fn drop(&mut self) {
        let previous = std::mem::take(&mut self.previous);
        DOCUMENT_PREFIXES.with(|p| *p.borrow_mut() = previous);
    }
}

#[cfg(test)]
mod tests {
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
                model::{Model, ThreemfExtensions, Unit},
                object::{Object, ObjectKind, ObjectType},
                resources::Resources,
                slice::{self},
                triangle_set,
            },
        },
        threemf_namespaces::ThreemfNamespace,
    };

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
                toolpathresource: Default::default(),
                any_extensions: Default::default(),
            },
            build: Build {
                uuid: None,
                toolpathid: Default::default(),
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
                toolpathresource: Default::default(),
                any_extensions: Default::default(),
            },
            build: Build {
                uuid: None,
                toolpathid: Default::default(),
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
                            minlength: Double::new(0.1),
                            radius: Double::new(0.05),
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
                toolpathresource: Default::default(),
                any_extensions: Default::default(),
            },
            build: Build {
                uuid: None,
                toolpathid: Default::default(),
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
                            minlength: Double::new(0.1),
                            radius: Double::new(0.05),
                            ballmode: Some(beamlattice::BallMode::Mixed),
                            ballradius: Some(Double::new(1.0)),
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
                toolpathresource: Default::default(),
                any_extensions: Default::default(),
            },
            build: Build {
                uuid: None,
                toolpathid: Default::default(),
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
                toolpathresource: Default::default(),
                any_extensions: Default::default(),
            },
            build: Build {
                uuid: None,
                toolpathid: Default::default(),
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
                toolpathresource: Default::default(),
                any_extensions: Default::default(),
            },
            build: Build {
                uuid: None,
                toolpathid: Default::default(),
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
                                minlength: Double::new(0.1),
                                radius: Double::new(0.05),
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
                toolpathresource: Default::default(),
                any_extensions: Default::default(),
            },
            build: Build {
                uuid: None,
                toolpathid: Default::default(),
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

        let namespaces = model.used_namespaces();
        assert_eq!(
            namespaces,
            vec![ThreemfNamespace::Core, ThreemfNamespace::Displacement]
        );
    }
}
