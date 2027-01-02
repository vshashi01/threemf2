# AGENTS.md - Development Guide for Coding Agents

## Build & Test Commands

- **Build**: `cargo build --all-features`
- **Test all**: `cargo test --all-features`
- **Test lazy reader**: `cargo test --features package-lazy-read`
- **Test foreign content**: `cargo test --features any` (and `--features any-unbounded-read` for the read-only unknown content)
- **Test archive files that are not parts**: `cargo test --features package-any`
- **Test feature combinations**: `cargo all-features test` (requires `cargo-all-features`)
- **Run benchmarks**: `cargo bench --package threemf2-benches` (add `--features any` to measure with foreign content kept, and `--features experimental-fast-read` to measure the fast list reading; data files are on Git LFS)
- **Fuzz**: `cargo +nightly fuzz run --fuzz-dir threemf2-fuzz <target> threemf2-fuzz/corpus/<target> threemf2-fuzz/seeds/<seeds>` (requires `cargo-fuzz`; targets `model`, `layer`, `package`, and `fast_read` with `--features experimental-fast-read`; see the README)
- **Run examples**: `cargo run --example write --features package-write`
- **Test the page of the viewer**: `cargo run --release -p threemf2-viewer --example test_page` (needs Chrome or Edge; add `-- --no-build` if only files in `threemf2-viewer/web` changed)
- **Lint/Format check**: `cargo fmt --all -- --check && cargo clippy --all-targets --all-features -- -D warnings`
- **Format code**: `cargo fmt --all`
- **MSRV**: 1.89.0 (Rust 2024 edition)

## Code Style & Conventions

- **Imports**: Group external crates, internal modules, and then std; use feature-gated imports (`#[cfg(feature = "...")]`)
- **Features**: Feature flags gate reading, writing and package I/O; gate code with `#[cfg(feature = "...")]`
- **3MF Extensions**: Current and future 3MF extensions are not gated as features - they are always available. When adding an extension:
  - In [threemf_namespaces.rs](threemf2/src/threemf_namespaces.rs), add its `_NS` and `_PREFIX` constants and a `ThreemfNamespace` variant with arms in `uri()` and `prefix()`
  - Add the variant to `KNOWN_EXTENSIONS`, so that `<model>` declares its prefix, the namespace lookups find it, and the prefix is never assigned to foreign content
  - Add a `uses_<ext>_ns` check to `Model::used_namespaces` in [namespaces.rs](threemf2/src/model/domain/namespaces.rs), so that the prefix is declared only when the document uses the extension
  - Give each new type a foreign content slot wherever the schema allows `xs:any` / `xs:anyAttribute` (see Foreign content below)
- **Derive macros**: Feature-gate serialization derives (`#[cfg_attr(feature = "write", derive(ToXml))]`, etc.)
- **XML macros**: Types with foreign content slots implement their XML with the crate's macros instead of derives:
  - `xml_struct!` ([xml/struct_macro.rs](threemf2/src/model/domain/xml/struct_macro.rs)) for elements with attributes and child elements; with `any: ()` for an element whose schema allows no foreign content, so that it has no `any_extensions` field but still reports what it drops
  - `xml_list!` ([xml/list.rs](threemf2/src/model/domain/xml/list.rs)) for numerous list elements such as `<vertices>`
  - `fast_item!` / `xml_item!` ([xml/item.rs](threemf2/src/model/domain/xml/item.rs)) for their entries
  - The generated code only lists the fields and calls the functions in [xml/rt.rs](threemf2/src/model/domain/xml/rt.rs); put new reading or writing logic there, not in the macros
- **Fast list reading** (`experimental-fast-read` feature): the package readers and `Layer::from_xml` read the numerous lists (mesh, slice, displacement, beam lattice and toolpath segment entries) with a byte scanner before instant-xml ([xml/fast_lists.rs](threemf2/src/model/domain/xml/fast_lists.rs)), and fall back to the generic reader for anything else. For a new numerous list, add a `Spec` with an entry reader that builds the entry exactly as its `fast_item!` or `xml_item!` reader would (`fast_item!` entries read their values with `XmlValue`, as the macro does) and gives up on anything missing or invalid, so that the generic reader reports it; cover it in [fast_lists_io.rs](threemf2/tests/fast_lists_io.rs)
- **Foreign content (`any` feature)**: Wherever the 3MF schemas allow `xs:any` / `xs:anyAttribute`, the type has an `any_extensions` field (`AnyExtensions`, `AnyAttributeExtensions` or `AnyElementExtensions`) and list types keep per-entry content in an `ItemAttributeExtensions` or `ItemAnyExtensions` table. These fields always exist and stay empty without the `any` feature. When adding a slot:
  - Expose it in the builder ([builder.rs](threemf2/src/model/builder.rs)) and the query views ([query.rs](threemf2/src/model/query.rs)) with the macros in [foreign/any_extensions.rs](threemf2/src/model/domain/foreign/any_extensions.rs):
    - A builder or view of the element that owns an `AnyExtensions` slot gets `any_extensions_builder_methods!` (`any_attribute` / `any_element`) or `any_extensions_view_methods!` (the view needs an inherent `fn any_extensions(&self) -> &'a AnyExtensions`)
    - Slots of child elements, list entries and per-entry tables get a `&mut` builder accessor (`foreign_content_accessor!`) and a view getter (`foreign_content_getters!`)
  - The namespace walk (`ForeignContent` in [foreign/any.rs](threemf2/src/model/domain/foreign/any.rs)), which declares on `<model>` the known 3MF namespaces used by foreign content, is generated by `xml_struct!` / `xml_list!` from the slot, child element and entry table fields. Types not built by the macros implement it by hand (`ObjectKind`, `Metadata`); child element types without foreign content use `no_foreign_content!`. A missing implementation fails the `any` build
  - Reading reports the foreign content it drops (`SkippedContent` in [foreign/skipped.rs](threemf2/src/model/domain/foreign/skipped.rs), per model part in `ThreemfPackage::skipped_content` and `ThreemfPackageLazyReader::skipped_content`). Hand-written readers pass unknown attributes and child elements to `rt::keep_foreign_attribute` / `rt::keep_foreign_element` (with `&mut ()` when the type has no slot) instead of ignoring them, so that drops are reported
- **Metadata groups**: Types with a `<metadatagroup>` (`Object`, build `Item`) expose it the same way everywhere:
  - The builder keeps the entries and a `metadata_group_any_extensions` field, offers `add_metadata` and `metadata_group_any_extensions_mut`, and builds the group with `MetadataGroup::from_parts` (no group without entries)
  - The view gets `metadata_group_view_methods!` in [query.rs](threemf2/src/model/query.rs) (`metadata_count`, `metadata_iter`, `metadata_group_any_extensions`)
  - A new object kind needs both: its builder carries the metadata group fields, and its view gets `metadata_group_view_methods!` and `any_extensions_view_methods!`, as `AnyShapeObjectView` does
- **Lazy Loading**: Use `with_model()` pattern for accessing models; prefer `CachePolicy::NoCache` for memory-constrained environments
- **Error handling**: Use `thiserror` for error types; see [error.rs](threemf2/src/package/error.rs) for the Error enum pattern
- **Naming**: Snake_case for files/functions, PascalCase for types/enums, SCREAMING_SNAKE_CASE for constants
- **Tests**: Use `pretty_assertions` for test assertions; no doc tests are added
  - **Unit tests in the domain module**: each module in `model/domain/` tests the XML of its own types in `#[cfg(test)]` modules gated on `write` (`toxml_*_test`) and `read` (`fromxml_*_test`). Cover every struct, every enum value, optional attributes left out, and the inputs that must fail (unknown enum values, missing required attributes, invalid numbers)
  - **Integration tests in `tests/`** with feature gates: whole documents and packages, the builder, the views and foreign content
- **Documentation**: Add doc comments (`///`) for public APIs; reference file paths as `[Type](src/path/file.rs)`
- **Commit messages and PR titles**: Use [Conventional Commits](https://www.conventionalcommits.org); the squash-merge title on `main` becomes the changelog entry (see Releases below):
  - `feat:` for features and `fix:` for bug fixes; add `!` for breaking changes (`feat!:`, `fix!:`)
  - Use `feat`, not `feature`: `feature:` is not recognized and lands under "Other"
  - `ci:`, `docs:`, `test:` and `chore:` for changes that users do not see
- **Changelog**: [threemf2/CHANGELOG.md](threemf2/CHANGELOG.md) is generated by `cargo changelog` (part of cargo-smart-release) from the commit messages, in [Keep a Changelog](https://keepachangelog.com/en/1.0.0/) style, and polished by hand before a release (see Releases below)
- **Clippy**: Code must pass `clippy --all-targets --all-features -- -D warnings` (warnings are errors in CI)

## Project Structure

The workspace has the `threemf2` crate plus `threemf2-tests` (integration tests with large Git LFS data), `threemf2-benches`, `threemf2-thumbnail`, `threemf2-viewer` (WebGPU viewer for the browser, see its [README](threemf2-viewer/README.md); it reads the scenes of `threemf2-thumbnail` through its `scene-parts` feature) and `threemf2-xsd-validation`. `threemf2-fuzz` (fuzz targets, nightly only) is kept out of the workspace.

- `threemf2/src/model/domain/`: Core 3MF data structures (model, object, mesh, resources, build, beamlattice, slice, material, etc.) and, in submodules, foreign content (`foreign/`, public as `any`, `any_extensions` and `skipped`) and the XML macros (`xml/`)
- `threemf2/src/model/builder.rs`, `threemf2/src/model/query.rs`: Model builder and query views
- `threemf2/src/package/`: Package I/O (ThreemfPackage, ThreemfPackageLazyReader, package builder, query helpers)
- `threemf2/tests/`: Integration tests (core_io, production_io, beamlattice_io, slice_io, material_io, displacement_io, boolean_io, toolpath_io, toolpath_layer_io, any_io, any_items_io, any_unbounded_io, package_any_io, duplicate_relationships_io, fast_lists_io, read_limits_io, roundtrip)
- `threemf2/examples/`: Feature-specific examples (write, unpack, package_read, builder, query, extension_element, etc.)
- `threemf2-benches/benches/`: Performance benchmarks
- `threemf2-fuzz/fuzz_targets/`: Fuzz targets for the readers, with seed files in `threemf2-fuzz/seeds/`

## Feature Flags Overview

- `write`, `read`: XML serialization and deserialization of the 3MF types
- `package-write`, `package-read`: Package I/O with ZIP (requires `write` / `read`)
- `package-lazy-read`: Lazy loading functionality (defers loading until accessed)
- `any`: Keep foreign XML content (`xs:any` / `xs:anyAttribute`) when reading and write it back; enables `AnyElement` and `ObjectKind::Any`
- `any-unbounded-read`: With `any`, also keep while reading the unknown content outside the `##other` rule (no namespace, core or the element's own namespace) as read-only `UnboundedContent`; writing drops it (`Model::unwritten_content`, `package::query::get_unwritten_content`)
- `package-any`: Keep the files of the archive that are not package parts (no relationship points to them) in `ThreemfPackage::unknown_unrelated_parts`, and write them back as bytes
- `uuid`: UUID validation for Production extension data
- `experimental-fast-read`: Read the numerous lists with the byte scanner in [xml/fast_lists.rs](threemf2/src/model/domain/xml/fast_lists.rs) before instant-xml (requires `read`); without it, a stand-in module in [xml/mod.rs](threemf2/src/model/domain/xml/mod.rs) reads with instant-xml alone. Experimental: may change or be removed in a minor release
- Default: `package-write`, `package-read`, `package-lazy-read`, `write`, `read`
- **Note**: 3MF extensions (beam lattice, production, etc.) are always available regardless of feature flags; `any` is about unknown extensions

## API Overview

### Core Data Structures

- `Model`: Root 3MF model with resources and build configuration
- `Object`: 3D objects (meshes, component assemblies, boolean shapes, displacement meshes, or foreign shapes with `any`)
- `Mesh`: Triangle mesh geometry
- `Component`: Object references with transforms
- `AnyElement` / `AnyAttribute`: Foreign XML content (`any` feature); `AnyElement::encode` / `decode` and `AnyAttributes::encode` / `decode` convert to and from user structs

### Package I/O

- `ThreemfPackage`: Eager loading - loads all data upfront
- `ThreemfPackageLazyReader`: Lazy loading - loads metadata first, data on-demand
- `ReadLimits`: the most bytes the readers unpack per file and per package (`from_reader_with_limits`); every archive read goes through `ReadBudget` in [read_limits.rs](threemf2/src/package/read_limits.rs)
- Query functions in `package::query` and `model::query` for inspecting loaded packages and models
- `package::query::get_skipped_content`: the model parts that dropped foreign content when read (all of it without `any`)
- `package::query::get_unknown_unrelated_parts`: the files of the archive that are not package parts (`package-any` feature)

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

- **Unit tests**: The XML of each domain type, in its module in `model/domain/`
- **Integration tests**: End-to-end functionality in `tests/`
- **Third-party compatibility**: Real-world 3MF file testing
- **Roundtrip testing**: Write → read verification
- **Feature gating**: Tests gated by required features
- **Performance**: Benchmarks for regression detection
- **No doc tests**: Documentation examples are not tested as runnable code

## Releases

Releases use [cargo-smart-release](https://github.com/GitoxideLabs/cargo-smart-release) (`cargo smart-release` and `cargo changelog`). Only `threemf2` is published; the other crates have `publish = false` and depend on it by path, so they need no version changes.

- **Dry run first**: without `--execute`, `cargo smart-release` only reports what it would do and changes nothing. Always pass `-u` (`--update-crates-index`), so it knows which versions crates.io already has:
  - `cargo smart-release threemf2 -u --no-changelog-preview -v`
  - `cargo changelog threemf2` previews the changelog without writing it
- **Prepare the release in a pull request**:
  - Bump `version` in [threemf2/Cargo.toml](threemf2/Cargo.toml) and the install examples in the README. Before 1.0, a breaking change bumps the minor version (0.4.x → 0.5.0)
  - Run `cargo changelog threemf2 --write`, then polish the `## Unreleased` section by hand: reword entries, add details, and fix entries in the wrong section
  - Keep the `<csr-id-…/>` markers and do not edit sections marked `<csr-read-only-do-not-edit/>`; both are regenerated
  - To move a generated entry to another section, rewrite it as plain text (without its marker) and list its commit as `<csr-id-<full sha>/>` directly under the `## Unreleased` heading, so it is not generated again
  - Run `cargo changelog threemf2 --write` once more: it must leave the file unchanged
- **Release from `main`** after the pull request is merged: `cargo smart-release threemf2 -u --execute`. Because the manifest version is not published yet, it is used as is. It then:
  - renames `## Unreleased` to the version, commits `Release threemf2 v<version>` and publishes to crates.io
  - creates the annotated tag `threemf2-v<version>` with the changelog section, pushes the commit and the tag, and creates the GitHub release
- **Every release must be tagged**: smart-release finds the unreleased commits from the latest `threemf2-v*` tag. A release without its tag makes the next release list commits that were already released
