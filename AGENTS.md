# AGENTS.md - Development Guide for Coding Agents

## Build & Test Commands

- **Build**: `cargo build --all-features`
- **Test all**: `cargo test --all-features`
- **Test lazy reader**: `cargo test --features package-lazy-read`
- **Test foreign content**: `cargo test --features any`
- **Test feature combinations**: `cargo all-features test` (requires `cargo-all-features`)
- **Run benchmarks**: `cargo bench --package threemf2-benches` (add `--features any` to measure with foreign content kept; data files are on Git LFS)
- **Run examples**: `cargo run --example write --features package-write`
- **Lint/Format check**: `cargo fmt --all -- --check && cargo clippy --all-targets --all-features -- -D warnings`
- **Format code**: `cargo fmt --all`
- **MSRV**: 1.89.0 (Rust 2024 edition)

## Code Style & Conventions

- **Imports**: Group external crates, internal modules, and then std; use feature-gated imports (`#[cfg(feature = "...")]`)
- **Features**: Feature flags gate reading, writing and package I/O; gate code with `#[cfg(feature = "...")]`
- **3MF Extensions**: Current and future 3MF extensions are not gated as features - they are always available. When adding an extension:
  - In [threemf_namespaces.rs](threemf2/src/threemf_namespaces.rs), add its `_NS` and `_PREFIX` constants and a `ThreemfNamespace` variant with arms in `uri()` and `prefix()`
  - Add the variant to `KNOWN_EXTENSIONS`, so that `<model>` declares its prefix, the namespace lookups find it, and the prefix is never assigned to foreign content
  - Add a `uses_<ext>_ns` check to `Model::used_namespaces` in [model.rs](threemf2/src/model/domain/model.rs), so that the prefix is declared only when the document uses the extension
  - Give each new type a foreign content slot wherever the schema allows `xs:any` / `xs:anyAttribute` (see Foreign content below)
- **Derive macros**: Feature-gate serialization derives (`#[cfg_attr(feature = "write", derive(ToXml))]`, etc.)
- **XML macros**: Types with foreign content slots implement their XML with the crate's macros instead of derives:
  - `xml_struct!` ([xml_struct.rs](threemf2/src/model/domain/xml_struct.rs)) for elements with attributes and child elements
  - `xml_list!` ([xml_item.rs](threemf2/src/model/domain/xml_item.rs)) for numerous list elements such as `<vertices>`
  - `fast_item!` / `xml_item!` ([xml_item.rs](threemf2/src/model/domain/xml_item.rs)) for their entries
- **Foreign content (`any` feature)**: Wherever the 3MF schemas allow `xs:any` / `xs:anyAttribute`, the type has an `any_extensions` field (`AnyExtensions`, `AnyAttributeExtensions` or `AnyElementExtensions`) and list types keep per-entry content in an `ItemAttributeExtensions` or `ItemAnyExtensions` table. These fields always exist and stay empty without the `any` feature. When adding a slot:
  - Expose it in the builder ([builder.rs](threemf2/src/model/builder.rs)) and the query views ([query.rs](threemf2/src/model/query.rs)) with the macros in [any_extensions.rs](threemf2/src/model/domain/any_extensions.rs):
    - A builder or view of the element that owns an `AnyExtensions` slot gets `any_extensions_builder_methods!` (`any_attribute` / `any_element`) or `any_extensions_view_methods!` (the view needs an inherent `fn any_extensions(&self) -> &'a AnyExtensions`)
    - Slots of child elements, list entries and per-entry tables get a `&mut` builder accessor (`foreign_content_accessor!`) and a view getter (`foreign_content_getters!`)
  - Add it to the namespace walk in `foreign_namespaces::Collector` in [model.rs](threemf2/src/model/domain/model.rs), so the known 3MF namespaces its content uses are declared on `<model>` (other foreign namespaces are declared where the content is written)
- **Metadata groups**: Types with a `<metadatagroup>` (`Object`, build `Item`) expose it the same way everywhere:
  - The builder keeps the entries and a `metadata_group_any_extensions` field, offers `add_metadata` and `metadata_group_any_extensions_mut`, and builds the group with `MetadataGroup::from_parts` (no group without entries)
  - The view gets `metadata_group_view_methods!` in [query.rs](threemf2/src/model/query.rs) (`metadata_count`, `metadata_iter`, `metadata_group_any_extensions`)
  - A new object kind needs both: its builder carries the metadata group fields, and its view gets `metadata_group_view_methods!` and `any_extensions_view_methods!`, as `AnyShapeObjectView` does
- **Lazy Loading**: Use `with_model()` pattern for accessing models; prefer `CachePolicy::NoCache` for memory-constrained environments
- **Error handling**: Use `thiserror` for error types; see [error.rs](threemf2/src/package/error.rs) for the Error enum pattern
- **Naming**: Snake_case for files/functions, PascalCase for types/enums, SCREAMING_SNAKE_CASE for constants
- **Tests**: Integration tests in `tests/` with feature gates; use `pretty_assertions` for test assertions; no doc tests are added
- **Documentation**: Add doc comments (`///`) for public APIs; reference file paths as `[Type](src/path/file.rs)`
- **Changelog**: Maintain Changelog.md following [Keep a Changelog](https://keepachangelog.com/en/1.0.0/) format; update for each release with categorized changes (Added, Changed, Fixed, etc.)
- **Clippy**: Code must pass `clippy --all-targets --all-features -- -D warnings` (warnings are errors in CI)

## Project Structure

The workspace has the `threemf2` crate plus `threemf2-tests` (integration tests with large Git LFS data), `threemf2-benches`, `threemf2-thumbnail` and `threemf2-xsd-validation`.

- `threemf2/src/model/domain/`: Core 3MF data structures (model, object, mesh, resources, build, beamlattice, slice, material, etc.), foreign content (`any`, `any_extensions`) and the XML macros
- `threemf2/src/model/builder.rs`, `threemf2/src/model/query.rs`: Model builder and query views
- `threemf2/src/package/`: Package I/O (ThreemfPackage, ThreemfPackageLazyReader, package builder, query helpers)
- `threemf2/tests/`: Integration tests (core_io, production_io, beamlattice_io, slice_io, material_io, displacement_io, boolean_io, any_io, any_items_io, roundtrip)
- `threemf2/examples/`: Feature-specific examples (write, unpack, package_read, builder, query, extension_element, etc.)
- `threemf2-benches/benches/`: Performance benchmarks

## Feature Flags Overview

- `write`, `read`: XML serialization and deserialization of the 3MF types
- `package-write`, `package-read`: Package I/O with ZIP (requires `write` / `read`)
- `package-lazy-read`: Lazy loading functionality (defers loading until accessed)
- `any`: Keep foreign XML content (`xs:any` / `xs:anyAttribute`) when reading and write it back; enables `AnyElement` and `ObjectKind::Any`
- `uuid`: UUID validation for Production extension data
- Default: `package-write`, `package-read`, `package-lazy-read`, `write`, `read`
- **Note**: 3MF extensions (beam lattice, production, etc.) are always available regardless of feature flags; `any` is about unknown extensions

## API Overview

### Core Data Structures

- `Model`: Root 3MF model with resources and build configuration
- `Object`: 3D objects (meshes, component assemblies, boolean shapes, displacement meshes, or foreign shapes with `any`)
- `Mesh`: Triangle mesh geometry
- `Component`: Object references with transforms
- `AnyElement` / `AnyAttribute`: Foreign XML content (`any` feature); `AnyElement::encode` / `decode` convert to and from user structs

### Package I/O

- `ThreemfPackage`: Eager loading - loads all data upfront
- `ThreemfPackageLazyReader`: Lazy loading - loads metadata first, data on-demand
- Query functions in `package::query` and `model::query` for inspecting loaded packages and models

### Usage Patterns

```rust
// Eager loading
let package = ThreemfPackage::from_reader(reader, unpack_sub_models)?;

// Lazy loading
let package = ThreemfPackageLazyReader::from_reader(reader, CachePolicy::NoCache)?;
package.with_model("path/to/model.model", |model| {
    // Work with model
})?;
```

## Testing Strategy

- **Integration tests**: End-to-end functionality in `tests/`
- **Third-party compatibility**: Real-world 3MF file testing
- **Roundtrip testing**: Write → read verification
- **Feature gating**: Tests gated by required features
- **Performance**: Benchmarks for regression detection
- **No doc tests**: Documentation examples are not tested as runnable code
