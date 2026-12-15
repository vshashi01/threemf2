# Spike: reading models with quick-xml instead of instant-xml

Branch `spike/quick-xml`, built on `perf/fast-list-reading` (PR 72). Not meant to be merged.

**Question:** what would reading with [quick-xml](https://crates.io/crates/quick-xml) 0.42 instead of instant-xml (on `xmlparser`) gain, and what would it cost, without the byte scanner of `experimental-fast-read`?

**Answer:** a quick-xml reader is at best about 15–35% faster than instant-xml on large mesh files, and only when it gives up some of the checks instant-xml makes. It stays 3–4 times slower than the byte scanner. Its strictness differs from instant-xml's in both directions.

## What was built

- `threemf2-benches/examples/tokenizers.rs`: times the raw tokenizers (`xmlparser`, quick-xml `Reader` and `NsReader`), the whole instant-xml read, the spike reader, and a package read of the same part stored uncompressed (with and without `experimental-fast-read`). Run with `cargo run --release -p threemf2-benches --example tokenizers --features spike-quick-xml -- <model parts>`.
- `threemf2/src/model/domain/xml/quick.rs` (feature `spike-quick-xml`): a hand-written quick-xml reader for core models — objects with meshes or components, the build and its items, model metadata and material color groups. Any other element of a 3MF namespace returns `QuickError::Unsupported`; foreign attributes and elements are dropped, as instant-xml does without `any`. Two entry points:
  - `spike_quick_read_model`: resolves every namespace through `NsReader` and checks duplicate attributes.
  - `spike_quick_read_model_fast`: inside `<vertices>` and `<triangles>`, matches entries by the list's own prefix (as the byte scanner does) instead of resolving namespaces, and skips the duplicate attribute check.
- `threemf2/tests/quick_spike_io.rs`: compares both entry points with `instant_xml::from_str::<Model>` on every model part of the test files, and prints how each reader treats malformed XML.

## Results

### Same models

On every model part of `threemf2/tests/data` and `threemf2-tests/tests/data` that the spike covers (24 parts, including `mgx-iron_giant_single` and `prusa-iron_giant`), both entry points read exactly the same `Model` as instant-xml. The other 42 parts use slices, beam lattices, displacement, booleans, thumbnails or metadata groups, which the spike does not read.

### Speed

Release build, best of 5 runs; the machine was somewhat noisy, so ranges are given where runs differed.

| | iron_giant_single (100 MB) | prusa-iron_giant (197 MB) |
|---|---|---|
| Tokenizing only: `xmlparser` | 299–327 ms | 571 ms |
| Tokenizing only: quick-xml `Reader` | 358–383 ms | 621–649 ms |
| Tokenizing only: quick-xml `Reader`, no duplicate check | 261–274 ms | — |
| Tokenizing only: quick-xml `NsReader` + values decoded | 625–726 ms | 1,127–1,224 ms |
| **instant-xml, whole model** | **707–810 ms** | **1,507–1,606 ms** |
| quick-xml spike, whole model | 814–833 ms | 1,383–1,417 ms |
| **quick-xml spike, fast lists, whole model** | **643 ms** | **1,037 ms** |
| **Package read with `experimental-fast-read`** (stored zip) | **221 ms** | **397 ms** |
| Package read without it (stored zip) | 813 ms | 1,694 ms |

- quick-xml's raw tokenizer is only faster than `xmlparser` with the duplicate attribute check turned off, and by about 15%.
- Resolving namespaces is the expensive part: `NsReader` roughly doubles the tokenizing time. A reader that resolves every element and attribute, as the plain spike does, is no faster than instant-xml.
- Skipping namespace resolution and duplicate checks inside the large lists makes the spike 15% (iron_giant) to 33% (prusa) faster than instant-xml. `NsReader` still tracks namespace scopes for every element; a plain `Reader` with its own prefix tracking might bring the 100 MB file towards 450–550 ms, but not below the ~270 ms the tokenizer alone needs.
- The byte scanner reads the whole package, unzip included, in less time than quick-xml needs to tokenize the model part.

### Strictness

How each reader treats malformed XML in a vertex list (`quick_spike_io::malformed_xml`):

| Input | instant-xml | quick-xml spike | spike, fast lists |
|---|---|---|---|
| Duplicate attribute (`x="1" x="5"`) | accepted | error | accepted |
| Mismatched end tag | error | error | error |
| Undeclared prefix on an attribute | error | accepted | accepted |
| Bare `&` in an attribute value | error | accepted | accepted |
| `<` in an attribute value | error | accepted | accepted |
| Unknown entity (`&foo;`) | error | accepted | accepted |
| Control character in a value | error | accepted | accepted |
| Character reference in a number (`x="&#49;"`) | accepted | accepted | accepted |
| Unquoted attribute value | error | error | error |
| Missing end tag of the root | accepted | error | error |
| Text after the root | accepted | accepted | accepted |
| Two root elements | accepted | accepted | accepted |
| `<!DOCTYPE>` | error | error (spike) | error (spike) |

- `xmlparser` checks every attribute value as it tokenizes; quick-xml only checks a value when it is decoded. The spike does not decode attributes it ignores, so malformed values of unknown attributes go through. Matching instant-xml would mean decoding (or at least scanning) every attribute value, which costs speed.
- quick-xml checks duplicate attributes, which instant-xml does not; turning the check off for speed loses it again.
- instant-xml stops at the end of the root element and never notices a missing root end tag, trailing text or a second root; quick-xml reports the missing end tag.

## Technical limits found

- **quick-xml 0.42 is `str`-based:** names, namespaces and attribute values are `&str` / `Cow<str>`. Entity and character references in text are separate `Event::GeneralRef` events, and attribute values are decoded with `normalized_value` (which also normalizes whitespace, unlike instant-xml) or the deprecated `unescape_value`. Metadata text with references needs extra handling.
- **Namespaces:** `NsReader` resolves correctly, including prefixes rebound on a nested element, but at a cost. A fast reader has to track prefixes itself, which is what the byte scanner already does.
- **Foreign content:** not tried. quick-xml gives byte positions (`buffer_position`), so an unknown subtree could be kept as a slice of the original text instead of being rebuilt token by token as `AnyElement` does now. That would change how `any` stores content.
- **Error messages:** quick-xml reports byte positions, which instant-xml does not. The messages would all change.
- **No shared reading code:** instant-xml's `Deserializer` is a concrete type over `xmlparser`, so quick-xml cannot be plugged in underneath. A migration needs its own reading trait, generated by `xml_struct!`, `xml_list!`, `fast_item!` and `xml_item!` (about 74 types), plus hand-written readers for the 18 `FromXml` implementations, the 6 types still on instant-xml's derive, foreign content (`foreign/any.rs`, 1,150 lines), `SkippedContent`, the content types and the relationships. Writing could stay on instant-xml.

## Conclusion

For speed, a quick-xml reader does not compete with the byte scanner, and on its own gains at most about a third over instant-xml, at the cost of checks. A migration would make sense only for other reasons — byte positions in errors, the duplicate attribute check, or dropping `xmlparser` — and would be a large change touching every reader.
