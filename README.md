# threemf2

Library for reading and writing 3MF (3D Manufacturing Format) packages with both eager and lazy loading support.

This repository uses a Cargo workspace with `threemf2` (main crate), `threemf2-benches` (benchmarks), and `threemf2-tests` (integration tests with large data). The `threemf2` crate provides a compact core model representation and I/O helpers for reading/writing 3MF packages with multiple loading strategies optimized for different use cases.

This crate is **100% safe Rust** — it explicitly forbids unsafe code (`#![forbid(unsafe_code)]`).

[![CI](https://github.com/vshashi01/threemf2/actions/workflows/CI.yml/badge.svg)](https://github.com/vshashi01/threemf2/actions/workflows/CI.yml) [![codecov](https://codecov.io/gh/vshashi01/threemf2/graph/badge.svg?token=O1EHCUZLT4)](https://codecov.io/gh/vshashi01/threemf2) [![docs.rs](https://docs.rs/threemf2/badge.svg)](https://docs.rs/threemf2)

## Supported 3MF Extensions and Maximum Supported Versions

| 3MF Specifications | Type      | Read<sup>1</sup> |  Write<sup>2</sup>   | Current supported version |
| ------------------ | --------- | :--------------: | :------------------: | ------------------------: |
| 3MF Core Spec      | Core      |       MUST       |         MUST         |                     1.3.0 |
| Triangle Set       | Extension |       MUST       |       OPTIONAL       |           Core Spec 1.3.0 |
| Production         | Extension |       MUST       |       OPTIONAL       |                     1.1.2 |
| Beam Lattice       | Extension |       MUST       |       OPTIONAL       |                     1.2.0 |
| Boolean Operations | Extension |       MUST       |       OPTIONAL       |                     1.1.1 |
| Slice              | Extension | MUST<sup>3</sup> | OPTIONAL<sup>3</sup> |                     1.0.2 |
| Materials          | Extension | MUST<sup>4</sup> | OPTIONAL<sup>4</sup> |                     1.2.1 |
| Displacement       | Extension | MUST<sup>5</sup> | OPTIONAL<sup>5</sup> |                     1.0.0 |
| Toolpath           | Extension | MUST<sup>6</sup> | OPTIONAL<sup>6</sup> |                     1.0.0 |

**Note: This library is still in active development, expect frequent API changes!!**

**Note<sub>1</sub>: Reading these data is currently MUST, which means if the data exists in the 3MF Model the library will automatically read it.**

**Note<sub>2</sub>: Writing these data is currently optional however they are available by default in the mapping of the Rust types and are not conditionally compiled out.**

**Note<sub>3</sub>: Slice extension data are read and written always as optional fields however the query and builder APIs are not stabilized hence expect future API changes.**

**Note<sub>4</sub>: Material extension data are read and written always as optional fields however the query and builder APIs are not stabilized hence expect future API changes. All display specific material properties defined in this extension are not supported currently.**

**Note<sub>5</sub>: Displacement extension data are read and written always as optional fields however the query and builder APIs are not stabilized hence expect future API changes.**

**Note<sub>6</sub>: Toolpath extension: the toolpath resource and the `tp:toolpathid` build attribute of the model document are read and written. Layer parts are kept as bytes in `ThreemfPackage::toolpath_layers`; `Layer::from_xml` / `package::query::get_toolpath_layer` parse them and `model::builder::LayerBuilder` builds them and `ThreemfPackageBuilder::add_toolpath_layer` writes them with their relationship. The deprecated draft namespace `http://schemas.microsoft.com/3dmanufacturing/toolpath/2019/05` and its layer relationship type are not supported and will not be: content in that namespace reads as foreign content. With the `any` feature it is kept (in the `any_extensions` of `<resources>` and `<build>`), and its layer parts are kept in `ThreemfPackage::unknown_parts`, so it is up to the user to migrate such files to the 1.0.0 namespace. The query and builder APIs are not stabilized.**

## Overview

threemf2 provides:

- **Core Data Structures**: Complete 3MF model representation ([`Model`](src/model/domain/model.rs), [`Object`](src/model/domain/object.rs), [`Mesh`](src/model/domain/mesh.rs), etc.)
- **Multiple Loading Strategies**:
  - [`package::ThreemfPackage`](src/package/threemf_package.rs) - Eager loading for complete data access
  - [`package::ThreemfPackageLazyReader`](src/package/threemf_package_lazy_reader.rs) - Lazy loading for memory-constrained environments
- **Flexible I/O**: Support for reading/writing 3MF packages with different performance characteristics
  - Easy reading of data through query APIs.
  - Easy creation of 3MF Model through builder APIs. See [`builder_example.rs`](examples/builder_example.rs) for the most basic starter guide.
- **Extension Support**: All 3MF extensions (Production, Beam Lattice, etc.) are always available — they are not behind feature flags because spec compliance is a core goal.
- **Custom Parts**: Support for known parts (thumbnails) and unknown parts (custom XML data). Files that a relationship points to are kept as unknown parts; other files in the archive, such as PrusaSlicer's `Metadata/Slic3r_PE.config`, are dropped when reading, or kept as unrelated parts with the `package-any` feature
- **Foreign Content** (`any` feature): XML from extensions this library does not model (`xs:any` / `xs:anyAttribute`) is kept when reading and written back, and can be read, added or changed through the query and builder APIs

## Quick Start

### Reading a 3MF file

```rust
use std::fs::File;
use threemf2::package::ThreemfPackage;

let file = File::open("model.3mf")?;
let package = ThreemfPackage::from_reader(file, true)?;

// Access the root model
let model = &package.root;

// Iterate over all mesh objects in the package
for mesh in threemf2::package::query::get_mesh_objects(&package) {
    println!("Object {} has {} vertices and {} triangles",
        mesh.view.id(),
        mesh.view.vertex_count(),
        mesh.view.triangle_count()
    );
}
```

### Reading files you do not trust

A ZIP entry can unpack to far more than its compressed size (a "zip bomb"). The package readers count the bytes they actually unpack and fail with `Error::ReadLimitExceeded` once a file or the whole package passes its limit. `from_reader` allows 1 GiB per file and 4 GiB per package; set lower limits with `from_reader_with_limits` when reading uploads or other untrusted input:

```rust
use threemf2::package::{ReadLimits, ThreemfPackage};

let limits = ReadLimits::new(64 << 20, 256 << 20);
let package = ThreemfPackage::from_reader_with_limits(file, true, limits)?;
```

`ThreemfPackageLazyReader::from_reader_with_limits` applies the file limit to each file it reads and the package limit to everything it keeps: what it reads when opening the package and each file it keeps afterwards.

Leave the `experimental-fast-read` feature off when reading untrusted input (see [its caveats](#caveats-of-experimental-fast-read)).

### Building a 3MF file

```rust
use threemf2::model::builder::{ModelBuilder, ObjectType, Unit};
use threemf2::package::ThreemfPackageBuilder;

let mut builder = ModelBuilder::new(Unit::Millimeter, true);
builder.add_build(None).unwrap();

let obj_id = builder
    .add_mesh_object(|obj| {
        obj.object_type(ObjectType::Model);
        obj.add_vertices(&[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]]);
        obj.add_triangle(&[0, 1, 2]);
        Ok(())
    })
    .unwrap();

builder.add_build_item(obj_id).unwrap();

let model = builder.build().unwrap();

let mut package_builder = ThreemfPackageBuilder::new();
package_builder.set_root_model(model);
let package = package_builder.build().unwrap();

let mut bytes: Vec<u8> = vec![];
package.write(std::io::Cursor::new(&mut bytes)).unwrap();
```

### Foreign extension content

With the `any` feature, elements and attributes in other namespaces are kept wherever the 3MF schemas allow them (objects, meshes, vertices, build items, materials, slices, ...). Each type has an `any_extensions` field, and list types such as vertices also keep the content of each entry. Without the feature, these containers stay empty and foreign content is skipped when reading. The package readers report the namespaces of the skipped content per model part (`ThreemfPackage::skipped_content`, `package::query::get_skipped_content`, `ThreemfPackageLazyReader::skipped_content`), so you can tell when enabling `any` would keep it.

Foreign content is held as [`AnyElement`](threemf2/src/model/domain/foreign/any.rs) and `AnyAttribute` values:

```rust
use threemf2::model::domain::any::AnyElement;

const ACME_NS: &str = "http://acme.example/3mf/labels/2026";

let label = AnyElement::new(ACME_NS, "label")?
    .with_prefix_hint("acme")
    .with_attribute(ACME_NS, "code", "42")?
    .with_text("Print with brim");

builder.add_mesh_object(|obj| {
    // ...
    obj.any_attribute(ACME_NS, "batch", "A-17")?
        .any_element(label)?;
    Ok(())
})?;

// Reading it back through the query API
for object in threemf2::model::query::get_objects_from_model(&package.root) {
    let batch = object.any_attribute(ACME_NS, "batch");
    for element in object.any_elements_in(ACME_NS) {
        // ...
    }
}
```

- **Typed extensions**: `AnyElement::encode(&value)` and `element.decode::<T>()` convert between an `AnyElement` and your own struct deriving `instant_xml::ToXml` / `FromXml` (use the same `instant-xml` version as this crate). Foreign attributes work the same way with `AnyAttributes::encode(&value)` and `attributes.decode::<T>(ns, name)`, where `ns` / `name` give the element the attributes are on (add an encoded set with `AnyAttributes::extend`). See [`extension_element.rs`](threemf2/examples/extension_element.rs).
- **Namespaces**: foreign content must not use the 3MF core namespace, or the namespace of the extension element that holds it. Its namespaces are declared when written; `with_prefix_hint` picks the prefix, and the prefixes of unknown extensions listed in `requiredextensions` / `recommendedextensions` are reused.
- **Foreign object shapes**: an object whose shape is a foreign element (instead of a mesh, components or a boolean shape) is read as `ObjectKind::Any`. Build one with `ModelBuilder::add_any_shape_object`, and query them with `get_any_shape_objects`.
- **Mutable access**: builders give `*_any_extensions_mut()` accessors for each slot, for example `vertices_any_extensions_mut()` on a mesh, and the query views have the matching `*_any_extensions()` getters.
- **Cost**: keeping foreign content makes reading a few percent slower on files with many small elements (many objects or build items), even when they have no foreign content.

## Performance Options

- **Memory-Optimized-Read**: Lower memory usage, good for large files.
- **Lazy Loading**: Defers loading until accessed, best for inspection-only use cases

Key types and files:

- Core model types in [src/model/domain/](src/model/domain/) — `model`, `object`, `resources`, `mesh`, `transform`, etc.
- [`package::ThreemfPackage`](src/package/threemf_package.rs) — eager loading entry point
- [`package::ThreemfPackageLazyReader`](src/package/threemf_package_lazy_reader.rs) — lazy loading entry point

## Cargo Features

This crate uses optional Cargo features to control functionality. Enable only what you need.

### Core Serialization Features

- `write` — Enable writing 3MF data (adds `ToXml` derive to all 3MF types using `instant_xml`)
- `read` — Enable memory-efficient reading (adds `FromXml` derive to all 3MF types using `instant_xml`)

### Package I/O Features

- `package-write` — Package writing with ZIP creation (requires `write`)
- `package-read` — Package reading with memory optimization (requires `read`)
- `package-lazy-read` — Lazy loading functionality (requires `package-read`)

### Extension Content Features

- `any` — Keep foreign XML content (`xs:any` / `xs:anyAttribute`) when reading and write it back, and enable the `AnyElement` API and foreign object shapes (`ObjectKind::Any`). Not enabled by default.
- `any-unbounded-read` — With `any`, also keep the unknown content that the schemas' `##other` rule excludes, such as an unmodelled attribute of an extension element (`displaypropertiesid` on `<m:colorgroup>`), an unprefixed attribute or an element in the parent's own namespace. It is read-only (`UnboundedContent`, through `unbounded()` on the slots and tables and `unbounded_content()` on the views) and is never written, so that the files written stay within the schemas; `Model::unwritten_content` and `package::query::get_unwritten_content` list what writing drops. Not enabled by default.

### Package Content Features

- `package-any` — Keep the files of the archive that are not package parts (neither `[Content_Types].xml`, a relationships file nor the target of a relationship), such as PrusaSlicer's `Metadata/Slic3r_PE.config`. They are read into `ThreemfPackage::unknown_unrelated_parts` (`package::query::get_unknown_unrelated_parts`; `unknown_unrelated_part_paths` and `with_unknown_unrelated_part` on the lazy reader), written back as bytes, and can be added with `ThreemfPackageBuilder::add_unknown_unrelated_part`. Not enabled by default.

### Utility Features

- `uuid` — Enable UUID validation for Production extension data (requires the `uuid` crate)

### Experimental Features

These may change or be removed in a minor release.

- `experimental-fast-read` — Read the numerous lists (mesh, slice, displacement and beam lattice entries, and the entries of toolpath layer segments) straight from the bytes before the text goes to instant-xml, about 3× faster for mesh, slice and toolpath layer files. Used by the package readers and `Layer::from_xml`; lists in any other form are read as before, and the models read are the same. Requires `read`. Not enabled by default. See the caveats below.

#### Caveats of `experimental-fast-read`

**Use it only for files you trust.** The byte scanner is new code. It is fuzzed, and it gives up on anything it does not fully understand, but it has not had the testing that instant-xml has. Its worst case also costs more than reading without it: when a list it marked is not taken by the reader (for example a list inside foreign content, or a prefix bound to another namespace in a child element), or when the marked copy fails to parse, the whole part is read again from the original text. Such a file takes up to about twice as long to read, and holds a copy of the part's text next to the original while it is read. The scanner's work grows in step with the part's size, so [`ReadLimits`](#reading-files-you-do-not-trust) bounds it too, but at about twice the cost of reading without the feature; set the limits with that in mind. For uploads and other untrusted input, read without this feature.

**Unmodelled content loses the speed-up.** The scanner reads a list only if every entry has nothing but the attributes the library models. One unknown attribute or child element on any entry, such as PrusaSlicer's painting data (`slic3rpe:mmu_segmentation` on `<triangle>`) or other foreign content, leaves the whole list to the generic reader. The time spent scanning the list up to that entry is lost, and the list's text stays in the copy, so reading needs more memory. Reading `prusa-iron_giant.3mf` (2.4 million triangles, a 197 MB model part):

| Model part | Without the feature | With the feature |
|---|---|---|
| As exported, no painting | 1990 ms | 650 ms |
| Every triangle painted | 2379 ms | 1958 ms (only the vertices are scanned) |
| Only the last triangle painted | 1869 ms | 1172 ms |

In these files, painting takes away most of the gain without making reading slower than without the feature.

### Default Features

`package-write`, `package-read`, `package-lazy-read`, `write`, `read`

### Feature Combinations

```toml
# Basic reading (default features)
threemf2 = "0.5.0"

# Full I/O with lazy loading (default)
threemf2 = { version = "0.5.0", features = ["package-lazy-read"] }

# Memory-constrained environments
threemf2 = { version = "0.5.0", features = ["package-lazy-read"], default-features = false }

# With UUID validation
threemf2 = { version = "0.5.0", features = ["uuid"] }

# Keep foreign extension content
threemf2 = { version = "0.5.0", features = ["any"] }
```

## Examples

The [examples/](examples/) directory contains runnable examples for different use cases:

- **`write.rs`** — Create and write 3MF packages
- **`builder_example.rs`** — Using ModelBuilder for ergonomic model construction
- **`builder_beamlattice_example.rs`** — Building models with beam lattice extensions
- **`unpack.rs`** — Lazy loading with `ThreemfPackageLazyReader`
- **`package_read.rs`** — Memory-efficient reading
- **`string_extraction.rs`** — Access raw XML content
- **`beamlattice_write.rs`** — Working with beam lattice extensions
- **`query_example.rs`** — Using the query API to inspect package contents
- **`boolean_write.rs`** — Creating boolean shape objects
- **`slice_write.rs`** — Creating slice stack data
- **`extension_element.rs`** — Adding a typed foreign extension element to an object and reading it back (`any` feature)
- **`toolpath.rs`** — Writing a Toolpath extension resource and its layer parts with `LayerBuilder`, then reading the layers back through `LayerView`

Run examples with:

```bash
cargo run --example write --features package-write
cargo run --example unpack --features package-lazy-read
cargo run --example query_example --features package-read,uuid
cargo run --example extension_element --features any
cargo run --example toolpath
```

## Benchmarks

The benchmarks use Criterion.rs as the benchmark harness on stable Rust channel.
Benchmarks are located in the `threemf2-benches` crate. To run them, use `cargo bench --package threemf2-benches`. The files used for the benchmarks are on Git LFS, so ensure `git lfs` is enabled.

- **reader** — Benchmarks deserializing a large model file directly.
- **threemf_reader_multi** — Benchmarks reading mesh packages of different sizes with `ThreemfPackage`.
- **threemf_reader_slices** — Benchmarks reading packages with slice data.
- **threemf_writer** — Benchmarks the writer method on a full 3MF package.
- **beam_lattice** — Benchmarks reading a generated model with a large beam lattice (100,000 beams and 100,000 balls).

Enable the `any` feature of `threemf2-benches` (`--features any`) to measure reading with foreign content kept.

## Fuzzing

The `threemf2-fuzz` crate has fuzz targets for the readers, run with [cargo-fuzz](https://github.com/rust-fuzz/cargo-fuzz) on a nightly toolchain. It is kept out of the workspace, so the stable builds do not need libFuzzer.

- **model** — Reads arbitrary text as a model with instant-xml; it must never panic.
- **layer** — Reads arbitrary text as a toolpath layer; `Layer::from_xml` must give the same result as instant-xml alone.
- **package** — Reads arbitrary bytes as a package with the eager and the lazy reader, under small read limits; they must never panic.
- **fast_read** — Reads arbitrary text as the root model of a package and checks it against instant-xml alone (requires `--features experimental-fast-read`).

Run a target from the repository root, starting from its seed files:

```bash
cargo install cargo-fuzz
mkdir -p threemf2-fuzz/corpus/fast_read
cargo +nightly fuzz run --fuzz-dir threemf2-fuzz --features experimental-fast-read fast_read threemf2-fuzz/corpus/fast_read threemf2-fuzz/seeds/model
```

The seeds are in `threemf2-fuzz/seeds/` (`model` for `model` and `fast_read`, `layer`, `package`). libFuzzer saves the new inputs it finds in the first folder, `threemf2-fuzz/corpus/<target>`, which git ignores and which must exist before the run. Pass `-- -max_total_time=<seconds>` to stop after a while. Crashing inputs are saved in `threemf2-fuzz/artifacts/<target>/`. On Windows (MSVC), the MSVC folder with `clang_rt.asan_dynamic-x86_64.dll` (`VC\Tools\MSVC\<version>\bin\Hostx64\x64`) must be on `PATH`.

## API Overview

### Core Data Structures

- `Model` — Root 3MF model with resources and build configuration
- `Object` — 3D objects (meshes, component assemblies, boolean shapes, or displacement meshes)
- `ToolpathResource` — Toolpath extension resource: laser sources, process profiles and layer part references
- `toolpath_layer::Layer` — Toolpath extension layer part: segments of points, 3D/6D points and hatches
- `Mesh` — Triangle mesh geometry with vertices and triangles
- `Component` — Object references with transforms (for assembly objects)
- `Build` — Defines which objects should be printed

### Package I/O

- `ThreemfPackage` — Eager loading — loads all data upfront into memory
- `ThreemfPackageLazyReader` — Lazy loading — loads metadata first, defers model data until accessed

### Query APIs

- `model::query` — Model-level queries: iterate over objects, meshes, build items, slice stacks, materials, etc.
- `package::query` — Package-level queries: iterate over all objects/meshes/items across root and sub-models

### Builder APIs

- `model::builder` — Programmatically construct `Model` instances with automatic ID management and extension detection
- `package::builder` — Assemble multiple models into a complete 3MF package with proper ZIP structure, content types, and relationships

## Building & Testing

### Requirements

- Rust 1.89.0 or later (2024 edition)
- Cargo package manager

### Build Commands

```bash
# Build with all features
cargo build --all-features

# Check formatting and linting
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
```

### Testing

```bash
# Run all tests in the workspace (includes threemf2, threemf2-tests)
cargo test

# Run tests for specific crates
cargo test --package threemf2  # Core tests (CI-focused)
cargo test --package threemf2-tests  # Integration tests with large data (requires Git LFS)

# Install cargo-all-features and run tests for multiple feature combinations at once
cargo all-features test

# Run benchmarks
cargo bench --package threemf2-benches
```

## Contributing

Contributions are welcome.

- Open an issue to discuss major changes or report bugs.
- Fork the repo and create a feature branch.
- Add tests that exercise new behavior (tests may be feature-gated).
- Run tests locally with all possible features, preferably use `cargo all-features test`.
- Add or update an example.
- Add or update the documentation.
- See [`ARCHITECTURE.md`](ARCHITECTURE.md) for a detailed guide to the crate structure.
- Submit a pull request with a clear description and link to any related issue.

### AI-Assisted Contributions

We welcome contributions created with the assistance of AI tools. However, all contributors must:

- **Clearly disclose AI assistance** in your pull request description and commit messages.
- **Provide due diligence** by:
  - Testing the code thoroughly (run all tests with `cargo-all-features`, see above).
  - Reviewing the generated code for correctness and adherence to project conventions.
  - Understanding what the code does and why it works.
  - Ensuring the contribution follows the project's style and patterns.
- **Take responsibility** for the final code quality and functionality.

AI tools can be excellent for productivity, but human oversight and understanding remain essential for maintaining code quality.

By contributing you agree to license your contributions under MIT or Apache 2.0 licenses.

## License

This project and its source code are released under [MIT](/LICENSE-MIT) or [Apache 2.0](/LICENSE-APACHE) licenses.
