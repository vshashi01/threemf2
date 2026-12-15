//! Spike: reads a core 3MF model with quick-xml instead of instant-xml, to measure what a
//! quick-xml reader costs and where it differs. Not for use: it covers only core models (objects
//! with meshes or components, the build, metadata and color groups) and returns
//! [QuickError::Unsupported] for any other element of a 3MF namespace. Foreign attributes and
//! elements are dropped, as instant-xml does without the `any` feature.

use std::borrow::Cow;

use quick_xml::NsReader;
use quick_xml::events::attributes::Attribute;
use quick_xml::events::{BytesStart, Event};
use quick_xml::name::{Namespace, PrefixDeclaration, ResolveResult};

use crate::model::domain::build::{Build, Item};
use crate::model::domain::component::{Component, Components};
use crate::model::domain::material::{ColorElement, ColorGroup};
use crate::model::domain::mesh::{Mesh, Triangle, Triangles, Vertex, Vertices};
use crate::model::domain::metadata::Metadata;
use crate::model::domain::model::{Model, ThreemfExtensions, Unit};
use crate::model::domain::object::{Object, ObjectKind, ObjectType};
use crate::model::domain::resources::Resources;
use crate::model::domain::transform::Transform;
use crate::model::domain::types::{
    Color, Double, OptionalResourceId, OptionalResourceIndex, PathResource, StrResource,
    UuidResource, XmlValue,
};
use crate::threemf_namespaces::{
    BEAM_LATTICE_BALLS_NS, BEAM_LATTICE_NS, BOOLEAN_NS, CORE_NS, CORE_TRIANGLESET_NS,
    DISPLACEMENT_NS, MATERIAL_NS, PROD_NS, SLICE_NS, TOOLPATH_NS, ThreemfNamespace, XML_NS,
};

/// Why the spike reader failed.
#[derive(Debug, thiserror::Error)]
pub enum QuickError {
    /// quick-xml or the document structure failed.
    #[error("xml: {0}")]
    Xml(String),
    /// Content the spike does not read.
    #[error("not supported by the spike: {0}")]
    Unsupported(String),
    /// An invalid value.
    #[error("invalid value for {0}: {1:?}")]
    Invalid(&'static str, String),
    /// A missing required value or element.
    #[error("missing {0}")]
    Missing(&'static str),
}

impl From<quick_xml::Error> for QuickError {
    fn from(error: quick_xml::Error) -> Self {
        Self::Xml(error.to_string())
    }
}

impl From<quick_xml::events::attributes::AttrError> for QuickError {
    fn from(error: quick_xml::events::attributes::AttrError) -> Self {
        Self::Xml(error.to_string())
    }
}

type Result<T> = std::result::Result<T, QuickError>;
type Reader<'x> = NsReader<&'x [u8]>;

/// The 3MF namespaces instant-xml reads elements of; the spike reports what it does not cover.
const KNOWN: [&str; 10] = [
    CORE_NS,
    PROD_NS,
    MATERIAL_NS,
    SLICE_NS,
    BEAM_LATTICE_NS,
    BEAM_LATTICE_BALLS_NS,
    DISPLACEMENT_NS,
    BOOLEAN_NS,
    CORE_TRIANGLESET_NS,
    TOOLPATH_NS,
];

/// Reads `text` as a model.
pub fn read_model(text: &str) -> Result<Model> {
    let mut reader = NsReader::from_str(text);
    loop {
        let (ns, event) = reader.read_resolved_event()?;
        let ns = ns_str(ns).map(str::to_owned);
        match event {
            Event::Empty(_) => return Err(QuickError::Missing("resources")),
            Event::Start(start) => {
                if ns.as_deref() != Some(CORE_NS) || start.local_name().as_ref() != "model" {
                    return Err(QuickError::Xml("the root is not a core <model>".into()));
                }
                let start = start.into_owned();
                return read_model_element(&mut reader, &start);
            }
            Event::Eof => return Err(QuickError::Xml("no root element".into())),
            Event::DocType(_) => return Err(QuickError::Unsupported("DOCTYPE".into())),
            _ => {}
        }
    }
}

fn ns_str(result: ResolveResult<'_>) -> Option<&str> {
    match result {
        ResolveResult::Bound(Namespace(ns)) => Some(ns),
        _ => None,
    }
}

/// The namespace of `attr`: `None` for an unprefixed attribute.
fn attribute_ns<'r>(reader: &'r Reader<'_>, attr: &Attribute<'_>) -> Option<&'r str> {
    attr.key.prefix()?;
    let (result, _) = reader.resolver().resolve_attribute(attr.key);
    ns_str(result)
}

/// The value of `attr` with its entities decoded, borrowed when it has none.
fn text<'a>(attr: &'a Attribute<'a>, field: &'static str) -> Result<Cow<'a, str>> {
    if memchr::memchr(b'&', attr.value.as_bytes()).is_none() {
        return Ok(Cow::Borrowed(attr.value.as_ref()));
    }
    #[allow(deprecated)]
    let value = attr
        .unescape_value()
        .map_err(|error| QuickError::Invalid(field, error.to_string()))?;
    Ok(Cow::Owned(value.into_owned()))
}

/// A value read with [XmlValue], as `fast_item!` reads it.
fn value<T: XmlValue>(attr: &Attribute<'_>, field: &'static str) -> Result<T> {
    let parsed = if memchr::memchr(b'&', attr.value.as_bytes()).is_none() {
        T::from_xml_bytes(attr.value.as_bytes())
    } else {
        T::from_xml_bytes(text(attr, field)?.as_bytes())
    };
    parsed.ok_or_else(|| QuickError::Invalid(field, attr.value.to_string()))
}

/// The child elements of the element just opened, until its end tag.
enum Child {
    Start(Option<String>, BytesStart<'static>),
    Empty(Option<String>, BytesStart<'static>),
    End,
}

fn next_child(reader: &mut Reader<'_>) -> Result<Child> {
    loop {
        let (ns, event) = reader.read_resolved_event()?;
        let ns = ns_str(ns).map(str::to_owned);
        return Ok(match event {
            Event::Start(start) => Child::Start(ns, start.into_owned()),
            Event::Empty(start) => Child::Empty(ns, start.into_owned()),
            Event::End(_) => Child::End,
            Event::Eof => return Err(QuickError::Xml("unexpected end of document".into())),
            _ => continue,
        });
    }
}

/// Skips a child the spike drops (foreign content) or reports one it does not cover.
fn other_child(
    reader: &mut Reader<'_>,
    ns: Option<&str>,
    start: &BytesStart<'_>,
    empty: bool,
) -> Result<()> {
    if ns.is_some_and(|ns| KNOWN.contains(&ns)) {
        return Err(QuickError::Unsupported(format!(
            "<{}> in {}",
            start.local_name().as_ref(),
            ns.unwrap_or_default()
        )));
    }
    if !empty {
        reader.read_to_end(start.name())?;
    }
    Ok(())
}

fn required<T>(value: Option<T>, field: &'static str) -> Result<T> {
    value.ok_or(QuickError::Missing(field))
}

fn read_model_element(reader: &mut Reader<'_>, start: &BytesStart<'_>) -> Result<Model> {
    let mut unit = None;
    let mut lang = None;
    let mut requiredextensions = ThreemfExtensions::default();
    let mut recommendedextensions = ThreemfExtensions::default();
    for attr in start.attributes() {
        let attr = attr?;
        match (attribute_ns(reader, &attr), attr.key.local_name().as_ref()) {
            (None, "unit") => unit = Some(unit_value(&text(&attr, "unit")?)?),
            (Some(XML_NS), "lang") => lang = Some(StrResource::from(text(&attr, "lang")?.as_ref())),
            (None, "requiredextensions") => {
                requiredextensions = extensions(reader, &text(&attr, "requiredextensions")?)
            }
            (None, "recommendedextensions") => {
                recommendedextensions = extensions(reader, &text(&attr, "recommendedextensions")?)
            }
            _ => {}
        }
    }

    let mut metadata = Vec::new();
    let mut resources = None;
    let mut build = None;
    loop {
        let (ns, start, empty) = match next_child(reader)? {
            Child::Start(ns, start) => (ns, start, false),
            Child::Empty(ns, start) => (ns, start, true),
            Child::End => break,
        };
        match (ns.as_deref(), start.local_name().as_ref()) {
            (Some(CORE_NS), "metadata") => metadata.push(read_metadata(reader, &start, empty)?),
            (Some(CORE_NS), "resources") => resources = Some(read_resources(reader, empty)?),
            (Some(CORE_NS), "build") => build = Some(read_build(reader, &start, empty)?),
            _ => other_child(reader, ns.as_deref(), &start, empty)?,
        }
    }

    Ok(Model {
        unit,
        lang,
        requiredextensions,
        recommendedextensions,
        metadata,
        resources: required(resources, "resources")?,
        build: required(build, "build")?,
        any_extensions: Default::default(),
    })
}

fn unit_value(value: &str) -> Result<Unit> {
    Ok(match value {
        "micron" => Unit::Micron,
        "millimeter" => Unit::Millimeter,
        "centimeter" => Unit::Centimeter,
        "inch" => Unit::Inch,
        "foot" => Unit::Foot,
        "meter" => Unit::Meter,
        _ => return Err(QuickError::Invalid("unit", value.into())),
    })
}

/// The extensions of `requiredextensions` or `recommendedextensions`, as instant-xml reads them.
fn extensions(reader: &Reader<'_>, value: &str) -> ThreemfExtensions {
    let mut found = Vec::new();
    for prefix in value.split_whitespace() {
        if let Some(uri) = namespace_of_prefix(reader, prefix)
            && let Some(ns) = ThreemfNamespace::try_from_uri(&uri, Some(prefix))
        {
            found.push(ns);
        }
    }
    ThreemfExtensions(found)
}

fn namespace_of_prefix(reader: &Reader<'_>, prefix: &str) -> Option<String> {
    reader
        .resolver()
        .bindings()
        .filter_map(|(declaration, Namespace(ns))| match declaration {
            PrefixDeclaration::Named(name) if name == prefix => Some(ns.to_owned()),
            _ => None,
        })
        .last()
}

fn read_metadata(reader: &mut Reader<'_>, start: &BytesStart<'_>, empty: bool) -> Result<Metadata> {
    let mut name = None;
    for attr in start.attributes() {
        let attr = attr?;
        match (attribute_ns(reader, &attr), attr.key.local_name().as_ref()) {
            (None, "name") => name = Some(StrResource::from(text(&attr, "name")?.as_ref())),
            (None, "preserve") => return Err(QuickError::Unsupported("metadata preserve".into())),
            _ => {}
        }
    }
    let name: StrResource = required(name, "name")?;
    let namespace = name
        .split_once(':')
        .and_then(|(prefix, _)| namespace_of_prefix(reader, prefix))
        .map(|uri| StrResource::from(uri.as_str()));

    let mut value: Option<String> = None;
    if !empty {
        loop {
            match reader.read_event()? {
                Event::Text(text) => {
                    let text = text.into_inner();
                    value.get_or_insert_with(String::new).push_str(&text);
                }
                Event::GeneralRef(_) | Event::CData(_) => {
                    return Err(QuickError::Unsupported("metadata entity or CDATA".into()));
                }
                Event::Start(child) => {
                    let child = child.into_owned();
                    reader.read_to_end(child.name())?;
                }
                Event::End(_) => break,
                Event::Eof => return Err(QuickError::Xml("unexpected end of document".into())),
                _ => {}
            }
        }
    }

    Ok(Metadata {
        name,
        namespace,
        preserve: None,
        value: value.map(|value| StrResource::from(value.as_str())),
        any_extensions: Default::default(),
    })
}

fn read_resources(reader: &mut Reader<'_>, empty: bool) -> Result<Resources> {
    let mut object = Vec::new();
    let mut colorgroup = Vec::new();
    if !empty {
        loop {
            let (ns, start, empty) = match next_child(reader)? {
                Child::Start(ns, start) => (ns, start, false),
                Child::Empty(ns, start) => (ns, start, true),
                Child::End => break,
            };
            match (ns.as_deref(), start.local_name().as_ref()) {
                (Some(CORE_NS), "object") => object.push(read_object(reader, &start, empty)?),
                (Some(MATERIAL_NS), "colorgroup") => {
                    colorgroup.push(read_colorgroup(reader, &start, empty)?)
                }
                _ => other_child(reader, ns.as_deref(), &start, empty)?,
            }
        }
    }
    Ok(Resources {
        object,
        basematerials: Vec::new(),
        slicestack: Vec::new(),
        colorgroup,
        texture2dgroup: Vec::new(),
        compositematerials: Vec::new(),
        multiproperties: Vec::new(),
        texture2d: Vec::new(),
        displacement2d: Vec::new(),
        normvectorgroup: Vec::new(),
        disp2dgroup: Vec::new(),
        toolpathresource: Vec::new(),
        any_extensions: Default::default(),
    })
}

fn read_colorgroup(
    reader: &mut Reader<'_>,
    start: &BytesStart<'_>,
    empty: bool,
) -> Result<ColorGroup> {
    let mut id = None;
    for attr in start.attributes() {
        let attr = attr?;
        if attribute_ns(reader, &attr).is_none() && attr.key.local_name().as_ref() == "id" {
            id = Some(value::<u32>(&attr, "id")?);
        }
    }
    let mut color = Vec::new();
    if !empty {
        loop {
            let (ns, start, empty) = match next_child(reader)? {
                Child::Start(ns, start) => (ns, start, false),
                Child::Empty(ns, start) => (ns, start, true),
                Child::End => break,
            };
            if ns.as_deref() == Some(MATERIAL_NS) && start.local_name().as_ref() == "color" {
                let mut value = None;
                for attr in start.attributes() {
                    let attr = attr?;
                    if attribute_ns(reader, &attr).is_none()
                        && attr.key.local_name().as_ref() == "color"
                    {
                        let hex = text(&attr, "color")?;
                        value = Some(
                            Color::from_hex(&hex)
                                .ok_or_else(|| QuickError::Invalid("color", hex.into_owned()))?,
                        );
                    }
                }
                color.push(ColorElement {
                    color: required(value, "color")?,
                });
                if !empty {
                    reader.read_to_end(start.name())?;
                }
            } else {
                other_child(reader, ns.as_deref(), &start, empty)?;
            }
        }
    }
    Ok(ColorGroup {
        id: required(id, "id")?,
        color,
        any_extensions: Default::default(),
    })
}

fn object_type(value: &str) -> Result<ObjectType> {
    Ok(match value {
        "model" => ObjectType::Model,
        "support" => ObjectType::Support,
        "solidsupport" => ObjectType::SolidSupport,
        "surface" => ObjectType::Surface,
        "other" => ObjectType::Other,
        _ => return Err(QuickError::Invalid("type", value.into())),
    })
}

fn read_object(reader: &mut Reader<'_>, start: &BytesStart<'_>, empty: bool) -> Result<Object> {
    let mut id = None;
    let mut objecttype = None;
    let mut partnumber = None;
    let mut name = None;
    let mut pid = OptionalResourceId::none();
    let mut pindex = OptionalResourceIndex::none();
    let mut uuid = None;
    for attr in start.attributes() {
        let attr = attr?;
        match (attribute_ns(reader, &attr), attr.key.local_name().as_ref()) {
            (None, "id") => id = Some(value::<u32>(&attr, "id")?),
            (None, "type") => objecttype = Some(object_type(&text(&attr, "type")?)?),
            (None, "partnumber") => {
                partnumber = Some(StrResource::from(text(&attr, "partnumber")?.as_ref()))
            }
            (None, "name") => name = Some(StrResource::from(text(&attr, "name")?.as_ref())),
            (None, "pid") => pid = value(&attr, "pid")?,
            (None, "pindex") => pindex = value(&attr, "pindex")?,
            (Some(PROD_NS), "UUID") => uuid = Some(UuidResource::from(text(&attr, "UUID")?.trim())),
            (None, "thumbnail") | (Some(SLICE_NS), _) => {
                return Err(QuickError::Unsupported("object thumbnail or slice".into()));
            }
            _ => {}
        }
    }

    let mut kind = None;
    if !empty {
        loop {
            let (ns, start, empty) = match next_child(reader)? {
                Child::Start(ns, start) => (ns, start, false),
                Child::Empty(ns, start) => (ns, start, true),
                Child::End => break,
            };
            match (ns.as_deref(), start.local_name().as_ref()) {
                (Some(CORE_NS), "mesh") => {
                    kind = Some(ObjectKind::Mesh(read_mesh(reader, empty)?));
                }
                (Some(CORE_NS), "components") => {
                    kind = Some(ObjectKind::Components(read_components(reader, empty)?));
                }
                _ => other_child(reader, ns.as_deref(), &start, empty)?,
            }
        }
    }

    Ok(Object {
        id: required(id, "id")?,
        objecttype,
        thumbnail: None,
        partnumber,
        name,
        pid,
        pindex,
        uuid,
        slicestackid: OptionalResourceId::none(),
        slicepath: None,
        meshresolution: None,
        metadatagroup: None,
        kind,
        any_extensions: Default::default(),
    })
}

fn read_mesh(reader: &mut Reader<'_>, empty: bool) -> Result<Mesh> {
    let mut vertices = None;
    let mut triangles = None;
    if !empty {
        loop {
            let (ns, start, empty) = match next_child(reader)? {
                Child::Start(ns, start) => (ns, start, false),
                Child::Empty(ns, start) => (ns, start, true),
                Child::End => break,
            };
            match (ns.as_deref(), start.local_name().as_ref()) {
                (Some(CORE_NS), "vertices") => {
                    vertices = Some(read_vertices(reader, &start, empty)?)
                }
                (Some(CORE_NS), "triangles") => {
                    triangles = Some(read_triangles(reader, &start, empty)?)
                }
                _ => other_child(reader, ns.as_deref(), &start, empty)?,
            }
        }
    }
    Ok(Mesh {
        vertices: required(vertices, "vertices")?,
        triangles: required(triangles, "triangles")?,
        trianglesets: None,
        beamlattice: None,
        any_extensions: Default::default(),
    })
}

/// Reads the entries of a list, calling `entry` with each `<tag>` start tag in the core namespace.
/// Entries are read without copying their start tags.
fn read_entries<T>(
    reader: &mut Reader<'_>,
    list: &BytesStart<'_>,
    empty: bool,
    tag: &str,
    mut entry: impl FnMut(&Reader<'_>, &BytesStart<'_>) -> Result<T>,
) -> Result<Vec<T>> {
    let mut entries = Vec::new();
    if empty {
        return Ok(entries);
    }
    if FAST.get() {
        return read_entries_fast(reader, list, tag, entries, entry);
    }
    loop {
        let (ns, event) = reader.read_resolved_event()?;
        let core = matches!(ns, ResolveResult::Bound(Namespace(ns)) if ns == CORE_NS);
        match event {
            Event::Empty(start) if core && start.local_name().as_ref() == tag => {
                entries.push(entry(reader, &start)?);
            }
            Event::Start(start) if core && start.local_name().as_ref() == tag => {
                let start = start.into_owned();
                entries.push(entry(reader, &start)?);
                reader.read_to_end(start.name())?;
            }
            Event::Start(start) => {
                let ns = ns_str(ns).map(str::to_owned);
                let start = start.into_owned();
                other_child(reader, ns.as_deref(), &start, false)?;
            }
            Event::Empty(start) => {
                let ns = ns_str(ns).map(str::to_owned);
                let start = start.into_owned();
                other_child(reader, ns.as_deref(), &start, true)?;
            }
            Event::End(_) => return Ok(entries),
            Event::Eof => return Err(QuickError::Xml("unexpected end of document".into())),
            _ => {}
        }
    }
}

fn read_vertices(reader: &mut Reader<'_>, list: &BytesStart<'_>, empty: bool) -> Result<Vertices> {
    let vertex = read_entries(reader, list, empty, "vertex", |reader, start| {
        let (mut x, mut y, mut z) = (None, None, None);
        for attr in attributes(start) {
            let attr = attr?;
            if attr.key.prefix().is_some() {
                let _ = attribute_ns(reader, &attr);
                continue;
            }
            match attr.key.local_name().as_ref() {
                "x" => x = Some(value::<Double>(&attr, "x")?),
                "y" => y = Some(value::<Double>(&attr, "y")?),
                "z" => z = Some(value::<Double>(&attr, "z")?),
                _ => {}
            }
        }
        Ok(Vertex {
            x: required(x, "x")?,
            y: required(y, "y")?,
            z: required(z, "z")?,
        })
    })?;
    Ok(Vertices {
        vertex,
        any_extensions: Default::default(),
        vertex_any_extensions: Default::default(),
    })
}

fn read_triangles(
    reader: &mut Reader<'_>,
    list: &BytesStart<'_>,
    empty: bool,
) -> Result<Triangles> {
    let triangle = read_entries(reader, list, empty, "triangle", |reader, start| {
        let (mut v1, mut v2, mut v3) = (None, None, None);
        let mut p = [OptionalResourceIndex::none(); 3];
        let mut pid = OptionalResourceId::none();
        for attr in attributes(start) {
            let attr = attr?;
            if attr.key.prefix().is_some() {
                let _ = attribute_ns(reader, &attr);
                continue;
            }
            match attr.key.local_name().as_ref() {
                "v1" => v1 = Some(value::<u32>(&attr, "v1")?),
                "v2" => v2 = Some(value::<u32>(&attr, "v2")?),
                "v3" => v3 = Some(value::<u32>(&attr, "v3")?),
                "p1" => p[0] = value(&attr, "p1")?,
                "p2" => p[1] = value(&attr, "p2")?,
                "p3" => p[2] = value(&attr, "p3")?,
                "pid" => pid = value(&attr, "pid")?,
                _ => {}
            }
        }
        Ok(Triangle {
            v1: required(v1, "v1")?,
            v2: required(v2, "v2")?,
            v3: required(v3, "v3")?,
            p1: p[0],
            p2: p[1],
            p3: p[2],
            pid,
        })
    })?;
    Ok(Triangles {
        triangle,
        any_extensions: Default::default(),
        triangle_any_extensions: Default::default(),
    })
}

fn read_components(reader: &mut Reader<'_>, empty: bool) -> Result<Components> {
    let mut component = Vec::new();
    if !empty {
        loop {
            let (ns, start, empty) = match next_child(reader)? {
                Child::Start(ns, start) => (ns, start, false),
                Child::Empty(ns, start) => (ns, start, true),
                Child::End => break,
            };
            if ns.as_deref() == Some(CORE_NS) && start.local_name().as_ref() == "component" {
                let reference = read_reference(reader, &start)?;
                component.push(Component {
                    objectid: reference.objectid,
                    transform: reference.transform,
                    path: reference.path,
                    uuid: reference.uuid,
                    any_extensions: Default::default(),
                });
                if !empty {
                    reader.read_to_end(start.name())?;
                }
            } else {
                other_child(reader, ns.as_deref(), &start, empty)?;
            }
        }
    }
    Ok(Components {
        component,
        any_extensions: Default::default(),
    })
}

/// The attributes `<item>` and `<component>` share.
struct Reference {
    objectid: u32,
    transform: Option<Transform>,
    partnumber: Option<StrResource>,
    path: Option<PathResource>,
    uuid: Option<UuidResource>,
}

fn read_reference(reader: &Reader<'_>, start: &BytesStart<'_>) -> Result<Reference> {
    let mut objectid = None;
    let mut transform = None;
    let mut partnumber = None;
    let mut path = None;
    let mut uuid = None;
    for attr in start.attributes() {
        let attr = attr?;
        match (attribute_ns(reader, &attr), attr.key.local_name().as_ref()) {
            (None, "objectid") => objectid = Some(value::<u32>(&attr, "objectid")?),
            (None, "transform") => {
                let value = text(&attr, "transform")?;
                transform = Some(
                    value
                        .parse::<Transform>()
                        .map_err(|_| QuickError::Invalid("transform", value.into_owned()))?,
                );
            }
            (None, "partnumber") => {
                partnumber = Some(StrResource::from(text(&attr, "partnumber")?.as_ref()))
            }
            (Some(PROD_NS), "path") => {
                let value = text(&attr, "path")?;
                if value.trim().is_empty() {
                    return Err(QuickError::Missing("path"));
                }
                path = Some(
                    PathResource::try_from(value.as_ref())
                        .map_err(|_| QuickError::Invalid("path", value.into_owned()))?,
                );
            }
            (Some(PROD_NS), "UUID") => uuid = Some(UuidResource::from(text(&attr, "UUID")?.trim())),
            _ => {}
        }
    }
    Ok(Reference {
        objectid: required(objectid, "objectid")?,
        transform,
        partnumber,
        path,
        uuid,
    })
}

fn read_build(reader: &mut Reader<'_>, start: &BytesStart<'_>, empty: bool) -> Result<Build> {
    let mut uuid = None;
    for attr in start.attributes() {
        let attr = attr?;
        match (attribute_ns(reader, &attr), attr.key.local_name().as_ref()) {
            (Some(PROD_NS), "UUID") => uuid = Some(UuidResource::from(text(&attr, "UUID")?.trim())),
            (Some(TOOLPATH_NS), _) => {
                return Err(QuickError::Unsupported("build toolpathid".into()));
            }
            _ => {}
        }
    }
    let mut item = Vec::new();
    if !empty {
        loop {
            let (ns, start, empty) = match next_child(reader)? {
                Child::Start(ns, start) => (ns, start, false),
                Child::Empty(ns, start) => (ns, start, true),
                Child::End => break,
            };
            if ns.as_deref() == Some(CORE_NS) && start.local_name().as_ref() == "item" {
                let reference = read_reference(reader, &start)?;
                if !empty {
                    // An item's children (its metadata group) are not covered.
                    match next_child(reader)? {
                        Child::End => {}
                        _ => return Err(QuickError::Unsupported("item children".into())),
                    }
                }
                item.push(Item {
                    objectid: reference.objectid,
                    transform: reference.transform,
                    partnumber: reference.partnumber,
                    path: reference.path,
                    uuid: reference.uuid,
                    metadatagroup: None,
                    any_extensions: Default::default(),
                });
            } else {
                other_child(reader, ns.as_deref(), &start, empty)?;
            }
        }
    }
    Ok(Build {
        uuid,
        toolpathid: OptionalResourceId::none(),
        item,
        any_extensions: Default::default(),
    })
}

thread_local! {
    /// Spike switch: read list entries without resolving namespaces or checking duplicate
    /// attributes, matching them by the list's own prefix as the byte scanner does.
    static FAST: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Reads `text` like [read_model], with the faster list reading of [FAST].
pub fn read_model_fast(text: &str) -> Result<Model> {
    FAST.set(true);
    let result = read_model(text);
    FAST.set(false);
    result
}

fn attributes<'a>(start: &'a BytesStart<'_>) -> quick_xml::events::attributes::Attributes<'a> {
    let mut attributes = start.attributes();
    attributes.with_checks(!FAST.get());
    attributes
}

fn read_entries_fast<T>(
    reader: &mut Reader<'_>,
    list: &BytesStart<'_>,
    tag: &str,
    mut entries: Vec<T>,
    mut entry: impl FnMut(&Reader<'_>, &BytesStart<'_>) -> Result<T>,
) -> Result<Vec<T>> {
    let qname = match list.name().prefix() {
        Some(prefix) => format!("{}:{tag}", prefix.as_ref()),
        None => tag.to_owned(),
    };
    loop {
        match reader.read_event()? {
            Event::Empty(start) if start.name().as_ref() == qname => {
                entries.push(entry(reader, &start)?);
            }
            Event::Start(start) if start.name().as_ref() == qname => {
                let start = start.into_owned();
                entries.push(entry(reader, &start)?);
                reader.read_to_end(start.name())?;
            }
            Event::Start(start) | Event::Empty(start) => {
                return Err(QuickError::Unsupported(format!(
                    "<{}> in a list (fast mode)",
                    start.name().as_ref()
                )));
            }
            Event::End(_) => return Ok(entries),
            Event::Eof => return Err(QuickError::Xml("unexpected end of document".into())),
            _ => {}
        }
    }
}
