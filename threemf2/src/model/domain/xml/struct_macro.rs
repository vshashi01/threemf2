//! `xml_struct!` generates `FromXml` and `ToXml` for 3MF element types that carry foreign
//! content (`xs:anyAttribute` / `xs:any`).
//!
//! The instant-xml derive drops unknown attributes and elements and has no hook to keep them, so
//! these types are implemented by this macro instead. The generated code produces the same XML
//! as the derive for the listed fields, and with the `any` feature it also reads and writes the
//! foreign content stored in the type's `AnyExtensions` / `AnyAttributeExtensions` field. With
//! `any`, it also implements the foreign namespace walk (`any::namespaces::ForeignContent`).
//!
//! The generated code only lists the fields; the logic is in [`rt`](super::rt).
//!
//! ```ignore
//! xml_struct! {
//!     Build {
//!         tag: "build",
//!         ns: CORE_NS,
//!         prefixes: [(PROD_PREFIX, PROD_NS)],
//!         force_prefix: false,
//!         attributes: { uuid: Option<UuidResource> => (PROD_NS, "UUID") },
//!         elements: { item: Vec<Item> => (CORE_NS, "item") },
//!         any: any_extensions: AnyAttributeExtensions,
//!     }
//! }
//! ```
//!
//! Inputs, in this order:
//!
//! - `tag`, `ns`: the element's local name and namespace.
//! - `prefixes`: an array of the `(prefix, namespace)` pairs declared on the start tag unless
//!   already in scope. Inside a document (see `document_namespaces`) nothing is declared; written
//!   on its own, a type declares all of them.
//! - `force_prefix`: write the element with a prefix even when its namespace is the default.
//! - `attributes`: `field: Type => (namespace, name)`; use `""` for attributes without namespace.
//! - `elements` (optional): child element fields, written in the listed order.
//! - `items` (optional): list entry fields as `field: Type => table`, where `Type` implements
//!   [`XmlItem`](super::item::XmlItem) and `table` is the `ItemAttributeExtensions` field holding
//!   the foreign attributes of the entries. Written after `elements`.
//! - `any`: the field holding the foreign content.
//! - `shape: field => Variant` (optional): an `Option<Enum>` element field whose foreign
//!   alternative (`Variant(AnyElement)`) takes the first foreign element when no other value was
//!   read, as for the shape of a 3MF object.
//! - `document_namespaces: path` (optional): marks the type as the root of a document. Called
//!   with `&self` before the start tag is written; returns the namespaces the whole document
//!   uses (`Vec<ThreemfNamespace>`). The type declares those of its `prefixes`, and the elements
//!   below it declare none (see `namespaces::DocumentScope`).
//! - `start_hook: path` (optional): called right after the start tag is opened with
//!   `(&self, &mut Serializer)`; returns the `(prefix, namespace)` pairs it declared.
//! - `self_closing: true` (optional): write `<tag ... />` when no child element is present
//!   (`None` optional children are skipped). The default matches the derive, which writes an
//!   open/close pair whenever the type has child element fields.

macro_rules! xml_struct {
    (
        $ty:ident {
            tag: $tag:literal,
            ns: $ns:expr,
            prefixes: $prefixes:expr,
            force_prefix: $force:literal,
            attributes: { $($afield:ident: $aty:ty => ($ans:expr, $aname:literal)),* $(,)? },
            $(elements: { $($efield:ident: $ety:ty => ($ens:expr, $ename:literal)),* $(,)? },)?
            $(items: { $($ifield:ident: $ity:ty => $itable:ident),* $(,)? },)?
            any: $any:ident: $anyty:ty,
            $(shape: $shape:ident => $variant:path,)?
            $(document_namespaces: $doc:path,)?
            $(start_hook: $hook:path,)?
            $(self_closing: $self_closing:literal,)?
        }
    ) => {
        #[cfg(feature = "read")]
        impl<'xml> ::instant_xml::FromXml<'xml> for $ty {
            #[inline]
            fn matches(id: ::instant_xml::Id<'_>, _field: Option<::instant_xml::Id<'_>>) -> bool {
                id == ::instant_xml::Id { ns: $ns, name: $tag }
            }

            fn deserialize<'cx>(
                into: &mut Self::Accumulator,
                field: &'static str,
                deserializer: &mut ::instant_xml::Deserializer<'cx, 'xml>,
            ) -> ::std::result::Result<(), ::instant_xml::Error> {
                #[allow(unused_imports)]
                use ::instant_xml::{Accumulate, FromXml, de::Node};
                use $crate::model::domain::xml::rt;

                if into.is_some() {
                    return Err(::instant_xml::Error::DuplicateValue(field));
                }

                $(let mut $afield = <$aty as FromXml<'xml>>::Accumulator::default();)*
                $($(let mut $efield = <$ety as FromXml<'xml>>::Accumulator::default();)*)?
                $($(
                    let mut $ifield: ::std::vec::Vec<$ity> = ::std::vec::Vec::new();
                    let mut $itable = ::std::default::Default::default();
                )*)?
                let mut $any = <$anyty>::default();

                while let Some(node) = deserializer.next() {
                    match node? {
                        Node::Attribute(attr) => {
                            let id = deserializer.attribute_id(&attr)?;
                            $(
                                // An unprefixed attribute also matches a field declared in the
                                // element's own namespace, as the derive allows; it is written
                                // unprefixed too.
                                if id.name == $aname
                                    && (id.ns == $ans || (id.ns.is_empty() && $ans == $ns))
                                {
                                    let name = stringify!($afield);
                                    rt::read_attribute::<$aty>(&mut $afield, name, deserializer, attr.value)?;
                                    continue;
                                }
                            )*
                            rt::keep_foreign_attribute(&mut $any, id, $ns, attr.prefix, &attr.value);
                        }
                        Node::Open(element) => {
                            let id = deserializer.element_id(&element)?;
                            let mut nested = deserializer.nested(element);
                            $($(
                                if id.ns == <$ity as rt::XmlItem>::NS && id.name == <$ity as rt::XmlItem>::TAG {
                                    rt::read_item_into(&mut nested, &mut $ifield, &mut $itable)?;
                                    continue;
                                }
                            )*)?
                            $($(
                                let field = ::instant_xml::Id { ns: $ens, name: $ename };
                                if <$ety as FromXml<'xml>>::matches(id, Some(field)) {
                                    let name = stringify!($efield);
                                    <$ety as FromXml<'xml>>::deserialize(&mut $efield, name, &mut nested)?;
                                    continue;
                                }
                            )*)?
                            rt::keep_foreign_element(&mut $any, &mut nested, id, $ns)?;
                        }
                        _ => {}
                    }
                }

                $(
                    #[cfg(feature = "any")]
                    rt::fill_shape($shape.get_mut(), &mut $any, $variant);
                )?

                *into = Some(Self {
                    $($afield: $afield.try_done(stringify!($afield))?,)*
                    $($($efield: $efield.try_done(stringify!($efield))?,)*)?
                    $($($ifield, $itable,)*)?
                    $any,
                });
                Ok(())
            }

            type Accumulator = Option<Self>;
            const KIND: ::instant_xml::Kind = ::instant_xml::Kind::Element;
        }

        #[cfg(feature = "write")]
        impl ::instant_xml::ToXml for $ty {
            fn serialize<W: ::std::fmt::Write + ?Sized>(
                &self,
                _field: Option<::instant_xml::Id<'_>>,
                serializer: &mut ::instant_xml::Serializer<W>,
            ) -> ::std::result::Result<(), ::instant_xml::Error> {
                #[allow(unused_imports)]
                use ::instant_xml::ToXml;
                use $crate::model::domain::xml::rt;

                // The names of the child element fields. As the derive does, a type with child
                // element fields writes an open/close pair unless it is `self_closing`.
                const CHILD_FIELDS: &[&str] =
                    &[$($(stringify!($efield),)*)? $($(stringify!($ifield),)*)?];
                const SELF_CLOSING: bool = false $(|| $self_closing)?;

                // Only the root of a document passes the namespaces the document uses.
                let document = None $(.or(Some($doc(self))))?;
                #[allow(unused_mut)]
                let mut start = rt::Start::write(serializer, $tag, $ns, $force, $prefixes, document)?;
                $(start.declared_by_hook($hook(self, serializer)?);)?

                $(rt::write_attribute(serializer, $aname, $ans, &self.$afield)?;)*
                #[allow(unused_mut)]
                let mut foreign = rt::Foreign::write_attributes(serializer, $ns, &self.$any, start.declared())?;
                $($(foreign.declare_items(serializer, <$ity as rt::XmlItem>::NS, &self.$ifield, &self.$itable)?;)*)?

                let has_children = match SELF_CLOSING {
                    true => false $($(|| ToXml::present(&self.$efield))*)? $($(|| !self.$ifield.is_empty())*)?,
                    false => !CHILD_FIELDS.is_empty(),
                };
                if !has_children && !foreign.has_elements() {
                    return start.end_empty(serializer);
                }

                serializer.end_start()?;
                $($(
                    let field = ::instant_xml::Id { ns: $ens, name: $ename };
                    ToXml::serialize(&self.$efield, Some(field), serializer)?;
                )*)?
                $($(foreign.write_items(serializer, &self.$ifield, &self.$itable)?;)*)?
                foreign.write_elements(serializer)?;
                start.close(serializer)
            }
        }

        // Walks the foreign content of this type and its children; see `any::namespaces`.
        #[cfg(feature = "any")]
        impl $crate::model::domain::xml::rt::ForeignContent for $ty {
            fn collect_namespaces<'a>(
                &'a self,
                collector: &mut $crate::model::domain::xml::rt::NamespaceCollector<'a>,
            ) {
                #[allow(unused_imports)]
                use $crate::model::domain::xml::rt::ForeignContent;

                collector.slot(&self.$any);
                $($(self.$efield.collect_namespaces(collector);)*)?
                $($(collector.table(&self.$itable);)*)?
            }
        }
    };
}

pub(crate) use xml_struct;
