//! Reading and writing the Toolpath extension elements of the model document.

mod common;

#[cfg(all(feature = "read", feature = "write"))]
mod toolpath {
    use pretty_assertions::assert_eq;

    use threemf2::model::domain::model::Model;
    use threemf2::model::domain::toolpath::{
        LaserSource, LaserSources, ModifierFactor, ModifierType, SyncGroup, ToolpathData,
        ToolpathLayer, ToolpathLayers, ToolpathProfile, ToolpathProfileModifier, ToolpathProfiles,
        ToolpathResource, ToolpathType,
    };
    use threemf2::model::{OptionalResourceId, ResourceIndexCollection};
    use threemf2::threemf_namespaces::{CORE_NS, PROD_NS, TOOLPATH_NS, ThreemfNamespace};

    use super::common::xml_roundtrip;

    /// A root model with a toolpath resource using every modelled element, selected by the build.
    fn model_xml() -> String {
        format!(
            r##"<model xmlns="{CORE_NS}" xmlns:p="{PROD_NS}" xmlns:tp="{TOOLPATH_NS}" unit="millimeter" requiredextensions="p tp">
  <resources>
    <object id="1" type="model" p:UUID="11111111-1111-1111-1111-111111111111">
      <mesh>
        <vertices><vertex x="0" y="0" z="0"/><vertex x="1" y="0" z="0"/><vertex x="0" y="1" z="0"/></vertices>
        <triangles><triangle v1="0" v2="1" v3="2"/></triangles>
      </mesh>
    </object>
    <tp:toolpathresource id="10" uuid="22222222-2222-2222-2222-222222222222" unitfactor="0.001" toolpathtype="3axis">
      <tp:lasersources default="1">
        <tp:lasersource index="0" name="left" minx="-100" maxx="100" miny="-50" maxy="50" cornerradius="5"/>
        <tp:lasersource index="1" name="right" centerx="200" centery="0"/>
        <tp:syncgroup id="1" lasers="0 1"/>
      </tp:lasersources>
      <tp:toolpathprofiles>
        <tp:toolpathprofile uuid="33333333-3333-3333-3333-333333333333" name="contour" laserpower="200" laserspeed="800" jumpspeed="2000" laserfocus="-0.5" spotradius="0.05" laserindex="0" prewaittime="10" postwaittime="20">
          <tp:modifier attribute="laserpower" type="linear" minvalue="0" maxvalue="300" factor="e"/>
          <tp:modifier attribute="laserspeed" type="nonlinear" minvalue="100" maxvalue="900" factor="h"/>
        </tp:toolpathprofile>
        <tp:toolpathprofile uuid="44444444-4444-4444-4444-444444444444" name="bead" depositionspeed="25" beadwidth="0.4" beadheight="0.2"/>
      </tp:toolpathprofiles>
      <tp:toolpathlayers zbottom="0">
        <tp:toolpathlayer ztop="30" path="/Toolpath/Layers/layer00001.xml"/>
        <tp:toolpathlayer ztop="60" path="/Toolpath/Layers/layer00002.xml"/>
      </tp:toolpathlayers>
      <tp:toolpathdata/>
    </tp:toolpathresource>
  </resources>
  <build p:UUID="55555555-5555-5555-5555-555555555555" tp:toolpathid="10">
    <item objectid="1" p:UUID="66666666-6666-6666-6666-666666666666"/>
  </build>
</model>"##
        )
    }

    fn expected_resource() -> ToolpathResource {
        ToolpathResource {
            id: 10,
            uuid: "22222222-2222-2222-2222-222222222222".into(),
            unitfactor: 0.001.into(),
            toolpathtype: Some(ToolpathType::ThreeAxis),
            lasersources: Some(LaserSources {
                default_laser: Some(1),
                lasersource: vec![
                    LaserSource {
                        index: 0,
                        name: "left".into(),
                        minx: Some(-100),
                        maxx: Some(100),
                        miny: Some(-50),
                        maxy: Some(50),
                        centerx: None,
                        centery: None,
                        cornerradius: Some(5),
                    },
                    LaserSource {
                        index: 1,
                        name: "right".into(),
                        minx: None,
                        maxx: None,
                        miny: None,
                        maxy: None,
                        centerx: Some(200),
                        centery: Some(0),
                        cornerradius: None,
                    },
                ],
                syncgroup: vec![SyncGroup {
                    id: 1,
                    lasers: ResourceIndexCollection::from_vec(vec![0, 1]),
                }],
            }),
            toolpathprofiles: Some(ToolpathProfiles {
                toolpathprofile: vec![
                    ToolpathProfile {
                        uuid: "33333333-3333-3333-3333-333333333333".into(),
                        name: "contour".into(),
                        laserpower: Some(200.0.into()),
                        laserspeed: Some(800.0.into()),
                        jumpspeed: Some(2000.0.into()),
                        laserfocus: Some((-0.5).into()),
                        spotradius: Some(0.05.into()),
                        laserindex: Some(0),
                        depositionspeed: None,
                        beadwidth: None,
                        beadheight: None,
                        prewaittime: Some(10.0.into()),
                        postwaittime: Some(20.0.into()),
                        modifier: vec![
                            ToolpathProfileModifier {
                                attribute: "laserpower".into(),
                                modifiertype: ModifierType::Linear,
                                minvalue: 0.0.into(),
                                maxvalue: 300.0.into(),
                                factor: ModifierFactor::E,
                                any_extensions: Default::default(),
                            },
                            ToolpathProfileModifier {
                                attribute: "laserspeed".into(),
                                modifiertype: ModifierType::Nonlinear,
                                minvalue: 100.0.into(),
                                maxvalue: 900.0.into(),
                                factor: ModifierFactor::H,
                                any_extensions: Default::default(),
                            },
                        ],
                        any_extensions: Default::default(),
                    },
                    ToolpathProfile {
                        uuid: "44444444-4444-4444-4444-444444444444".into(),
                        name: "bead".into(),
                        laserpower: None,
                        laserspeed: None,
                        jumpspeed: None,
                        laserfocus: None,
                        spotradius: None,
                        laserindex: None,
                        depositionspeed: Some(25.0.into()),
                        beadwidth: Some(0.4.into()),
                        beadheight: Some(0.2.into()),
                        prewaittime: None,
                        postwaittime: None,
                        modifier: vec![],
                        any_extensions: Default::default(),
                    },
                ],
            }),
            toolpathlayers: Some(ToolpathLayers {
                zbottom: Some(0),
                toolpathlayer: vec![
                    ToolpathLayer {
                        ztop: Some(30),
                        path: "/Toolpath/Layers/layer00001.xml".try_into().unwrap(),
                        any_extensions: Default::default(),
                    },
                    ToolpathLayer {
                        ztop: Some(60),
                        path: "/Toolpath/Layers/layer00002.xml".try_into().unwrap(),
                        any_extensions: Default::default(),
                    },
                ],
            }),
            toolpathdata: Some(ToolpathData::default()),
            any_extensions: Default::default(),
        }
    }

    #[test]
    fn reads_the_toolpath_resource_and_build_selection() {
        let model: Model = xml_roundtrip(&model_xml());

        assert_eq!(model.resources.toolpathresource, vec![expected_resource()]);
        assert_eq!(model.build.toolpathid, OptionalResourceId::new(10));
    }

    #[test]
    fn writes_the_toolpath_elements_with_the_tp_prefix() {
        let model: Model = instant_xml::from_str(&model_xml()).unwrap();
        let xml = instant_xml::to_string(&model).unwrap();

        let model_start = &xml[..xml.find('>').unwrap()];
        assert!(
            model_start.contains(&format!(r#"xmlns:tp="{TOOLPATH_NS}""#)),
            "{model_start}"
        );
        for expected in [
            r#"<tp:toolpathresource id="10" uuid="22222222-2222-2222-2222-222222222222" unitfactor="0.001" toolpathtype="3axis">"#,
            r#"<tp:lasersources default="1">"#,
            r#"<tp:syncgroup id="1" lasers="0 1" />"#,
            r#"<tp:modifier attribute="laserpower" type="linear" minvalue="0" maxvalue="300" factor="e" />"#,
            r#"<tp:toolpathlayer ztop="30" path="/Toolpath/Layers/layer00001.xml" />"#,
            r#"tp:toolpathid="10""#,
        ] {
            assert!(xml.contains(expected), "missing {expected} in {xml}");
        }
        // The toolpath namespace is declared once, on <model>.
        assert_eq!(xml.matches("xmlns:tp=").count(), 1, "{xml}");
    }

    #[test]
    fn namespace_is_declared_only_when_used() {
        let mut model: Model = instant_xml::from_str(&model_xml()).unwrap();
        model.resources.toolpathresource.clear();
        model.build.toolpathid = OptionalResourceId::none();
        model.requiredextensions =
            threemf2::model::domain::model::ThreemfExtensions::new(&[ThreemfNamespace::Prod]);

        let xml = instant_xml::to_string(&model).unwrap();
        assert!(!xml.contains("xmlns:tp="), "{xml}");
    }

    /// Adds the resource of [`model_xml`] through the builder.
    fn add_resource(
        builder: &mut threemf2::model::builder::ModelBuilder,
    ) -> Result<u32, threemf2::model::builder::ToolpathResourceError> {
        builder.add_toolpath_resource(|tp| {
            tp.uuid("22222222-2222-2222-2222-222222222222")
                .unit_factor(0.001)
                .toolpath_type(ToolpathType::ThreeAxis)
                .default_laser(1)
                .add_laser_source(0, "left", |laser| {
                    laser.bounds(-100, -50, 100, 50).corner_radius(5);
                })
                .add_laser_source(1, "right", |laser| {
                    laser.center(200, 0);
                })
                .add_sync_group(1, &[0, 1])
                .add_profile("33333333-3333-3333-3333-333333333333", "contour", |p| {
                    p.laser_power(200.0)
                        .laser_speed(800.0)
                        .jump_speed(2000.0)
                        .laser_focus(-0.5)
                        .spot_radius(0.05)
                        .laser_index(0)
                        .pre_wait_time(10.0)
                        .post_wait_time(20.0)
                        .add_modifier(
                            "laserpower",
                            ModifierType::Linear,
                            0.0,
                            300.0,
                            ModifierFactor::E,
                        )
                        .add_modifier(
                            "laserspeed",
                            ModifierType::Nonlinear,
                            100.0,
                            900.0,
                            ModifierFactor::H,
                        );
                })
                .add_profile("44444444-4444-4444-4444-444444444444", "bead", |p| {
                    p.deposition_speed(25.0).bead_width(0.4).bead_height(0.2);
                })
                .z_bottom(0)
                .add_layer("/Toolpath/Layers/layer00001.xml", Some(30))?
                .add_layer("/Toolpath/Layers/layer00002.xml", Some(60))?;
            Ok(())
        })
    }

    #[cfg(all(feature = "package-read", feature = "package-write"))]
    #[test]
    fn builder_adds_a_toolpath_resource_and_selects_it() {
        use threemf2::model::builder::{ModelBuilder, ModelError};
        use threemf2::model::domain::model::Unit;
        use threemf2::model::domain::toolpath_layer::Layer;
        use threemf2::package::{ThreemfPackage, ThreemfPackageBuilder};

        use threemf2::model::builder::ToolpathResourceError;

        use super::common::production_builder;

        let mut bare = ModelBuilder::new(Unit::Millimeter, true);
        assert!(matches!(
            bare.build_toolpath_id(10),
            Err(ModelError::BuildItemNotSet)
        ));
        // The Toolpath extension requires the Production extension.
        assert_eq!(
            add_resource(&mut bare).err(),
            Some(ToolpathResourceError::ProductionNotRequired)
        );

        let mut builder = production_builder();
        let id = add_resource(&mut builder).unwrap();
        // Resource ids are shared across types: the object took 1.
        assert_eq!(id, 2);
        builder.build_toolpath_id(id).unwrap();
        assert!(matches!(
            builder.build_toolpath_id(0),
            Err(ModelError::InvalidResourceId(0))
        ));
        let model = builder.build().unwrap();

        assert_eq!(
            model.resources.toolpathresource,
            vec![ToolpathResource {
                id: 2,
                toolpathdata: None,
                ..expected_resource()
            }]
        );
        assert!(
            model
                .requiredextensions
                .get()
                .contains(&ThreemfNamespace::Toolpath)
        );

        let mut package = ThreemfPackageBuilder::new();
        package.set_root_model(model.clone());
        for path in [
            "/Toolpath/Layers/layer00001.xml",
            "/Toolpath/Layers/layer00002.xml",
        ] {
            package.add_toolpath_layer(path, &Layer::default()).unwrap();
        }
        let mut bytes = std::io::Cursor::new(Vec::new());
        package.build().unwrap().write(&mut bytes).unwrap();
        bytes.set_position(0);
        let package = ThreemfPackage::from_reader(bytes, true).unwrap();
        assert_eq!(package.root, model);
    }

    #[test]
    fn builder_checks_the_toolpath_resource() {
        use threemf2::model::builder::ToolpathResourceError;

        use super::common::production_builder;

        let check = |f: fn(&mut threemf2::model::builder::ToolpathResourceBuilder)| {
            let mut builder = production_builder();
            builder
                .add_toolpath_resource(|tp| {
                    tp.uuid("22222222-2222-2222-2222-222222222222")
                        .unit_factor(0.001);
                    f(tp);
                    Ok(())
                })
                .err()
        };

        assert_eq!(check(|_| {}), None);
        let mut builder = production_builder();
        assert_eq!(
            builder.add_toolpath_resource(|_| Ok(())).err(),
            Some(ToolpathResourceError::UuidNotSet)
        );
        assert_eq!(
            check(|tp| {
                tp.unit_factor(0.0);
            }),
            Some(ToolpathResourceError::InvalidUnitFactor)
        );
        assert_eq!(
            check(|tp| {
                tp.add_laser_source(0, "a", |_| {})
                    .add_laser_source(0, "b", |_| {});
            }),
            Some(ToolpathResourceError::DuplicateLaserIndex(0))
        );
        assert_eq!(
            check(|tp| {
                tp.add_laser_source(0, "a", |_| {}).default_laser(3);
            }),
            Some(ToolpathResourceError::UnknownLaserIndex(3))
        );
        assert_eq!(
            check(|tp| {
                tp.add_laser_source(0, "a", |_| {})
                    .add_sync_group(1, &[0, 2]);
            }),
            Some(ToolpathResourceError::UnknownLaserIndex(2))
        );
        assert_eq!(
            check(|tp| {
                tp.add_laser_source(0, "a", |_| {}).add_profile(
                    "33333333-3333-3333-3333-333333333333",
                    "p",
                    |p| {
                        p.laser_index(1);
                    },
                );
            }),
            Some(ToolpathResourceError::UnknownLaserIndex(1))
        );
        // Without laser sources, no laser index is declared.
        assert_eq!(
            check(|tp| {
                tp.add_profile("33333333-3333-3333-3333-333333333333", "p", |p| {
                    p.laser_index(0);
                });
            }),
            Some(ToolpathResourceError::UnknownLaserIndex(0))
        );
        assert_eq!(
            check(|tp| {
                tp.add_laser_source(0, "a", |_| {})
                    .add_sync_group(1, &[0])
                    .add_sync_group(1, &[0]);
            }),
            Some(ToolpathResourceError::DuplicateSyncGroup(1))
        );
        assert_eq!(
            check(|tp| {
                tp.add_profile("33333333-3333-3333-3333-333333333333", "a", |_| {})
                    .add_profile("33333333-3333-3333-3333-333333333333", "b", |_| {});
            }),
            Some(ToolpathResourceError::DuplicateProfileUuid(
                "33333333-3333-3333-3333-333333333333".to_owned()
            ))
        );
        let mut builder = production_builder();
        assert!(matches!(
            builder.add_toolpath_resource(|tp| {
                tp.uuid("u").unit_factor(1.0).add_layer("", None)?;
                Ok(())
            }),
            Err(ToolpathResourceError::InvalidPath(_))
        ));
    }

    #[test]
    fn view_reads_the_toolpath_resource() {
        use threemf2::model::query::{
            get_toolpath_resource_from_model, get_toolpath_resources_from_model,
        };

        let model: Model = xml_roundtrip(&model_xml());
        assert_eq!(get_toolpath_resources_from_model(&model).count(), 1);
        assert!(get_toolpath_resource_from_model(1, &model).is_none());
        let view = get_toolpath_resource_from_model(10, &model).unwrap();

        assert_eq!(view.id(), 10);
        assert_eq!(
            view.uuid().as_deref(),
            Some("22222222-2222-2222-2222-222222222222")
        );
        assert_eq!(view.unit_factor(), 0.001);
        assert_eq!(view.toolpath_type(), ToolpathType::ThreeAxis);
        assert_eq!(view.default_laser(), Some(1));
        assert_eq!(view.laser_sources().count(), 2);
        assert_eq!(
            view.laser_source(1).map(|laser| laser.centerx),
            Some(Some(200))
        );
        assert_eq!(
            view.sync_groups().next().map(|group| &group.lasers[..]),
            Some(&[0, 1][..])
        );

        assert_eq!(view.profile_count(), 2);
        let bead = view
            .profile_by_uuid("44444444-4444-4444-4444-444444444444")
            .unwrap();
        assert_eq!(bead.name(), "bead");
        assert_eq!(bead.bead_width(), Some(0.4));
        assert_eq!(bead.laser_power(), None);
        let contour = view.profiles().next().unwrap();
        assert_eq!(contour.laser_power(), Some(200.0));
        assert_eq!(contour.laser_index(), Some(0));
        assert_eq!(contour.modifiers().len(), 2);
        assert!(view.profile_by_uuid("unknown").is_none());

        assert_eq!(view.z_bottom(), Some(0));
        assert_eq!(view.layer_count(), 2);
        let layers = view
            .layers()
            .map(|layer| (layer.path().to_owned(), layer.z_top()))
            .collect::<Vec<_>>();
        assert_eq!(
            layers,
            vec![
                ("/Toolpath/Layers/layer00001.xml".to_owned(), Some(30)),
                ("/Toolpath/Layers/layer00002.xml".to_owned(), Some(60)),
            ]
        );
    }

    #[cfg(feature = "any")]
    #[test]
    fn builder_and_view_carry_the_foreign_content() {
        use threemf2::model::domain::any::AnyElement;
        use threemf2::model::query::get_toolpath_resource_from_model;

        const SKY_NS: &str = "http://schemas.scanlab.com/skywriting/2023/01";

        let mut builder = super::common::production_builder();
        let id = builder
            .add_toolpath_resource(|tp| {
                tp.uuid("22222222-2222-2222-2222-222222222222")
                    .unit_factor(0.001)
                    .add_profile("33333333-3333-3333-3333-333333333333", "p", |p| {
                        p.add_modifier(
                            "laserpower",
                            ModifierType::Constant,
                            0.0,
                            1.0,
                            ModifierFactor::E,
                        );
                        p.any_extensions_mut()
                            .attributes_mut()
                            .set(SKY_NS, "mode", "3")
                            .unwrap();
                        p.modifier_any_extensions_mut(0)
                            .unwrap()
                            .attributes_mut()
                            .set(SKY_NS, "curve", "s")
                            .unwrap();
                    })
                    .add_layer("/Toolpath/Layers/layer00001.xml", None)?;
                tp.any_extensions_mut()
                    .attributes_mut()
                    .set(SKY_NS, "machine", "m1")
                    .unwrap();
                tp.layer_any_extensions_mut(0)
                    .unwrap()
                    .attributes_mut()
                    .set(SKY_NS, "power", "9")
                    .unwrap();
                tp.data_any_extensions_mut()
                    .push_element(AnyElement::new(SKY_NS, "settings").unwrap())
                    .unwrap();
                Ok(())
            })
            .unwrap();
        let model = builder.build().unwrap();
        let written = instant_xml::to_string(&model).unwrap();
        let model: Model = instant_xml::from_str(&written).unwrap();

        let view = get_toolpath_resource_from_model(id, &model).unwrap();
        assert_eq!(
            view.any_extensions().attributes().get(SKY_NS, "machine"),
            Some("m1")
        );
        let profile = view.profiles().next().unwrap();
        assert_eq!(
            profile.any_extensions().attributes().get(SKY_NS, "mode"),
            Some("3")
        );
        assert_eq!(
            profile.modifiers()[0]
                .any_extensions
                .attributes()
                .get(SKY_NS, "curve"),
            Some("s")
        );
        let layer = view.layers().next().unwrap();
        assert_eq!(
            layer.any_extensions().attributes().get(SKY_NS, "power"),
            Some("9")
        );
        assert_eq!(
            view.data_any_extensions().unwrap().elements()[0].name(),
            "settings"
        );
    }

    #[cfg(feature = "any")]
    #[test]
    fn keeps_machine_specific_profile_attributes_and_vendor_data() {
        const SKY_NS: &str = "http://schemas.scanlab.com/skywriting/2023/01";

        let xml = model_xml()
            .replace(
                r#"unit="millimeter""#,
                &format!(r#"xmlns:sky="{SKY_NS}" unit="millimeter""#),
            )
            .replace(r#"name="bead""#, r#"name="bead" sky:mode="3""#)
            .replace(
                "<tp:toolpathdata/>",
                r#"<tp:toolpathdata><sky:settings level="2"/></tp:toolpathdata>"#,
            );
        let model: Model = xml_roundtrip(&xml);

        let resource = &model.resources.toolpathresource[0];
        let profile = &resource.toolpathprofiles.as_ref().unwrap().toolpathprofile[1];
        assert_eq!(
            profile.any_extensions.attributes().get(SKY_NS, "mode"),
            Some("3")
        );
        let data = resource.toolpathdata.as_ref().unwrap();
        let elements = data.any_extensions.elements();
        assert_eq!(elements.len(), 1);
        assert_eq!(elements[0].name(), "settings");
        assert_eq!(elements[0].attribute("", "level"), Some("2"));
    }

    #[cfg(feature = "package-read")]
    #[test]
    fn foreign_content_on_elements_without_a_slot_is_reported() {
        use std::io::{Cursor, Write};
        use threemf2::package::{ThreemfPackage, query::get_skipped_content};

        const OTHER_NS: &str = "http://example.com/other";
        let model = model_xml()
            .replace(
                r#"unit="millimeter""#,
                &format!(r#"xmlns:o="{OTHER_NS}" unit="millimeter""#),
            )
            .replace(r#"name="right""#, r#"name="right" o:power="1""#);

        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default();
        for (name, content) in [
            (
                "[Content_Types].xml",
                r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="model" ContentType="application/vnd.ms-package.3dmanufacturing-3dmodel+xml"/></Types>"#,
            ),
            (
                "_rels/.rels",
                r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Target="/3D/3dmodel.model" Id="rel0" Type="http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel"/></Relationships>"#,
            ),
            ("3D/3dmodel.model", model.as_str()),
        ] {
            zip.start_file(name, options).unwrap();
            zip.write_all(content.as_bytes()).unwrap();
        }
        let mut bytes = zip.finish().unwrap();
        bytes.set_position(0);

        let package = ThreemfPackage::from_reader(bytes, true).unwrap();
        let skipped = get_skipped_content(&package)
            .flat_map(|(_, content)| content.namespaces().map(str::to_owned).collect::<Vec<_>>())
            .collect::<Vec<_>>();
        assert_eq!(skipped, vec![OTHER_NS.to_owned()]);
        assert_eq!(
            package.root.resources.toolpathresource,
            vec![expected_resource()]
        );
    }
}
