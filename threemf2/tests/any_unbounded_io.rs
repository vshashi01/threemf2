//! Unknown content outside the `##other` rule, kept read-only with the `any-unbounded-read`
//! feature: attributes and child elements without namespace, in the 3MF core namespace or in the
//! element's own namespace. Reading keeps them, writing drops them.

mod common;

#[cfg(all(
    feature = "any-unbounded-read",
    feature = "package-read",
    feature = "package-write"
))]
mod tests {
    use pretty_assertions::assert_eq;

    use crate::common::ACME_NS;
    use threemf2::{
        model::{
            domain::{any::AnyAttributes, model::Model},
            query::get_mesh_objects_from_model,
        },
        package::{ThreemfPackageBuilder, query::get_unwritten_content},
        threemf_namespaces::{BEAM_LATTICE_NS, CORE_NS, MATERIAL_NS},
    };

    /// A model with unknown content in an extension element (`<m:colorgroup>`), on a core
    /// element (`<object>`), on list entries (`<vertex>`, `<b:beam>`), and foreign content next
    /// to it.
    fn model() -> Model {
        let xml = format!(
            r##"<model xmlns="{CORE_NS}" xmlns:m="{MATERIAL_NS}" xmlns:b="{BEAM_LATTICE_NS}" xmlns:acme="{ACME_NS}" unit="millimeter">
  <resources>
    <m:colorgroup id="1" displaypropertiesid="10" acme:cg="1"><m:color color="#FF0000"/><m:extra/></m:colorgroup>
    <object id="2" type="model" batch="7" acme:obj="2">
      <mesh>
        <vertices><vertex x="0" y="0" z="0" weight="0.5"/><vertex x="1" y="0" z="0"/><vertex x="0" y="1" z="0"/></vertices>
        <triangles><triangle v1="0" v2="1" v3="2"/></triangles>
        <b:beamlattice minlength="0.1" radius="1"><b:beams><b:beam v1="0" v2="1"><b:note/></b:beam></b:beams></b:beamlattice>
      </mesh>
    </object>
  </resources>
  <build><item objectid="2"/></build>
</model>"##
        );
        instant_xml::from_str(&xml).expect("read model")
    }

    #[test]
    fn unknown_content_is_kept_read_only() {
        let model = model();

        // Unmodelled attribute and child element of an extension element.
        let group = &model.resources.colorgroup[0];
        let unbounded = group.any_extensions.unbounded();
        assert_eq!(
            unbounded.attributes().get("", "displaypropertiesid"),
            Some("10")
        );
        assert_eq!(unbounded.elements()[0].ns(), MATERIAL_NS);
        assert_eq!(unbounded.elements()[0].name(), "extra");
        // Foreign content stays where it was.
        assert_eq!(
            group.any_extensions.attributes().get(ACME_NS, "cg"),
            Some("1")
        );
        assert_eq!(group.any_extensions.attributes().len(), 1);

        // Unprefixed attribute of a core element, also through the query view.
        let object = get_mesh_objects_from_model(&model).next().unwrap();
        assert_eq!(
            object.unbounded_content().attributes().get("", "batch"),
            Some("7")
        );
        assert_eq!(object.any_attribute(ACME_NS, "obj"), Some("2"));

        // List entries: an attribute of a vertex and an own-namespace child of a beam.
        let mesh = model.resources.object[0].get_mesh().unwrap();
        let vertices = &mesh.vertices.vertex_any_extensions;
        assert!(vertices.is_empty());
        let vertex = vertices.unbounded(0).unwrap();
        assert_eq!(vertex.attributes().get("", "weight"), Some("0.5"));
        assert!(vertices.unbounded(1).is_none());
        let beams = &mesh.beamlattice.as_ref().unwrap().beams.beam_any_extensions;
        assert!(beams.is_empty());
        assert_eq!(beams.unbounded(0).unwrap().elements()[0].name(), "note");

        assert_eq!(
            model.unwritten_content().namespaces().collect::<Vec<_>>(),
            vec!["", BEAM_LATTICE_NS, MATERIAL_NS]
        );
    }

    #[test]
    fn writing_drops_unknown_content() {
        let model = model();
        let xml = instant_xml::to_string(&model).expect("write model");
        for unknown in [
            "displaypropertiesid",
            "<m:extra",
            "batch=",
            "weight=",
            "<b:note",
        ] {
            assert!(!xml.contains(unknown), "{unknown} written: {xml}");
        }
        // Foreign content is still written.
        assert!(xml.contains(r#"acme:cg="1""#), "{xml}");
        assert!(xml.contains(r#"acme:obj="2""#), "{xml}");

        let reread: Model = instant_xml::from_str(&xml).expect("read back");
        assert!(reread.unwritten_content().is_empty());
        assert_eq!(
            reread.resources.colorgroup[0].color,
            model.resources.colorgroup[0].color
        );
    }

    #[test]
    fn package_lists_unwritten_content() {
        let mut builder = ThreemfPackageBuilder::new();
        builder.set_root_model(model());
        let package = builder.build().expect("package");

        let unwritten: Vec<_> = get_unwritten_content(&package).collect();
        assert_eq!(unwritten.len(), 1);
        let (path, content) = &unwritten[0];
        assert_eq!(*path, None);
        assert!(content.contains(""));
        assert!(content.contains(MATERIAL_NS));
    }

    /// Unknown content can only be read, not created.
    #[test]
    fn unknown_content_cannot_be_created() {
        let mut attributes = AnyAttributes::new();
        assert!(attributes.set("", "batch", "7").is_err());
        assert!(attributes.set(CORE_NS, "batch", "7").is_err());
    }
}
