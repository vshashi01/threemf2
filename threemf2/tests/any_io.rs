//! End-to-end tests for foreign (xs:any / xs:anyAttribute) content with the `any` feature:
//! builder -> package write -> package read -> query.

#[cfg(all(
    feature = "any",
    feature = "package-read",
    feature = "package-write",
    feature = "package-lazy-read"
))]
mod tests {
    use instant_xml::{FromXml, ToXml};
    use pretty_assertions::assert_eq;

    use threemf2::{
        model::{
            builder::{ItemBuilder, ItemError, ModelBuilder, ModelError, ObjectId, Unit},
            domain::{
                any::{AnyAttributes, AnyElement, AnyError, AnyNode},
                model::Model,
            },
            query::get_items_from_model,
        },
        package::{
            CachePolicy, ThreemfPackage, ThreemfPackageBuilder, ThreemfPackageLazyReader,
            query::get_items,
        },
    };

    use std::io::Cursor;

    const ACME_NS: &str = "http://acme.example/3mf/2026";

    fn add_triangle_object(builder: &mut ModelBuilder) -> ObjectId {
        builder
            .add_mesh_object(|obj| {
                obj.add_vertices(&[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]])
                    .add_triangle(&[0, 1, 2]);
                Ok(())
            })
            .expect("mesh object")
    }

    fn acme_info() -> AnyElement {
        AnyElement::new(ACME_NS, "info")
            .unwrap()
            .with_prefix_hint("acme")
            .with_attribute("", "rev", "3")
            .unwrap()
            .with_child(AnyElement::new(ACME_NS, "note").unwrap().with_text("hello"))
    }

    fn build_model() -> Model {
        let mut builder = ModelBuilder::new(Unit::Millimeter, true);
        let object = add_triangle_object(&mut builder);
        builder.add_build(None).unwrap();
        builder
            .add_build_item_advanced(object, |item| {
                item.partnumber("part-1")
                    .any_attribute(ACME_NS, "batch", "42")?
                    .any_element(acme_info())?;
                Ok(())
            })
            .unwrap();
        builder.add_build_item(object).unwrap();
        builder.build().expect("model")
    }

    fn write(model: Model) -> Cursor<Vec<u8>> {
        let mut package_builder = ThreemfPackageBuilder::new();
        package_builder.set_root_model(model);
        let package = package_builder.build().expect("package");

        let mut buf = Cursor::new(Vec::new());
        package.write(&mut buf).expect("write package");
        buf.set_position(0);
        buf
    }

    #[test]
    fn builder_adds_foreign_content_to_item() {
        let model = build_model();
        let items = get_items_from_model(&model).collect::<Vec<_>>();

        assert_eq!(items[0].any_attribute(ACME_NS, "batch"), Some("42"));
        assert_eq!(items[0].any_elements(), &[acme_info()]);
        assert!(items[1].any_extensions().is_empty());
    }

    #[test]
    fn foreign_content_survives_package_roundtrip() {
        let model = build_model();
        let mut buf = write(model.clone());

        let package = ThreemfPackage::from_reader(&mut buf, false).expect("read package");
        assert_eq!(package.root.build, model.build);

        let items = get_items(&package).collect::<Vec<_>>();
        assert_eq!(items.len(), 2);

        let first = &items[0].view;
        assert_eq!(first.part_number(), Some("part-1"));
        assert_eq!(first.any_attribute(ACME_NS, "batch"), Some("42"));
        assert_eq!(first.any_attributes().len(), 1);

        let info = first.any_elements_in(ACME_NS).collect::<Vec<_>>();
        assert_eq!(info.len(), 1);
        assert!(info[0].is(ACME_NS, "info"));
        assert_eq!(info[0].attribute("", "rev"), Some("3"));
        assert_eq!(info[0].child(ACME_NS, "note").unwrap().text(), "hello");
        assert!(matches!(
            info[0].children()[0],
            AnyNode::Element(ref note) if note.is(ACME_NS, "note")
        ));

        assert!(items[1].view.any_extensions().is_empty());
        assert_eq!(items[1].view.any_elements_in(ACME_NS).count(), 0);
    }

    #[test]
    fn foreign_content_is_read_by_lazy_reader() {
        let mut buf = write(build_model());

        let package = ThreemfPackageLazyReader::from_reader(&mut buf, CachePolicy::NoCache)
            .expect("read package");
        let batch = package
            .with_model(package.root_model_path(), |model| {
                get_items_from_model(model)
                    .next()
                    .and_then(|item| item.any_attribute(ACME_NS, "batch").map(str::to_owned))
            })
            .expect("root model");

        assert_eq!(batch.as_deref(), Some("42"));
    }

    #[test]
    fn builder_rejects_invalid_foreign_content() {
        type AddItem = fn(&mut ItemBuilder) -> Result<(), ItemError>;
        let invalid: [(AddItem, AnyError); 3] = [
            (
                |item| {
                    item.any_attribute("", "batch", "42")?;
                    Ok(())
                },
                AnyError::NotForeignNamespace(String::new()),
            ),
            (
                |item| {
                    item.any_attribute(ACME_NS, "not:valid", "42")?;
                    Ok(())
                },
                AnyError::InvalidName("not:valid".to_owned()),
            ),
            (
                |item| {
                    item.any_element(AnyElement::new("", "info").unwrap())?;
                    Ok(())
                },
                AnyError::NotForeignNamespace(String::new()),
            ),
        ];

        for (add, expected) in invalid {
            let mut builder = ModelBuilder::new(Unit::Millimeter, true);
            let object = add_triangle_object(&mut builder);
            builder.add_build(None).unwrap();

            let result = builder.add_build_item_advanced(object, add);
            match result {
                Err(ModelError::ItemError(ItemError::InvalidAnyExtension(err))) => {
                    assert_eq!(err, expected)
                }
                other => panic!("unexpected result: {:?}", other.map(|_| ())),
            }
        }
    }

    #[test]
    fn builder_rejects_invalid_item_path() {
        let mut builder = ModelBuilder::new(Unit::Millimeter, true);
        let object = add_triangle_object(&mut builder);
        builder.add_build(None).unwrap();

        let result = builder.add_build_item_advanced(object, |item| {
            item.path("")?;
            Ok(())
        });
        assert!(matches!(
            result,
            Err(ModelError::ItemError(ItemError::InvalidPath(_)))
        ));
    }
    /// A model with foreign content in every core extension point, plus an unknown required
    /// extension.
    fn model_xml_with_foreign_content() -> String {
        let core = threemf2::threemf_namespaces::CORE_NS;
        format!(
            r##"<model xmlns="{core}" xmlns:acme="{ACME_NS}" unit="millimeter" requiredextensions="acme" acme:model="1">
  <metadata name="Title" acme:meta="2">Hello</metadata>
  <resources acme:res="3">
    <basematerials id="1" acme:bm="4"><base name="Red" displaycolor="#FF0000" acme:base="5"/></basematerials>
    <object id="2" type="model" acme:obj="6">
      <metadatagroup acme:mg="14"><metadata name="Part">Gear</metadata></metadatagroup>
      <mesh acme:mesh="7">
        <vertices acme:verts="8"><vertex x="0" y="0" z="0"/><vertex x="1" y="0" z="0"/><vertex x="0" y="1" z="0"/></vertices>
        <triangles acme:tris="9"><triangle v1="0" v2="1" v3="2"/></triangles>
        <acme:meshdata/>
      </mesh>
      <acme:objdata/>
    </object>
    <object id="3" type="model"><acme:shape kind="sphere"/></object>
    <object id="4" type="model"><components acme:comps="10"><component objectid="2" acme:comp="11"><acme:compdata/></component></components></object>
    <acme:texture id="20"/>
  </resources>
  <build acme:build="12"><item objectid="4" acme:item="13"><acme:itemdata/></item></build>
  <acme:modeldata/>
</model>"##
        )
    }

    fn assert_foreign_content(model: &Model) {
        use threemf2::model::domain::object::ObjectKind;

        let attr = |ext: &threemf2::model::domain::any::AnyAttributes, name: &str| {
            ext.get(ACME_NS, name).map(str::to_owned)
        };
        let names = |elements: &[AnyElement]| {
            elements
                .iter()
                .map(|e| e.name().to_owned())
                .collect::<Vec<_>>()
        };

        assert_eq!(
            attr(model.any_extensions.attributes(), "model").as_deref(),
            Some("1")
        );
        assert_eq!(names(model.any_extensions.elements()), ["modeldata"]);
        assert_eq!(
            attr(model.metadata[0].any_extensions.attributes(), "meta").as_deref(),
            Some("2")
        );
        assert_eq!(model.metadata[0].value.as_deref(), Some("Hello"));

        let resources = &model.resources;
        assert_eq!(
            attr(resources.any_extensions.attributes(), "res").as_deref(),
            Some("3")
        );
        assert_eq!(names(resources.any_extensions.elements()), ["texture"]);
        let bm = &resources.basematerials[0];
        assert_eq!(
            attr(bm.any_extensions.attributes(), "bm").as_deref(),
            Some("4")
        );
        assert_eq!(
            attr(bm.base[0].any_extensions.attributes(), "base").as_deref(),
            Some("5")
        );

        let mesh_object = &resources.object[0];
        assert_eq!(
            attr(mesh_object.any_extensions.attributes(), "obj").as_deref(),
            Some("6")
        );
        assert_eq!(names(mesh_object.any_extensions.elements()), ["objdata"]);
        let group = mesh_object.metadatagroup.as_ref().expect("metadata group");
        assert_eq!(group.metadata[0].value.as_deref(), Some("Gear"));
        assert_eq!(
            attr(group.any_extensions.attributes(), "mg").as_deref(),
            Some("14")
        );
        let mesh = mesh_object.get_mesh().expect("mesh");
        assert_eq!(
            attr(mesh.any_extensions.attributes(), "mesh").as_deref(),
            Some("7")
        );
        assert_eq!(names(mesh.any_extensions.elements()), ["meshdata"]);
        assert_eq!(
            attr(mesh.vertices.any_extensions.attributes(), "verts").as_deref(),
            Some("8")
        );
        assert_eq!(
            attr(mesh.triangles.any_extensions.attributes(), "tris").as_deref(),
            Some("9")
        );
        assert_eq!(mesh.vertices.vertex.len(), 3);

        match &resources.object[1].kind {
            Some(ObjectKind::Any(shape)) => {
                assert!(shape.is(ACME_NS, "shape"));
                assert_eq!(shape.attribute("", "kind"), Some("sphere"));
            }
            other => panic!("expected a foreign shape, got {other:?}"),
        }
        assert!(resources.object[1].any_extensions.is_empty());

        let components = resources.object[2]
            .get_components_object()
            .expect("components");
        assert_eq!(
            attr(components.any_extensions.attributes(), "comps").as_deref(),
            Some("10")
        );
        let component = &components.component[0];
        assert_eq!(
            attr(component.any_extensions.attributes(), "comp").as_deref(),
            Some("11")
        );
        assert_eq!(names(component.any_extensions.elements()), ["compdata"]);

        assert_eq!(
            attr(model.build.any_extensions.attributes(), "build").as_deref(),
            Some("12")
        );
        let item = &model.build.item[0];
        assert_eq!(
            attr(item.any_extensions.attributes(), "item").as_deref(),
            Some("13")
        );
        assert_eq!(names(item.any_extensions.elements()), ["itemdata"]);
    }

    #[test]
    fn foreign_content_in_all_core_elements_roundtrips() {
        let xml = model_xml_with_foreign_content();
        let model = instant_xml::from_str::<Model>(&xml).expect("read model");
        assert_foreign_content(&model);

        // The unknown required extension and every foreign namespace survive the package writer,
        // which strips unused namespace declarations from <model>.
        let mut buf = write(model.clone());
        let package = ThreemfPackage::from_reader(&mut buf, false).expect("read package");
        assert_foreign_content(&package.root);
        assert_eq!(package.root, model);
    }

    #[test]
    fn builder_and_views_for_objects_components_and_model() {
        use threemf2::model::query::{
            get_components_objects_from_model, get_mesh_objects_from_model, get_model_view,
        };

        let mut builder = ModelBuilder::new(Unit::Millimeter, true);
        builder.any_attribute(ACME_NS, "model", "1").unwrap();
        builder
            .any_element(AnyElement::new(ACME_NS, "modeldata").unwrap())
            .unwrap();

        let mesh_id = builder
            .add_mesh_object(|obj| {
                obj.any_attribute(ACME_NS, "obj", "2")?
                    .any_element(acme_info())?;
                obj.add_vertices(&[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]])
                    .add_triangle(&[0, 1, 2]);
                Ok(())
            })
            .unwrap();
        let assembly_id = builder
            .add_components_object(|obj| {
                obj.add_component_advanced(mesh_id, |component| {
                    component.any_attribute(ACME_NS, "comp", "3")?;
                    Ok(())
                })?;
                Ok(())
            })
            .unwrap();
        builder.add_build(None).unwrap();
        builder.add_build_item(assembly_id).unwrap();

        let invalid = builder.add_mesh_object(|obj| {
            obj.any_attribute("", "obj", "2")?;
            Ok(())
        });
        assert!(matches!(
            invalid,
            Err(threemf2::model::builder::MeshObjectError::InvalidAnyExtension(_))
        ));

        let model = builder.build().unwrap();
        let mut buf = write(model);
        let package = ThreemfPackage::from_reader(&mut buf, false).expect("read package");
        let model = &package.root;

        let view = get_model_view(model);
        assert_eq!(view.any_attribute(ACME_NS, "model"), Some("1"));
        assert_eq!(view.any_elements_in(ACME_NS).count(), 1);

        let mesh_object = get_mesh_objects_from_model(model).next().unwrap();
        assert_eq!(mesh_object.any_attribute(ACME_NS, "obj"), Some("2"));
        assert_eq!(mesh_object.any_elements(), &[acme_info()]);
        assert!(mesh_object.mesh_any_extensions().is_empty());

        let assembly = get_components_objects_from_model(model).next().unwrap();
        let component = assembly.components().next().unwrap();
        assert_eq!(component.any_attribute(ACME_NS, "comp"), Some("3"));
    }
    /// Reads `xml`, writes it back and reads it again; returns the first read value after
    /// checking the round trip.
    fn roundtrip<T>(xml: &str) -> T
    where
        T: for<'xml> instant_xml::FromXml<'xml> + instant_xml::ToXml + PartialEq + std::fmt::Debug,
    {
        let value = instant_xml::from_str::<T>(xml).expect("read");
        let written = instant_xml::to_string(&value).expect("write");
        let reread = instant_xml::from_str::<T>(&written).expect("read back");
        assert_eq!(
            reread, value,
            "round trip changed the value; written: {written}"
        );
        value
    }

    #[test]
    fn foreign_content_in_extension_elements_roundtrips() {
        use threemf2::model::domain::{
            beamlattice::BeamLattice, displacement::DisplacementMesh,
            displacement::NormVectorGroup, material::ColorGroup, slice::Slice,
            triangle_set::TriangleSets,
        };
        use threemf2::threemf_namespaces::{
            BEAM_LATTICE_NS, CORE_TRIANGLESET_NS, DISPLACEMENT_NS, MATERIAL_NS, SLICE_NS,
        };

        let a = |attrs: &threemf2::model::domain::any::AnyAttributes, name: &str| {
            attrs.get(ACME_NS, name).map(str::to_owned)
        };

        // Attribute-only slot (material).
        let group: ColorGroup = roundtrip(&format!(
            r##"<colorgroup xmlns="{MATERIAL_NS}" xmlns:acme="{ACME_NS}" id="1" acme:cg="1"><color color="#FF0000FF" /></colorgroup>"##
        ));
        assert_eq!(
            a(group.any_extensions.attributes(), "cg").as_deref(),
            Some("1")
        );

        // Attributes and elements (slice), with a foreign element after the known children.
        let slice: Slice = roundtrip(&format!(
            r#"<slice xmlns="{SLICE_NS}" xmlns:acme="{ACME_NS}" ztop="0.1" acme:s="2"><vertices><vertex x="0" y="0" /><vertex x="1" y="0" /></vertices><polygon startv="0"><segment v2="1" /></polygon><acme:layerinfo n="7"/></slice>"#
        ));
        assert_eq!(
            a(slice.any_extensions.attributes(), "s").as_deref(),
            Some("2")
        );
        assert_eq!(
            slice.any_extensions.elements()[0].attribute("", "n"),
            Some("7")
        );

        // Elements-only slot (<b:beams>) inside a full slot (<b:beamlattice>); `cap` is an
        // unprefixed attribute declared in the beam lattice namespace.
        let lattice: BeamLattice = roundtrip(&format!(
            r#"<beamlattice xmlns="{BEAM_LATTICE_NS}" xmlns:acme="{ACME_NS}" minlength="0.0001" radius="1" cap="sphere" acme:bl="3"><beams><beam v1="0" v2="1" r1="1.5" r2="1.6" /><acme:beamnote/></beams><acme:latticenote/></beamlattice>"#
        ));
        assert_eq!(
            a(lattice.any_extensions.attributes(), "bl").as_deref(),
            Some("3")
        );
        assert_eq!(lattice.any_extensions.elements()[0].name(), "latticenote");
        assert_eq!(
            lattice.beams.any_extensions.elements()[0].name(),
            "beamnote"
        );
        assert!(lattice.cap.is_some());

        // Triangle sets.
        let sets: TriangleSets = roundtrip(&format!(
            r#"<trianglesets xmlns="{CORE_TRIANGLESET_NS}" xmlns:acme="{ACME_NS}" acme:ts="4"><triangleset name="A" identifier="a" acme:set="5"><ref index="2" /><acme:setnote/></triangleset></trianglesets>"#
        ));
        assert_eq!(
            a(sets.any_extensions.attributes(), "ts").as_deref(),
            Some("4")
        );
        let set = &sets.trianglesets[0];
        assert_eq!(
            a(set.any_extensions.attributes(), "set").as_deref(),
            Some("5")
        );
        assert_eq!(set.any_extensions.elements()[0].name(), "setnote");

        // Hand-written readers (displacement).
        let group: NormVectorGroup = roundtrip(&format!(
            r#"<normvectorgroup xmlns="{DISPLACEMENT_NS}" xmlns:acme="{ACME_NS}" id="1" acme:nvg="6"><normvector x="0" y="0" z="1" /><acme:nvgnote/></normvectorgroup>"#
        ));
        assert_eq!(
            a(group.any_extensions.attributes(), "nvg").as_deref(),
            Some("6")
        );
        assert_eq!(group.any_extensions.elements()[0].name(), "nvgnote");
        assert_eq!(group.normvector.len(), 1);

        let mesh: DisplacementMesh = roundtrip(&format!(
            r#"<displacementmesh xmlns="{DISPLACEMENT_NS}" xmlns:acme="{ACME_NS}" acme:dm="7"><vertices acme:v="8"><vertex x="0" y="0" z="0" /><vertex x="1" y="0" z="0" /><vertex x="0" y="1" z="0" /></vertices><triangles acme:t="9"><triangle v1="0" v2="1" v3="2" /></triangles><acme:meshnote/></displacementmesh>"#
        ));
        assert_eq!(
            a(mesh.any_extensions.attributes(), "dm").as_deref(),
            Some("7")
        );
        assert_eq!(
            a(mesh.vertices.any_extensions.attributes(), "v").as_deref(),
            Some("8")
        );
        assert_eq!(
            a(mesh.triangles.any_extensions.attributes(), "t").as_deref(),
            Some("9")
        );
        assert_eq!(mesh.any_extensions.elements()[0].name(), "meshnote");
        assert_eq!(mesh.vertices.vertex.len(), 3);
    }

    #[test]
    fn own_namespace_content_is_not_foreign() {
        use threemf2::model::domain::material::ColorGroup;
        use threemf2::threemf_namespaces::MATERIAL_NS;

        // `##other` excludes the extension's own namespace: an unknown `m:` attribute or element
        // on <m:colorgroup> is not foreign content and is not kept.
        let group = instant_xml::from_str::<ColorGroup>(&format!(
            r##"<m:colorgroup xmlns:m="{MATERIAL_NS}" id="1" m:unknown="x"><m:color color="#FF0000FF" /></m:colorgroup>"##
        ))
        .expect("read");
        assert!(group.any_extensions.is_empty());
        assert_eq!(group.color.len(), 1);
    }

    #[test]
    fn extension_builders_expose_foreign_content() {
        use threemf2::model::query::{get_color_groups_from_model, get_mesh_objects_from_model};

        let mut builder = ModelBuilder::new(Unit::Millimeter, true);
        builder.add_color_group(|group| {
            group
                .any_extensions_mut()
                .attributes_mut()
                .set(ACME_NS, "cg", "1")
                .unwrap();
            group.add_color(threemf2::model::Color {
                r: 255,
                g: 0,
                b: 0,
                a: 255,
            });
        });
        let object = builder
            .add_mesh_object(|obj| {
                obj.add_vertices(&[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]])
                    .add_triangle(&[0, 1, 2]);
                obj.mesh_any_extensions_mut()
                    .push_element(AnyElement::new(ACME_NS, "meshnote").unwrap())?;
                Ok(())
            })
            .unwrap();
        builder.add_build(None).unwrap();
        builder.add_build_item(object).unwrap();

        let mut buf = write(builder.build().unwrap());
        let package = ThreemfPackage::from_reader(&mut buf, false).expect("read package");
        let model = &package.root;

        let group = get_color_groups_from_model(model).next().unwrap();
        assert_eq!(
            group.any_extensions().attributes().get(ACME_NS, "cg"),
            Some("1")
        );
        let mesh = get_mesh_objects_from_model(model).next().unwrap();
        assert_eq!(mesh.mesh_any_extensions().elements()[0].name(), "meshnote");
    }

    /// A user defined extension element, modelled with the instant-xml derive.
    #[derive(Debug, PartialEq, FromXml, ToXml)]
    #[xml(ns("http://acme.example/3mf/2026"), rename = "label")]
    struct AcmeLabel {
        #[xml(attribute)]
        code: u32,
        part: Vec<AcmePart>,
    }

    #[derive(Debug, PartialEq, FromXml, ToXml)]
    #[xml(ns("http://acme.example/3mf/2026"), rename = "part")]
    struct AcmePart {
        #[xml(direct)]
        text: String,
    }

    fn acme_label() -> AcmeLabel {
        AcmeLabel {
            code: 42,
            part: vec![
                AcmePart {
                    text: "left".to_owned(),
                },
                AcmePart {
                    text: "right".to_owned(),
                },
            ],
        }
    }

    #[test]
    fn typed_extension_element_encode_decode() {
        let element = AnyElement::encode(&acme_label()).expect("encode");
        let expected = AnyElement::new(ACME_NS, "label")
            .unwrap()
            .with_attribute("", "code", "42")
            .unwrap()
            .with_child(AnyElement::new(ACME_NS, "part").unwrap().with_text("left"))
            .with_child(AnyElement::new(ACME_NS, "part").unwrap().with_text("right"));
        assert_eq!(element, expected);

        assert_eq!(
            expected.decode::<AcmeLabel>().expect("decode"),
            acme_label()
        );

        // A type for another element does not match.
        assert!(expected.decode::<AcmePart>().is_err());
        // An invalid value fails to parse.
        let invalid = AnyElement::new(ACME_NS, "label")
            .unwrap()
            .with_attribute("", "code", "abc")
            .unwrap();
        assert!(invalid.decode::<AcmeLabel>().is_err());
    }

    #[test]
    fn typed_extension_element_survives_package_roundtrip() {
        use threemf2::model::query::get_mesh_objects_from_model;

        let mut builder = ModelBuilder::new(Unit::Millimeter, true);
        let object = builder
            .add_mesh_object(|obj| {
                obj.add_vertices(&[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]])
                    .add_triangle(&[0, 1, 2]);
                obj.mesh_any_extensions_mut()
                    .push_element(AnyElement::encode(&acme_label()).expect("encode"))?;
                Ok(())
            })
            .unwrap();
        builder.add_build(None).unwrap();
        builder.add_build_item(object).unwrap();

        let mut buf = write(builder.build().unwrap());
        let package = ThreemfPackage::from_reader(&mut buf, false).expect("read package");
        let mesh = get_mesh_objects_from_model(&package.root).next().unwrap();
        let label = mesh.mesh_any_extensions().elements()[0]
            .decode::<AcmeLabel>()
            .expect("decode");
        assert_eq!(label, acme_label());
    }

    /// User defined foreign attributes of `<mesh>`, modelled with the instant-xml derive. A set
    /// of attributes has no name of its own, so the type names the element they are on.
    #[derive(Debug, Default, PartialEq, FromXml, ToXml)]
    #[xml(
        ns(
            "http://schemas.microsoft.com/3dmanufacturing/core/2015/02",
            acme = "http://acme.example/3mf/2026"
        ),
        rename = "mesh"
    )]
    struct AcmeMeshInfo {
        #[xml(attribute, ns(ACME_NS))]
        weight: Option<u32>,
        #[xml(attribute, ns(ACME_NS))]
        label: Option<String>,
    }

    const CORE: &str = threemf2::threemf_namespaces::CORE_NS;

    #[test]
    fn typed_foreign_attributes_encode_decode() {
        let info = AcmeMeshInfo {
            weight: Some(2),
            label: Some("left".to_owned()),
        };
        let attributes = AnyAttributes::encode(&info).expect("encode");
        let mut expected = AnyAttributes::new();
        expected.set(ACME_NS, "weight", "2").unwrap();
        expected.set(ACME_NS, "label", "left").unwrap();
        assert_eq!(attributes, expected);
        assert_eq!(
            expected
                .decode::<AcmeMeshInfo>(CORE, "mesh")
                .expect("decode"),
            info
        );

        // A missing attribute is `None`, and attributes the type does not model are ignored.
        let mut partial = AnyAttributes::new();
        partial.set(ACME_NS, "weight", "3").unwrap();
        partial.set(ACME_NS, "other", "x").unwrap();
        assert_eq!(
            partial
                .decode::<AcmeMeshInfo>(CORE, "mesh")
                .expect("decode"),
            AcmeMeshInfo {
                weight: Some(3),
                label: None
            }
        );

        // The type must match the element the attributes are on, and the values must parse.
        assert!(expected.decode::<AcmeMeshInfo>(CORE, "vertex").is_err());
        let mut invalid = AnyAttributes::new();
        invalid.set(ACME_NS, "weight", "abc").unwrap();
        assert!(invalid.decode::<AcmeMeshInfo>(CORE, "mesh").is_err());

        // Attributes cannot hold the child elements of a value.
        assert!(AnyAttributes::encode(&acme_label()).is_err());
    }

    #[test]
    fn typed_foreign_attributes_survive_package_roundtrip() {
        use threemf2::model::query::get_mesh_objects_from_model;

        let info = AcmeMeshInfo {
            weight: Some(7),
            label: None,
        };
        let mut builder = ModelBuilder::new(Unit::Millimeter, true);
        let object = builder
            .add_mesh_object(|obj| {
                obj.add_vertices(&[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]])
                    .add_triangle(&[0, 1, 2]);
                obj.mesh_any_extensions_mut()
                    .attributes_mut()
                    .extend(AnyAttributes::encode(&info).expect("encode"));
                Ok(())
            })
            .unwrap();
        builder.add_build(None).unwrap();
        builder.add_build_item(object).unwrap();

        let mut buf = write(builder.build().unwrap());
        let package = ThreemfPackage::from_reader(&mut buf, false).expect("read package");
        let mesh = get_mesh_objects_from_model(&package.root).next().unwrap();
        let decoded = mesh
            .mesh_any_extensions()
            .attributes()
            .decode::<AcmeMeshInfo>(CORE, "mesh")
            .expect("decode");
        assert_eq!(decoded, info);
    }

    #[test]
    fn foreign_content_reuses_model_extension_prefixes() {
        use threemf2::threemf_namespaces::ThreemfNamespace;

        const OTHER_NS: &str = "http://other.example/3mf";

        let mut builder = ModelBuilder::new(Unit::Millimeter, true);
        builder.add_recommended_extension(ThreemfNamespace::Unknown {
            prefix: "acme".into(),
            uri: ACME_NS.into(),
        });
        builder.add_build(None).unwrap();
        let object = builder
            .add_mesh_object(|obj| {
                obj.add_vertices(&[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]])
                    .add_triangle(&[0, 1, 2]);
                obj.any_attribute(ACME_NS, "batch", "7")?
                    // The hint is ignored: `acme` is taken by the model's declaration.
                    .any_element(
                        AnyElement::new(OTHER_NS, "note")
                            .unwrap()
                            .with_prefix_hint("acme")
                            .with_child(AnyElement::new(ACME_NS, "label").unwrap()),
                    )?;
                Ok(())
            })
            .unwrap();
        builder.add_build_item(object).unwrap();
        let model = builder.build().unwrap();

        let xml = instant_xml::to_string(&model).expect("write model");
        assert_eq!(xml.matches(&format!("=\"{ACME_NS}\"")).count(), 1, "{xml}");
        assert!(
            xml.contains(&format!(
                r#"<object id="1" type="model" xmlns:ns0="{OTHER_NS}" acme:batch="7">"#
            )),
            "{xml}"
        );
        assert!(xml.contains("<ns0:note><acme:label /></ns0:note>"), "{xml}");

        // The package keeps the declaration on <model> and reads the content back unchanged.
        let mut buf = write(model.clone());
        let package = ThreemfPackage::from_reader(&mut buf, false).expect("read package");
        assert_eq!(package.root.resources, model.resources);
    }

    #[test]
    fn foreign_content_in_extension_namespaces_is_declared_on_model() {
        use threemf2::threemf_namespaces::{MATERIAL_NS, PROD_NS, SLICE_NS, ThreemfNamespace};

        // Foreign content in 3MF extension namespaces the model does not use otherwise: an
        // element in the material namespace, a nested attribute in the production namespace on a
        // build item, and a foreign attribute in the slice namespace on a vertex.
        let mut builder = ModelBuilder::new(Unit::Millimeter, true);
        builder.add_build(None).unwrap();
        let object = builder
            .add_mesh_object(|obj| {
                obj.add_vertices(&[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]])
                    .add_triangle(&[0, 1, 2]);
                obj.any_element(AnyElement::new(MATERIAL_NS, "future").unwrap())?;
                obj.vertex_any_extensions_mut()
                    .entry(1)
                    .set(SLICE_NS, "hint", "1")?;
                Ok(())
            })
            .unwrap();
        builder
            .add_build_item_advanced(object, |item| {
                item.any_element(
                    AnyElement::new(ACME_NS, "info").unwrap().with_child(
                        AnyElement::new(ACME_NS, "part")
                            .unwrap()
                            .with_attribute(PROD_NS, "ref", "x")
                            .unwrap(),
                    ),
                )?;
                Ok(())
            })
            .unwrap();
        let model = builder.build().unwrap();

        let used = model.used_namespaces();
        for ns in [
            ThreemfNamespace::Material,
            ThreemfNamespace::Prod,
            ThreemfNamespace::Slice,
        ] {
            assert!(used.contains(&ns), "{ns:?} missing from {used:?}");
        }
        assert!(!used.contains(&ThreemfNamespace::BeamLattice));

        // Declared once on <model>, used with the 3MF prefixes below it.
        let xml = instant_xml::to_string(&model).expect("write model");
        for ns in [MATERIAL_NS, PROD_NS, SLICE_NS] {
            assert_eq!(xml.matches(&format!("=\"{ns}\"")).count(), 1, "{xml}");
        }
        assert!(xml.contains("<m:future />"), "{xml}");
        assert!(xml.contains("p:ref=\"x\""), "{xml}");
        assert!(xml.contains("s:hint=\"1\""), "{xml}");

        // The package reads back with all foreign content intact.
        let mut buf = write(model.clone());
        let package = ThreemfPackage::from_reader(&mut buf, false).expect("read package");
        assert_eq!(package.root.resources, model.resources);
        assert_eq!(package.root.build, model.build);
    }

    #[test]
    fn foreign_content_in_deep_slots_is_declared_on_model() {
        use threemf2::threemf_namespaces::{
            BEAM_LATTICE_NS, BOOLEAN_NS, CORE_NS, MATERIAL_NS, PROD_NS, SLICE_NS, ThreemfNamespace,
        };

        // The only content in the material, production and boolean namespaces is foreign content
        // deep in the tree: an attribute on a slice vertex and on a polygon segment (per-entry
        // tables of a slice) and a child element of a beam (per-entry table with elements).
        let xml = format!(
            r#"<model xmlns="{CORE_NS}" xmlns:s="{SLICE_NS}" xmlns:b="{BEAM_LATTICE_NS}" xmlns:m="{MATERIAL_NS}" xmlns:p="{PROD_NS}" xmlns:bo="{BOOLEAN_NS}" unit="millimeter"><resources><s:slicestack id="1" zbottom="0"><s:slice ztop="1"><s:vertices><s:vertex x="0" y="0" bo:v="1"/><s:vertex x="1" y="0"/></s:vertices><s:polygon startv="0"><s:segment v2="1" m:seg="2"/></s:polygon></s:slice></s:slicestack><object id="2" type="model"><mesh><vertices><vertex x="0" y="0" z="0"/><vertex x="1" y="0" z="0"/></vertices><triangles></triangles><b:beamlattice minlength="0.1" radius="1"><b:beams><b:beam v1="0" v2="1"><p:info/></b:beam></b:beams></b:beamlattice></mesh></object></resources><build></build></model>"#
        );
        let model = instant_xml::from_str::<Model>(&xml).expect("read model");

        let used = model.used_namespaces();
        for ns in [
            ThreemfNamespace::Material,
            ThreemfNamespace::Prod,
            ThreemfNamespace::Boolean,
        ] {
            assert!(used.contains(&ns), "{ns:?} missing from {used:?}");
        }

        // Written back with each namespace declared once, on <model>.
        let written = instant_xml::to_string(&model).expect("write model");
        for ns in [MATERIAL_NS, PROD_NS, BOOLEAN_NS] {
            assert_eq!(
                written.matches(&format!("=\"{ns}\"")).count(),
                1,
                "{written}"
            );
        }
        assert_eq!(instant_xml::from_str::<Model>(&written).unwrap(), model);
    }

    #[test]
    fn foreign_shape_objects_are_queryable() {
        use threemf2::model::{
            domain::object::ObjectType,
            query::{ObjectKindView, get_any_shape_objects_from_model, get_objects_from_model},
        };
        use threemf2::package::query::get_any_shape_objects;
        use threemf2::threemf_namespaces::ThreemfNamespace;

        let shape = AnyElement::new(ACME_NS, "sphere")
            .unwrap()
            .with_attribute("", "radius", "5")
            .unwrap();

        let mut builder = ModelBuilder::new(Unit::Millimeter, true);
        builder.add_required_extension(ThreemfNamespace::Unknown {
            prefix: "acme".into(),
            uri: ACME_NS.into(),
        });
        builder.add_build(None).unwrap();
        let mesh = add_triangle_object(&mut builder);
        let sphere = builder
            .add_any_shape_object(|obj| {
                obj.name("Sphere")
                    .part_number("SPH-1")
                    .object_type(ObjectType::Support);
                obj.any_attribute(ACME_NS, "batch", "4")?;
                obj.shape(shape.clone())?;
                Ok(())
            })
            .unwrap();
        builder.add_build_item(mesh).unwrap();
        builder.add_build_item(sphere).unwrap();
        let model = builder.build().unwrap();

        // The shape uses the prefix of the registered extension.
        let xml = instant_xml::to_string(&model).expect("write model");
        assert!(
            xml.contains(r#"acme:batch="4"><acme:sphere radius="5" /></object>"#),
            "{xml}"
        );

        let mut buf = write(model);
        let package = ThreemfPackage::from_reader(&mut buf, false).expect("read package");

        let kinds: Vec<_> = get_objects_from_model(&package.root)
            .map(|object| (object.kind(), object.is_any_shape()))
            .collect();
        assert_eq!(
            kinds,
            [(ObjectKindView::Mesh, false), (ObjectKindView::Any, true)]
        );

        let views: Vec<_> = get_any_shape_objects_from_model(&package.root).collect();
        assert_eq!(views.len(), 1);
        let view = &views[0];
        assert_eq!(view.id(), sphere.0);
        assert_eq!(view.name(), Some("Sphere"));
        assert_eq!(view.part_number(), Some("SPH-1"));
        assert_eq!(view.object_type(), ObjectType::Support);
        assert_eq!(view.uuid(), None);
        assert_eq!(view.shape(), &shape);
        assert!(view.is_shape(ACME_NS, "sphere"));
        assert_eq!(view.shape().attribute("", "radius"), Some("5"));
        assert_eq!(view.object().kind(), ObjectKindView::Any);
        assert_eq!(view.metadata_count(), 0);
        assert_eq!(view.any_attribute(ACME_NS, "batch"), Some("4"));

        let package_views: Vec<_> = get_any_shape_objects(&package).collect();
        assert_eq!(package_views.len(), 1);
        assert_eq!(package_views[0].view.id(), sphere.0);
        assert_eq!(package_views[0].origin_model_path, None);
    }

    #[test]
    fn any_shape_object_builder_errors() {
        use threemf2::model::builder::AnyShapeObjectError;
        use threemf2::threemf_namespaces::CORE_NS;

        let mut builder = ModelBuilder::new(Unit::Millimeter, true);
        assert!(matches!(
            builder.add_any_shape_object(|_| Ok(())),
            Err(AnyShapeObjectError::ShapeNotSet)
        ));
        assert!(matches!(
            builder.add_any_shape_object(|obj| {
                obj.shape(AnyElement::new(CORE_NS, "sphere").unwrap())?;
                Ok(())
            }),
            Err(AnyShapeObjectError::InvalidAnyExtension(
                AnyError::NotForeignNamespace(_)
            ))
        ));

        builder.make_production_extension_required().unwrap();
        let shape = || AnyElement::new(ACME_NS, "sphere").unwrap();
        assert!(matches!(
            builder.add_any_shape_object(|obj| {
                obj.shape(shape())?;
                Ok(())
            }),
            Err(AnyShapeObjectError::ObjectUuidNotSet)
        ));
        let id = builder
            .add_any_shape_object(|obj| {
                obj.uuid("2c7c17d8-22b5-4d84-8835-1976022ea369");
                obj.shape(shape())?;
                Ok(())
            })
            .expect("object with uuid");
        assert_eq!(id.0, 1);
    }

    #[test]
    fn builder_reaches_every_foreign_slot() {
        use threemf2::model::query::{
            get_base_materials_from_model, get_components_objects_from_model,
            get_displacement_mesh_objects_from_model, get_mesh_objects_from_model, get_model_view,
        };

        let el = |name: &str| AnyElement::new(ACME_NS, name).unwrap();
        let mut builder = ModelBuilder::new(Unit::Millimeter, true);
        builder.add_metadata("Title", Some("Slots"));
        builder
            .metadata_any_extensions_mut(0)
            .unwrap()
            .attributes_mut()
            .set(ACME_NS, "meta", "1")
            .unwrap();
        assert!(builder.metadata_any_extensions_mut(1).is_none());
        builder
            .resources_any_extensions_mut()
            .push_element(el("resource"))
            .unwrap();
        assert!(builder.build_any_extensions_mut().is_none());
        builder.add_build(None).unwrap();
        builder
            .build_any_extensions_mut()
            .unwrap()
            .attributes_mut()
            .set(ACME_NS, "build", "2")
            .unwrap();

        let base = builder.add_base_materials(|materials| {
            materials.add_base("Red", "#FF0000");
            materials
                .any_extensions_mut()
                .attributes_mut()
                .set(ACME_NS, "bm", "3")
                .unwrap();
            materials
                .base_any_extensions_mut(0)
                .unwrap()
                .attributes_mut()
                .set(ACME_NS, "base", "4")
                .unwrap();
        });

        let mesh = builder
            .add_mesh_object(|obj| {
                obj.add_vertices(&[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]])
                    .add_triangle(&[0, 1, 2]);
                obj.add_metadata("Part", None);
                obj.metadata_any_extensions_mut(0)
                    .unwrap()
                    .attributes_mut()
                    .set(ACME_NS, "objmeta", "5")?;
                obj.metadata_group_any_extensions_mut()
                    .attributes_mut()
                    .set(ACME_NS, "group", "6")?;
                obj.vertices_any_extensions_mut()
                    .attributes_mut()
                    .set(ACME_NS, "verts", "7")?;
                obj.triangles_any_extensions_mut()
                    .attributes_mut()
                    .set(ACME_NS, "tris", "8")?;
                obj.add_triangle_sets(|sets| {
                    sets.add_set_advanced("Top", "top", |set| {
                        set.add_ref(0).add_range(0, 0);
                        set.any_extensions_mut()
                            .push_element(el("setdata"))
                            .unwrap();
                        set.ref_any_extensions_mut()
                            .entry(0)
                            .attributes_mut()
                            .set(ACME_NS, "r", "9")
                            .unwrap();
                        set.refrange_any_extensions_mut()
                            .entry(0)
                            .attributes_mut()
                            .set(ACME_NS, "rr", "10")
                            .unwrap();
                    });
                });
                obj.add_beam_lattice(|lattice| {
                    lattice.add_beam(0, 1).add_ball(0);
                    lattice.add_beamset(|set| {
                        set.add_beam_ref(0);
                    });
                    lattice
                        .beams_any_extensions_mut()
                        .push_element(el("beamsdata"))
                        .unwrap();
                    lattice
                        .balls_any_extensions_mut()
                        .push_element(el("ballsdata"))
                        .unwrap();
                    lattice
                        .beamsets_any_extensions_mut()
                        .push_element(el("setsdata"))
                        .unwrap();
                });
                Ok(())
            })
            .unwrap();

        let displaced = builder
            .add_displacement_mesh_object(|obj| {
                obj.add_vertices(&[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]]);
                obj.add_triangle(&[0, 1, 2]);
                obj.vertices_any_extensions_mut()
                    .attributes_mut()
                    .set(ACME_NS, "dverts", "11")?;
                obj.triangles_any_extensions_mut()
                    .attributes_mut()
                    .set(ACME_NS, "dtris", "12")?;
                Ok(())
            })
            .unwrap();

        let assembly = builder
            .add_components_object(|obj| {
                obj.add_component(mesh);
                obj.components_any_extensions_mut()
                    .attributes_mut()
                    .set(ACME_NS, "comps", "13")?;
                Ok(())
            })
            .unwrap();

        builder
            .add_build_item_advanced(assembly, |item| {
                item.add_metadata("Plate", Some("1"));
                item.metadata_any_extensions_mut(0)
                    .unwrap()
                    .attributes_mut()
                    .set(ACME_NS, "itemmeta", "14")?;
                item.metadata_group_any_extensions_mut()
                    .attributes_mut()
                    .set(ACME_NS, "itemgroup", "15")?;
                Ok(())
            })
            .unwrap();
        builder.add_build_item(displaced).unwrap();

        let mut buf = write(builder.build().unwrap());
        let package = ThreemfPackage::from_reader(&mut buf, false).expect("read package");
        let model = &package.root;
        let get = |ext: &threemf2::model::domain::any::AnyAttributes, name: &str| {
            ext.get(ACME_NS, name).map(str::to_owned)
        };
        let one = |value: &str| Some(value.to_owned());

        let view = get_model_view(model);
        let metadata = view.metadata_iter().next().unwrap();
        assert_eq!(
            get(metadata.any_extensions().attributes(), "meta"),
            one("1")
        );
        assert_eq!(
            view.resources_any_extensions().elements(),
            &[el("resource")]
        );
        assert_eq!(
            get(view.build_any_extensions().attributes(), "build"),
            one("2")
        );

        let materials = get_base_materials_from_model(model).next().unwrap();
        assert_eq!(materials.id(), base);
        assert_eq!(get(materials.any_extensions().attributes(), "bm"), one("3"));
        let base_ext = materials.base_any_extensions(0).unwrap();
        assert_eq!(get(base_ext.attributes(), "base"), one("4"));
        assert!(materials.base_any_extensions(1).is_none());

        let mesh_view = get_mesh_objects_from_model(model).next().unwrap();
        let object_meta = mesh_view.metadata_iter().next().unwrap();
        assert_eq!(
            get(object_meta.any_extensions().attributes(), "objmeta"),
            one("5")
        );
        let group = mesh_view.metadata_group_any_extensions().unwrap();
        assert_eq!(get(group.attributes(), "group"), one("6"));
        assert_eq!(
            get(mesh_view.vertices_any_extensions().attributes(), "verts"),
            one("7")
        );
        assert_eq!(
            get(mesh_view.triangles_any_extensions().attributes(), "tris"),
            one("8")
        );
        let set = mesh_view.triangle_sets().unwrap().next().unwrap();
        assert_eq!(set.any_extensions().elements(), &[el("setdata")]);
        let set_ref = set.ref_any_extensions().get(0).unwrap();
        assert_eq!(get(set_ref.attributes(), "r"), one("9"));
        let set_range = set.refrange_any_extensions().get(0).unwrap();
        assert_eq!(get(set_range.attributes(), "rr"), one("10"));
        let lattice = mesh_view.lattice().unwrap();
        assert_eq!(
            lattice.beams_any_extensions().elements(),
            &[el("beamsdata")]
        );
        assert_eq!(
            lattice.balls_any_extensions().unwrap().elements(),
            &[el("ballsdata")]
        );
        assert_eq!(
            lattice.beamsets_any_extensions().unwrap().elements(),
            &[el("setsdata")]
        );

        let displaced_view = get_displacement_mesh_objects_from_model(model)
            .next()
            .unwrap();
        assert_eq!(
            get(
                displaced_view.vertices_any_extensions().attributes(),
                "dverts"
            ),
            one("11")
        );
        assert_eq!(
            get(
                displaced_view.triangles_any_extensions().attributes(),
                "dtris"
            ),
            one("12")
        );

        let components = get_components_objects_from_model(model).next().unwrap();
        assert_eq!(
            get(components.components_any_extensions().attributes(), "comps"),
            one("13")
        );

        let item = get_items_from_model(model).next().unwrap();
        let item_meta = item.metadata_iter().next().unwrap();
        assert_eq!(
            get(item_meta.any_extensions().attributes(), "itemmeta"),
            one("14")
        );
        let item_group = item.metadata_group_any_extensions().unwrap();
        assert_eq!(get(item_group.attributes(), "itemgroup"), one("15"));
    }

    #[test]
    fn builder_reaches_slice_ref_foreign_content() {
        let mut builder = ModelBuilder::new(Unit::Millimeter, true);
        builder.add_build(None).unwrap();
        builder
            .add_slice_stack(|stack| {
                stack.zbottom(0.0);
                stack.add_sliceref(1, "/3D/slices.model")?;
                stack
                    .sliceref_any_extensions_mut(0)
                    .unwrap()
                    .attributes_mut()
                    .set(ACME_NS, "ref", "1")
                    .unwrap();
                assert!(stack.sliceref_any_extensions_mut(1).is_none());
                Ok(())
            })
            .unwrap();
        let mesh = add_triangle_object(&mut builder);
        builder.add_build_item(mesh).unwrap();
        let model = builder.build().unwrap();

        let xml = instant_xml::to_string(&model).expect("write model");
        let read = instant_xml::from_str::<Model>(&xml).expect("read model");
        let sliceref = &read.resources.slicestack[0].sliceref[0];
        assert_eq!(
            sliceref.any_extensions.attributes().get(ACME_NS, "ref"),
            Some("1")
        );
    }
}
