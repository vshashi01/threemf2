//! Foreign XML content: the content of the `xs:any` / `xs:anyAttribute` extension points that
//! belongs to no 3MF namespace the crate implements.
//!
//! - [`any`]: the owned foreign content (`AnyElement`, `AnyAttribute`), its reading and writing,
//!   and the namespace walk (`any` feature)
//! - [`any_extensions`]: the slots the 3MF types keep it in, present with or without the feature
//! - [`skipped`]: the report of the foreign content dropped while reading
//!
//! They are public as `model::domain::any`, `model::domain::any_extensions` and
//! `model::domain::skipped`.

/// Owned foreign XML content for the `xs:any` and `xs:anyAttribute` extension points.
#[cfg(feature = "any")]
pub mod any;

/// Always-present containers for foreign XML content, populated with the `any` feature.
pub mod any_extensions;

/// The report of the foreign content dropped while reading a model.
pub mod skipped;
