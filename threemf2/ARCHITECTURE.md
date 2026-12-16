# Architecture of `threemf2`

This document describes the high-level architecture of the `threemf2` crate. It is intended for **new contributors** who want to understand how the crate is organized, why specific design decisions were made, and how to navigate the codebase.

---

## 1. Overview & Design Goals

The `threemf2` crate is the main library in the workspace. It provides read and write support for the 3MF (3D Manufacturing Format) file format, which is a ZIP-based container format used for 3D printing workflows.

**Primary design goals:**

- **Spec compliance**: Correctly parse and write all 3MF core specification elements and extensions. The library is designed to handle real-world 3MF files from CAD tools and slicers.
- **Memory efficiency**: 3MF files can contain large triangle meshes. Parsing is streaming, and the types are kept compact.
- **Forward compatibility**: Content from extensions the library does not model can be kept and written back unchanged (`any` feature, see [Section 7](#7-foreign-content-any-feature)).
- **Feature flexibility**: Not all users need the same capabilities. Serialization, package I/O and foreign content are behind Cargo feature flags so consumers only compile what they need.
- **Ergonomics**: Provide stable, easy-to-use APIs for inspecting data (`query` modules) and building models (`builder` modules).
- **Safety**: The crate explicitly forbids unsafe code. All serialization, ZIP I/O, and data processing is done with safe Rust abstractions.

**The crate is part of a workspace** that also includes `threemf2-benches` (performance benchmarks), `threemf2-tests` (integration tests with large data files), `threemf2-thumbnail` (thumbnail utilities) and `threemf2-xsd-validation` (checks written models against the 3MF XSD schemas). This document covers only the `threemf2` crate itself.

---

## 2. High-Level Module Structure

The crate is divided into three top-level modules:

```
src/
├── lib.rs                              # Crate entry point, feature-gated module exports
├── threemf_namespaces.rs               # Namespaces and prefixes of the 3MF core spec and its extensions
├── model/                              # Core 3MF data model
│   ├── mod.rs                          # Public re-exports
│   ├── domain/                         # XML-mapped types, foreign content and the XML macros
│   ├── query.rs                        # Stable read-only views (ModelView, ObjectView, etc.)
│   └── builder.rs                      # Programmatic construction of domain types (ModelBuilder, etc.)
└── package/                            # ZIP-based package I/O
    ├── mod.rs                          # Public re-exports
    ├── threemf_package.rs              # Eager loading (all data upfront)
    ├── threemf_package_lazy_reader.rs  # Lazy loading (on-demand)
    ├── query.rs                        # Package-level iteration (cross-model queries)
    ├── builder.rs                      # Programmatic construction of ThreemfPackage
    ├── domain/                         # ZIP internals (content types, relationships, validators)
    └── error.rs                        # Unified error type
```

### 2.1. Module responsibilities

| Module               | Responsibility                                                                                                                                                                                       |
| -------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `threemf_namespaces` | Defines the XML namespace URIs and prefixes of the 3MF core spec and extensions, the `ThreemfNamespace` enum, and `KNOWN_EXTENSIONS`, the single list of the extensions this library models. |
| `model`              | The **data layer**. Maps 3MF XML elements to Rust types. Contains serialization/deserialization logic, foreign content, query APIs, and builder APIs.                                                 |
| `package`            | The **I/O layer**. Reads and writes ZIP archives containing 3MF model files, thumbnails, and relationships. Only compiled when a package I/O feature is enabled.                                      |

---

## 3. Core Data Layer (`model`)

### 3.1. Domain types (`model/domain/`)

The `domain/` directory contains the Rust types that map directly to the 3MF XML schema:

| File(s)                                                                                   | Contents                                                                                                      |
| ----------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------- |
| `model.rs`                                                                                | `Model`, the root element.                                                                     |
| `namespaces.rs`                                                                           | The namespaces declared on `<model>` (`used_namespaces`) and the document scopes (see [Section 6.2](#62-namespace-tracking)). |
| `resources.rs`, `object.rs`, `mesh.rs`, `component.rs`, `build.rs`, `metadata.rs`         | Core specification: resources, objects and their shapes (`ObjectKind`), meshes, components, build items.    |
| `triangle_set.rs`, `beamlattice.rs`, `boolean.rs`, `displacement.rs`, `material.rs`, `slice.rs`, `toolpath.rs`, `toolpath_layer.rs` | Extensions: triangle sets, beam lattice, boolean operations, displacement, materials, slices, toolpaths (the model document part and the layer parts). |
| `types.rs`, `transform.rs`, `constants.rs`                                                | Compact value types (see [Section 8](#8-compact-type-system)), transforms and shared constants.              |
| `foreign/` (`any.rs`, `any_extensions.rs`, `skipped.rs`)                                                 | Foreign content and the report of what reading dropped, public as `domain::any`, `domain::any_extensions` and `domain::skipped` (see [Section 7](#7-foreign-content-any-feature)). |
| `xml/` (`struct_macro.rs`, `list.rs`, `item.rs`, `rt.rs`, `helpers.rs`)                            | The XML macros and the functions their generated code calls (`rt.rs`), crate-private (see [Section 3.2](#32-xml-serialization)).                    |

### 3.2. XML serialization

Domain types are serialized with [`instant-xml`](https://crates.io/crates/instant-xml) (see [Section 5](#5-serialization-strategy)) in one of two ways.

**Derives.** Types without a foreign content slot, such as value types and enums, use feature-gated derives:

```rust
#[cfg_attr(feature = "read", derive(FromXml))]
#[cfg_attr(feature = "write", derive(ToXml))]
#[derive(Debug, Clone, PartialEq)]
```

- **`write` feature** → adds the `ToXml` derive (serializes to an XML string).
- **`read` feature** → adds the `FromXml` derive (streaming deserialization).

**Crate macros.** The `instant-xml` derive drops unknown attributes and elements and has no hook to keep them. Every type with a foreign content slot therefore implements `FromXml` / `ToXml` with the crate's macros instead. They produce the same XML as the derive for the listed fields, and with the `any` feature they also read and write the foreign content:

- **`xml_struct!`** ([xml/struct_macro.rs](src/model/domain/xml/struct_macro.rs)) for elements with attributes, child elements and list entries, such as `<object>` or `<build>`. Attributes and child elements are named after their field, attributes have no namespace and child elements the element's own, unless the input says otherwise (`id: ResourceId`, `uuid: Option<UuidResource> => (PROD_NS, "UUID")`); `force_prefix` defaults to `true`. Optional inputs cover the few special cases:
  - `shape`: the first foreign element becomes an object's shape (`ObjectKind::Any`) when it has no known shape.
  - `document_root` (`namespaces` and `start_hook`): used by `Model` only, for the document-wide namespace declarations (see [Section 6.2](#62-namespace-tracking)).
  - `self_closing`: writes `<item ... />` when no child element is present.
- **`xml_list!`** ([xml/list.rs](src/model/domain/xml/list.rs)) for list elements with numerous entries, such as `<vertices>` or `<triangles>`. Their entries do not carry their own foreign content field; the list keeps it in a per-entry table (see [Section 7.1](#71-where-foreign-content-is-stored)).
- **`fast_item!` / `xml_item!`** ([xml/item.rs](src/model/domain/xml/item.rs)) for those entries (`<vertex>`, `<triangle>`, `<beam>`, ...). `fast_item!` reads attributes straight from the bytes for the hot loops of large meshes.

`Metadata` is the one type written by hand ([metadata.rs](src/model/domain/metadata.rs)): its value is the element's text, which the macros do not handle.

### 3.3. Query views (`model/query.rs`)

The raw domain types are faithful to the XML structure, which makes them stable for serialization but sometimes awkward for consumers. The **query view pattern** provides a stable, read-only API layer over the raw types.

**Why views matter**: If the internal domain types change (e.g., adding new fields, renaming private members), the public query API can remain stable. Contributors should add new public-facing query methods here rather than exposing raw domain structs directly.

Views share their methods through small macros: `any_extensions_view_methods!` and `foreign_content_getters!` for foreign content, and `metadata_group_view_methods!` for `<metadatagroup>`.

### 3.4. Builder API (`model/builder.rs`)

The builder API provides a programmatic way to construct 3MF models without manually managing IDs, extensions, or namespace declarations.

**Design notes**:

- Object IDs are automatically managed by `ModelBuilder`. Consumers use type-safe `ObjectId` handles.
- The builder automatically detects and adds required extensions (e.g., Beam Lattice, Boolean Operations, Production) based on what features are used.
- Models get `xml:lang="en-US"` (`ModelBuilder::DEFAULT_LANG`) unless `lang()` sets another language.
- With the `any` feature, builders can attach foreign content (`any_attribute`, `any_element` and the `*_any_extensions_mut` accessors).

---

## 4. Package I/O Layer (`package`)

The `package` module handles the physical ZIP archive format that 3MF files use. This module is **feature-gated** and only compiled when a package I/O feature is enabled.

### 4.1. Eager loading: `ThreemfPackage`

`ThreemfPackage` (`threemf_package.rs`) loads the entire 3MF file into memory upfront:

- **Reading**: The `from_reader()` method reads the ZIP archive, parses `[Content_Types].xml`, discovers all relationship files, and loads all models, thumbnails, and unknown parts into the respective `HashMap`s. With the `package-any` feature it also reads the files that are not package parts (neither `[Content_Types].xml`, a relationships file nor the target of a relationship in any relationships file) into `unknown_unrelated_parts`; `zip_utils::unrelated_part_paths` finds them, reading the relationships files that were not processed for their targets.
- **Read limits**: every file is read through a `ReadBudget` (`read_limits.rs`), which reads through `take(limit + 1)` and fails with `Error::ReadLimitExceeded` once a file passes `ReadLimits::max_part_size()` or all files together pass `max_package_size()`. It counts the bytes actually unpacked, not the sizes the archive claims, and reserves at most 1 MiB before reading, whatever size the archive claims for the file. `from_reader` uses `ReadLimits::default()`; `from_reader_with_limits` takes others, built with `ReadLimits::new`, which lowers a part limit above the package limit to it.
- **Writing**: The `write()` method writes a well-formed ZIP archive with all parts, relationship files, and content types. With `package-any` it then writes the unrelated files as they are, and fails if one of their paths is also written as a part or relationships file.

### 4.2. Lazy loading: `ThreemfPackageLazyReader`

`ThreemfPackageLazyReader` (`threemf_package_lazy_reader.rs`) is designed for memory-constrained environments or when you only need to inspect package metadata without loading all data.

**How it works**:

- On construction, it only parses `[Content_Types].xml` and relationship files.
- Its `ReadLimits` apply `max_part_size` to each file read and `max_package_size` to everything the reader keeps over its life: what is read on construction and each file kept afterwards (the root model, and with `CacheAll` the sub-models, thumbnails, unknown parts and files that are not package parts). Reads that are not kept (everything read with `NoCache`, `with_model_xml`, `toolpath_layer`) get a fresh per-file budget.
- Models, thumbnails, and unknown parts are loaded **on-demand** via `with_model()`, `with_thumbnail()`, and `with_unknown_part()` callbacks. With `package-any`, the paths of the files that are not package parts are found on construction (`unknown_unrelated_part_paths()`) and their bytes are read with `with_unknown_unrelated_part()`.
- The `CachePolicy` controls whether loaded data is cached:
  - `CacheAll` — keeps sub-models, thumbnails and unknown parts after first access (good for repeated access).
  - `NoCache` — reads them from the ZIP on every access and drops them once the callback returns (best for memory-constrained, one-pass patterns).
  - Under both, the root model is kept once read (`root_model()` returns a reference), and so are the skipped-content reports of the models read.
- Raw XML access is also available via `with_model_xml()`, `with_relationships_xml()`, and `with_content_types_xml()` for string extraction without deserialization.

### 4.3. Package query API (`package/query.rs`)

The package-level query API extends the model-level query views to work across **all models** in a package (root + sub-models).

Examples:

- `get_models()` → iterates over all models with path information.
- `get_objects()` → iterates over all objects across all models.
- `get_mesh_objects()`, `get_components_objects()`, `get_boolean_shape_objects()`, `get_displacement_mesh_objects()` → iterate over the objects of one kind across all models; `get_any_shape_objects()` does the same for foreign shapes (`any` feature).
- `get_items()` → iterates over all build items across all models.
- `get_slice_stacks()` → iterates over all slice stacks across all models.

Each result includes an `origin_model_path` field indicating which model file the data came from.

### 4.4. Package builder (`package/builder.rs`)

`ThreemfPackageBuilder` assembles multiple models into a single 3MF package with correct ZIP structure, content types, and relationships.

**Responsibilities**:

- Validates that root and sub-model paths are unique and well-formed.
- Automatically generates content types and relationship files.
- Handles thumbnails and unknown parts (custom OPC parts).

### 4.5. ZIP internals (`package/domain/`)

- **`content_types.rs`** — `[Content_Types].xml` representation. Tracks default content types by file extension.
- **`relationship.rs`** — OPC relationship files. Tracks which part depends on which other part.
- **`thumbnail_handle.rs`** — Thumbnail image data with format detection (PNG, JPEG).
- **`zip_utils.rs`** — ZIP archive helpers: read ZIP entries to strings, discover relationship files, dispatch to XML deserializers.
- **`validator.rs` / `validator_rules.rs`** — Package validation rules.

### 4.6. Error handling (`package/error.rs`)

The `Error` enum is a unified error type for all package I/O operations, using `thiserror`. Its variants cover I/O and ZIP failures (`Io`, `Zip`), XML errors (`InstantXmlError`), reading and writing problems (`ReadError`, `WriteError`), thumbnails (`ThumbnailError`), missing parts (`ResourceNotFound`) and invalid part paths (`PathResourceError`).

---

## 5. Serialization Strategy

`instant-xml` is the only XML backend. The DOM-based `speed-optimized-read` backend (built on `serde-roxmltree`) was removed after 0.4.1.

- **Backend**: `instant-xml` crate (version 0.7.6).
- **Strategy**: Streaming XML parser. Reads XML incrementally without building a full DOM tree.
- **Pros**: Lower peak memory usage. Suitable for large files.
- **Fast paths**: List entries are read by `fast_item!` code that matches attributes by name and parses each value with `XmlValue::from_xml_bytes` (`types.rs`: `lexical-core` after trimming the XML whitespace around the value, which the schemas allow), instead of going through the derive's generic machinery. `Double`'s `FromXml` uses the same function. Entries are read strictly, as the schemas say: a missing required attribute or an invalid value fails the entry, and a failed entry fails its list (skipping it would shift the indices that triangles and other entries point to).
- **Fast list reading (`experimental-fast-read`)**: Before the text of a model or layer part goes to instant-xml, `xml/fast_lists.rs` finds the numerous lists (mesh, slice, displacement, beam lattice and toolpath segment entries) with `memchr`, builds their entries straight from the bytes, and parses a copy of the text without them; `xml_list!` and `xml_struct!` take the entries back by a marker attribute. Lists in any other form, and parts that already hold the marker name, are read by instant-xml alone, and a copy that fails to parse or leaves a list untaken is read again from the original text, so the result is the same. Without the feature, a stand-in module in `xml/mod.rs` reads with instant-xml alone.
- **Feature**: `read` (for deserialization), `write` (for serialization).

---

## 6. Extension Handling Philosophy

### 6.1. Always compiled

3MF extensions (Beam Lattice, Production, Materials, Slice, Boolean Operations, Displacement, Toolpath, Triangle Set) are **never** behind Cargo feature flags. They are always compiled into the crate. This is a deliberate design choice: 3MF is a specification-driven format, and the library must be able to read and write any valid 3MF file by default.

The extensions the library models are listed once, in `KNOWN_EXTENSIONS` ([threemf_namespaces.rs](src/threemf_namespaces.rs)). The `ThreemfNamespace` lookups, the prefixes declared on `<model>` and the prefixes reserved from foreign content are all derived from that list.

### 6.2. Namespace tracking

When a model is written, every namespace it uses is declared once, on `<model>`. All of this lives in [namespaces.rs](src/model/domain/namespaces.rs):

- **Known extensions**: `Model::used_namespaces()` reports the extensions the model uses (`uses_<ext>_ns` checks), plus the extensions listed in `requiredextensions` / `recommendedextensions`. `<model>` declares the prefixes of these from `KNOWN_EXTENSIONS`; the others are left out.
- **Nested elements**: Elements below `<model>` also list prefixes, so that they are valid XML when written on their own. Inside a model they declare nothing: the namespaces the model uses are already in scope, and the ones it does not use are left out.
- **Unknown extensions** listed in `requiredextensions` / `recommendedextensions` are declared on `<model>` with the prefix they were read with.
- **Foreign content** that uses a known 3MF namespace is found by the `ForeignContent` walk ([foreign/any.rs](src/model/domain/foreign/any.rs)) and declared on `<model>` too. `xml_struct!` and `xml_list!` generate the walk from each type's slot, child element and entry table fields, so it follows the type definitions. Foreign content in any other namespace declares it where it is written (see [Section 7.3](#73-writing)).

Nested elements are written by separate `ToXml` calls that only share the serializer, which can only hold `'static` prefixes. The document-wide information is therefore kept in two thread-local scopes for the duration of the `<model>` write: `DocumentScope` (a flag that a model is being written, so that nested elements declare nothing) and, with `any`, `DocumentPrefixes` (the unknown extension prefixes declared on `<model>`).

### 6.3. Unknown extensions

For forward compatibility, the library supports `ThreemfNamespace::Unknown { prefix, uri }`. If a 3MF file lists an extension the library does not recognize in `requiredextensions` or `recommendedextensions`, the namespace is kept during reading and declared again during writing.

The content of such extensions is not parsed into typed Rust structures. Without the `any` feature it is skipped when reading; with it, it is kept as foreign content and written back (see [Section 7](#7-foreign-content-any-feature)).

---

## 7. Foreign Content (`any` feature)

The 3MF schemas allow foreign content (`xs:any` / `xs:anyAttribute`, `namespace="##other"`) on most of their elements. Content is foreign to an element when it is in a namespace other than the element's own, the 3MF core namespace, "no namespace" and `xmlns`. With the `any` feature the library keeps this content when reading and writes it back.

### 7.1. Where foreign content is stored

Every type with an extension point has an always-present field ([foreign/any_extensions.rs](src/model/domain/foreign/any_extensions.rs)):

| Type                      | Used for                                                                                    |
| ------------------------- | ------------------------------------------------------------------------------------------- |
| `AnyExtensions`           | Elements that allow both foreign attributes and foreign child elements, such as `<object>`. |
| `AnyAttributeExtensions`  | Elements that only allow foreign attributes, such as `<metadata>` or `<vertices>`.          |
| `AnyElementExtensions`    | Elements that only allow foreign child elements, such as `<b:beams>`.                       |
| `ItemAttributeExtensions` | Foreign attributes of the entries of a list, such as each `<vertex>` of `<vertices>`.       |
| `ItemAnyExtensions`       | Foreign attributes and child elements of list entries, such as each `<b:beam>`.             |

The fields exist in every build, so struct literals compile the same way with and without the feature. Without `any` they are empty and zero-sized.

List entries are numerous and read in hot loops, so they do not carry their own field. The list element keeps one table that maps an entry's index to its foreign content, and only entries that have foreign content appear in it.

The content itself is owned ([foreign/any.rs](src/model/domain/foreign/any.rs)): `AnyAttribute` / `AnyAttributes` for attributes, and `AnyElement` / `AnyNode` for elements with their full subtree. Names are identified by namespace URI and local name; prefixes are only kept as hints. `AnyElement::encode` / `decode` convert to and from user types that implement `ToXml` / `FromXml`; `AnyAttributes::encode` / `decode` do the same for a set of attributes, which `decode` places on an element named by the caller, since attributes have no name of their own.

**Foreign object shapes.** An extension can replace an object's `<mesh>` or `<components>` with its own shape element. When an object has no known shape, its first foreign element is stored as `ObjectKind::Any`. Without the `any` feature such a shape is skipped, so `Object::kind` is `None`.

**Skipped content.** Reading reports the foreign content it drops ([foreign/skipped.rs](src/model/domain/foreign/skipped.rs)): all of it without the `any` feature, and with it the content the types have no place for (such as a foreign element where only foreign attributes are kept). The package readers record a `SkippedContent`, the set of dropped namespaces, for each model part: `ThreemfPackage::skipped_content` (also `package::query::get_skipped_content`) and `ThreemfPackageLazyReader::skipped_content(path)`. The readers drop content through `rt::keep_foreign_attribute` / `rt::keep_foreign_element`, which add to a thread-local recording that the package reader opens around each model part.

**Unbounded content (`any-unbounded-read`).** With this feature the readers also keep the content outside the `##other` rule that the type does not model: attributes and elements without namespace, in the core namespace or in the element's own namespace, and foreign content the slot has no storage for. `rt::keep_foreign_attribute` / `rt::keep_foreign_element` put it in an `UnboundedContent` of the slot (a boxed `unbounded` field, `None` until something is kept) or, for list entries, in a separate index table of the `ItemAttributeExtensions` / `ItemAnyExtensions`. Types without a slot (`()`) still drop it. It is read-only: the public API cannot add to it, and the writer never looks at it, so the files written stay within the schemas. `Model::unwritten_content` collects its namespaces with the same `ForeignContent` walk (in an "unwritten" mode of the `NamespaceCollector`), and `package::query::get_unwritten_content` lists it per model part. The content is no longer reported as skipped, since it was kept.

### 7.2. Reading

The generated readers match the listed attributes and child elements first. Anything else is captured if it is foreign to the element and the element has a slot for it, and skipped otherwise. List readers report the foreign content of each entry to the list's per-entry table.

### 7.3. Writing

Foreign attributes are written on the start tag of their element, together with the declarations of the namespaces they and the element's foreign children need. List elements declare the namespaces of their entries' foreign content on their own start tag, so that entries do not repeat them.

A namespace already in scope is reused. Otherwise the prefix hint is used if it is free, or a new `nsN` prefix is assigned. Prefixes of the known extensions and `xml` / `xmlns` are never assigned to foreign namespaces. Content added through the builders or the domain types is checked when written: an attribute or element that is not foreign to its element is an error.

### 7.4. Adding a slot

When the schema of a new type allows foreign content, add the field and wire it through the builder and the query views; the macros include it in the namespace walk. [AGENTS.md](../AGENTS.md) lists the steps and the macros to use.

---

## 8. Compact Type System

The 3MF specification defines many integer IDs and indices. The crate uses custom types to minimize memory usage and enforce spec constraints:

| Type                      | Description                          | Memory optimization                                                                  |
| ------------------------- | ------------------------------------ | ------------------------------------------------------------------------------------ |
| `ResourceId`              | `u32` alias for object/property IDs  | Standard size                                                                        |
| `OptionalResourceId`      | Optional `ResourceId`                | `Option<NonZeroU32>` — 4 bytes instead of 8                                          |
| `OptionalResourceIndex`   | Optional `ResourceIndex`             | Sentinel `u32` (`u32::MAX`) — 4 bytes instead of 8                                   |
| `StrResource`             | String value                         | `CompactString` — inline small strings, no heap allocation for ≤24 bytes             |
| `PathResource`            | Package-internal path                | Validated, normalized path with spec-compliant rules                                 |
| `Double`                  | `f64` newtype                        | Uses `lexical-core` for fast parsing, avoids `std::str::parse` overhead              |
| `Color`                   | sRGB color                           | 4 bytes (`u8` x 4), supports `#RRGGBB` and `#RRGGBBAA`                               |
| `UuidResource`            | UUID string                          | Optional `uuid` crate feature for validation; stores as string when feature disabled |
| `ResourceIdCollection`    | Space-delimited `ResourceId` list    | Thin wrapper over `Vec<u32>` with custom XML serialization                           |
| `ResourceIndexCollection` | Space-delimited `ResourceIndex` list | Thin wrapper over `Vec<u32>` with custom XML serialization                           |

These types are defined in `model/domain/types.rs` and are reused throughout the domain model.

---

## 9. Feature Flag Architecture

The crate uses Cargo features to control compilation of serialization, package I/O and foreign content.

### 9.1. Feature categories

| Category            | Features                                            | Description                                                                         |
| ------------------- | --------------------------------------------------- | ----------------------------------------------------------------------------------- |
| **Serialization**   | `write`, `read`                                     | XML serialization and deserialization of the 3MF types.                             |
| **Package I/O**     | `package-write`, `package-read`, `package-lazy-read`, `package-any` | Controls which ZIP I/O types and methods are compiled; `package-any` also keeps the archive files that are not package parts.                              |
| **Foreign content** | `any`, `any-unbounded-read` | Keeps foreign XML content when reading and writes it back; `any-unbounded-read` also keeps the content outside the `##other` rule, read-only (see [Section 7](#7-foreign-content-any-feature)). |
| **Utility**         | `uuid`                                              | Enables UUID validation for Production extension data.                              |
| **Experimental**    | `experimental-fast-read` | Reads the numerous lists with a byte scanner before instant-xml (see [Section 5](#5-serialization-strategy)); may change or be removed in a minor release. |

### 9.2. Default features

```toml
default = [
    "package-write",
    "package-read",
    "package-lazy-read",
    "write",
    "read",
]
```

This gives users a full-featured crate with eager + lazy reading and writing out of the box. `any` and `uuid` are opt-in.

### 9.3. Feature dependencies

```
package-write                    # requires write
package-read                     # requires read
package-lazy-read                # requires package-read
experimental-fast-read           # requires read
```

### 9.4. Gating pattern

The crate uses `#[cfg(any(feature = "...", ...))]` extensively:

- On `mod` declarations to hide entire modules.
- On `impl` blocks to hide methods.
- On `pub use` re-exports to hide public types.
- On `#[cfg_attr(feature = "...", derive(...))]` to attach serialization derives conditionally, which keeps the domain type definitions clean.

This ensures that the crate compiles cleanly with minimal feature sets and that users do not see APIs they cannot use. Foreign content fields are the one exception: they always exist (see [Section 7.1](#71-where-foreign-content-is-stored)).

---

## 10. Safety Policy

The crate explicitly forbids unsafe code. This is enforced at the crate root:

```rust
#![forbid(unsafe_code)]
```

This is a hard architectural boundary. All serialization, ZIP I/O, XML parsing, and data processing is implemented with safe Rust abstractions. No unsafe code is permitted or required.

---

## 11. Testing & Quality

### 11.1. Unit tests

Tests are embedded in the source files using `#[cfg(test)]` modules. This keeps tests close to the code they exercise. For example:

- `model/domain/model.rs` contains `mod write_tests` and `mod memory_optimized_read_tests`.
- `model/domain/object.rs` contains `mod any_shape_tests` for foreign object shapes.
- `package/threemf_package.rs` contains tests for reading, writing, round-tripping, and namespace tracking.
- `package/threemf_package_lazy_reader.rs` contains tests for lazy loading, caching, and string extraction.

### 11.2. Integration tests

- `threemf2/tests/` holds end-to-end tests per area (core, production, beam lattice, slice, material, displacement, boolean, toolpath), round-trip tests, and the foreign content tests (`any_io`, `any_items_io`).
- The separate `threemf2-tests` crate uses real-world 3MF files (some stored in Git LFS) for third-party compatibility.
- `threemf2-xsd-validation` validates written models against the 3MF XSD schemas.

### 11.3. CI requirements

- All code must pass `cargo fmt --all -- --check`.
- All code must pass `cargo clippy --all-targets --all-features -- -D warnings` (warnings are treated as errors).
- Tests should run with `cargo test --all-features`.

### 11.4. Benchmarks

Performance benchmarks are in `threemf2-benches`. They measure reading (single models, multi-model packages, slices) and writing of packages, and compare reading with `lib3mf` and `lib3mf_rs`. Running them with `--features any` measures the cost of keeping foreign content.

### 11.5. Releases

Only `threemf2` is published to crates.io; the other workspace crates have `publish = false` and use it by path. Releases are made with cargo-smart-release:

- Commit messages follow Conventional Commits (`feat:`, `fix:`, `!` for breaking changes), and `cargo changelog` turns them into [`CHANGELOG.md`](CHANGELOG.md), which is polished by hand before each release.
- The version bump and the changelog are prepared in a pull request; `cargo smart-release threemf2 -u --execute` on `main` then publishes the crate, tags it `threemf2-v<version>` and creates the GitHub release.
- The latest `threemf2-v*` tag marks what is already released, so every release must be tagged.

The step-by-step procedure is in [`AGENTS.md`](../AGENTS.md#releases).

---

## 12. Code Conventions

- **Imports**: Grouped as external crates → internal modules → `std`.
- **Feature gates**: Use `#[cfg(feature = "...")]` on imports and modules.
- **Naming**: `snake_case` for files and functions, `PascalCase` for types and enums, `SCREAMING_SNAKE_CASE` for constants.
- **Documentation**: All public APIs must have doc comments (`///`). File paths are referenced as `[Type](src/path/file.rs)`.
- **Error handling**: Use `thiserror` for error types. Prefer `Result` over panics for recoverable errors.
- **No doc tests**: The project does not add runnable doc tests.
- **Tests**: Use `pretty_assertions` for better test failure messages.

---

## 13. How to Navigate the Codebase

**If you want to...**

- **Add a new 3MF extension** → Add its namespace, prefix and `ThreemfNamespace` variant to `threemf_namespaces.rs` and the variant to `KNOWN_EXTENSIONS`, add domain types in `model/domain/` (with foreign content slots where the schema allows them), update `Model::used_namespaces()`, add query views in `model/query.rs`, and add builder support in `model/builder.rs`. [AGENTS.md](../AGENTS.md) has the full checklist.
- **Change serialization behavior** → Look at the type's `#[cfg_attr(...)]` derives, or, for types with foreign content, its `xml_struct!` / `xml_list!` / `fast_item!` invocation and the macros in `model/domain/xml/` (`struct_macro.rs`, `list.rs`, `item.rs`).
- **Work on foreign content** → Read `model/domain/foreign/any.rs` (owned content, reading and writing) and `any_extensions.rs` (the slot types and the builder and view macros).
- **Add a new package I/O feature** → Feature-gate the new code in `package/mod.rs`, add methods to `ThreemfPackage` or `ThreemfPackageLazyReader`, add tests in the same file.
- **Add a new query API** → Add the view struct in `model/query.rs` (or `package/query.rs` for cross-model queries), add a public function that returns it.
- **Fix a bug in type parsing** → Look at `model/domain/types.rs` for the custom type definitions (`Double`, `Color`, `OptionalResourceId`, etc.).
- **Understand the ZIP format handling** → Read `package/domain/zip_utils.rs`, `content_types.rs`, and `relationship.rs`.
- **Add a builder feature** → Extend `model/builder.rs` or `package/builder.rs`. Follow the existing builder pattern with `&mut self` chaining and validation at `build()` time.

---

## 14. Related Documents

- [`README.md`](../README.md) — User-facing documentation, feature flag guide, examples.
- [`AGENTS.md`](../AGENTS.md) — Development guide for coding agents: build commands, test commands, code style, extension and foreign content checklists.
- [`CHANGELOG.md`](CHANGELOG.md) — Release history, generated by `cargo changelog` from the commit messages and polished by hand (Keep a Changelog style).
- [3MF Specification](https://3mf.io/specification/) — Official 3MF specification.
- [Open Packaging Conventions](https://standards.iso.org/ittf/PubliclyAvailableStandards/c061796_ISO_IEC_29500-2_2012.zip) — ZIP/OPC format specification.
