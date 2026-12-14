//! `xml_list!` generates `FromXml` and `ToXml` for the list elements of numerous entries (such as
//! `<vertices>`), whose entries are implemented with [`fast_item!`](super::fast_item) or
//! [`xml_item!`](super::xml_item).

/// Implements `FromXml` and `ToXml` for the list element of a numerous entry type (such as
/// `<vertices>`). A malformed entry fails the list, since skipping it would shift the indices of the
/// entries after it; child elements other than entries are skipped. The entries are collected into a buffer preallocated with `capacity`.
///
/// - `force_prefix` (optional, default `true`): as for [`xml_struct!`](super::xml_struct).
/// - `attributes`: the list element's own attributes, as `field: Type = kind` with the kinds of
///   [`fast_item!`](super::fast_item), plus `checked` (a `lexical_core` integer that fails the list if invalid).
///   Empty values are ignored.
/// - `items`: the entry field, its [`XmlItem`](super::item::XmlItem) type and the table of their foreign content, if
///   its schema type allows any (`field: Type => table`; without `=> table`, foreign content of the
///   entries is dropped).
/// - `any` (optional): the type of the `any_extensions` field holding the list element's own
///   foreign content. With an `AnyExtensions`, foreign
///   child elements are kept there instead of being read as entries.
///
/// ```ignore
/// xml_list! {
///     Triangles {
///         tag: "triangles",
///         ns: DISPLACEMENT_NS,
///         force_prefix: false,
///         attributes: { did: OptionalResourceId = optional },
///         items: triangle: Triangle => triangle_any_extensions,
///         capacity: constants::MAX_TRIANGLE_BUFFER,
///         any: AnyAttributeExtensions,
///     }
/// }
/// ```
macro_rules! xml_list {
    (
        $ty:ident {
            tag: $tag:literal,
            ns: $ns:expr,
            $(force_prefix: $force:literal,)?
            attributes: { $($afield:ident: $aty:ty = $kind:ident),* $(,)? },
            items: $ifield:ident: $ity:ty $(=> $itable:ident)?,
            capacity: $capacity:expr,
            $(any: $anyty:ty,)?
        }
    ) => {
        #[cfg(feature = "read")]
        impl<'xml> ::instant_xml::FromXml<'xml> for $ty {
            #[inline]
            fn matches(id: ::instant_xml::Id<'_>, _: Option<::instant_xml::Id<'_>>) -> bool {
                id == ::instant_xml::Id { ns: $ns, name: $tag }
            }

            fn deserialize<'cx>(
                into: &mut Self::Accumulator,
                field: &'static str,
                deserializer: &mut ::instant_xml::Deserializer<'cx, 'xml>,
            ) -> ::std::result::Result<(), ::instant_xml::Error> {
                use ::instant_xml::de::Node;
                use $crate::model::domain::xml::rt;

                if into.is_some() {
                    return Err(::instant_xml::Error::DuplicateValue(field));
                }

                $(let mut $afield = rt::fast_item!(@init $kind $aty);)*
                let mut $ifield: ::std::vec::Vec<$ity> = ::std::vec::Vec::with_capacity($capacity);
                // Without a table or slot, `()` takes the foreign content and drops it.
                let (mut no_table, mut no_slot) = ((), ());
                #[allow(unused_variables)]
                let (table, slot) = (&mut no_table, &mut no_slot);
                $(
                    let mut $itable = ::std::default::Default::default();
                    let table = &mut $itable;
                )?
                $(
                    let mut any_extensions: $anyty = ::std::default::Default::default();
                    let slot = &mut any_extensions;
                )?

                while let Some(node) = deserializer.next() {
                    let Ok(node) = node else { continue };
                    match node {
                        Node::Attribute(attr) => {
                            // A list the fast path already read (see `fast_lists`).
                            if rt::FAST_LISTS
                                && attr.prefix.is_none()
                                && attr.local == rt::FAST_LIST_MARKER
                                && let Some(items) = rt::take_fast_list::<$ity>(&attr.value)
                            {
                                $ifield = items;
                                continue;
                            }
                            let Ok(id) = deserializer.attribute_id(&attr) else { continue };
                            if id.ns.is_empty() {
                                #[allow(clippy::match_single_binding)]
                                match id.name {
                                    $(
                                        // An empty value leaves the field unset; it is not unknown content.
                                        stringify!($afield) => {
                                            if !attr.value.is_empty() {
                                                let value = attr.value.as_bytes();
                                                rt::fast_item!(@assign $kind $aty, $afield, value);
                                            }
                                            continue;
                                        }
                                    )*
                                    _ => {}
                                }
                            }
                            rt::keep_foreign_attribute(&mut *slot, id, $ns, attr.prefix, &attr.value);
                        }
                        Node::Open(element) => {
                            let id = deserializer.element_id(&element);
                            let mut nested = deserializer.nested(element);
                            let Ok(id) = id else {
                                nested.ignore()?;
                                continue;
                            };
                            if id.name == <$ity as rt::XmlItem>::TAG && id.ns == <$ity as rt::XmlItem>::NS {
                                // A malformed entry fails the list (see above).
                                rt::read_item_into(&mut nested, &mut $ifield, &mut *table)?;
                                continue;
                            }
                            // Any other child element is not an entry.
                            rt::keep_foreign_element(&mut *slot, &mut nested, id, $ns)?;
                        }
                        _ => {}
                    }
                }

                $ifield.shrink_to_fit();
                *into = Some(Self {
                    $($afield: rt::fast_item!(@done $kind $afield),)*
                    $ifield,
                    $($itable,)?
                    $(any_extensions: ::std::convert::identity::<$anyty>(any_extensions),)?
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
                _: Option<::instant_xml::Id<'_>>,
                serializer: &mut ::instant_xml::Serializer<W>,
            ) -> ::std::result::Result<(), ::instant_xml::Error> {
                use $crate::model::domain::xml::rt;

                #[allow(unused_variables)]
                let (table, slot) = (&(), &());
                $(let table = &self.$itable;)?
                $(let slot: &$anyty = &self.any_extensions;)?

                let start = rt::Start::write(serializer, $tag, $ns, true $(&& $force)?, [], None)?;
                $(rt::write_attribute(serializer, stringify!($afield), "", &self.$afield)?;)*
                let mut foreign = rt::Foreign::write_attributes(serializer, $ns, slot, &[])?;
                foreign.declare_items(serializer, $ns, &self.$ifield, table)?;
                serializer.end_start()?;

                foreign.write_items(serializer, &self.$ifield, table)?;
                foreign.write_elements(serializer)?;
                start.close(serializer)
            }
        }

        // Walks the foreign content of the list and its entries; see `any::namespaces`.
        #[cfg(feature = "any")]
        impl $crate::model::domain::xml::rt::ForeignContent for $ty {
            #[allow(unused_variables)]
            fn collect_namespaces<'a>(
                &'a self,
                collector: &mut $crate::model::domain::xml::rt::NamespaceCollector<'a>,
            ) {
                $(
                    let slot: &$anyty = &self.any_extensions;
                    collector.slot(slot);
                )?
                $(collector.table(&self.$itable);)?
            }
        }
    };
}

pub(crate) use xml_list;
