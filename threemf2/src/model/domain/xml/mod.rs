//! The XML machinery behind the 3MF types that carry foreign content: the macros that generate
//! their `FromXml` / `ToXml` implementations (and, with the `any` feature, their foreign
//! namespace walk), and the helpers those implementations share.
//!
//! - [`xml_struct!`] for elements with attributes and child elements ([struct_macro.rs](struct_macro.rs))
//! - [`xml_list!`] for list elements of numerous entries, such as `<vertices>` ([list.rs](list.rs))
//! - [`fast_item!`] / [`xml_item!`] for their entries ([item.rs](item.rs))
//! - [`rt`]: the functions the generated code calls, so the macros only list the fields

#[cfg(feature = "read")]
pub(crate) mod fast_lists;
#[cfg(feature = "read")]
pub(crate) mod helpers;
pub(crate) mod item;
pub(crate) mod list;
pub(crate) mod rt;
pub(crate) mod struct_macro;

#[cfg(any(feature = "read", feature = "write"))]
pub(crate) use item::{fast_item, xml_item};
pub(crate) use list::xml_list;
pub(crate) use struct_macro::xml_struct;
