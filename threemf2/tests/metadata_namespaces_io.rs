//! Vendor-defined metadata names (`vendor:Name`): the core specification (3.4.1) requires their
//! prefix to be declared on `<model>`, so the namespace is kept when reading and declared there
//! when writing.

#[cfg(all(feature = "read", feature = "write"))]
mod tests {
    use pretty_assertions::assert_eq;

    use threemf2::model::builder::{ModelBuilder, Unit};
    use threemf2::model::domain::model::Model;
    use threemf2::threemf_namespaces::{CORE_NS, PROD_NS};

    const VENDOR_NS: &str = "http://vendor.example/3mf/2026";

    fn namespace_of<'a>(model: &'a Model, name: &str) -> Option<&'a str> {
        model
            .metadata
            .iter()
            .find(|m| m.name.as_ref() == name)
            .unwrap_or_else(|| panic!("no metadata {name}"))
            .namespace
            .as_deref()
    }

    /// The start tag of `<model>` in `xml`.
    fn model_start(xml: &str) -> &str {
        let start = xml.find("<model").unwrap();
        &xml[start..start + xml[start..].find('>').unwrap()]
    }

    /// A model with one cube object and build item, set up by `f`.
    fn build(f: impl FnOnce(&mut ModelBuilder) -> threemf2::model::builder::ObjectId) -> Model {
        let mut builder = ModelBuilder::new(Unit::Millimeter, true);
        let id = f(&mut builder);
        builder.add_build(None).unwrap();
        builder.add_build_item(id).unwrap();
        builder.build().unwrap()
    }

    fn cube(builder: &mut ModelBuilder) -> threemf2::model::builder::ObjectId {
        builder
            .add_mesh_object(|obj| {
                obj.add_vertex(&[0.0, 0.0, 0.0])
                    .add_vertex(&[1.0, 0.0, 0.0])
                    .add_vertex(&[0.0, 1.0, 0.0])
                    .add_triangle(&[0, 1, 2]);
                Ok(())
            })
            .unwrap()
    }

    #[test]
    fn reading_resolves_the_prefix_of_metadata_names() {
        let xml = format!(
            r#"<model xmlns="{CORE_NS}" xmlns:vendor="{VENDOR_NS}">
                <metadata name="Title">t</metadata>
                <metadata name="vendor:Version">1</metadata>
                <metadata name="unbound:Version">2</metadata>
                <resources /><build />
            </model>"#
        );
        let model = instant_xml::from_str::<Model>(&xml).unwrap();

        assert_eq!(namespace_of(&model, "Title"), None);
        assert_eq!(namespace_of(&model, "vendor:Version"), Some(VENDOR_NS));
        // An undeclared prefix is read leniently, without a namespace.
        assert_eq!(namespace_of(&model, "unbound:Version"), None);
    }

    #[test]
    fn writing_declares_metadata_namespaces_once_on_model() {
        let model = build(|builder| {
            builder
                .add_metadata("Title", Some("t"))
                .add_namespaced_metadata("vendor", VENDOR_NS, "Version", Some("1"))
                .add_namespaced_metadata("vendor", VENDOR_NS, "Profile", Some("fine"));
            builder
                .add_mesh_object(|obj| {
                    obj.add_namespaced_metadata("other", "http://other.example/ns", "Part", None)
                        .add_vertex(&[0.0, 0.0, 0.0])
                        .add_vertex(&[1.0, 0.0, 0.0])
                        .add_vertex(&[0.0, 1.0, 0.0])
                        .add_triangle(&[0, 1, 2]);
                    Ok(())
                })
                .unwrap()
        });

        let xml = instant_xml::to_string(&model).unwrap();
        let start = model_start(&xml);
        assert!(
            start.contains(&format!(r#"xmlns:vendor="{VENDOR_NS}""#)),
            "{start}"
        );
        // Names in object (and build item) metadata groups are declared on <model> too.
        assert!(
            start.contains(r#"xmlns:other="http://other.example/ns""#),
            "{start}"
        );
        assert_eq!(xml.matches("xmlns:vendor=").count(), 1);
        assert_eq!(xml.matches("xmlns:other=").count(), 1);
        assert!(xml.contains(r#"<metadata name="vendor:Version">1</metadata>"#));

        let reread = instant_xml::from_str::<Model>(&xml).unwrap();
        assert_eq!(reread, model);
    }

    #[test]
    fn build_item_metadata_is_declared_on_model() {
        let mut builder = ModelBuilder::new(Unit::Millimeter, true);
        let id = cube(&mut builder);
        builder.add_build(None).unwrap();
        builder
            .add_build_item_advanced(id, |item| {
                item.add_namespaced_metadata("vendor", VENDOR_NS, "Plate", Some("2"));
                Ok(())
            })
            .unwrap();
        let model = builder.build().unwrap();

        let xml = instant_xml::to_string(&model).unwrap();
        assert!(model_start(&xml).contains(&format!(r#"xmlns:vendor="{VENDOR_NS}""#)));
        assert_eq!(instant_xml::from_str::<Model>(&xml).unwrap(), model);
    }

    /// A name with the prefix of a known extension is declared by `<model>`'s own context,
    /// even when the model does not otherwise use that extension.
    #[test]
    fn known_extension_prefix_is_declared_once() {
        let model = build(|builder| {
            builder.add_namespaced_metadata("p", PROD_NS, "Note", Some("n"));
            cube(builder)
        });

        let xml = instant_xml::to_string(&model).unwrap();
        assert!(model_start(&xml).contains(&format!(r#"xmlns:p="{PROD_NS}""#)));
        assert_eq!(xml.matches("xmlns:p=").count(), 1);
        assert_eq!(instant_xml::from_str::<Model>(&xml).unwrap(), model);
    }

    /// One prefix cannot be declared for two namespaces on `<model>`.
    #[test]
    fn conflicting_metadata_prefixes_fail_to_write() {
        let two_namespaces = build(|builder| {
            builder
                .add_namespaced_metadata("vendor", VENDOR_NS, "A", None)
                .add_namespaced_metadata("vendor", "http://elsewhere.example/ns", "B", None);
            cube(builder)
        });
        assert!(instant_xml::to_string(&two_namespaces).is_err());

        let known_prefix = build(|builder| {
            builder.add_namespaced_metadata("p", VENDOR_NS, "A", None);
            cube(builder)
        });
        assert!(instant_xml::to_string(&known_prefix).is_err());
    }
}
