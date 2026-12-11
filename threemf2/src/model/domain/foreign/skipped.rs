//! The report of the foreign content dropped while reading a model.
//!
//! Reading keeps foreign content (`xs:any` / `xs:anyAttribute`) only with the `any` feature, and
//! even then only where the type has a place for it. Everything else is dropped. While a model
//! is read inside `record_skipped`, the namespaces of the dropped content are collected, so a
//! reader can tell its user that content was lost, for example that a document uses an extension
//! the crate does not implement and the `any` feature would have kept it.

use std::collections::BTreeSet;

#[cfg(feature = "read")]
use std::cell::RefCell;

/// The namespaces of the foreign content dropped while reading a model.
///
/// Content is dropped when the `any` feature is disabled, and with it where the 3MF type has no
/// place for it (such as a foreign element on an element that only allows foreign attributes,
/// or an attribute name that cannot be represented). Unknown content in a 3MF namespace the
/// crate implements is invalid rather than foreign, and is not reported.
///
/// With the `any-unbounded-read` feature, that unknown content is kept read-only instead, and the
/// same type lists what writing a model drops (`Model::unwritten_content`),
/// with `""` for content without namespace.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SkippedContent {
    namespaces: BTreeSet<String>,
}

impl SkippedContent {
    /// Returns `true` if nothing was dropped.
    pub fn is_empty(&self) -> bool {
        self.namespaces.is_empty()
    }

    /// The namespaces of the dropped content, in sorted order.
    pub fn namespaces(&self) -> impl Iterator<Item = &str> {
        self.namespaces.iter().map(String::as_str)
    }

    /// Returns `true` if content in the namespace `ns` was dropped.
    pub fn contains(&self, ns: &str) -> bool {
        self.namespaces.contains(ns)
    }

    /// The report of the given namespaces.
    #[cfg(feature = "any-unbounded-read")]
    pub(crate) fn from_namespaces<'a>(namespaces: impl IntoIterator<Item = &'a str>) -> Self {
        Self {
            namespaces: namespaces.into_iter().map(str::to_owned).collect(),
        }
    }
}

/// Namespace URI bound to the reserved `xmlns` prefix.
#[cfg(any(feature = "read", feature = "any"))]
pub(crate) const XMLNS_NS: &str = "http://www.w3.org/2000/xmlns/";

/// Returns `true` if `ns` may be used for top-level content of an `##other` slot: any namespace
/// except "no namespace", the 3MF core namespace and the reserved `xmlns` namespace.
#[cfg(any(feature = "read", feature = "any"))]
pub(crate) fn is_foreign_namespace(ns: &str) -> bool {
    !ns.is_empty() && ns != crate::threemf_namespaces::CORE_NS && ns != XMLNS_NS
}

/// Returns `true` if `ns` may be used for `##other` content of an element in namespace `own`.
///
/// `##other` excludes the namespace of the schema that declares the slot, so foreign content of
/// an extension element must not use that extension's namespace either.
#[cfg(any(feature = "read", all(feature = "any", feature = "write")))]
pub(crate) fn is_foreign_for(ns: &str, own: &str) -> bool {
    is_foreign_namespace(ns) && ns != own
}

#[cfg(feature = "read")]
thread_local! {
    /// The namespaces dropped so far by the read in progress; `None` outside [`record_skipped`].
    static SKIPPED: RefCell<Option<BTreeSet<String>>> = const { RefCell::new(None) };
}

/// Runs `read` and returns its result with the foreign content it dropped.
#[cfg(feature = "package-read")]
pub(crate) fn record_skipped<T>(read: impl FnOnce() -> T) -> (T, SkippedContent) {
    /// Restores the enclosing recording, also when `read` panics.
    struct Scope(Option<BTreeSet<String>>);

    impl Drop for Scope {
        fn drop(&mut self) {
            let previous = self.0.take();
            SKIPPED.with_borrow_mut(|skipped| *skipped = previous);
        }
    }

    let _scope = Scope(SKIPPED.with_borrow_mut(|skipped| skipped.replace(BTreeSet::new())));
    let result = read();
    let namespaces = SKIPPED.with_borrow_mut(|skipped| skipped.take().unwrap_or_default());
    (result, SkippedContent { namespaces })
}

/// Records that content in `ns` was dropped from an element in `own`, if it is foreign there.
#[cfg(feature = "read")]
pub(crate) fn skip(ns: &str, own: &str) {
    if !is_foreign_for(ns, own) {
        return;
    }
    SKIPPED.with_borrow_mut(|skipped| {
        if let Some(skipped) = skipped
            && !skipped.contains(ns)
        {
            skipped.insert(ns.to_owned());
        }
    });
}

#[cfg(all(test, feature = "package-read"))]
mod tests {
    use pretty_assertions::assert_eq;

    use super::{record_skipped, skip};

    #[test]
    fn records_foreign_namespaces_only() {
        let ((), skipped) = record_skipped(|| {
            skip("http://example.com/b", "own");
            skip("http://example.com/a", "own");
            skip("http://example.com/a", "own");
            skip("own", "own");
            skip("", "own");
            skip(crate::threemf_namespaces::CORE_NS, "own");
        });
        assert_eq!(
            skipped.namespaces().collect::<Vec<_>>(),
            vec!["http://example.com/a", "http://example.com/b"]
        );
    }

    #[test]
    fn ignores_skips_outside_a_recording() {
        skip("http://example.com/a", "own");
        let ((), skipped) = record_skipped(|| {});
        assert!(skipped.is_empty());
    }

    #[test]
    fn nested_recordings_are_separate() {
        let (inner, outer) = record_skipped(|| {
            skip("http://example.com/outer", "own");
            let ((), inner) = record_skipped(|| skip("http://example.com/inner", "own"));
            skip("http://example.com/outer2", "own");
            inner
        });
        assert_eq!(
            inner.namespaces().collect::<Vec<_>>(),
            vec!["http://example.com/inner"]
        );
        assert_eq!(
            outer.namespaces().collect::<Vec<_>>(),
            vec!["http://example.com/outer", "http://example.com/outer2"]
        );
    }
}
