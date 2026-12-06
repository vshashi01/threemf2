//! `xml_list!` generates `FromXml` and `ToXml` for the list elements of numerous entries (such as
//! `<vertices>`), whose entries are implemented with [`fast_item!`](super::fast_item) or
//! [`xml_item!`](super::xml_item).

/// Implements `FromXml` and `ToXml` for the list element of a numerous entry type (such as
/// `<vertices>`), read leniently: malformed entries are skipped and child elements other than
/// entries are skipped. The entries are collected into a buffer preallocated with `capacity`.
///
/// - `attributes`: the list element's own attributes, as `field: Type = kind` with the kinds of
///   [`fast_item!`](super::fast_item), plus `checked` (a `lexical_core` integer that fails the list if invalid).
///   Empty values are ignored.
/// - `items`: the entry field, its [`XmlItem`](super::item::XmlItem) type and the table of their foreign content, if
///   its schema type allows any (`field: Type => table`; without `=> table`, foreign content of the
///   entries is dropped).
/// - `any` (optional): the list element's own foreign content. With an `AnyExtensions`, foreign
///   child elements are kept there instead of being read as entries.
///
/// ```ignore
/// xml_list! {
///     Triangles {
///         tag: "triangles",
///         ns: DISPLACEMENT_NS,
///         force_prefix: false,
///         attributes: { did: OptionalResourceId = bytes },
///         items: triangle: Triangle => triangle_any_extensions,
///         capacity: constants::MAX_TRIANGLE_BUFFER,
///         any: any_extensions: AnyAttributeExtensions,
///     }
/// }
/// ```
macro_rules! xml_list {
    (
        $ty:ident {
            tag: $tag:literal,
            ns: $ns:expr,
            force_prefix: $force:literal,
            attributes: { $($afield:ident: $aty:ty = $kind:ident),* $(,)? },
            items: $ifield:ident: $ity:ty $(=> $itable:ident)?,
            capacity: $capacity:expr,
            $(any: $any:ident: $anyty:ty,)?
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

                if into.is_some() {
                    return Err(::instant_xml::Error::DuplicateValue(field));
                }

                $(let mut $afield = $crate::model::domain::xml::fast_item!(@init $kind $aty);)*
                let mut $ifield: ::std::vec::Vec<$ity> = ::std::vec::Vec::with_capacity($capacity);
                let mut no_table = ();
                #[allow(unused_variables)]
                let table = &mut no_table;
                $(
                    let mut $itable = ::std::default::Default::default();
                    let table = &mut $itable;
                )?
                $(
                    #[allow(unused_mut)]
                    let mut $any = <$anyty>::default();
                )?

                while let Some(node) = deserializer.next() {
                    let Ok(node) = node else { continue };
                    match node {
                        #[allow(unused_variables)]
                        Node::Attribute(attr) => {
                            let Ok(id) = deserializer.attribute_id(&attr) else { continue };
                            if id.ns.is_empty() && !attr.value.is_empty() {
                                #[allow(clippy::match_single_binding)]
                                match id.name {
                                    $(
                                        stringify!($afield) => {
                                            $crate::model::domain::xml::fast_item!(
                                                @assign $kind $aty, $afield, attr.value.as_bytes()
                                            );
                                            continue;
                                        }
                                    )*
                                    _ => {}
                                }
                            }
                            $(
                                #[cfg(feature = "any")]
                                if let Some(attributes) =
                                    $crate::model::domain::any_extensions::AnySlot::slot_attributes_mut(
                                        &mut $any,
                                    )
                                {
                                    $crate::model::domain::any::read::capture_attribute(
                                        attributes,
                                        id,
                                        $ns,
                                        attr.prefix,
                                        &attr.value,
                                    );
                                }
                            )?
                        }
                        Node::Open(element) => {
                            let id = deserializer.element_id(&element);
                            let mut nested = deserializer.nested(element);
                            let Ok(id) = id else {
                                nested.ignore()?;
                                continue;
                            };
                            if id.name == <$ity as $crate::model::domain::xml::item::XmlItem>::TAG
                                && id.ns == <$ity as $crate::model::domain::xml::item::XmlItem>::NS
                            {
                                // Malformed entries are skipped.
                                let _ = $crate::model::domain::xml::item::read_item_into(
                                    &mut nested,
                                    &mut $ifield,
                                    &mut *table,
                                );
                                continue;
                            }
                            $(
                                #[cfg(feature = "any")]
                                if let Some(elements) =
                                    $crate::model::domain::any_extensions::AnySlot::slot_elements_mut(
                                        &mut $any,
                                    )
                                    && $crate::model::domain::any::is_foreign_for(id.ns, $ns)
                                {
                                    elements.push(
                                        $crate::model::domain::any::read::read_element(
                                            &mut nested,
                                            id,
                                        )?,
                                    );
                                    continue;
                                }
                            )?
                            // Any other child element is not an entry.
                            nested.ignore()?;
                        }
                        _ => {}
                    }
                }

                $ifield.shrink_to_fit();
                *into = Some(Self {
                    $($afield: $crate::model::domain::xml::fast_item!(@done $kind $afield),)*
                    $ifield,
                    $($itable,)?
                    $($any,)?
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
                #[allow(unused_imports)]
                use ::instant_xml::ToXml;

                let mut context = ::instant_xml::ser::Context::<0>::default();
                context.default_ns = $ns;
                context.force_prefix = $force;
                let element = serializer.write_start($tag, $ns, Some(context))?;
                $(
                    if ToXml::present(&self.$afield) {
                        serializer.write_attr(stringify!($afield), "", &self.$afield)?;
                    }
                )*

                #[allow(unused_variables)]
                let table = &();
                $(let table = &self.$itable;)?

                #[cfg(feature = "any")]
                #[allow(unused_variables)]
                let (foreign_attributes, foreign_elements) = (
                    $crate::model::domain::any::AnyAttributes::empty(),
                    &[] as &[$crate::model::domain::any::AnyElement],
                );
                $(
                    #[cfg(feature = "any")]
                    let (foreign_attributes, foreign_elements) = (
                        $crate::model::domain::any_extensions::AnySlot::slot_attributes(&self.$any),
                        $crate::model::domain::any_extensions::AnySlot::slot_elements(&self.$any),
                    );
                )?
                #[cfg(feature = "any")]
                let mut scope = $crate::model::domain::any::write::write_foreign_attributes(
                    serializer,
                    &[],
                    $ns,
                    foreign_attributes,
                    foreign_elements,
                )?;
                #[cfg(feature = "any")]
                $crate::model::domain::any::write::declare_item_namespaces(
                    serializer,
                    &mut scope,
                    $ns,
                    table,
                    self.$ifield.len(),
                    <$ity as $crate::model::domain::xml::item::XmlItem>::TAG,
                )?;
                serializer.end_start()?;

                #[cfg(feature = "any")]
                $crate::model::domain::xml::item::write_items(
                    serializer,
                    &self.$ifield,
                    table,
                    &scope,
                )?;
                #[cfg(not(feature = "any"))]
                $crate::model::domain::xml::item::write_items(
                    serializer,
                    &self.$ifield,
                    table,
                )?;
                #[cfg(feature = "any")]
                $crate::model::domain::any::write::write_foreign_elements(
                    serializer,
                    &scope,
                    foreign_elements,
                )?;
                serializer.write_close(element)
            }
        }

        // Walks the foreign content of the list and its entries; see `any::namespaces`.
        #[cfg(feature = "any")]
        impl $crate::model::domain::any::namespaces::ForeignContent for $ty {
            #[allow(unused_variables)]
            fn collect_namespaces<'a>(
                &'a self,
                collector: &mut $crate::model::domain::any::namespaces::NamespaceCollector<'a>,
            ) {
                $(collector.slot(&self.$any);)?
                $(collector.table(&self.$itable);)?
            }
        }
    };
}

pub(crate) use xml_list;
