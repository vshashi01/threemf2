//! `xml_struct!` generates `FromXml` and `ToXml` for 3MF element types that carry foreign
//! content (`xs:anyAttribute` / `xs:any`).
//!
//! The instant-xml derive drops unknown attributes and elements and has no hook to keep them, so
//! these types are implemented by this macro instead. The generated code produces the same XML
//! as the derive for the listed fields, and with the `any` feature it also reads and writes the
//! foreign content stored in the type's `any_extensions` field. With `any`, it also implements
//! the foreign namespace walk (`any::namespaces::ForeignContent`).
//!
//! The generated code only lists the fields; the logic is in [`rt`](super::rt).
//!
//! ```ignore
//! xml_struct! {
//!     Object {
//!         tag: "object",
//!         ns: CORE_NS,
//!         prefixes: [(PROD_PREFIX, PROD_NS), (SLICE_PREFIX, SLICE_NS)],
//!         attributes: {
//!             id: ResourceId,
//!             objecttype: Option<ObjectType> => "type",
//!             uuid: Option<UuidResource> => (PROD_NS, "UUID"),
//!             slicestackid: OptionalResourceId => (SLICE_NS),
//!         },
//!         elements: {
//!             metadatagroup: Option<MetadataGroup>,
//!             kind: Option<ObjectKind>,
//!         },
//!         any: AnyExtensions,
//!         shape: kind => ObjectKind::Any,
//!     }
//! }
//! ```
//!
//! Inputs, in this order:
//!
//! - `tag`, `ns`: the element's local name and namespace.
//! - `prefixes` (optional): an array of the `(prefix, namespace)` pairs declared on the start tag
//!   unless already in scope. Inside a document (see `document_root`) nothing is declared;
//!   written on its own, a type declares all of them.
//! - `force_prefix` (optional, default `true`): write the element with the prefix of its
//!   namespace. With `false`, an element in another namespace than its parent's is written with
//!   its prefix and also redeclares its namespace as the default, so its children are written
//!   without prefix. Elements in the core namespace are unaffected.
//! - `attributes`: `field: Type`, an attribute without namespace named after the field, or with
//!   `=> "name"` (another name), `=> (NS)` (in the namespace `NS`) or `=> (NS, "name")` (both).
//! - `elements` (optional): child element fields as `field: Type`, written in the listed order.
//!   They are matched as the field name in the element's own namespace, or as given with
//!   `=> (NS)` (in the namespace `NS`) or `=> (NS, "name")` (both).
//! - `items` (optional): list entry fields as `field: Type => table`, where `Type` implements
//!   [`XmlItem`](super::item::XmlItem) and `table` is the `ItemAttributeExtensions` field holding
//!   the foreign attributes of the entries. Written after `elements`.
//! - `any`: the type of the `any_extensions` field holding the foreign content. `any: ()` for a
//!   type whose schema allows no foreign content: it has no such field, and what is read is
//!   dropped (and reported as skipped).
//! - `shape: field => Variant` (optional): an `Option<Enum>` element field whose foreign
//!   alternative (`Variant(AnyElement)`) takes the first foreign element when no other value was
//!   read, as for the shape of a 3MF object.
//! - `document_root` (optional): marks the type as the root of a document.
//!   - `namespaces: path` is called with `&self` before the start tag is written and returns the
//!     namespaces the whole document uses (`Vec<ThreemfNamespace>`). The type declares those of
//!     its `prefixes`, and the elements below it declare none (see `namespaces::DocumentScope`).
//!   - `start_hook: path` is called right after the start tag is opened with
//!     `(&self, &mut Serializer)` and returns the `(prefix, namespace)` pairs it declared.
//! - `self_closing: true` (optional): write `<tag ... />` when no child element is present
//!   (`None` optional children and empty lists are skipped). The default matches the derive, which writes an
//!   open/close pair whenever the type has child element fields.

macro_rules! xml_struct {
    // `(namespace, name)` of an attribute: no namespace and the field name unless given.
    (@attribute $field:ident) => { ("", stringify!($field)) };
    (@attribute $field:ident $name:literal) => { ("", $name) };
    (@attribute $field:ident ($ns:expr)) => { ($ns, stringify!($field)) };
    (@attribute $field:ident ($ns:expr, $name:literal)) => { ($ns, $name) };
    // `Id` of a child element: the field name in the element's own namespace unless given.
    (@element $own:expr; $field:ident) => {
        ::instant_xml::Id { ns: $own, name: stringify!($field) }
    };
    (@element $own:expr; $field:ident ($ns:expr)) => {
        ::instant_xml::Id { ns: $ns, name: stringify!($field) }
    };
    (@element $own:expr; $field:ident ($ns:expr, $name:literal)) => {
        ::instant_xml::Id { ns: $ns, name: $name }
    };
    (@prefixes) => { [] };
    (@prefixes $prefixes:expr) => { $prefixes };
    // The `any_extensions` slot of `$this`, or `&()` for a type declared with `any: ()`.
    (@slot $this:tt ()) => { &() };
    (@slot $this:tt $anyty:tt) => { &$this.any_extensions };
    // The struct literal, with the `any_extensions` field unless the type has no slot.
    (@new $slot:ident () { $($body:tt)* }) => { Self { $($body)* } };
    (@new $slot:ident $anyty:tt { $($body:tt)* }) => { Self { $($body)* $slot } };
    (
        $ty:ident {
            tag: $tag:literal,
            ns: $ns:expr,
            $(prefixes: $prefixes:expr,)?
            $(force_prefix: $force:literal,)?
            attributes: { $($afield:ident: $aty:ty $(=> $aspec:tt)?),* $(,)? },
            $(elements: { $($efield:ident: $ety:ty $(=> $espec:tt)?),* $(,)? },)?
            $(items: { $($ifield:ident: $ity:ty => $itable:ident),* $(,)? },)?
            any: $anyty:tt,
            $(shape: $shape:ident => $variant:path,)?
            $(document_root: { namespaces: $doc:path, start_hook: $hook:path $(,)? },)?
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
                let mut any_extensions = <$anyty>::default();

                while let Some(node) = deserializer.next() {
                    match node? {
                        Node::Attribute(attr) => {
                            // A list the fast path already read (see `fast_lists`).
                            $($(
                                if rt::FAST_LISTS
                                    && attr.prefix.is_none()
                                    && attr.local == rt::FAST_LIST_MARKER
                                    && let Some(items) = rt::take_fast_list::<$ity>(&attr.value)
                                {
                                    $ifield = items;
                                    continue;
                                }
                            )*)?
                            let id = deserializer.attribute_id(&attr)?;
                            $(
                                let (ns, name) = rt::xml_struct!(@attribute $afield $($aspec)?);
                                // An unprefixed attribute also matches a field declared in the
                                // element's own namespace, as the derive allows; it is written
                                // unprefixed too.
                                if id.name == name && (id.ns == ns || (id.ns.is_empty() && ns == $ns)) {
                                    let field = stringify!($afield);
                                    rt::read_attribute::<$aty>(&mut $afield, field, deserializer, attr.value)?;
                                    continue;
                                }
                            )*
                            rt::keep_foreign_attribute(&mut any_extensions, id, $ns, attr.prefix, &attr.value);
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
                                let field = rt::xml_struct!(@element $ns; $efield $($espec)?);
                                if <$ety as FromXml<'xml>>::matches(id, Some(field)) {
                                    let field = stringify!($efield);
                                    <$ety as FromXml<'xml>>::deserialize(&mut $efield, field, &mut nested)?;
                                    continue;
                                }
                            )*)?
                            rt::keep_foreign_element(&mut any_extensions, &mut nested, id, $ns)?;
                        }
                        _ => {}
                    }
                }

                $(
                    #[cfg(feature = "any")]
                    rt::fill_shape($shape.get_mut(), &mut any_extensions, $variant);
                )?

                *into = Some(rt::xml_struct!(@new any_extensions $anyty {
                    $($afield: $afield.try_done(stringify!($afield))?,)*
                    $($($efield: $efield.try_done(stringify!($efield))?,)*)?
                    $($($ifield, $itable,)*)?
                }));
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
                const FORCE_PREFIX: bool = true $(&& $force)?;

                // Only the root of a document passes the namespaces the document uses.
                let document = None $(.or(Some($doc(self))))?;
                let prefixes = rt::xml_struct!(@prefixes $($prefixes)?);
                #[allow(unused_mut)]
                let mut start = rt::Start::write(serializer, $tag, $ns, FORCE_PREFIX, prefixes, document)?;
                $(start.declared_by_hook($hook(self, serializer)?);)?

                $(
                    let (ns, name) = rt::xml_struct!(@attribute $afield $($aspec)?);
                    rt::write_attribute(serializer, name, ns, &self.$afield)?;
                )*
                #[allow(unused_mut)]
                let mut foreign = rt::Foreign::write_attributes(serializer, $ns, rt::xml_struct!(@slot self $anyty), start.declared())?;
                $($(foreign.declare_items(serializer, <$ity as rt::XmlItem>::NS, &self.$ifield, &self.$itable)?;)*)?

                #[allow(unused_imports)]
                use rt::{AnyChild as _, ListChild as _};
                let has_children = match SELF_CLOSING {
                    true => false $($(|| (&self.$efield).child_present())*)? $($(|| !self.$ifield.is_empty())*)?,
                    false => !CHILD_FIELDS.is_empty(),
                };
                if !has_children && !foreign.has_elements() {
                    return start.end_empty(serializer);
                }

                serializer.end_start()?;
                $($(
                    let field = rt::xml_struct!(@element $ns; $efield $($espec)?);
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

                collector.slot($crate::model::domain::xml::rt::xml_struct!(@slot self $anyty));
                $($(self.$efield.collect_namespaces(collector);)*)?
                $($(collector.table(&self.$itable);)*)?
                // The entries' own child elements, such as the `<sub>` points of a toolpath hatch.
                $($(
                    #[cfg(any(feature = "read", feature = "write"))]
                    for item in &self.$ifield {
                        <$ity as $crate::model::domain::xml::rt::XmlItem>::collect_child_namespaces(
                            item, collector,
                        );
                    }
                )*)?
            }
        }
    };
}

pub(crate) use xml_struct;
