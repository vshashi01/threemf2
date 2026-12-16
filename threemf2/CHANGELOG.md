# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## 0.6.0 (2026-12-16)

<csr-id-86cb036432da78842b5ec5b1accb1236855e538b/>



### Chore

 - <csr-id-66a6cc364bdc8743acb037f3f19b697da7c603c0/> Prepare threemf2 0.6.0

### Chore

 - <csr-id-86cb036432da78842b5ec5b1accb1236855e538b/> Bump the dependencies to their latest versions
   - `instant-xml` 0.7.9, `thiserror` 2.0.21 and `uuid` 1.29.3

### New Features

 - <csr-id-0d7ada26f65e486f5b3c8540ad35ae445f1c0c87/> Add an experimental-fast-read feature that reads numerous lists with a byte scanner
   - The package readers and `Layer::from_xml` read the mesh, slice, displacement, beam lattice
   and toolpath layer segment lists straight from the bytes, about 3× faster for mesh, slice and
   toolpath layer files; the models read are the same
   - Opt-in and experimental: it may change or be removed in a minor release. See the caveats in
   the README before using it, and read untrusted files without it
   - New `threemf2-fuzz` crate with fuzz targets for the readers

### Bug Fixes

 - <csr-id-10507b234d9c4bc11e7be460cc72de4065bd4fd8/> Read resource ids and indices with the list rules instead of panicking
   - An optional resource index above the 3MF limit fails to read instead of panicking
   - Only XML whitespace around a value is accepted
 - <csr-id-c1db6755630f94af351583e3d8157f2f2d00db86/> Keep nothing but the root model with CachePolicy::NoCache
   - With `NoCache`, `ThreemfPackageLazyReader` reads sub-models, thumbnails and unknown parts on
   each access and drops them afterwards, as the policy always promised; the root model is still
   kept once read
 - <csr-id-30c35b1bc66932e9138fc1525dd70860bd2bfe8a/> Reject colors with non-hex characters instead of panicking

### Performance

 - <csr-id-2d5af99ecd2da15d4e3bca12f9c3b99b046dc0ca/> Read beam lattice entries with fast_item!
   - Beams and balls are read like the other list entries, with their values read by `XmlValue`

### Bug Fixes (BREAKING)

 - <csr-id-30636e6f155d0b7b09ec7a3ba230411123241572/> Use Double for the beam lattice numbers
   - `BeamLattice::minlength`, `radius` and `ballradius`, `Beam::r1` and `r2`, and `Ball::r` are
   `Double` / `Option<Double>` instead of `f64` / `Option<f64>`
   - The builders keep taking `f64` and the views keep returning `f64`
 - <csr-id-6e03ad087169ce45273acf03dbfe9fa9e65fc3f1/> Fail to read a transform that is not 12 numbers instead of panicking
 - <csr-id-2d40e65671e6a09db31959e687a5082485acda2a/> Read list entries strictly per the schemas and accept surrounding whitespace
   - A list entry missing a required attribute, or with an invalid value, fails its list (and the
   part) instead of being skipped, which shifted the indices of the entries after it
   - Values with whitespace around them are read
 - <csr-id-b473c1803ae53e1aadaadb3505335c30f10e72b8/> Limit how many bytes the package readers unpack
   - The readers count the bytes they unpack and fail with `Error::ReadLimitExceeded` past the
   limit; `from_reader` allows 1 GiB per file and 4 GiB per package
   - Set other limits with `ReadLimits` and `from_reader_with_limits`

### Commit Statistics

<csr-read-only-do-not-edit/>

 - 11 commits contributed to the release over the course of 2 calendar days.
 - 3 days passed between releases.
 - 11 commits were understood as [conventional](https://www.conventionalcommits.org).
 - 11 unique issues were worked on: [#71](https://github.com/vshashi01/threemf2/issues/71), [#72](https://github.com/vshashi01/threemf2/issues/72), [#75](https://github.com/vshashi01/threemf2/issues/75), [#77](https://github.com/vshashi01/threemf2/issues/77), [#78](https://github.com/vshashi01/threemf2/issues/78), [#79](https://github.com/vshashi01/threemf2/issues/79), [#80](https://github.com/vshashi01/threemf2/issues/80), [#81](https://github.com/vshashi01/threemf2/issues/81), [#83](https://github.com/vshashi01/threemf2/issues/83), [#84](https://github.com/vshashi01/threemf2/issues/84), [#85](https://github.com/vshashi01/threemf2/issues/85)

### Commit Details

<csr-read-only-do-not-edit/>

<details><summary>view details</summary>

 * **[#71](https://github.com/vshashi01/threemf2/issues/71)**
    - Limit how many bytes the package readers unpack ([`b473c18`](https://github.com/vshashi01/threemf2/commit/b473c1803ae53e1aadaadb3505335c30f10e72b8))
 * **[#72](https://github.com/vshashi01/threemf2/issues/72)**
    - Add an experimental-fast-read feature that reads numerous lists with a byte scanner ([`0d7ada2`](https://github.com/vshashi01/threemf2/commit/0d7ada26f65e486f5b3c8540ad35ae445f1c0c87))
 * **[#75](https://github.com/vshashi01/threemf2/issues/75)**
    - Read list entries strictly per the schemas and accept surrounding whitespace ([`2d40e65`](https://github.com/vshashi01/threemf2/commit/2d40e65671e6a09db31959e687a5082485acda2a))
 * **[#77](https://github.com/vshashi01/threemf2/issues/77)**
    - Fail to read a transform that is not 12 numbers instead of panicking ([`6e03ad0`](https://github.com/vshashi01/threemf2/commit/6e03ad087169ce45273acf03dbfe9fa9e65fc3f1))
 * **[#78](https://github.com/vshashi01/threemf2/issues/78)**
    - Reject colors with non-hex characters instead of panicking ([`30c35b1`](https://github.com/vshashi01/threemf2/commit/30c35b1bc66932e9138fc1525dd70860bd2bfe8a))
 * **[#79](https://github.com/vshashi01/threemf2/issues/79)**
    - Keep nothing but the root model with CachePolicy::NoCache ([`c1db675`](https://github.com/vshashi01/threemf2/commit/c1db6755630f94af351583e3d8157f2f2d00db86))
 * **[#80](https://github.com/vshashi01/threemf2/issues/80)**
    - Use Double for the beam lattice numbers ([`30636e6`](https://github.com/vshashi01/threemf2/commit/30636e6f155d0b7b09ec7a3ba230411123241572))
 * **[#81](https://github.com/vshashi01/threemf2/issues/81)**
    - Read beam lattice entries with fast_item! ([`2d5af99`](https://github.com/vshashi01/threemf2/commit/2d5af99ecd2da15d4e3bca12f9c3b99b046dc0ca))
 * **[#83](https://github.com/vshashi01/threemf2/issues/83)**
    - Read resource ids and indices with the list rules instead of panicking ([`10507b2`](https://github.com/vshashi01/threemf2/commit/10507b234d9c4bc11e7be460cc72de4065bd4fd8))
 * **[#84](https://github.com/vshashi01/threemf2/issues/84)**
    - Bump the dependencies to their latest versions ([`86cb036`](https://github.com/vshashi01/threemf2/commit/86cb036432da78842b5ec5b1accb1236855e538b))
 * **[#85](https://github.com/vshashi01/threemf2/issues/85)**
    - Prepare threemf2 0.6.0 ([`66a6cc3`](https://github.com/vshashi01/threemf2/commit/66a6cc364bdc8743acb037f3f19b697da7c603c0))
</details>

## 0.5.0 (2026-12-13)

<csr-id-4871421d0b30a596adca57800c6cefc9d2d98f5f/>
<csr-id-47f8d04d913a6057e55dd47c2f54ee89a3d56381/>
<csr-id-053f1eac2d9652bd6eab707740846b5d4b8ac528/>


<csr-id-47f8d04d913a6057e55dd47c2f54ee89a3d56381/>
<csr-id-053f1eac2d9652bd6eab707740846b5d4b8ac528/>

### Chore

 - <csr-id-053f1eac2d9652bd6eab707740846b5d4b8ac528/> Prepare threemf2 0.5.0 and document the release process

### New Features

 - Add the Toolpath extension ([#59](https://github.com/vshashi01/threemf2/issues/59))
   - Reads and writes the 1.0.0 toolpath resource (`<tp:toolpathresource>`) and the
   `tp:toolpathid` build attribute
   - Toolpath layer parts are kept in `ThreemfPackage::toolpath_layers`, parsed with
   `Layer::from_xml` and written with `ThreemfPackageBuilder::add_toolpath_layer`
   - Builders (`ToolpathResourceBuilder`, `LayerBuilder`) and views (`ToolpathResourceView`,
   `LayerView`); the deprecated 2019/05 draft namespace is not supported

### New Features (BREAKING)

 - Add support for xs:any and xs:anyAttributes that allows reading and writing extended content ([#57](https://github.com/vshashi01/threemf2/issues/57))
   - New `any` feature keeps foreign XML content wherever the 3MF schemas allow it, and writes it
   back; `any-unbounded-read` also keeps unknown content outside the `##other` rule, read-only
   - New `package-any` feature keeps the archive files that are not package parts
   - Readers report the foreign content they drop (`ThreemfPackage::skipped_content`)

### Bug Fixes

 - <csr-id-3051a74c8adf1b1781fc7c78d8c9474ca96c6799/> Read each relationship target once and check the last segment of package paths
   - `PathResource` rejects `.` and `..` in every segment, and requires an extension where one is
   asked for
 - <csr-id-3d5b5c4bbbf3150ac8f1b1513919c693b86737cb/> Bump dependencies and fix some clippy warnings
 - <csr-id-fa498eb6642f32dd3b8f5ac714d1188161387a8b/> Remove custom triangle_set serialization code
   Removed unneeded custom code for serialization for triangle_set
   extension types
 - <csr-id-91a06badc500ef5a4938c5d084706cb1f371b085/> Increase coverage
   - Add tests for some From<String> implementation
   - Split the Coverage pipeline to Covergae and all-features-test pipeline

### Bug Fixes (BREAKING)

 - <csr-id-49b7c95185ccf90fb310524ee9772352739d8d91/> Rename features `memory-optimized-read` to `read` and `package-memory-optimized-read` to `package-read`
   - Renamed features
   - Deprecated `from_reader_with_memory_optimized` for `from_reader`
   - Fixed examples
 - <csr-id-f0fd94ab9e001f82aa61c6b92890eb1090ae4cda/> Remove `speed optimized-read`
   - Removed all conditional branches involving `speed-optimized-read` and
   `io-speed-optimized-read`
   - Remove all conditional tests
   - Pruned all direct and dev depedencies to only preserve the needed
   dependencies post removal

### Commit Statistics

<csr-read-only-do-not-edit/>

 - 10 commits contributed to the release.
 - 9 commits were understood as [conventional](https://www.conventionalcommits.org).
 - 9 unique issues were worked on: [#52](https://github.com/vshashi01/threemf2/issues/52), [#53](https://github.com/vshashi01/threemf2/issues/53), [#54](https://github.com/vshashi01/threemf2/issues/54), [#55](https://github.com/vshashi01/threemf2/issues/55), [#56](https://github.com/vshashi01/threemf2/issues/56), [#57](https://github.com/vshashi01/threemf2/issues/57), [#59](https://github.com/vshashi01/threemf2/issues/59), [#68](https://github.com/vshashi01/threemf2/issues/68), [#70](https://github.com/vshashi01/threemf2/issues/70)

### Commit Details

<csr-read-only-do-not-edit/>

<details><summary>view details</summary>

 * **[#52](https://github.com/vshashi01/threemf2/issues/52)**
    - Remove `speed optimized-read` ([`f0fd94a`](https://github.com/vshashi01/threemf2/commit/f0fd94ab9e001f82aa61c6b92890eb1090ae4cda))
 * **[#53](https://github.com/vshashi01/threemf2/issues/53)**
    - Rename features `memory-optimized-read` to `read` and `package-memory-optimized-read` to `package-read` ([`49b7c95`](https://github.com/vshashi01/threemf2/commit/49b7c95185ccf90fb310524ee9772352739d8d91))
 * **[#54](https://github.com/vshashi01/threemf2/issues/54)**
    - Increase coverage ([`91a06ba`](https://github.com/vshashi01/threemf2/commit/91a06badc500ef5a4938c5d084706cb1f371b085))
 * **[#55](https://github.com/vshashi01/threemf2/issues/55)**
    - Remove custom triangle_set serialization code ([`fa498eb`](https://github.com/vshashi01/threemf2/commit/fa498eb6642f32dd3b8f5ac714d1188161387a8b))
 * **[#56](https://github.com/vshashi01/threemf2/issues/56)**
    - Bump dependencies and fix some clippy warnings ([`3d5b5c4`](https://github.com/vshashi01/threemf2/commit/3d5b5c4bbbf3150ac8f1b1513919c693b86737cb))
 * **[#57](https://github.com/vshashi01/threemf2/issues/57)**
    - Add support for xs:any and xs:anyAttributes that allows reading and writing extended content ([`47f8d04`](https://github.com/vshashi01/threemf2/commit/47f8d04d913a6057e55dd47c2f54ee89a3d56381))
 * **[#59](https://github.com/vshashi01/threemf2/issues/59)**
    - Add the Toolpath extension ([`4871421`](https://github.com/vshashi01/threemf2/commit/4871421d0b30a596adca57800c6cefc9d2d98f5f))
 * **[#68](https://github.com/vshashi01/threemf2/issues/68)**
    - Read each relationship target once and check the last segment of package paths ([`3051a74`](https://github.com/vshashi01/threemf2/commit/3051a74c8adf1b1781fc7c78d8c9474ca96c6799))
 * **[#70](https://github.com/vshashi01/threemf2/issues/70)**
    - Prepare threemf2 0.5.0 and document the release process ([`053f1ea`](https://github.com/vshashi01/threemf2/commit/053f1eac2d9652bd6eab707740846b5d4b8ac528))
 * **Uncategorized**
    - Release threemf2 v0.5.0 ([`833f495`](https://github.com/vshashi01/threemf2/commit/833f495b08f4bbc05a806c55e737fceb4d643dd6))
</details>

## 0.4.1 (2026-08-17)

### Bug Fixes

 - <csr-id-cee575d04caed1f0e1f8ce149cae70411190c2a7/> Bump dependencies
   - Bumped dependencies of all crates 
   - improved the XSD validation tests
   - excluded all unpublished crates from cargo deny explicitly

### Commit Statistics

<csr-read-only-do-not-edit/>

 - 2 commits contributed to the release.
 - 54 days passed between releases.
 - 1 commit was understood as [conventional](https://www.conventionalcommits.org).
 - 1 unique issue was worked on: [#51](https://github.com/vshashi01/threemf2/issues/51)

### Commit Details

<csr-read-only-do-not-edit/>

<details><summary>view details</summary>

 * **[#51](https://github.com/vshashi01/threemf2/issues/51)**
    - Bump dependencies ([`cee575d`](https://github.com/vshashi01/threemf2/commit/cee575d04caed1f0e1f8ce149cae70411190c2a7))
 * **Uncategorized**
    - Release threemf2 v0.4.1 ([`e615735`](https://github.com/vshashi01/threemf2/commit/e6157357bea7f934c491d5596b35a80b28d7af56))
</details>

## 0.4.0 (2026-06-23)

### New Features

 - <csr-id-4b333d0d849596380fac7331eb64b1c37b6cf025/> Add UuidResource type to parse and validate with uuid crate optionally
   - Introduces `UuidResource` type with capability to deserialize and
   serialize with both `memory-optimized-read` and `speed-optimized-read`
   features
   - `UuidResource` supports native Uuid parsing when the `uuid` feature is
   enabled with the support `uuid` crate.
 - <csr-id-b4801dd17d04c3bd2300ba8e2d062ba65713232e/> Introduce ThreemfExtensions type to manage extension namespaces
   - `requiredextensions` and `recommendedextensions` fields in the Model
   struct now has strongly defined namespaces
   - Deserializers smartly evaluates the the namespace prefixes defined in
   the fields above.
   - Removed the need to specially parse xmlns definitions on Model
   deserialization, which improves performance by 10%
   - Fixed the used_namespaces function to include Core namespace always
   and fixed processing of some namespace utilities for displacement mesh
   type.
   - Further performance optimization to avoid allocation churn in
   Vertices, Triangles and Transform types upon deserialization.
   - Moved builder functions to core: This is an ongoing work to continue
   in future PR.
   - Moved to instant-xml version 0.7.4 and migrated all writers to use
   force-prefix flag to always use prefix only.

### Bug Fixes

 - <csr-id-656c7a4874bd2a58a77b06b237b9118134910729/> Improve Docs
   - Added ARCHITECTURE.md
   - Updated README.md
   - Added clippy warning to missing public docs
   - Added basic docs
 - <csr-id-e5f967e62461a3da2215feaa320a786ddf761db1/> Updated instant-xml to 0.7.5

### New Features (BREAKING)

 - <csr-id-c9a1a0d7bbe38511fd7aed7e0906aebfe20129c2/> Reorganized core and io modules to model and package modules respectively
   - `core` module renamed to `model`
   > - Introduced `domain` sub-module to encapsulate all domain specific
   types and structs used throughout the 3MF Specification
   > - `query` and `builder` sub-modules within this module are the direct
   public API for reading and writing 3MF Model struct(s)
   > - Re-exports useful domain specific types or enums for `query` and
   `builder` compatibility
   
   - `io` module renamed to `package` module
   > - Introduced `domain` sub-module to encapsulate all domain specific
   types and structs used for 3MF Package Archive
   > - `query` and `builder` modules within this module are the direct
   public API for reading and writing 3MF Package(s).
   
   - `io-write` feature renamed to `package-write`
   - `io-memory-optimized-read` feature renamed to
   `package-memory-optimized-read`
   - `io-lazy-read` feature renamed to `package-lazy-read`

### Commit Statistics

<csr-read-only-do-not-edit/>

 - 14 commits contributed to the release over the course of 15 calendar days.
 - 50 days passed between releases.
 - 5 commits were understood as [conventional](https://www.conventionalcommits.org).
 - 13 unique issues were worked on: [#38](https://github.com/vshashi01/threemf2/issues/38), [#39](https://github.com/vshashi01/threemf2/issues/39), [#40](https://github.com/vshashi01/threemf2/issues/40), [#41](https://github.com/vshashi01/threemf2/issues/41), [#42](https://github.com/vshashi01/threemf2/issues/42), [#43](https://github.com/vshashi01/threemf2/issues/43), [#44](https://github.com/vshashi01/threemf2/issues/44), [#45](https://github.com/vshashi01/threemf2/issues/45), [#46](https://github.com/vshashi01/threemf2/issues/46), [#47](https://github.com/vshashi01/threemf2/issues/47), [#48](https://github.com/vshashi01/threemf2/issues/48), [#49](https://github.com/vshashi01/threemf2/issues/49), [#50](https://github.com/vshashi01/threemf2/issues/50)

### Commit Details

<csr-read-only-do-not-edit/>

<details><summary>view details</summary>

 * **[#38](https://github.com/vshashi01/threemf2/issues/38)**
    - Introduce ThreemfExtensions type to manage extension namespaces ([`b4801dd`](https://github.com/vshashi01/threemf2/commit/b4801dd17d04c3bd2300ba8e2d062ba65713232e))
 * **[#39](https://github.com/vshashi01/threemf2/issues/39)**
    - Add UuidResource type to parse and validate with uuid crate optionally ([`4b333d0`](https://github.com/vshashi01/threemf2/commit/4b333d0d849596380fac7331eb64b1c37b6cf025))
 * **[#40](https://github.com/vshashi01/threemf2/issues/40)**
    - Feat!(core): Introduce PathResource type to replace all path fields ([`7af4f80`](https://github.com/vshashi01/threemf2/commit/7af4f802901ca3733ddd1f65fc712a7e4d9b5228))
 * **[#41](https://github.com/vshashi01/threemf2/issues/41)**
    - Fix!(core): Remove None as a variant from UuidResource ([`9728217`](https://github.com/vshashi01/threemf2/commit/9728217078c3d0e14b280d07a803308816417355))
 * **[#42](https://github.com/vshashi01/threemf2/issues/42)**
    - Updated instant-xml to 0.7.5 ([`e5f967e`](https://github.com/vshashi01/threemf2/commit/e5f967e62461a3da2215feaa320a786ddf761db1))
 * **[#43](https://github.com/vshashi01/threemf2/issues/43)**
    - Feat!(core): Introduce StrResource to enable SSO ([`ac75e85`](https://github.com/vshashi01/threemf2/commit/ac75e85da45f87b6a43473d4d1a44e8d9d87495b))
 * **[#44](https://github.com/vshashi01/threemf2/issues/44)**
    - Feat!(core,io): Deprecated speed-optimized-read ([`2f9f56f`](https://github.com/vshashi01/threemf2/commit/2f9f56ff47d7b30486e45677e9ab3f5e4a006072))
 * **[#45](https://github.com/vshashi01/threemf2/issues/45)**
    - Feat!(core,io): Split query to core and io package ([`7c6f128`](https://github.com/vshashi01/threemf2/commit/7c6f128c0fd66a6872fb86a58f28dae4e773ad8a))
 * **[#46](https://github.com/vshashi01/threemf2/issues/46)**
    - Feat!(io,core): Introduced ThreemfPackageBuilder as public API for creating 3MF packages ([`81cfd06`](https://github.com/vshashi01/threemf2/commit/81cfd06c2f8c28d8dbe876d3268b1a66adfb4121))
 * **[#47](https://github.com/vshashi01/threemf2/issues/47)**
    - Reorganized core and io modules to model and package modules respectively ([`c9a1a0d`](https://github.com/vshashi01/threemf2/commit/c9a1a0d7bbe38511fd7aed7e0906aebfe20129c2))
 * **[#48](https://github.com/vshashi01/threemf2/issues/48)**
    - Feat!(model): PathResource now return an error with Path with backslashes ([`c6d73a9`](https://github.com/vshashi01/threemf2/commit/c6d73a9aab6ae58860b56db34e8a7b60fc9dfce2))
 * **[#49](https://github.com/vshashi01/threemf2/issues/49)**
    - Improve Docs ([`656c7a4`](https://github.com/vshashi01/threemf2/commit/656c7a4874bd2a58a77b06b237b9118134910729))
 * **[#50](https://github.com/vshashi01/threemf2/issues/50)**
    - Update version to 0.4.0 ([`0df9de7`](https://github.com/vshashi01/threemf2/commit/0df9de74f34597c669bb7df095ce874a14a7a461))
 * **Uncategorized**
    - Release threemf2 v0.4.0 ([`bfb3294`](https://github.com/vshashi01/threemf2/commit/bfb3294206ffa2abde421669a46072ee2b0a787e))
</details>

## 0.3.0 (2026-05-04)

### New Features (BREAKING)

 - <csr-id-e9092445f995d41f5aa84c75fd9e064168b44eeb/> Added partial support 3MF Displacement extension
   Latest spec can be found here: [3MF
   Displacement](https://github.com/3MFConsortium/spec_displacement/blob/master/3MF%20Displacement%20Extension.md)
   At the time of writing this, the latest spec version is **1.0.0**.
   
   Checklist to add support for new extension
   
   - [x] Add the necessary types and fields to the core module 
   - [x] Add the serialization and deserialization of the new types and
   fields along with tests
   - [x] Introduce the new namespaces in threemf_namespace module
   - [x] Add the used_namespace utility handling for Model struct for the
   new namespace
   - [x] Add test to ensure the new namespaces are reported by the readers
   in io module
   - [ ] Add query methods and tests to io::query module for reading from
   3MF Package
   - [ ] Add Builders and tests to io::builder module for writing to 3MF
   Model
   - [ ] Add integration tests to threemf2 crate (and if needed to
   threemf2_tests crate)
   - [x] Add XSD Validation for writing Model files with the target
   namespace entities
   - [ ] Add some thumbnail entity for the new types (if relevant)
   - [ ] Add examples
 - <csr-id-27efe0d15580b815e533b8e7a0fc7d222c74d4d0/> Add material extension support
   3MF Material extensions introduce a capability to define Material
   resources such as colors, textures and display properties for the
   objects in the 3mf Model file. This enables communicating vertex or
   triangle colors along with textured parts through 3mf file
   
   Latest spec can be found here: [3MF Material
   Extension](https://github.com/3MFConsortium/spec_materials/blob/master/3MF%20Materials%20Extension.md)
   At the time of writing this, the latest spec version is **1.2.1**.
   
   Checklist to add support for new extension
   
   - [x] Add the necessary types and fields to the core module 
   - [x] Add the serialization and deserialization of the new types and
   fields along with tests
   - [x] Introduce the new namespaces in threemf_namespace module
   - [x] Add the used_namespace utility handling for Model struct for the
   new namespace
   - [x] Add test to ensure the new namespaces are reported by the readers
   in io module
   - [ ] Add query methods and tests to io::query module for reading from
   3MF Package
   - [ ] Add Builders and tests to io::builder module for writing to 3MF
   Model
   - [x] Add integration tests to threemf2 crate (and if needed to
   threemf2_tests crate)
   - [x] Add XSD Validation for writing Model files with the target
   namespace entities
   - [ ] Add some thumbnail entity for the new types (if relevant)
   - [ ] Add examples 
   
   This is a large extension as such the support for this extension will be
   split to 2 parts since one is more useful than the other.
   
   This PR is to addresses issue #34 partially.
 - <csr-id-85d28a804714c5c2539cb94079d68cab20ecc088/> Added basic support for Slice extension
   3MF Slice extensions introduce a capability to define slicestack
   geometry for Objects on top of their core geometry. This enables
   communicating 2.5D geometries with 3MF files.
   
   Latest spec can be found here: [3MF Slice
   Extension](https://github.com/3MFConsortium/spec_slice/blob/master/3MF%20Slice%20Extension.md)
   At the time of writing this, the latest spec version is **1.0.2**.
   
   Checklist to add support for new extension
   
   - [x] Add the necessary types and fields to the core module 
   - [x] Add the serialization and deserialization of the new types and
   fields along with tests
   - [x] Introduce the new namespaces in threemf_namespace module
   - [x] Add the used_namespace utility handling for Model struct for the
   new namespace
   - [x] Add test to ensure the new namespaces are reported by the readers
   in io module
   - [ ] Add query methods and tests to io::query module for reading from
   3MF Package
   - [ ] Add Builders and tests to io::builder module for writing to 3MF
   Model
   - [x] Add integration tests to threemf2 crate (and if needed to
   threemf2_tests crate)
   - [x] Add XSD Validation for writing Model files with the target
   namespace entities
   - [ ] Add some thumbnail entity for the new types (if relevant)
   - [ ] Add examples

### Commit Statistics

<csr-read-only-do-not-edit/>

 - 5 commits contributed to the release over the course of 14 calendar days.
 - 34 days passed between releases.
 - 3 commits were understood as [conventional](https://www.conventionalcommits.org).
 - 3 unique issues were worked on: [#33](https://github.com/vshashi01/threemf2/issues/33), [#35](https://github.com/vshashi01/threemf2/issues/35), [#37](https://github.com/vshashi01/threemf2/issues/37)

### Commit Details

<csr-read-only-do-not-edit/>

<details><summary>view details</summary>

 * **[#33](https://github.com/vshashi01/threemf2/issues/33)**
    - Added basic support for Slice extension ([`85d28a8`](https://github.com/vshashi01/threemf2/commit/85d28a804714c5c2539cb94079d68cab20ecc088))
 * **[#35](https://github.com/vshashi01/threemf2/issues/35)**
    - Add material extension support ([`27efe0d`](https://github.com/vshashi01/threemf2/commit/27efe0d15580b815e533b8e7a0fc7d222c74d4d0))
 * **[#37](https://github.com/vshashi01/threemf2/issues/37)**
    - Added partial support 3MF Displacement extension ([`e909244`](https://github.com/vshashi01/threemf2/commit/e9092445f995d41f5aa84c75fd9e064168b44eeb))
 * **Uncategorized**
    - Bump threemf2 v0.3.0 ([`cd33240`](https://github.com/vshashi01/threemf2/commit/cd3324031d7309366d716302c37c8a0b67b2a56c))
    - Updated docs ([`17a98ee`](https://github.com/vshashi01/threemf2/commit/17a98eef0018f98e688b0c887fd7dcba4ee163d8))
</details>

## 0.2.0 (2026-03-30)

### Changed

- **Core types have been changed for better memory usage**
  - Changed all uses of `usize` for resource ID with a custom `ResourceId` type alias with u32
  - Changed all uses of `usize` for resource index with a custom `ResourceIndex` type alias with u32
  - Changed all uses of `Option<usize>` for optional resource Ids with a custom `OptionalResourceId` type backed by u32
  - Change all uses if `Option<usize>` for optional resource index with a custom `OptionalResourceIndex` type backed by u32
  - `Object` struct is changed to have a field `kind` of type `ObjectKind` where the specific geometry is a variant inside type `ObjectKind`. This ensures future extensions to `ObjectKind` to (hopefully) not be breaking change.
- **Some fields with f64 have been changed for faster deserialization**
  - Uses of f64 in the `Mesh` struct has been updated to use a new type Double with deserialization based on `lexical::f64` which improves performance significantly.
- **Capacity based Vec handling for Vertices and Triangles**
  - When deserializing `Mesh` with `memory-optimized-read` now the `Vertex` and `Triangle` collections are allocated in larger chunks to reduce the memory reallocation overhead for very large meshes.

### Added

- **Boolean Operations Extension Support**
  - Added `BooleanShape`, `Boolean`, and `BooleanOperation` types to `core::boolean` module
  - Added XML serialization/deserialization support (ToXml/FromXml) for boolean operations
  - Added namespace definitions: `BOOLEAN_NS` and `BOOLEAN_PREFIX` in `threemf_namespaces`
  - Added `ObjectKind::BooleanShape` variant to support boolean shape objects
  - Added example: `examples/boolean.rs` demonstrating boolean operations usage
  - Added `BooleanShapeRef` reference type for querying boolean shape objects
  - Added `BooleanRef` reference type for boolean operands
  - Added `get_boolean_shape_objects()` to query boolean shapes from packages
  - Added `get_boolean_shape_objects_from_model()` for model-level queries
  - Added helper methods: `is_union()`, `is_difference()`, `is_intersection()`
  - Added `base_objectid()`, `operation()`, and `booleans()` accessors
  - Added `BooleanObjectBuilder` for creating boolean shape objects
  - Added `BooleanShapeBuilder` for configuring base objects and operations
  - Added `BooleanBuilder` for configuring boolean operands
- **Added Validator**
  - A new io::validator functionality is added to allow users to validate the 3MF Model or 3MF Package against some rules.
  - Currently only supports a limited set of rules. This is meant for future extension.

### Fixed

- Fixed namespace handling
  - Namespaces were previously handled wrongly when writing 3MF packages where the required-extensions field was set wrongly leading to files not readable in specific readers.

### Commit Statistics

<csr-read-only-do-not-edit/>

 - 25 commits contributed to the release.
 - 0 commits were understood as [conventional](https://www.conventionalcommits.org).
 - 8 unique issues were worked on: [#22](https://github.com/vshashi01/threemf2/issues/22), [#24](https://github.com/vshashi01/threemf2/issues/24), [#25](https://github.com/vshashi01/threemf2/issues/25), [#26](https://github.com/vshashi01/threemf2/issues/26), [#27](https://github.com/vshashi01/threemf2/issues/27), [#28](https://github.com/vshashi01/threemf2/issues/28), [#29](https://github.com/vshashi01/threemf2/issues/29), [#30](https://github.com/vshashi01/threemf2/issues/30)

### Commit Details

<csr-read-only-do-not-edit/>

<details><summary>view details</summary>

 * **[#22](https://github.com/vshashi01/threemf2/issues/22)**
    - Reorganize to workspace ([`59062cd`](https://github.com/vshashi01/threemf2/commit/59062cd2d495d88416f63b379078420639dd235e))
 * **[#24](https://github.com/vshashi01/threemf2/issues/24)**
    - Speed up ([`fdac242`](https://github.com/vshashi01/threemf2/commit/fdac242d72b55d656e56f4cec1fbb2070fe05531))
 * **[#25](https://github.com/vshashi01/threemf2/issues/25)**
    - Xsd validation ([`32c00c3`](https://github.com/vshashi01/threemf2/commit/32c00c3f2de42dadb62e8e4ea88c91ac7e88241c))
 * **[#26](https://github.com/vshashi01/threemf2/issues/26)**
    - Validator ([`888763b`](https://github.com/vshashi01/threemf2/commit/888763baff5bf1b5f1739d69ce51f0c4781e1fcf))
 * **[#27](https://github.com/vshashi01/threemf2/issues/27)**
    - Thumbnail generator ([`d1e213d`](https://github.com/vshashi01/threemf2/commit/d1e213da7c82cd971d6986e9114affc7f951396c))
 * **[#28](https://github.com/vshashi01/threemf2/issues/28)**
    - Update-deps ([`8bd1ecb`](https://github.com/vshashi01/threemf2/commit/8bd1ecb2d45f42a096789ab7da263a4ef2b3191f))
 * **[#29](https://github.com/vshashi01/threemf2/issues/29)**
    - Add Boolean shape extension support ([`1ea1cd2`](https://github.com/vshashi01/threemf2/commit/1ea1cd25af0de910f4ad910dde0bba9f51bc0a19))
 * **[#30](https://github.com/vshashi01/threemf2/issues/30)**
    - Release v0.2.0 ([`69e5347`](https://github.com/vshashi01/threemf2/commit/69e53473f10a4079a181e8cfadeb2212038f0970))
 * **Uncategorized**
    - Release threemf2 v0.2.0 ([`767f009`](https://github.com/vshashi01/threemf2/commit/767f009c518e6599fab08cb4e3417ce5af92eeea))
    - Release threemf2 v0.2.0 ([`0500a8a`](https://github.com/vshashi01/threemf2/commit/0500a8af11792ff60952659e6b8d277d6c4c2a69))
    - Fixed the issue with xmlns missed in the namespace definitions for the model element. ([`b03ca18`](https://github.com/vshashi01/threemf2/commit/b03ca1802d95ea2d5ac53834ac31ef3a5ca0a363))
    - Fixed depedency and atttribute issue when only speed-optimized-read is enabled ([`5603a9a`](https://github.com/vshashi01/threemf2/commit/5603a9ab698293aff295c584ad7f9e0b1290c0e8))
    - Adjusting changelogs prior to release of threemf2 v0.1.2 ([`2839d6e`](https://github.com/vshashi01/threemf2/commit/2839d6e80af0926c10eb21c9bbcec524e98452f5))
    - Update version ([`f0a51e8`](https://github.com/vshashi01/threemf2/commit/f0a51e8ff3ee9c0deada4f99c28fd6f21d5f3a19))
    - Adjusting changelogs prior to release of threemf2 v0.1.1 ([`d405cd7`](https://github.com/vshashi01/threemf2/commit/d405cd734396349d21899cd2148b5ad6e28bfbd2))
    - Update changelog for updating examples ([`88533b4`](https://github.com/vshashi01/threemf2/commit/88533b41b99d585b27abd8658d3e3ac8febda019))
    - Readded required features to examples ([`870b1df`](https://github.com/vshashi01/threemf2/commit/870b1dfcdf3546d4ecf05a686eb4c5711533f354))
    - Adjusting changelogs prior to release of threemf2 v0.1.1 ([`46c0322`](https://github.com/vshashi01/threemf2/commit/46c03226ae8a31d3754164c56e7e95eabcdf68af))
    - Update readme ([`6e7e937`](https://github.com/vshashi01/threemf2/commit/6e7e9375c31af0d99458a8ea378b84398ffcf434))
    - Fixed Readme ([`1ed1e3c`](https://github.com/vshashi01/threemf2/commit/1ed1e3cfc7a59e2840353478443d868d71ccb1cb))
    - Adjusting changelogs prior to release of threemf2 v0.1.0 ([`e1457c4`](https://github.com/vshashi01/threemf2/commit/e1457c4f407df4b85e1910e7dc4be4fbdb904b4e))
    - Adjusting changelogs prior to release of threemf2 v0.1.0 ([`7690689`](https://github.com/vshashi01/threemf2/commit/76906891365ebf0cd632d2d2f8eb4e4b1fab77cc))
    - Update changelog ([`8b22a39`](https://github.com/vshashi01/threemf2/commit/8b22a39ebc7258ffc5df57f11e93fbfd86dfe732))
    - Adjusting changelogs prior to release of threemf2 v0.1.0 ([`1a2ecd5`](https://github.com/vshashi01/threemf2/commit/1a2ecd50d22590564e9f2a7ac2c8fd4ef979f514))
    - Clean up of toml file ([`36e84d7`](https://github.com/vshashi01/threemf2/commit/36e84d7b0ee127ef30d9eb51bf21da6c6779832d))
</details>

## 0.1.2 (2025-11-30)

## 0.1.1 (2025-11-30)

## v0.1.0 (2025-11-30)

