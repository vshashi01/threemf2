/// Defines the type representing the 3MF Model element and elements and attributes related to it.
pub mod model;

/// The namespaces declared on the 3MF Model element and the document scopes that reuse them.
pub(crate) mod namespaces;

/// Defines the type representing the Metadata element and other elements and attributes related to it.
pub mod metadata;

/// Defines the type representing the Resources elements and other elements and attributes related to it.
pub mod resources;

/// Defines the type representing a  Object and other elements and atrributes related to it.
pub mod object;

/// Defines the type representing a Mesh object and other elements and attributes related to it.
pub mod mesh;

/// Defines the type representing a Components object and other elements and attributes related to it.
pub mod component;

/// Defines the Transform type for use in Model.
pub mod transform;

/// Defines the type representing Build and other elements and attributes related to it.
pub mod build;

/// Defines the type representing Triangle Sets and other elements and attributes related to it.
pub mod triangle_set;

/// Defines the type representing a Beam Lattice element and other elements and attributes related to it.
pub mod beamlattice;

/// Defines the type representing a Boolean Shape element and other elements and attributes related to it.
pub mod boolean;

/// Defines the type representing the Slice extension element and related elements.
pub mod slice;

/// Defines the type representing the Material extension elements and related elements.
pub mod material;

/// Defines the type representing the Displacement extension elements and related elements.
pub mod displacement;

/// Defines the types of the Toolpath extension elements of the model document.
pub mod toolpath;

/// Defines the types of the Toolpath extension layer parts.
pub mod toolpath_layer;

pub mod types;

mod foreign;
#[cfg(feature = "any")]
pub use foreign::any;
pub use foreign::any_extensions;
pub use foreign::skipped;

#[cfg(any(feature = "read", feature = "write", feature = "any"))]
pub(crate) mod xml;

mod constants;

/// Spike: reads a core model with quick-xml (see `xml/quick.rs`).
#[cfg(feature = "spike-quick-xml")]
pub use xml::quick::{
    QuickError as SpikeQuickError, read_model as spike_quick_read_model,
    read_model_fast as spike_quick_read_model_fast,
};
