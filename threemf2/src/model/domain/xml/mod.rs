//! The XML machinery behind the 3MF types that carry foreign content: the macros that generate
//! their `FromXml` / `ToXml` implementations (and, with the `any` feature, their foreign
//! namespace walk), and the helpers those implementations share.
//!
//! - [`xml_struct!`] for elements with attributes and child elements ([struct_macro.rs](struct_macro.rs))
//! - [`xml_list!`] for list elements of numerous entries, such as `<vertices>` ([list.rs](list.rs))
//! - [`fast_item!`] / [`xml_item!`] for their entries ([item.rs](item.rs))
//! - [`rt`]: the functions the generated code calls, so the macros only list the fields

#[cfg(feature = "experimental-fast-read")]
pub(crate) mod fast_lists;
/// Without the `experimental-fast-read` feature: the same functions, reading with instant-xml alone.
#[cfg(all(feature = "read", not(feature = "experimental-fast-read")))]
pub(crate) mod fast_lists {
    use crate::model::domain::model::Model;
    use crate::model::domain::skipped::{SkippedContent, record_skipped};

    /// Whether the fast path is compiled in.
    pub(crate) const ENABLED: bool = false;

    /// The attribute that marks a list read by the fast path.
    pub(crate) const MARKER: &str = "threemf2-fast-list";

    /// No list is read by the fast path.
    #[inline(always)]
    pub(crate) fn take<T>(_index: &str) -> Option<Vec<T>> {
        None
    }

    /// Reads a model part, with the foreign content dropped while reading it.
    #[cfg_attr(not(feature = "package-read"), allow(dead_code))]
    pub(crate) fn read_model(text: &str) -> (Result<Model, instant_xml::Error>, SkippedContent) {
        read(text)
    }

    /// Reads the root element `T` of a part, with the foreign content dropped while reading it.
    pub(crate) fn read<T>(text: &str) -> (Result<T, instant_xml::Error>, SkippedContent)
    where
        T: for<'xml> instant_xml::FromXml<'xml>,
    {
        record_skipped(|| instant_xml::from_str::<T>(text))
    }
}
#[cfg(feature = "read")]
pub(crate) mod helpers;
pub(crate) mod item;
pub(crate) mod list;
#[cfg(feature = "spike-quick-xml")]
pub(crate) mod quick;
pub(crate) mod rt;
pub(crate) mod struct_macro;

#[cfg(any(feature = "read", feature = "write"))]
pub(crate) use item::{fast_item, xml_item};
pub(crate) use list::xml_list;
pub(crate) use struct_macro::xml_struct;
