//! Reading and writing of list entries (such as `<vertex>` or `<beam>`) together with the
//! per-entry foreign content kept by their list element in an
//! [`ItemAttributeExtensions`](crate::model::domain::any_extensions::ItemAttributeExtensions) or
//! [`ItemAnyExtensions`](crate::model::domain::any_extensions::ItemAnyExtensions).
//!
//! List entries are read and written in hot loops, so they do not carry their own foreign
//! content field. [`XmlItem::read_item`] collects foreign content in an `AnyExtensions` that
//! [`read_item_into`] stores in the list's table under the entry's index, and [`write_items`]
//! writes it back from that table.

#[cfg(feature = "read")]
use instant_xml::Deserializer;
#[cfg(feature = "write")]
use instant_xml::{Id, Serializer, ToXml};

#[cfg(any(feature = "read", feature = "write"))]
use instant_xml::Error;

#[cfg(feature = "read")]
use crate::model::domain::any_extensions::AnyExtensions;
#[cfg(any(feature = "read", feature = "write"))]
use crate::model::domain::any_extensions::ItemTable;

/// A list entry whose foreign content is kept by its list element.
#[cfg(any(feature = "read", feature = "write"))]
pub(crate) trait XmlItem: Sized {
    /// Local name of the entry element.
    const TAG: &'static str;
    /// Namespace of the entry element.
    const NS: &'static str;

    /// Reads the entry whose start tag was just consumed, passing foreign content to `capture`.
    #[cfg(feature = "read")]
    fn read_item(
        deserializer: &mut Deserializer<'_, '_>,
        capture: &mut AnyExtensions,
    ) -> Result<Self, Error>;

    /// Writes the start tag and the schema attributes, exactly as the entry's `ToXml` does,
    /// leaving the start tag open, and returns the element to close.
    ///
    /// Only used for entries with foreign content, so unused without the `any` feature.
    #[cfg(feature = "write")]
    #[cfg_attr(not(feature = "any"), allow(dead_code))]
    fn write_open<W: std::fmt::Write + ?Sized>(
        &self,
        serializer: &mut Serializer<'_, W>,
    ) -> Result<instant_xml::ser::Element<'static, 0>, Error>;

    /// Whether the entry has child elements of its own (such as `<sub>`), which
    /// [`write_children`](Self::write_children) writes after the start tag.
    #[cfg(feature = "write")]
    #[cfg_attr(not(feature = "any"), allow(dead_code))]
    fn has_children(&self) -> bool {
        false
    }

    /// Writes the entry's own child elements; see [`has_children`](Self::has_children).
    #[cfg(feature = "write")]
    #[cfg_attr(not(feature = "any"), allow(dead_code))]
    fn write_children<W: std::fmt::Write + ?Sized>(
        &self,
        _serializer: &mut Serializer<'_, W>,
    ) -> Result<(), Error> {
        Ok(())
    }

    /// Records the foreign content of the entry's own child elements (see
    /// [`has_children`](Self::has_children)) in the namespace walk. The entry's own foreign
    /// content is in its list's table, which the walk records separately.
    #[cfg(feature = "any")]
    fn collect_child_namespaces<'a>(
        &'a self,
        _collector: &mut crate::model::domain::any::namespaces::NamespaceCollector<'a>,
    ) {
    }
}

/// Implements `FromXml` and [`XmlItem`] for a list entry whose fields are all attributes. Its
/// `ToXml` stays derived; `write_open` writes the same start tag and attributes. Foreign child
/// elements are passed to the capture, which keeps them for tables with element storage.
///
/// `force_prefix` is optional and defaults to `true`, as for [`xml_struct!`](super::xml_struct); it
/// must match the derived `ToXml`. Attributes are unqualified and named after their field, or as
/// given with `field: Type => "name"`.
///
/// ```ignore
/// xml_item! {
///     Beam {
///         tag: "beam",
///         ns: BEAM_LATTICE_NS,
///         force_prefix: false,
///         attributes: { v1: ResourceIndex, r1: Option<f64> },
///     }
/// }
/// ```
#[cfg(any(feature = "read", feature = "write"))]
macro_rules! xml_item {
    (
        $ty:ident {
            tag: $tag:literal,
            ns: $ns:expr,
            $(force_prefix: $force:literal,)?
            attributes: { $($afield:ident: $aty:ty $(=> $aname:literal)?),* $(,)? },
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
                use $crate::model::domain::xml::rt;

                if into.is_some() {
                    return Err(::instant_xml::Error::DuplicateValue(field));
                }
                *into = Some(<Self as rt::XmlItem>::read_item(
                    deserializer,
                    &mut rt::AnyExtensions::default(),
                )?);
                Ok(())
            }

            type Accumulator = Option<Self>;
            const KIND: ::instant_xml::Kind = ::instant_xml::Kind::Element;
        }

        impl $crate::model::domain::xml::rt::XmlItem for $ty {
            const TAG: &'static str = $tag;
            const NS: &'static str = $ns;

            #[cfg(feature = "read")]
            fn read_item(
                deserializer: &mut ::instant_xml::Deserializer<'_, '_>,
                capture: &mut $crate::model::domain::xml::rt::AnyExtensions,
            ) -> ::std::result::Result<Self, ::instant_xml::Error> {
                use $crate::model::domain::xml::rt;
                #[allow(unused_imports)]
                use ::instant_xml::{Accumulate, FromXml, de::Node};

                $(let mut $afield = <$aty as FromXml<'_>>::Accumulator::default();)*

                while let Some(node) = deserializer.next() {
                    match node? {
                        Node::Attribute(attr) => {
                            let id = deserializer.attribute_id(&attr)?;
                            if !id.ns.is_empty() {
                                rt::keep_foreign_attribute(capture, id, $ns, attr.prefix, &attr.value);
                                continue;
                            }
                            $(
                                let (_, name) = rt::xml_struct!(@attribute $afield $($aname)?);
                                if id.name == name {
                                    rt::read_attribute::<$aty>(
                                        &mut $afield,
                                        stringify!($afield),
                                        deserializer,
                                        attr.value,
                                    )?;
                                    continue;
                                }
                            )*
                            #[cfg(feature = "any-unbounded-read")]
                            rt::keep_foreign_attribute(capture, id, $ns, attr.prefix, &attr.value);
                        }
                        Node::Open(element) => {
                            let id = deserializer.element_id(&element)?;
                            let mut nested = deserializer.nested(element);
                            rt::keep_foreign_element(capture, &mut nested, id, $ns)?;
                        }
                        _ => {}
                    }
                }

                Ok(Self {
                    $($afield: $afield.try_done(stringify!($afield))?,)*
                })
            }

            #[cfg(feature = "write")]
            fn write_open<W: ::std::fmt::Write + ?Sized>(
                &self,
                serializer: &mut ::instant_xml::Serializer<'_, W>,
            ) -> ::std::result::Result<::instant_xml::ser::Element<'static, 0>, ::instant_xml::Error>
            {
                #[allow(unused_imports)]
                use ::instant_xml::ToXml;

                let mut context = ::instant_xml::ser::Context::<0>::default();
                context.default_ns = $ns;
                context.force_prefix = true $(&& $force)?;
                let element = serializer.write_start($tag, $ns, Some(context))?;
                $(
                    if ToXml::present(&self.$afield) {
                        let (_, name) = $crate::model::domain::xml::rt::xml_struct!(@attribute $afield $($aname)?);
                        serializer.write_attr(name, "", &self.$afield)?;
                    }
                )*
                Ok(element)
            }
        }
    };
}

#[cfg(any(feature = "read", feature = "write"))]
pub(crate) use xml_item;

/// Implements `FromXml` and [`XmlItem`] for a numerous list entry (such as `<vertex>`) with a
/// lenient fast reader: values are parsed with `lexical_core`, and a missing or unparsable value
/// falls back to its default instead of failing the entry, so list indices never shift. Its
/// `ToXml` stays derived; `write_open` writes the same start tag and attributes. `force_prefix` is
/// optional and defaults to `true`; it must match the derived `ToXml`.
///
/// Each attribute is `field: Type = kind`, where `kind` is one of:
/// - `number`: a [`Double`](crate::model::Double), `0` if missing or invalid.
/// - `index`: a plain integer, `0` if missing or invalid.
/// - `optional`: an `OptionalResourceIndex` / `OptionalResourceId`, `none()` if missing or
///   invalid.
/// - `bytes`: a type built with `From<&[u8]>` from the raw value, `none()` if missing.
/// - `checked`: a plain integer, `0` if missing; an invalid value fails the entry.
/// - `opt` / `opt_number`: an `Option` of an integer / of a `Double`, `None` if missing; an
///   invalid value fails the entry.
/// - `required` / `required_number`: an integer / a `Double` that must be present; a missing or
///   invalid value fails the entry.
///
/// `elements` (optional) lists child element fields of the entry as `field: Vec<Type>`, read with
/// `Type`'s `FromXml` (such as the `<sub>` points of a toolpath hatch). With them, the macro also
/// implements `ToXml`, which writes an empty element when every list is empty; without them,
/// `ToXml` stays derived. Other child elements are dropped and reported as skipped.
///
/// ```ignore
/// fast_item! {
///     Vertex {
///         tag: "vertex",
///         ns: CORE_NS,
///         force_prefix: false,
///         attributes: { x: Double = number, y: Double = number, z: Double = number },
///     }
/// }
/// ```
#[cfg(any(feature = "read", feature = "write"))]
macro_rules! fast_item {
    (@init number $ty:ty) => { 0.0_f64 };
    (@init index $ty:ty) => { <$ty as ::std::default::Default>::default() };
    (@init optional $ty:ty) => { <$ty>::none() };
    (@init bytes $ty:ty) => { <$ty>::none() };

    (@assign number $ty:ty, $var:ident, $value:expr) => {
        $var = ::lexical_core::parse($value).unwrap_or_default()
    };
    (@assign index $ty:ty, $var:ident, $value:expr) => {
        $var = ::lexical_core::parse($value).unwrap_or_default()
    };
    (@assign optional $ty:ty, $var:ident, $value:expr) => {
        if let Ok(value) = ::lexical_core::parse($value) {
            $var = <$ty>::new(value);
        }
    };
    (@assign bytes $ty:ty, $var:ident, $value:expr) => {
        $var = $value.into()
    };
    (@init checked $ty:ty) => { <$ty as ::std::default::Default>::default() };
    (@assign checked $ty:ty, $var:ident, $value:expr) => {
        $var = ::lexical_core::parse($value).map_err(|_| {
            ::instant_xml::Error::MissingValue(concat!("Invalid values as ", stringify!($var)))
        })?
    };

    (@init opt $ty:ty) => { ::std::option::Option::None };
    (@assign opt $ty:ty, $var:ident, $value:expr) => {
        $var = Some(::lexical_core::parse($value).map_err(|_| {
            ::instant_xml::Error::MissingValue(concat!("Invalid values as ", stringify!($var)))
        })?)
    };
    (@init opt_number $ty:ty) => { ::std::option::Option::None };
    (@assign opt_number $ty:ty, $var:ident, $value:expr) => {
        $var = Some($crate::model::Double::new(::lexical_core::parse($value).map_err(|_| {
            ::instant_xml::Error::MissingValue(concat!("Invalid values as ", stringify!($var)))
        })?))
    };

    (@init required $ty:ty) => { ::std::option::Option::None::<$ty> };
    (@assign required $ty:ty, $var:ident, $value:expr) => {
        $var = Some(::lexical_core::parse($value).map_err(|_| {
            ::instant_xml::Error::MissingValue(concat!("Invalid values as ", stringify!($var)))
        })?)
    };
    (@init required_number $ty:ty) => { ::std::option::Option::None::<f64> };
    (@assign required_number $ty:ty, $var:ident, $value:expr) => {
        $var = Some(::lexical_core::parse($value).map_err(|_| {
            ::instant_xml::Error::MissingValue(concat!("Invalid values as ", stringify!($var)))
        })?)
    };

    (@done number $var:ident) => { $crate::model::Double::new($var) };
    (@done required $var:ident) => {
        $var.ok_or(::instant_xml::Error::MissingValue(stringify!($var)))?
    };
    (@done required_number $var:ident) => {
        $crate::model::Double::new(
            $var.ok_or(::instant_xml::Error::MissingValue(stringify!($var)))?,
        )
    };
    (@done $kind:ident $var:ident) => { $var };

    (
        $ty:ident {
            tag: $tag:literal,
            ns: $ns:expr,
            $(force_prefix: $force:literal,)?
            attributes: { $($afield:ident: $aty:ty = $kind:ident),* $(,)? },
            $(elements: { $($efield:ident: $ety:ty),* $(,)? },)?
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
                _: &'static str,
                deserializer: &mut ::instant_xml::Deserializer<'cx, 'xml>,
            ) -> ::std::result::Result<(), ::instant_xml::Error> {
                use $crate::model::domain::xml::rt;

                *into = Some(<Self as rt::XmlItem>::read_item(
                    deserializer,
                    &mut rt::AnyExtensions::default(),
                )?);
                Ok(())
            }

            type Accumulator = Option<Self>;
            const KIND: ::instant_xml::Kind = ::instant_xml::Kind::Element;
        }

        impl $crate::model::domain::xml::rt::XmlItem for $ty {
            const TAG: &'static str = $tag;
            const NS: &'static str = $ns;

            #[cfg(feature = "read")]
            fn read_item(
                deserializer: &mut ::instant_xml::Deserializer<'_, '_>,
                capture: &mut $crate::model::domain::xml::rt::AnyExtensions,
            ) -> ::std::result::Result<Self, ::instant_xml::Error> {
                use $crate::model::domain::xml::rt;
                use ::instant_xml::de::Node;

                $(let mut $afield = rt::fast_item!(@init $kind $aty);)*
                $($(
                    let mut $efield: <$ety as ::instant_xml::FromXml<'_>>::Accumulator =
                        ::std::default::Default::default();
                )*)?

                while let Some(node) = deserializer.next() {
                    match node? {
                        Node::Attribute(attr) => {
                            // Schema attributes are unqualified; prefixed ones belong to other
                            // namespaces.
                            if attr.prefix.is_some() {
                                let id = deserializer.attribute_id(&attr)?;
                                rt::keep_foreign_attribute(capture, id, $ns, attr.prefix, &attr.value);
                                continue;
                            }

                            match attr.local {
                                $(
                                    stringify!($afield) => {
                                        rt::fast_item!(
                                            @assign $kind $aty, $afield, attr.value.as_bytes()
                                        );
                                    }
                                )*
                                #[cfg(feature = "any-unbounded-read")]
                                _ => {
                                    let id = deserializer.attribute_id(&attr)?;
                                    rt::keep_foreign_attribute(capture, id, $ns, None, &attr.value);
                                }
                                #[cfg(not(feature = "any-unbounded-read"))]
                                _ => {}
                            }
                        }
                        Node::Open(data) => {
                            // The entries keep no foreign elements, only their own children.
                            let id = deserializer.element_id(&data)?;
                            let mut nested = deserializer.nested(data);
                            $($(
                                if <$ety as ::instant_xml::FromXml<'_>>::matches(id, None) {
                                    <$ety as ::instant_xml::FromXml<'_>>::deserialize(
                                        &mut $efield,
                                        stringify!($efield),
                                        &mut nested,
                                    )?;
                                    continue;
                                }
                            )*)?
                            rt::keep_foreign_element(&mut (), &mut nested, id, $ns)?;
                        }
                        Node::Text(_) => {}
                        _ => {
                            return Err(::instant_xml::Error::UnexpectedNode(
                                "Unexpected".to_owned(),
                            ));
                        }
                    }
                }

                Ok(Self {
                    $($afield: rt::fast_item!(@done $kind $afield),)*
                    $($($efield: ::instant_xml::Accumulate::try_done($efield, stringify!($efield))?,)*)?
                })
            }

            #[cfg(feature = "write")]
            fn write_open<W: ::std::fmt::Write + ?Sized>(
                &self,
                serializer: &mut ::instant_xml::Serializer<'_, W>,
            ) -> ::std::result::Result<::instant_xml::ser::Element<'static, 0>, ::instant_xml::Error>
            {
                #[allow(unused_imports)]
                use ::instant_xml::ToXml;

                let mut context = ::instant_xml::ser::Context::<0>::default();
                context.default_ns = $ns;
                context.force_prefix = true $(&& $force)?;
                let element = serializer.write_start($tag, $ns, Some(context))?;
                $(
                    if ToXml::present(&self.$afield) {
                        serializer.write_attr(stringify!($afield), "", &self.$afield)?;
                    }
                )*
                Ok(element)
            }

            $(
                #[cfg(feature = "write")]
                fn has_children(&self) -> bool {
                    false $(|| !self.$efield.is_empty())*
                }

                #[cfg(feature = "write")]
                fn write_children<W: ::std::fmt::Write + ?Sized>(
                    &self,
                    serializer: &mut ::instant_xml::Serializer<'_, W>,
                ) -> ::std::result::Result<(), ::instant_xml::Error> {
                    $(::instant_xml::ToXml::serialize(&self.$efield, None, serializer)?;)*
                    Ok(())
                }

                #[cfg(feature = "any")]
                fn collect_child_namespaces<'c>(
                    &'c self,
                    collector: &mut $crate::model::domain::xml::rt::NamespaceCollector<'c>,
                ) {
                    use $crate::model::domain::xml::rt::ForeignContent;

                    $(self.$efield.collect_namespaces(collector);)*
                }
            )?
        }

        // An entry with child elements writes itself; one without keeps its derived `ToXml`.
        $(
            #[cfg(feature = "write")]
            impl ::instant_xml::ToXml for $ty {
                fn serialize<W: ::std::fmt::Write + ?Sized>(
                    &self,
                    _: Option<::instant_xml::Id<'_>>,
                    serializer: &mut ::instant_xml::Serializer<W>,
                ) -> ::std::result::Result<(), ::instant_xml::Error> {
                    use $crate::model::domain::xml::rt::XmlItem;

                    let element = self.write_open(serializer)?;
                    if false $(|| !self.$efield.is_empty())* {
                        serializer.end_start()?;
                        self.write_children(serializer)?;
                        serializer.write_close(element)
                    } else {
                        serializer.end_empty()
                    }
                }
            }
        )?
    };
}

#[cfg(any(feature = "read", feature = "write"))]
pub(crate) use fast_item;

/// Reads one entry and appends it to `items`, recording its foreign content in `table`.
#[cfg(feature = "read")]
#[inline]
pub(crate) fn read_item_into<T: XmlItem, Tb: ItemTable>(
    deserializer: &mut Deserializer<'_, '_>,
    items: &mut Vec<T>,
    table: &mut Tb,
) -> Result<(), Error> {
    let mut capture = AnyExtensions::default();
    let item = T::read_item(deserializer, &mut capture)?;
    #[cfg(feature = "any")]
    if !capture.is_empty() || capture.has_unbounded() {
        table.push_read(items.len(), capture);
    }
    #[cfg(not(feature = "any"))]
    let _ = table;
    items.push(item);
    Ok(())
}

/// Writes the entries of a list and the foreign content recorded for them in `table`.
///
/// With the `any` feature, the namespaces must have been declared on the list element with
/// [`declare_item_namespaces`](crate::model::domain::any::write::declare_item_namespaces), which
/// returned `scope`.
#[cfg(feature = "write")]
pub(crate) fn write_items<T: XmlItem + ToXml, Tb: ItemTable, W: std::fmt::Write + ?Sized>(
    serializer: &mut Serializer<'_, W>,
    items: &[T],
    table: &Tb,
    #[cfg(feature = "any")] scope: &crate::model::domain::any::write::ForeignScope,
) -> Result<(), Error> {
    let id = Some(Id {
        ns: T::NS,
        name: T::TAG,
    });

    #[cfg(feature = "any")]
    if table.last_index().is_some() {
        use crate::model::domain::any::write::{write_foreign_elements, write_item_attributes};

        let mut entries = table.entry_parts().peekable();
        for (index, item) in items.iter().enumerate() {
            match entries.next_if(|(i, _, _)| *i == index) {
                Some((_, attributes, elements))
                    if !attributes.is_empty() || !elements.is_empty() =>
                {
                    let element = item.write_open(serializer)?;
                    write_item_attributes(serializer, scope, attributes)?;
                    if elements.is_empty() && !item.has_children() {
                        serializer.end_empty()?;
                    } else {
                        serializer.end_start()?;
                        item.write_children(serializer)?;
                        write_foreign_elements(serializer, scope, elements)?;
                        serializer.write_close(element)?;
                    }
                }
                _ => item.serialize(id, serializer)?,
            }
        }
        return Ok(());
    }

    #[cfg(not(feature = "any"))]
    let _ = table;

    for item in items {
        item.serialize(id, serializer)?;
    }
    Ok(())
}
