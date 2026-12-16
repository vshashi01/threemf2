//! A fast path for the numerous lists of a model: the mesh `<vertices>` and `<triangles>`, the
//! slice `<vertices>` and `<polygon>`, the displacement `<vertices>`, `<triangles>`,
//! `<normvectorgroup>` and `<disp2dgroup>`, the beam lattice `<beams>` and `<balls>`, and the
//! entries of a toolpath layer `<segment>` (see [`SPECS`]).
//!
//! Before the text of a model or layer part goes to instant-xml, [`read`] looks for these lists and scans
//! their entries straight from the bytes. Each list it can read keeps its start tag, with its
//! attributes, in a copy of the text, gets a marker attribute ([`MARKER`]) holding the read's
//! generation and the list's index, and loses its entries; the list reader
//! ([`xml_list!`](super::xml_list) or [`xml_struct!`](super::xml_struct)) takes the entries back
//! with [`take`].
//!
//! The scanned lists wait in a thread-local table, one entry per read in progress, keyed by a
//! generation that is never reused on the thread. A read nested in another, or a marker left from
//! a read that is over, can never take another read's lists, and a read's lists are dropped when
//! it ends, also when it panics.
//!
//! The scanner only accepts the plain form of the entries: elements with the list's prefix whose
//! attributes are known and appear once, with nothing but whitespace between them. Their values
//! are read with `XmlValue` (see [`required`] and [`optional`]), as `fast_item!` reads them.
//! `<disp2dcoord>` is still read by `xml_item!`, so the scanner accepts its `n` only as plain
//! digits ([`uint`]).
//!
//! Anything else leaves the list to the generic reader, so foreign content and invalid values are
//! read, kept and reported exactly as before.
//!
//! The result is the same as reading the original text, or the original text is read instead: if
//! the copy fails to parse, or a marked list was not taken by a list reader (because the element
//! was not the list it looked like, for example inside foreign content or with its prefix bound to
//! another namespace), the original text is read again.
//!
//! A part whose text already holds the marker name is read by the generic reader alone, so that a
//! marker written in the file can never take the entries of another list.
//!
//! The fast path is compiled in with the `experimental-fast-read` feature; without it, the
//! stand-in module in [`xml`](super) reads with instant-xml alone.

use std::any::Any;
use std::cell::{Cell, RefCell};

use memchr::{memchr, memchr2, memmem};

use crate::model::domain::beamlattice::{Ball, Beam};
use crate::model::domain::displacement;
use crate::model::domain::mesh;
use crate::model::domain::model::Model;
use crate::model::domain::skipped::{SkippedContent, record_skipped};
use crate::model::domain::slice;
use crate::model::domain::toolpath_layer::{Hatch, Point, Point3d, Point6d};
use crate::model::domain::types::XmlValue;
use crate::threemf_namespaces::{
    BEAM_LATTICE_BALLS_NS, BEAM_LATTICE_NS, CORE_NS, DISPLACEMENT_NS, SLICE_NS, TOOLPATH_NS,
};

/// Whether the fast path is compiled in.
pub(crate) const ENABLED: bool = true;

/// The attribute that marks a list read by the fast path; its value is `<generation>:<index>`, the
/// read the list belongs to and its index in that read.
pub(crate) const MARKER: &str = "threemf2-fast-list";

/// The lists read by the fast path, by index; `None` once taken.
type Lists = Vec<Option<Box<dyn Any>>>;

thread_local! {
    /// The generation of the next read on this thread.
    static NEXT_GENERATION: Cell<u64> = const { Cell::new(0) };
    /// The lists of each read in progress on this thread, by generation. A read nested in another
    /// adds its own entry, so that neither read takes the other's lists.
    static READS: RefCell<Vec<(u64, Lists)>> = const { RefCell::new(Vec::new()) };
}

/// A new generation, never used before on this thread.
fn next_generation() -> u64 {
    NEXT_GENERATION.with(|next| next.replace(next.get() + 1))
}

/// Calls `f` with the lists of `generation` available to [take], and returns whether `f` took all
/// of them. The lists are dropped afterwards, also when `f` panics.
fn with_lists<R>(generation: u64, lists: Lists, f: impl FnOnce() -> R) -> (R, bool) {
    /// Drops the lists of its generation.
    struct Scope(u64);
    impl Drop for Scope {
        fn drop(&mut self) {
            READS.with_borrow_mut(|reads| reads.retain(|(generation, _)| *generation != self.0));
        }
    }

    let _scope = Scope(generation);
    READS.with_borrow_mut(|reads| reads.push((generation, lists)));
    let result = f();
    let all_taken = READS.with_borrow(|reads| {
        reads
            .iter()
            .filter(|(read, _)| *read == generation)
            .all(|(_, lists)| lists.iter().all(Option::is_none))
    });
    (result, all_taken)
}

/// Takes the entries of the list marked with `marker` (`<generation>:<index>`), if its read is in
/// progress and the fast path read it as a list of `T`.
pub(crate) fn take<T: 'static>(marker: &str) -> Option<Vec<T>> {
    let (generation, index) = marker.split_once(':')?;
    let generation: u64 = generation.parse().ok()?;
    let index: usize = index.parse().ok()?;
    READS.with_borrow_mut(|reads| {
        let (_, lists) = reads.iter_mut().find(|(read, _)| *read == generation)?;
        let slot = lists.get_mut(index)?;
        if !slot.as_ref()?.is::<Vec<T>>() {
            return None;
        }
        slot.take()?.downcast::<Vec<T>>().ok().map(|items| *items)
    })
}

/// Reads a model part, with the foreign content dropped while reading it.
#[cfg_attr(not(feature = "package-read"), allow(dead_code))]
pub(crate) fn read_model(text: &str) -> (Result<Model, instant_xml::Error>, SkippedContent) {
    read(text)
}

/// Reads the root element `T` of a part, with the foreign content dropped while reading it.
pub(crate) fn read<T>(text: &str) -> (Result<T, instant_xml::Error>, SkippedContent)
where
    T: for<'xml> instant_xml::FromXml<'xml>,
{
    let generation = next_generation();
    if let Some((copy, lists)) = prepare(text, generation) {
        let ((model, skipped), all_taken) = with_lists(generation, lists, || {
            record_skipped(|| instant_xml::from_str::<T>(&copy))
        });
        if model.is_ok() && all_taken {
            return (model, skipped);
        }
    }
    record_skipped(|| instant_xml::from_str::<T>(text))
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
    // A segment holds one kind of entry; `segment_entries` reads whichever kind it finds.
    Spec {
        ns: TOOLPATH_NS,
        list: "segment",
        entry: "point",
        read: segment_entries,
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
fn prepare(text: &str, generation: u64) -> Option<(String, Lists)> {
    let bytes = text.as_bytes();
    // A part that already holds the marker name could hand one list's entries to another.
    if memmem::find(bytes, MARKER.as_bytes()).is_some() {
        return None;
    }
    let mut found = Vec::new();
    let declarations = declarations(root_start_tag(text));
    for spec in SPECS {
        // Each prefix is one more pass over the text.
        for prefix in prefixes_of(&declarations, spec.ns)? {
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
    for list in found {
        // A list found again for another namespace bound to the same prefix (or otherwise inside
        // one already taken) is left out; the generic reader decides what it is.
        if list.start_end < position {
            continue;
        }
        let index = lists.len();
        // The start tag stays and gets the marker, the entries go, the end tag stays.
        copy.push_str(&text[position..list.start_end]);
        copy.push_str(&format!(" {MARKER}=\"{generation}:{index}\">"));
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
            // The XML declaration, a processing instruction, a comment or a DOCTYPE, skipped to its
            // first `>`. That may be inside a comment; the wrong declarations it can lead to only
            // mark lists whose readers do not take them, so the original text is read again.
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

/// The most prefixes bound to one list namespace that the fast path scans for. Producers bind one;
/// a part with more is left to the generic reader, so that the scan stays linear.
const MAX_PREFIXES: usize = 8;

/// The prefixes `declarations` bind to `ns`, or `None` if there are more than [`MAX_PREFIXES`].
fn prefixes_of<'a>(declarations: &[(&'a str, &str)], ns: &str) -> Option<Vec<&'a str>> {
    let mut prefixes = Vec::new();
    for (prefix, declared) in declarations {
        if *declared == ns && !prefixes.contains(prefix) {
            if prefixes.len() == MAX_PREFIXES {
                return None;
            }
            prefixes.push(*prefix);
        }
    }
    Some(prefixes)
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
        // A start tag before `close` would find the same end tag, so the search goes on after it,
        // also when the end tag is not one; searching to it again from each of them would make
        // the scan quadratic.
        position = close + 2;
        let end_gt = skip_space(bytes, close + 2 + name.len());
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
///
/// It never reads past the next `<`, which cannot appear in a start tag, so that scanning many
/// broken start tags stays linear.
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
        let mut name_end = j;
        while name_end < bytes.len()
            && !is_xml_space(bytes[name_end])
            && !matches!(bytes[name_end], b'=' | b'<' | b'>' | b'/' | b'"' | b'\'')
        {
            name_end += 1;
        }
        if &bytes[j..name_end] == MARKER.as_bytes() {
            return None;
        }
        let equals = skip_space(bytes, name_end);
        if bytes.get(equals) != Some(&b'=') {
            return None;
        }
        let quote_at = skip_space(bytes, equals + 1);
        let quote = *bytes.get(quote_at)?;
        if quote != b'"' && quote != b'\'' {
            return None;
        }
        let value_end = quote_at + 1 + memchr2(quote, b'<', &bytes[quote_at + 1..])?;
        if bytes[value_end] != quote {
            return None;
        }
        i = value_end + 1;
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
// The entries read their values with `XmlValue`, as `fast_item!` does. The one exception is the `n`
// of `<disp2dcoord>`, still an `xml_item!` entry, which is read only as plain digits (`uint`).
// Anything missing or invalid leaves the list to the generic reader, which reports it.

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
    entries(
        content,
        tag,
        [
            b"v1", b"v2", b"r1", b"r2", b"p1", b"p2", b"pid", b"cap1", b"cap2",
        ],
        |[v1, v2, r1, r2, p1, p2, pid, cap1, cap2]| {
            Some(Beam {
                v1: required(v1)?,
                v2: required(v2)?,
                r1: optional(r1)?,
                r2: optional(r2)?,
                p1: optional(p1)?,
                p2: optional(p2)?,
                pid: optional(pid)?,
                cap1: optional(cap1)?,
                cap2: optional(cap2)?,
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
                vindex: required(vindex)?,
                r: optional(r)?,
                p: optional(p)?,
                pid: optional(pid)?,
            })
        },
    )
}

/// Reads the entries of a toolpath layer `<segment>`: `<point>`, `<point3d>`, `<point6d>` or
/// `<hatch>`, whichever its first entry is. `tag` is the `<point>` tag with the segment's prefix.
fn segment_entries(content: &[u8], tag: &[u8]) -> Option<Box<dyn Any>> {
    /// Reads geometry entries of type `$ty` with the required attributes `$req`, and the optional
    /// `tag` and factors that every geometry entry has.
    macro_rules! geometry {
        ($ty:ident, $tag:expr, [$($req:ident),*]) => {
            entries(
                content,
                $tag,
                [
                    $(stringify!($req).as_bytes(),)*
                    b"tag", b"e", b"f", b"g", b"h", b"e1", b"e2", b"f1", b"f2", b"g1", b"g2",
                    b"h1", b"h2",
                ],
                |[$($req,)* tag, e, f, g, h, e1, e2, f1, f2, g1, g2, h1, h2]| {
                    Some($ty {
                        $($req: required($req)?,)*
                        tag: optional(tag)?,
                        e: optional(e)?,
                        f: optional(f)?,
                        g: optional(g)?,
                        h: optional(h)?,
                        e1: optional(e1)?,
                        e2: optional(e2)?,
                        f1: optional(f1)?,
                        f2: optional(f2)?,
                        g1: optional(g1)?,
                        g2: optional(g2)?,
                        h1: optional(h1)?,
                        h2: optional(h2)?,
                        sub: Vec::new(),
                    })
                },
            )
        };
    }

    let prefix = tag.strip_suffix(b"point")?;
    let first = skip_space(content, 0);
    let name = content
        .get(first + 1..)
        .and_then(|rest| rest.strip_prefix(prefix));
    let is = |kind: &[u8]| name.is_some_and(|name| name.starts_with(kind));
    let tag_of = |kind: &[u8]| [prefix, kind].concat();
    if is(b"point3d") {
        geometry!(Point3d, &tag_of(b"point3d"), [x, y, z])
    } else if is(b"point6d") {
        geometry!(Point6d, &tag_of(b"point6d"), [x, y, z, i, j, k, w])
    } else if is(b"hatch") {
        geometry!(Hatch, &tag_of(b"hatch"), [x1, y1, x2, y2])
    } else {
        geometry!(Point, tag, [x, y])
    }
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
            Some(Some(crate::model::domain::beamlattice::CapMode::Butt))
        );
        for content in [
            "<beam v1=\"1\"/>",
            "<beam v1=\"1\" v2=\"2\" cap1=\"Butt\"/>",
            "<beam v1=\"1\" v2=\"2\" cap1=\" butt\"/>",
            "<beam v1=\"1\" v2=\"2\" pid=\"0\"/>",
            "<beam v1=\"1\" v2=\"2\" pid=\"2147483648\"/>",
            "<beam v1=\"1\" v2=\"2\" p1=\"3000000000\"/>",
            "<beam v1=\"x\" v2=\"2\"/>",
            "<beam v1=\"1\" v2=\"2\" r1=\"1e\"/>",
        ] {
            assert_eq!(read_beams(content), None, "{content}");
        }
    }

    #[test]
    fn beams_and_balls_read_like_fast_item() {
        // The scanner reads beam and ball values with `XmlValue`, as `fast_item!` does, so every
        // form gives the same entry, or no entry, in both readers.
        for (attributes, ball) in [
            ("v1=\"+1\" v2=\"2\"", "vindex=\"+1\""),
            ("v1=\"1\" v2=\"2\" r1=\"+1\"", "vindex=\"1\" r=\"+1\""),
            ("v1=\"1\" v2=\"2\" r1=\"1.\"", "vindex=\"1\" r=\"1.\""),
            ("v1=\"1\" v2=\"2\" r1=\".5\"", "vindex=\"1\" r=\".5\""),
            (
                "v1=\"1\" v2=\"2\" r1=\" 2e-1 \"",
                "vindex=\" 1 \" r=\"\t0.5\"",
            ),
            ("v1=\"1\" v2=\"2\" r1=\"inf\"", "vindex=\"1\" r=\"NaN\""),
            (
                "v1=\"1\" v2=\"2\" cap2=\"hemisphere\"",
                "vindex=\"1\" p=\"4\"",
            ),
        ] {
            let scanned = read::<Beam>(beams, "beam", &format!("<beam {attributes}/>"));
            let generic = instant_xml::from_str::<Beam>(&format!(
                "<beam xmlns=\"{BEAM_LATTICE_NS}\" {attributes}/>"
            ))
            .ok();
            assert_eq!(
                scanned.map(|beams| beams[0].clone()),
                generic,
                "{attributes}"
            );

            let scanned = read::<Ball>(balls, "ball", &format!("<ball {ball}/>"));
            let generic = instant_xml::from_str::<Ball>(&format!(
                "<ball xmlns=\"{BEAM_LATTICE_BALLS_NS}\" {ball}/>"
            ))
            .ok();
            // `NaN` is not equal to itself, so compare the debug output.
            assert_eq!(
                format!("{:?}", scanned.map(|balls| balls[0].clone())),
                format!("{generic:?}"),
                "{ball}"
            );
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
    fn reads_segment_entries_of_each_kind() {
        assert_eq!(
            read::<Point>(
                segment_entries,
                "point",
                "<point x=\"1\" y=\" 2\" e=\"0.5\" tag=\"3\"/>\n<point x=\"-1\" y=\"0\"></point>"
            ),
            Some(vec![
                Point {
                    x: 1,
                    y: 2,
                    e: Some(0.5.into()),
                    tag: Some(3),
                    ..Point::default()
                },
                Point {
                    x: -1,
                    ..Point::default()
                },
            ])
        );
        assert_eq!(
            read::<Hatch>(
                segment_entries,
                "tp:point",
                "<tp:hatch x1=\"0\" y1=\"1\" x2=\"2\" y2=\"3\"/>"
            ),
            Some(vec![Hatch {
                x1: 0,
                y1: 1,
                x2: 2,
                y2: 3,
                ..Hatch::default()
            }])
        );
        assert_eq!(
            read::<Point3d>(
                segment_entries,
                "point",
                "<point3d x=\"0\" y=\"0\" z=\"5\"/>"
            ),
            Some(vec![Point3d {
                z: 5,
                ..Point3d::default()
            }])
        );
        assert_eq!(
            read::<Point6d>(
                segment_entries,
                "point",
                "<point6d x=\"0\" y=\"0\" z=\"0\" i=\"0\" j=\"0\" k=\"0\" w=\"1\"/>"
            ),
            Some(vec![Point6d {
                w: 1.0.into(),
                ..Point6d::default()
            }])
        );
        assert_eq!(read::<Point>(segment_entries, "point", ""), Some(vec![]));
    }

    #[test]
    fn leaves_other_segments_to_the_generic_reader() {
        for content in [
            "<point x=\"0\" y=\"0\"><sub t=\"0.5\"/></point>",
            "<point x=\"0\" y=\"0\"/><hatch x1=\"0\" y1=\"0\" x2=\"1\" y2=\"1\"/>",
            "<point x=\"0\"/>",
            "<point x=\"0\" y=\"0\" e=\"x\"/>",
            "<pointx x=\"0\" y=\"0\"/>",
            "<tp:point x=\"0\" y=\"0\"/>",
        ] {
            assert!(
                segment_entries(content.as_bytes(), b"point").is_none(),
                "{content}"
            );
        }
    }

    #[test]
    fn overlapping_lists_do_not_panic() {
        // The default prefix is bound to two list namespaces, so two specs find the same list.
        let text = format!(
            "<model xmlns=\"{CORE_NS}\" xmlns=\"{DISPLACEMENT_NS}\"><resources><object id=\"1\"><mesh><vertices><vertex x=\"1\" y=\"2\" z=\"3\"/></vertices><triangles/></mesh></object></resources><build/></model>"
        );
        assert_eq!(
            read_model(&text).0.is_ok(),
            instant_xml::from_str::<Model>(&text).is_ok()
        );
    }

    fn lists(values: &[u32]) -> Lists {
        values
            .iter()
            .map(|value| Some(Box::new(vec![*value]) as Box<dyn Any>))
            .collect()
    }

    #[test]
    fn a_nested_read_takes_only_its_own_lists() {
        let (outer, inner) = (next_generation(), next_generation());
        let ((), outer_all_taken) = with_lists(outer, lists(&[1, 2]), || {
            let ((), inner_all_taken) = with_lists(inner, lists(&[3]), || {
                assert_eq!(take::<u32>(&format!("{outer}:0")), Some(vec![1]));
                assert_eq!(take::<u32>(&format!("{inner}:0")), Some(vec![3]));
                // The inner read has no second list, and does not see the outer one.
                assert_eq!(take::<u32>(&format!("{inner}:1")), None);
            });
            assert!(inner_all_taken);
            // The inner read's lists are gone once it is done; the outer ones are still there.
            assert_eq!(take::<u32>(&format!("{inner}:0")), None);
            assert_eq!(take::<u32>(&format!("{outer}:1")), Some(vec![2]));
        });
        assert!(outer_all_taken);
    }

    #[test]
    fn markers_of_other_reads_take_nothing() {
        let done = next_generation();
        with_lists(done, lists(&[1]), || ());
        let current = next_generation();
        let ((), all_taken) = with_lists(current, lists(&[2]), || {
            // A read that is over, a read that never ran, and malformed markers.
            assert_eq!(take::<u32>(&format!("{done}:0")), None);
            assert_eq!(take::<u32>(&format!("{}:0", current + 100)), None);
            for marker in ["0", "", ":", "x:0", &format!("{current}:x")] {
                assert_eq!(take::<u32>(marker), None, "{marker}");
            }
            // The wrong type leaves the list in place.
            assert_eq!(take::<f64>(&format!("{current}:0")), None);
        });
        assert!(!all_taken);
    }

    #[test]
    fn the_lists_are_dropped_when_reading_panics() {
        let generation = next_generation();
        let result = std::panic::catch_unwind(|| {
            with_lists(generation, lists(&[1]), || panic!("reading failed"))
        });
        assert!(result.is_err());
        assert_eq!(take::<u32>(&format!("{generation}:0")), None);
        assert!(READS.with_borrow(Vec::is_empty));
    }

    #[test]
    fn a_marker_in_the_text_leaves_the_part_to_the_generic_reader() {
        let text = format!(
            "<model xmlns=\"{CORE_NS}\"><resources><object id=\"1\"><mesh><vertices {MARKER}=\"0\"><vertex x=\"9\" y=\"9\" z=\"9\"/></vertices><triangles/></mesh></object><object id=\"2\"><mesh><vertices><vertex x=\"1\" y=\"1\" z=\"1\"/></vertices><triangles/></mesh></object></resources><build/></model>"
        );
        assert!(prepare(&text, 0).is_none());
        assert_eq!(
            read_model(&text).0.unwrap(),
            instant_xml::from_str::<Model>(&text).unwrap()
        );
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
        assert_eq!(prefixes_of(&declarations(&text), CORE_NS), Some(vec![""]));
        assert_eq!(
            prefixes_of(&declarations(&text), SLICE_NS),
            Some(vec!["s", "t"])
        );
        assert_eq!(
            prefixes_of(&declarations(&text), DISPLACEMENT_NS),
            Some(Vec::<&str>::new())
        );
    }

    /// A model whose root binds `count` prefixes to the core namespace, with one mesh.
    fn model_with_prefixes(count: usize) -> String {
        let declarations: String = (0..count)
            .map(|i| format!(" xmlns:p{i}=\"{CORE_NS}\""))
            .collect();
        format!(
            "<model xmlns=\"{CORE_NS}\"{declarations}><resources><object id=\"1\"><mesh><vertices><vertex x=\"1\" y=\"2\" z=\"3\"/></vertices><triangles/></mesh></object></resources><build/></model>"
        )
    }

    #[test]
    fn too_many_prefixes_leave_the_part_to_the_generic_reader() {
        // The default namespace and the prefixes are all bound to the core namespace.
        assert!(prepare(&model_with_prefixes(MAX_PREFIXES - 1), 0).is_some());
        let text = model_with_prefixes(MAX_PREFIXES);
        assert!(prepare(&text, 0).is_none());
        assert_eq!(
            read_model(&text).0.unwrap(),
            instant_xml::from_str::<Model>(&text).unwrap()
        );
        // Thousands of prefixes are not scanned for one by one (instant-xml then refuses the part).
        assert!(prepare(&model_with_prefixes(100_000), 0).is_none());
    }

    #[test]
    fn broken_lists_are_scanned_once() {
        // Each of these, repeated, made every start tag search to the end of the text again.
        for broken in [
            "<vertices>",
            "<vertices a>",
            "<vertices a=\"1>",
            "<vertices a=1>",
        ] {
            let text = format!(
                "<model xmlns=\"{CORE_NS}\"><resources>{}</verticesX><mesh><vertices><vertex x=\"1\" y=\"2\" z=\"3\"/></vertices></mesh></resources></model>",
                broken.repeat(200_000)
            );
            // The list after them is still found.
            let (_, lists) = prepare(&text, 0).unwrap();
            assert_eq!(lists.len(), 1, "{broken}");
        }
    }

    #[test]
    fn marks_the_lists_it_reads() {
        let text = format!(
            "<model xmlns=\"{CORE_NS}\" xmlns:s=\"{SLICE_NS}\"><mesh><vertices><vertex x=\"1\" y=\"0\" z=\"0\"/></vertices>\
            <triangles><triangle v1=\"0\" foo=\"1\"/></triangles></mesh>\
            <s:polygon startv=\"2\"><s:segment v2=\"1\"/></s:polygon><s:polygon/>\
            <mesh><vertices></vertices><triangles><triangle v1=\"0\" v2=\"1\" v3=\"2\"/></triangles></mesh></model>"
        );
        let (copy, lists) = prepare(&text, 7).unwrap();
        assert_eq!(
            copy,
            format!(
                "<model xmlns=\"{CORE_NS}\" xmlns:s=\"{SLICE_NS}\"><mesh><vertices {MARKER}=\"7:0\"></vertices>\
                <triangles><triangle v1=\"0\" foo=\"1\"/></triangles></mesh>\
                <s:polygon startv=\"2\" {MARKER}=\"7:1\"></s:polygon><s:polygon/>\
                <mesh><vertices {MARKER}=\"7:2\"></vertices><triangles {MARKER}=\"7:3\"></triangles></mesh></model>"
            )
        );
        assert_eq!(lists.len(), 4);
        assert_eq!(prepare("<model/>", 7).map(|(copy, _)| copy), None);
    }
}
