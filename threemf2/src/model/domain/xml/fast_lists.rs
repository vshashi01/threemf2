//! A fast path for the two largest lists of a model, `<vertices>` and `<triangles>`.
//!
//! Before the model text goes to instant-xml, [`read_model`] looks for these lists and scans
//! their entries straight from the bytes. Each list it can read is replaced in a copy of the text
//! by an empty list with a marker attribute ([`MARKER`]) holding the list's index; the list reader
//! ([`xml_list!`](super::xml_list)) takes the entries back with [`take`].
//!
//! The scanner only accepts the plain form of a list: `<vertices>` / `<triangles>` without
//! attributes and prefix, and entries without prefix whose attributes are known, appear once,
//! hold a valid number and need no entity decoding, with nothing but whitespace between them.
//! Anything else leaves the list to the generic reader, so foreign content and invalid values are
//! read, kept and reported exactly as before.
//!
//! The result is the same as reading the original text, or the original text is read instead: if
//! the copy fails to parse, or a marked list was not taken by a list reader (because the list was
//! not a core mesh list, for example inside foreign content), the original text is read again.

// Only the package readers use the fast path; without them only `take` and `MARKER` are used.
#![cfg_attr(not(feature = "package-read"), allow(dead_code))]

use std::any::Any;
use std::cell::RefCell;

use memchr::{memchr, memmem};

use crate::model::domain::mesh::{Triangle, Vertex};
use crate::model::domain::model::Model;
use crate::model::domain::skipped::{SkippedContent, record_skipped};
use crate::model::{Double, OptionalResourceId, OptionalResourceIndex};

/// The attribute that marks a list read by the fast path; its value is the list's index.
pub(crate) const MARKER: &str = "threemf2-fast-list";

/// The lists read by the fast path, by index; `None` once taken.
type Lists = Vec<Option<Box<dyn Any>>>;

thread_local! {
    /// The lists read by the fast path for the model being read, by index; `None` once taken.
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

/// A list read by the fast path: where its content is in the text, and its entries.
struct Found {
    open: usize,
    content: usize,
    close: usize,
    items: Box<dyn Any>,
}

/// Reads the lists the fast path accepts and returns the text with them marked, or `None` if
/// there are none.
fn prepare(text: &str) -> Option<(String, Lists)> {
    let bytes = text.as_bytes();
    let mut found = Vec::new();
    find_lists(bytes, "vertices", &mut found, read_vertices);
    find_lists(bytes, "triangles", &mut found, read_triangles);
    if found.is_empty() {
        return None;
    }
    found.sort_by_key(|list| list.open);

    let removed: usize = found.iter().map(|list| list.close - list.open).sum();
    let mut copy = String::with_capacity(text.len() - removed + found.len() * 40);
    let mut lists = Vec::with_capacity(found.len());
    let mut position = 0;
    for (index, list) in found.into_iter().enumerate() {
        // `<vertices` stays, the `>` and the entries are replaced, `</vertices>` stays.
        copy.push_str(&text[position..list.content - 1]);
        copy.push_str(&format!(" {MARKER}=\"{index}\">"));
        position = list.close;
        lists.push(Some(list.items));
    }
    copy.push_str(&text[position..]);
    Some((copy, lists))
}

/// Finds each `<tag>` … `</tag>` in `bytes` and keeps the lists `read` accepts.
fn find_lists(
    bytes: &[u8],
    tag: &str,
    found: &mut Vec<Found>,
    read: fn(&[u8]) -> Option<Box<dyn Any>>,
) {
    let open_tag = format!("<{tag}>");
    let close_tag = format!("</{tag}>");
    let open_finder = memmem::Finder::new(open_tag.as_bytes());
    let close_finder = memmem::Finder::new(close_tag.as_bytes());
    let mut position = 0;
    while let Some(start) = open_finder.find(&bytes[position..]) {
        let open = position + start;
        let content = open + open_tag.len();
        let Some(length) = close_finder.find(&bytes[content..]) else {
            return;
        };
        let close = content + length;
        if let Some(items) = read(&bytes[content..close]) {
            found.push(Found {
                open,
                content,
                close,
                items,
            });
        }
        position = close;
    }
}

fn read_vertices(content: &[u8]) -> Option<Box<dyn Any>> {
    let mut vertices = Vec::new();
    let mut xyz = [0.0_f64; 3];
    scan(content, b"vertex", |attribute| {
        let Some((name, value)) = attribute else {
            vertices.push(Vertex {
                x: Double::new(xyz[0]),
                y: Double::new(xyz[1]),
                z: Double::new(xyz[2]),
            });
            xyz = [0.0; 3];
            return Some(0);
        };
        let index = match name {
            b"x" => 0,
            b"y" => 1,
            b"z" => 2,
            _ => return None,
        };
        xyz[index] = lexical_core::parse(value).ok()?;
        Some(1 << index)
    })?;
    vertices.shrink_to_fit();
    Some(Box::new(vertices))
}

fn read_triangles(content: &[u8]) -> Option<Box<dyn Any>> {
    let mut triangles = Vec::new();
    // v1, v2, v3, p1, p2, p3, pid
    let mut values: [Option<u32>; 7] = [None; 7];
    scan(content, b"triangle", |attribute| {
        let Some((name, value)) = attribute else {
            let pindex = |value: Option<u32>| {
                value.map_or(OptionalResourceIndex::none(), OptionalResourceIndex::new)
            };
            triangles.push(Triangle {
                v1: values[0].unwrap_or_default(),
                v2: values[1].unwrap_or_default(),
                v3: values[2].unwrap_or_default(),
                p1: pindex(values[3]),
                p2: pindex(values[4]),
                p3: pindex(values[5]),
                pid: values[6].map_or(OptionalResourceId::none(), OptionalResourceId::new),
            });
            values = [None; 7];
            return Some(0);
        };
        let index = match name {
            b"v1" => 0,
            b"v2" => 1,
            b"v3" => 2,
            b"p1" => 3,
            b"p2" => 4,
            b"p3" => 5,
            b"pid" => 6,
            _ => return None,
        };
        values[index] = Some(lexical_core::parse(value).ok()?);
        Some(1 << index)
    })?;
    triangles.shrink_to_fit();
    Some(Box::new(triangles))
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

/// Scans the entries `<tag a="1" …/>` or `<tag a="1" …></tag>` that make up `content`, with
/// only whitespace between them. Calls `entry` with `Some((name, value))` for each attribute and
/// with `None` at the end of each entry; for an attribute it returns the attribute's bit, so that
/// a repeated attribute is refused. Returns `None` for anything else, or when `entry` does.
fn scan(
    content: &[u8],
    tag: &[u8],
    mut entry: impl FnMut(Option<(&[u8], &[u8])>) -> Option<u32>,
) -> Option<()> {
    let b = content;
    let mut i = 0;
    loop {
        i = skip_space(b, i);
        if i == b.len() {
            return Some(());
        }
        if b[i] != b'<' || !b[i + 1..].starts_with(tag) {
            return None;
        }
        i += 1 + tag.len();
        let mut seen = 0_u32;
        loop {
            let j = skip_space(b, i);
            if b.get(j..j + 2) == Some(b"/>") {
                entry(None)?;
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
                entry(None)?;
                i = m + 1;
                break;
            }
            // Attributes are separated from the tag name and from each other by whitespace.
            if j == i {
                return None;
            }
            let equals = j + memchr(b'=', &b[j..])?;
            let name = &b[j..equals];
            let quote_at = skip_space(b, equals + 1);
            let quote = *b.get(quote_at)?;
            if quote != b'"' && quote != b'\'' {
                return None;
            }
            let end = quote_at + 1 + memchr(quote, &b[quote_at + 1..])?;
            let value = &b[quote_at + 1..end];
            let bit = entry(Some((name, value)))?;
            if seen & bit != 0 {
                return None;
            }
            seen |= bit;
            i = end + 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;

    fn vertices(content: &str) -> Option<Vec<Vertex>> {
        read_vertices(content.as_bytes()).map(|items| *items.downcast::<Vec<Vertex>>().unwrap())
    }

    fn triangles(content: &str) -> Option<Vec<Triangle>> {
        read_triangles(content.as_bytes()).map(|items| *items.downcast::<Vec<Triangle>>().unwrap())
    }

    #[test]
    fn reads_plain_entries() {
        assert_eq!(
            vertices(
                "\n  <vertex x=\"1\" y='2.5' z=\"-3e1\"/>\r\n\t<vertex z=\"1\" x=\"2\" y=\"3\"></vertex>\n"
            ),
            Some(vec![
                Vertex::new(1.0, 2.5, -30.0),
                Vertex::new(2.0, 3.0, 1.0)
            ])
        );
        assert_eq!(vertices(""), Some(vec![]));
        assert_eq!(
            triangles("<triangle v1=\"0\" v2=\"1\" v3=\"2\" p1=\"3\" pid=\"4\" />"),
            Some(vec![Triangle {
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
    fn missing_attributes_take_the_defaults() {
        assert_eq!(
            vertices("<vertex x=\"1\"/>"),
            Some(vec![Vertex::new(1.0, 0.0, 0.0)])
        );
    }

    #[test]
    fn leaves_other_forms_to_the_generic_reader() {
        for content in [
            "<vertex x=\"1\" y=\"2\" z=\"3\" foo=\"1\"/>",
            "<vertex x=\"1\" p:y=\"2\"/>",
            "<m:vertex x=\"1\"/>",
            "<vertex x=\"1\" x=\"2\"/>",
            "<vertex x=\"\"/>",
            "<vertex x=\"a\"/>",
            "<vertex x=\" 1\"/>",
            "<vertex x=\"&#49;\"/>",
            "<vertex x = \"1\"/>",
            "<vertex x=1/>",
            "<vertexx x=\"1\"/>",
            "<vertex x=\"1\"y=\"2\"/>",
            "<vertex x=\"1\">text</vertex>",
            "<vertex x=\"1\"></vertexx>",
            "<!-- comment --><vertex x=\"1\"/>",
            "text<vertex x=\"1\"/>",
            "<vertex x=\"1\"/>\u{c}",
            "<vertex x=\"1\"",
        ] {
            assert_eq!(vertices(content), None, "{content}");
        }
    }

    #[test]
    fn marks_the_lists_it_reads() {
        let text = "<model><mesh><vertices><vertex x=\"1\"/></vertices>\
            <triangles><triangle v1=\"0\" foo=\"1\"/></triangles></mesh>\
            <mesh><vertices></vertices><triangles><triangle v1=\"0\"/></triangles></mesh></model>";
        let (copy, lists) = prepare(text).unwrap();
        assert_eq!(
            copy,
            format!(
                "<model><mesh><vertices {MARKER}=\"0\"></vertices>\
                <triangles><triangle v1=\"0\" foo=\"1\"/></triangles></mesh>\
                <mesh><vertices {MARKER}=\"1\"></vertices><triangles {MARKER}=\"2\"></triangles></mesh></model>"
            )
        );
        assert_eq!(lists.len(), 3);
        assert_eq!(prepare("<model/>").map(|(copy, _)| copy), None);
    }
}
