//! A fast path for the numerous lists of a model: the mesh `<vertices>` and `<triangles>`, the
//! slice `<vertices>` and `<polygon>`, the displacement `<vertices>`, `<triangles>`,
//! `<normvectorgroup>` and `<disp2dgroup>`, and the beam lattice `<beams>` and `<balls>` (see
//! [`SPECS`]).
//!
//! Before the model text goes to instant-xml, [`read_model`] looks for these lists and scans
//! their entries straight from the bytes. Each list it can read keeps its start tag, with its
//! attributes, in a copy of the text, gets a marker attribute ([`MARKER`]) holding the list's
//! index, and loses its entries; the list reader ([`xml_list!`](super::xml_list) or
//! [`xml_struct!`](super::xml_struct)) takes the entries back with [`take`].
//!
//! The scanner only accepts the plain form of the entries: elements with the list's prefix whose
//! attributes are known, appear once and hold a number in its plain form (see [`float`] and
//! [`uint`]), with nothing but whitespace between them. Anything else leaves the list to the
//! generic reader, so foreign content and invalid values are read, kept and reported exactly as
//! before.
//!
//! The result is the same as reading the original text, or the original text is read instead: if
//! the copy fails to parse, or a marked list was not taken by a list reader (because the element
//! was not the list it looked like, for example inside foreign content or with its prefix bound to
//! another namespace), the original text is read again.

// Only the package readers use the fast path; without them only `take` and `MARKER` are used.
#![cfg_attr(not(feature = "package-read"), allow(dead_code))]

use std::any::Any;
use std::cell::RefCell;

use memchr::{memchr, memmem};

use crate::model::domain::beamlattice::{Ball, Beam, CapMode};
use crate::model::domain::displacement;
use crate::model::domain::mesh;
use crate::model::domain::model::Model;
use crate::model::domain::skipped::{SkippedContent, record_skipped};
use crate::model::domain::slice;
use crate::model::domain::types::XmlValue;
use crate::threemf_namespaces::{
    BEAM_LATTICE_BALLS_NS, BEAM_LATTICE_NS, CORE_NS, DISPLACEMENT_NS, SLICE_NS,
};

/// The attribute that marks a list read by the fast path; its value is the list's index.
pub(crate) const MARKER: &str = "threemf2-fast-list";

/// The lists read by the fast path, by index; `None` once taken.
type Lists = Vec<Option<Box<dyn Any>>>;

thread_local! {
    /// The lists read by the fast path for the model being read.
    static LISTS: RefCell<Lists> = const { RefCell::new(Vec::new()) };
}

/// Takes the entries of the list marked with `index`, if the fast path read it as a list of `T`.
pub(crate) fn take<T: 'static>(index: &str) -> Option<Vec<T>> {
    let index: usize = index.parse().ok()?;
    LISTS.with_borrow_mut(|lists| {
        let slot = lists.get_mut(index)?;
        if !slot.as_ref()?.is::<Vec<T>>() {
            return None;
        }
        slot.take()?.downcast::<Vec<T>>().ok().map(|items| *items)
    })
}

/// Reads a model part, with the foreign content dropped while reading it.
pub(crate) fn read_model(text: &str) -> (Result<Model, instant_xml::Error>, SkippedContent) {
    if let Some((copy, lists)) = prepare(text) {
        /// Clears the lists, also when reading panics.
        struct Scope;
        impl Drop for Scope {
            fn drop(&mut self) {
                LISTS.with_borrow_mut(Vec::clear);
            }
        }

        let _scope = Scope;
        LISTS.with_borrow_mut(|stash| *stash = lists);
        let (model, skipped) = record_skipped(|| instant_xml::from_str::<Model>(&copy));
        let all_taken = LISTS.with_borrow(|lists| lists.iter().all(Option::is_none));
        if model.is_ok() && all_taken {
            return (model, skipped);
        }
    }
    record_skipped(|| instant_xml::from_str::<Model>(text))
}

/// Reads the content of a list with the given entry tag, or `None` to leave it to the generic reader.
type ReadList = fn(&[u8], &[u8]) -> Option<Box<dyn Any>>;

/// A list the fast path reads: its element, the element of its entries, and how to read them.
struct Spec {
    ns: &'static str,
    list: &'static str,
    entry: &'static str,
    read: ReadList,
}

/// The lists the fast path reads.
const SPECS: &[Spec] = &[
    Spec {
        ns: CORE_NS,
        list: "vertices",
        entry: "vertex",
        read: mesh_vertices,
    },
    Spec {
        ns: CORE_NS,
        list: "triangles",
        entry: "triangle",
        read: mesh_triangles,
    },
    Spec {
        ns: SLICE_NS,
        list: "vertices",
        entry: "vertex",
        read: slice_vertices,
    },
    Spec {
        ns: SLICE_NS,
        list: "polygon",
        entry: "segment",
        read: slice_segments,
    },
    Spec {
        ns: DISPLACEMENT_NS,
        list: "vertices",
        entry: "vertex",
        read: displacement_vertices,
    },
    Spec {
        ns: DISPLACEMENT_NS,
        list: "triangles",
        entry: "triangle",
        read: displacement_triangles,
    },
    Spec {
        ns: DISPLACEMENT_NS,
        list: "normvectorgroup",
        entry: "normvector",
        read: norm_vectors,
    },
    Spec {
        ns: DISPLACEMENT_NS,
        list: "disp2dgroup",
        entry: "disp2dcoord",
        read: disp2d_coords,
    },
    Spec {
        ns: BEAM_LATTICE_NS,
        list: "beams",
        entry: "beam",
        read: beams,
    },
    Spec {
        ns: BEAM_LATTICE_BALLS_NS,
        list: "balls",
        entry: "ball",
        read: balls,
    },
];

/// A list read by the fast path: the `>` of its start tag, its end tag, and its entries.
struct Found {
    start_end: usize,
    close: usize,
    items: Box<dyn Any>,
}

/// Reads the lists the fast path accepts and returns the text with them marked, or `None` if
/// there are none.
fn prepare(text: &str) -> Option<(String, Lists)> {
    let bytes = text.as_bytes();
    let mut found = Vec::new();
    let declarations = declarations(root_start_tag(text));
    for spec in SPECS {
        for prefix in prefixes_of(&declarations, spec.ns) {
            find_lists(bytes, prefix, spec, &mut found);
        }
    }
    if found.is_empty() {
        return None;
    }
    found.sort_by_key(|list| list.start_end);

    let mut copy = String::with_capacity(text.len() / 8 + found.len() * 32);
    let mut lists = Vec::with_capacity(found.len());
    let mut position = 0;
    for (index, list) in found.into_iter().enumerate() {
        // The start tag stays and gets the marker, the entries go, the end tag stays.
        copy.push_str(&text[position..list.start_end]);
        copy.push_str(&format!(" {MARKER}=\"{index}\">"));
        position = list.close;
        lists.push(Some(list.items));
    }
    copy.push_str(&text[position..]);
    Some((copy, lists))
}

/// The text up to the end of the start tag of the root element, where 3MF producers declare the
/// namespaces. A namespace declared further down only leaves its lists to the generic reader.
fn root_start_tag(text: &str) -> &str {
    let bytes = text.as_bytes();
    let mut position = 0;
    while let Some(at) = memchr(b'<', &bytes[position..]) {
        let start = position + at;
        let end = match bytes.get(start + 1) {
            // The XML declaration, a processing instruction, a comment or a DOCTYPE.
            Some(b'?' | b'!') => memchr(b'>', &bytes[start..]).map(|end| start + end),
            _ => {
                let mut name_end = start + 1;
                while name_end < bytes.len()
                    && !is_xml_space(bytes[name_end])
                    && !matches!(bytes[name_end], b'>' | b'/')
                {
                    name_end += 1;
                }
                start_tag_end(bytes, name_end)
                    .or_else(|| memchr(b'>', &bytes[start..]).map(|end| start + end))
            }
        };
        let Some(end) = end else {
            return text;
        };
        if !matches!(bytes.get(start + 1), Some(b'?' | b'!')) {
            return &text[..=end];
        }
        position = end + 1;
    }
    text
}

/// The namespace declarations in `text` as `(prefix, namespace)`, with `""` as the prefix of a
/// default namespace declaration, found in one pass.
fn declarations(text: &str) -> Vec<(&str, &str)> {
    let bytes = text.as_bytes();
    let mut declarations = Vec::new();
    for at in memmem::find_iter(bytes, b"xmlns") {
        // An attribute name starts after whitespace.
        if at == 0 || !is_xml_space(bytes[at - 1]) {
            continue;
        }
        let mut i = at + 5;
        let prefix = if bytes.get(i) == Some(&b':') {
            let start = i + 1;
            while i < bytes.len() && !is_xml_space(bytes[i]) && bytes[i] != b'=' {
                i += 1;
            }
            &text[start..i]
        } else {
            ""
        };
        i = skip_space(bytes, i);
        if bytes.get(i) != Some(&b'=') {
            continue;
        }
        let quote_at = skip_space(bytes, i + 1);
        let Some(&quote) = bytes.get(quote_at) else {
            continue;
        };
        if quote != b'"' && quote != b'\'' {
            continue;
        }
        let Some(length) = memchr(quote, &bytes[quote_at + 1..]) else {
            continue;
        };
        declarations.push((prefix, &text[quote_at + 1..quote_at + 1 + length]));
    }
    declarations
}

/// The prefixes `declarations` bind to `ns`.
fn prefixes_of<'a>(declarations: &[(&'a str, &str)], ns: &str) -> Vec<&'a str> {
    let mut prefixes = Vec::new();
    for (prefix, declared) in declarations {
        if *declared == ns && !prefixes.contains(prefix) {
            prefixes.push(*prefix);
        }
    }
    prefixes
}

/// Finds each list of `spec` written with `prefix` in `bytes` and keeps the lists it can read.
fn find_lists(bytes: &[u8], prefix: &str, spec: &Spec, found: &mut Vec<Found>) {
    let name = match prefix {
        "" => spec.list.to_owned(),
        prefix => format!("{prefix}:{}", spec.list),
    };
    let entry = match prefix {
        "" => spec.entry.to_owned(),
        prefix => format!("{prefix}:{}", spec.entry),
    };
    let (start_tag, end_tag) = (format!("<{name}"), format!("</{name}"));
    let start_finder = memmem::Finder::new(start_tag.as_bytes());
    let end_finder = memmem::Finder::new(end_tag.as_bytes());
    let mut position = 0;
    while let Some(at) = start_finder.find(&bytes[position..]) {
        let after_name = position + at + 1 + name.len();
        position = after_name;
        let Some(start_end) = start_tag_end(bytes, after_name) else {
            continue;
        };
        let content = start_end + 1;
        let Some(length) = end_finder.find(&bytes[content..]) else {
            return;
        };
        let close = content + length;
        let end_name = close + 2 + name.len();
        let end_gt = skip_space(bytes, end_name);
        if bytes.get(end_gt) != Some(&b'>') {
            continue;
        }
        if let Some(items) = (spec.read)(&bytes[content..close], entry.as_bytes()) {
            found.push(Found {
                start_end,
                close,
                items,
            });
        }
        position = end_gt + 1;
    }
}

/// The position of the `>` that ends the start tag whose name ends before `i`, if the tag has no
/// marker yet and is not empty (`/>`).
fn start_tag_end(bytes: &[u8], mut i: usize) -> Option<usize> {
    loop {
        let j = skip_space(bytes, i);
        match bytes.get(j)? {
            b'>' => return Some(j),
            b'/' => return None,
            _ => {}
        }
        // Attributes are separated from the name and from each other by whitespace.
        if j == i {
            return None;
        }
        let equals = j + memchr(b'=', &bytes[j..])?;
        if &bytes[j..equals] == MARKER.as_bytes() {
            return None;
        }
        let quote_at = skip_space(bytes, equals + 1);
        let quote = *bytes.get(quote_at)?;
        if quote != b'"' && quote != b'\'' {
            return None;
        }
        i = quote_at + 2 + memchr(quote, &bytes[quote_at + 1..])?;
    }
}

fn is_xml_space(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | b'\n' | b'\r')
}

fn skip_space(bytes: &[u8], mut i: usize) -> usize {
    while i < bytes.len() && is_xml_space(bytes[i]) {
        i += 1;
    }
    i
}

/// A number in the plain form `-?digits(.digits)?([eE][+-]?digits)?`, which `str::parse` (used by
/// instant-xml for `f64` attributes) and `lexical-core` read to the same value.
fn float(value: &[u8]) -> Option<f64> {
    let digits = |i: usize| {
        let mut j = i;
        while j < value.len() && value[j].is_ascii_digit() {
            j += 1;
        }
        (j > i).then_some(j)
    };
    let mut i = usize::from(value.first() == Some(&b'-'));
    i = digits(i)?;
    if value.get(i) == Some(&b'.') {
        i = digits(i + 1)?;
    }
    if matches!(value.get(i), Some(b'e' | b'E')) {
        i += 1;
        if matches!(value.get(i), Some(b'+' | b'-')) {
            i += 1;
        }
        i = digits(i)?;
    }
    if i != value.len() {
        return None;
    }
    lexical_core::parse(value).ok()
}

/// An unsigned integer in the plain form `digits`, which `str::parse` (used by instant-xml for
/// integer attributes) and `lexical-core` read to the same value.
fn uint(value: &[u8]) -> Option<u32> {
    if value.is_empty() || !value.iter().all(u8::is_ascii_digit) {
        return None;
    }
    lexical_core::parse(value).ok()
}

/// A required value, read with `XmlValue` as `fast_item!` reads it. A missing or invalid value
/// gives `None`, which leaves the list to the generic reader to report.
fn required<T: XmlValue>(value: Option<&[u8]>) -> Option<T> {
    T::from_xml_bytes(value?)
}

/// An optional value, read with `XmlValue` as `fast_item!` reads it: the type's default if
/// missing. An invalid value gives `None`, which leaves the list to the generic reader to report.
fn optional<T: XmlValue + Default>(value: Option<&[u8]>) -> Option<T> {
    value.map_or(Some(T::default()), T::from_xml_bytes)
}

/// Reads the entries `<tag a="1" …/>` or `<tag a="1" …></tag>` that make up `content`, with only
/// whitespace between them. `names` are the attributes an entry may have; `build` makes an entry
/// from their values. Returns `None` for anything else, or when `build` does.
fn entries<T: 'static, const N: usize>(
    content: &[u8],
    tag: &[u8],
    names: [&[u8]; N],
    build: impl Fn([Option<&[u8]>; N]) -> Option<T>,
) -> Option<Box<dyn Any>> {
    let b = content;
    let mut items = Vec::new();
    let mut i = 0;
    loop {
        i = skip_space(b, i);
        if i == b.len() {
            items.shrink_to_fit();
            return Some(Box::new(items));
        }
        if b[i] != b'<' || !b[i + 1..].starts_with(tag) {
            return None;
        }
        i += 1 + tag.len();
        let mut values: [Option<&[u8]>; N] = [None; N];
        loop {
            let j = skip_space(b, i);
            if b.get(j..j + 2) == Some(b"/>") {
                i = j + 2;
                break;
            }
            if b.get(j) == Some(&b'>') {
                // `<tag …></tag>`: only whitespace may come before the end tag.
                let k = skip_space(b, j + 1);
                if b.get(k..k + 2) != Some(b"</") || !b[k + 2..].starts_with(tag) {
                    return None;
                }
                let m = skip_space(b, k + 2 + tag.len());
                if b.get(m) != Some(&b'>') {
                    return None;
                }
                i = m + 1;
                break;
            }
            // Attributes are separated from the tag name and from each other by whitespace.
            if j == i {
                return None;
            }
            let equals = j + memchr(b'=', &b[j..])?;
            let field = names.iter().position(|name| *name == &b[j..equals])?;
            let quote_at = skip_space(b, equals + 1);
            let quote = *b.get(quote_at)?;
            if quote != b'"' && quote != b'\'' {
                return None;
            }
            let end = quote_at + 1 + memchr(quote, &b[quote_at + 1..])?;
            if values[field].replace(&b[quote_at + 1..end]).is_some() {
                return None;
            }
            i = end + 1;
        }
        items.push(build(values)?);
    }
}

// --- The entries, read as their readers would read them ---
//
// The `fast_item!` entries read their values with `XmlValue`, as `fast_item!` does. The `xml_item!`
// entries (beams, balls, `<disp2dcoord>`) read each value in the form its `FromXml` accepts. Anything
// missing or invalid leaves the list to the generic reader, which reports it.

fn mesh_vertices(content: &[u8], tag: &[u8]) -> Option<Box<dyn Any>> {
    entries(content, tag, [b"x", b"y", b"z"], |[x, y, z]| {
        Some(mesh::Vertex {
            x: required(x)?,
            y: required(y)?,
            z: required(z)?,
        })
    })
}

fn mesh_triangles(content: &[u8], tag: &[u8]) -> Option<Box<dyn Any>> {
    entries(
        content,
        tag,
        [b"v1", b"v2", b"v3", b"p1", b"p2", b"p3", b"pid"],
        |[v1, v2, v3, p1, p2, p3, pid]| {
            Some(mesh::Triangle {
                v1: required(v1)?,
                v2: required(v2)?,
                v3: required(v3)?,
                p1: optional(p1)?,
                p2: optional(p2)?,
                p3: optional(p3)?,
                pid: optional(pid)?,
            })
        },
    )
}

fn slice_vertices(content: &[u8], tag: &[u8]) -> Option<Box<dyn Any>> {
    entries(content, tag, [b"x", b"y"], |[x, y]| {
        Some(slice::Vertex {
            x: required(x)?,
            y: required(y)?,
        })
    })
}

fn slice_segments(content: &[u8], tag: &[u8]) -> Option<Box<dyn Any>> {
    entries(
        content,
        tag,
        [b"v2", b"p1", b"p2", b"pid"],
        |[v2, p1, p2, pid]| {
            Some(slice::Segment {
                v2: required(v2)?,
                p1: optional(p1)?,
                p2: optional(p2)?,
                pid: optional(pid)?,
            })
        },
    )
}

fn displacement_vertices(content: &[u8], tag: &[u8]) -> Option<Box<dyn Any>> {
    entries(content, tag, [b"x", b"y", b"z"], |[x, y, z]| {
        Some(displacement::Vertex {
            x: required(x)?,
            y: required(y)?,
            z: required(z)?,
        })
    })
}

fn displacement_triangles(content: &[u8], tag: &[u8]) -> Option<Box<dyn Any>> {
    entries(
        content,
        tag,
        [
            b"v1", b"v2", b"v3", b"d1", b"d2", b"d3", b"did", b"p1", b"p2", b"p3", b"pid",
        ],
        |[v1, v2, v3, d1, d2, d3, did, p1, p2, p3, pid]| {
            Some(displacement::Triangle {
                v1: required(v1)?,
                v2: required(v2)?,
                v3: required(v3)?,
                d1: optional(d1)?,
                d2: optional(d2)?,
                d3: optional(d3)?,
                did: optional(did)?,
                p1: optional(p1)?,
                p2: optional(p2)?,
                p3: optional(p3)?,
                pid: optional(pid)?,
            })
        },
    )
}

fn norm_vectors(content: &[u8], tag: &[u8]) -> Option<Box<dyn Any>> {
    entries(content, tag, [b"x", b"y", b"z"], |[x, y, z]| {
        Some(displacement::NormVector {
            x: required(x)?,
            y: required(y)?,
            z: required(z)?,
        })
    })
}

fn disp2d_coords(content: &[u8], tag: &[u8]) -> Option<Box<dyn Any>> {
    entries(content, tag, [b"u", b"v", b"n", b"f"], |[u, v, n, f]| {
        Some(displacement::Disp2DCoord {
            u: required(u)?,
            v: required(v)?,
            n: uint(n?)?,
            f: optional(f)?,
        })
    })
}

fn beams(content: &[u8], tag: &[u8]) -> Option<Box<dyn Any>> {
    let cap = |value: Option<&[u8]>| -> Option<Option<CapMode>> {
        match value {
            None => Some(None),
            Some(b"hemisphere") => Some(Some(CapMode::Hemisphere)),
            Some(b"sphere") => Some(Some(CapMode::Sphere)),
            Some(b"butt") => Some(Some(CapMode::Butt)),
            Some(_) => None,
        }
    };
    let radius = |value: Option<&[u8]>| -> Option<Option<f64>> {
        match value {
            None => Some(None),
            Some(value) => float(value).map(Some),
        }
    };
    entries(
        content,
        tag,
        [
            b"v1", b"v2", b"r1", b"r2", b"p1", b"p2", b"pid", b"cap1", b"cap2",
        ],
        |[v1, v2, r1, r2, p1, p2, pid, cap1, cap2]| {
            Some(Beam {
                v1: uint(v1?)?,
                v2: uint(v2?)?,
                r1: radius(r1)?,
                r2: radius(r2)?,
                p1: optional(p1)?,
                p2: optional(p2)?,
                pid: optional(pid)?,
                cap1: cap(cap1)?,
                cap2: cap(cap2)?,
            })
        },
    )
}

fn balls(content: &[u8], tag: &[u8]) -> Option<Box<dyn Any>> {
    entries(
        content,
        tag,
        [b"vindex", b"r", b"p", b"pid"],
        |[vindex, r, p, pid]| {
            Some(Ball {
                vindex: uint(vindex?)?,
                r: match r {
                    None => None,
                    Some(r) => Some(float(r)?),
                },
                p: optional(p)?,
                pid: optional(pid)?,
            })
        },
    )
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;
    use crate::model::{OptionalResourceId, OptionalResourceIndex};

    fn read<T: 'static>(read: ReadList, tag: &str, content: &str) -> Option<Vec<T>> {
        read(content.as_bytes(), tag.as_bytes()).map(|items| *items.downcast::<Vec<T>>().unwrap())
    }

    fn vertices(content: &str) -> Option<Vec<mesh::Vertex>> {
        read(mesh_vertices, "vertex", content)
    }

    #[test]
    fn reads_plain_entries() {
        assert_eq!(
            vertices(
                "\n  <vertex x=\"1\" y='2.5' z=\"-3e1\"/>\r\n\t<vertex z=\"1\" x=\"2\" y=\"3\"></vertex>\n"
            ),
            Some(vec![
                mesh::Vertex::new(1.0, 2.5, -30.0),
                mesh::Vertex::new(2.0, 3.0, 1.0)
            ])
        );
        assert_eq!(vertices(""), Some(vec![]));
        assert_eq!(
            read(
                mesh_triangles,
                "triangle",
                "<triangle v1=\"0\" v2=\"1\" v3=\"2\" p1=\"3\" pid=\"4\" />"
            ),
            Some(vec![mesh::Triangle {
                v1: 0,
                v2: 1,
                v3: 2,
                p1: OptionalResourceIndex::new(3),
                p2: OptionalResourceIndex::none(),
                p3: OptionalResourceIndex::none(),
                pid: OptionalResourceId::new(4),
            }])
        );
    }

    #[test]
    fn reads_prefixed_entries() {
        assert_eq!(
            read::<slice::Segment>(
                slice_segments,
                "s:segment",
                "<s:segment v2=\"1\"></s:segment>"
            ),
            Some(vec![slice::Segment {
                v2: 1,
                p1: OptionalResourceIndex::none(),
                p2: OptionalResourceIndex::none(),
                pid: OptionalResourceId::none(),
            }])
        );
        assert_eq!(
            read::<slice::Segment>(slice_segments, "s:segment", "<segment v2=\"1\"/>"),
            None
        );
    }

    #[test]
    fn reads_values_with_surrounding_whitespace() {
        assert_eq!(
            vertices("<vertex x=\" 1\" y=\"2 \" z=\"\t3\n\"/>"),
            Some(vec![mesh::Vertex::new(1.0, 2.0, 3.0)])
        );
    }

    #[test]
    fn missing_or_invalid_values_leave_the_list() {
        assert_eq!(vertices("<vertex x=\"1\" y=\"2\"/>"), None);
        for content in [
            "<triangle v1=\"0\" v2=\"1\"/>",
            "<triangle v1=\"0\" v2=\"1\" v3=\"2\" pid=\"0\"/>",
            "<triangle v1=\"0\" v2=\"1\" v3=\"2\" p1=\"3000000000\"/>",
            "<triangle v1=\"0\" v2=\"1\" v3=\"2\" p1=\"x\"/>",
        ] {
            assert_eq!(
                read::<mesh::Triangle>(mesh_triangles, "triangle", content),
                None,
                "{content}"
            );
        }
    }

    #[test]
    fn strict_entries_need_their_values() {
        let beam = "<beam v1=\"1\" v2=\"2\" r1=\"0.5\" cap1=\"butt\" pid=\"3\"/>";
        let read_beams = |content: &str| read::<Beam>(beams, "beam", content);
        assert_eq!(
            read_beams(beam).map(|beams| beams[0].cap1.clone()),
            Some(Some(CapMode::Butt))
        );
        for content in [
            "<beam v1=\"1\"/>",
            "<beam v1=\"1\" v2=\"2\" cap1=\"Butt\"/>",
            "<beam v1=\"1\" v2=\"2\" pid=\"0\"/>",
            "<beam v1=\"1\" v2=\"2\" pid=\"2147483648\"/>",
            "<beam v1=\"+1\" v2=\"2\"/>",
            "<beam v1=\"1\" v2=\"2\" r1=\"+1\"/>",
            "<beam v1=\"1\" v2=\"2\" r1=\"1.\"/>",
            "<beam v1=\"1\" v2=\"2\" r1=\".5\"/>",
            "<beam v1=\"1\" v2=\"2\" r1=\"1e\"/>",
            "<beam v1=\"1\" v2=\"2\" r1=\"inf\"/>",
        ] {
            assert_eq!(read_beams(content), None, "{content}");
        }
    }

    #[test]
    fn leaves_other_forms_to_the_generic_reader() {
        for content in [
            "<vertex x=\"1\" y=\"2\" z=\"3\" foo=\"1\"/>",
            "<vertex x=\"1\" y=\"0\" p:z=\"2\"/>",
            "<m:vertex x=\"1\" y=\"0\" z=\"0\"/>",
            "<vertex x=\"1\" x=\"2\" y=\"0\" z=\"0\"/>",
            "<vertex x=\"\" y=\"0\" z=\"0\"/>",
            "<vertex x=\"a\" y=\"0\" z=\"0\"/>",
            "<vertex x=\"&#49;\" y=\"0\" z=\"0\"/>",
            "<vertex x = \"1\" y=\"0\" z=\"0\"/>",
            "<vertex x=1 y=\"0\" z=\"0\"/>",
            "<vertexx x=\"1\" y=\"0\" z=\"0\"/>",
            "<vertex x=\"1\"y=\"2\" z=\"0\"/>",
            "<vertex x=\"1\" y=\"0\" z=\"0\">text</vertex>",
            "<vertex x=\"1\" y=\"0\" z=\"0\"></vertexx>",
            "<!-- comment --><vertex x=\"1\" y=\"0\" z=\"0\"/>",
            "text<vertex x=\"1\" y=\"0\" z=\"0\"/>",
            "<vertex x=\"1\" y=\"0\" z=\"0\"/>\u{c}",
            "<vertex x=\"1\" y=\"0\" z=\"0\"",
        ] {
            assert_eq!(vertices(content), None, "{content}");
        }
    }

    #[test]
    fn finds_the_root_start_tag() {
        let text = "<?xml version=\"1.0\"?><!-- a > b --><model a=\"x > y\" xmlns=\"n\"><resources/></model>";
        assert_eq!(
            root_start_tag(text),
            "<?xml version=\"1.0\"?><!-- a > b --><model a=\"x > y\" xmlns=\"n\">"
        );
    }

    #[test]
    fn finds_the_prefixes_of_a_namespace() {
        let text = format!(
            "<model xmlns=\"{CORE_NS}\" xmlns:s=\"{SLICE_NS}\"><x xmlns:t = '{SLICE_NS}'/></model>"
        );
        assert_eq!(prefixes_of(&declarations(&text), CORE_NS), vec![""]);
        assert_eq!(prefixes_of(&declarations(&text), SLICE_NS), vec!["s", "t"]);
        assert_eq!(
            prefixes_of(&declarations(&text), DISPLACEMENT_NS),
            Vec::<&str>::new()
        );
    }

    #[test]
    fn marks_the_lists_it_reads() {
        let text = format!(
            "<model xmlns=\"{CORE_NS}\" xmlns:s=\"{SLICE_NS}\"><mesh><vertices><vertex x=\"1\" y=\"0\" z=\"0\"/></vertices>\
            <triangles><triangle v1=\"0\" foo=\"1\"/></triangles></mesh>\
            <s:polygon startv=\"2\"><s:segment v2=\"1\"/></s:polygon><s:polygon/>\
            <mesh><vertices></vertices><triangles><triangle v1=\"0\" v2=\"1\" v3=\"2\"/></triangles></mesh></model>"
        );
        let (copy, lists) = prepare(&text).unwrap();
        assert_eq!(
            copy,
            format!(
                "<model xmlns=\"{CORE_NS}\" xmlns:s=\"{SLICE_NS}\"><mesh><vertices {MARKER}=\"0\"></vertices>\
                <triangles><triangle v1=\"0\" foo=\"1\"/></triangles></mesh>\
                <s:polygon startv=\"2\" {MARKER}=\"1\"></s:polygon><s:polygon/>\
                <mesh><vertices {MARKER}=\"2\"></vertices><triangles {MARKER}=\"3\"></triangles></mesh></model>"
            )
        );
        assert_eq!(lists.len(), 4);
        assert_eq!(prepare("<model/>").map(|(copy, _)| copy), None);
    }
}
