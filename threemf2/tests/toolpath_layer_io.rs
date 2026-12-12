//! Reading and writing Toolpath extension layer parts.

mod common;

#[cfg(all(feature = "read", feature = "write"))]
mod toolpath_layer {
    use pretty_assertions::assert_eq;

    use threemf2::model::domain::toolpath_layer::{
        Hatch, Layer, LayerData, LayerPart, LayerParts, LayerProfile, LayerProfiles, Point,
        Point3d, Point6d, Segment, SegmentType, Segments, Sub,
    };
    use threemf2::threemf_namespaces::TOOLPATH_NS;

    use super::common::xml_roundtrip;

    const PART_UUID: &str = "2f1d3c4b-5a6e-4d7c-8b9a-0c1d2e3f4a5b";
    const PROFILE_UUID: &str = "54066b90-8346-402b-8bc9-7d7cfdd54686";

    /// A layer with every modelled element and attribute.
    fn layer_xml() -> String {
        format!(
            r#"<layer xmlns="{TOOLPATH_NS}">
  <parts><part id="1" uuid="{PART_UUID}"/></parts>
  <profiles><profile id="1" uuid="{PROFILE_UUID}"/></profiles>
  <data/>
  <segments>
    <segment type="loop" profileid="1" partid="1" laserindex="2" lasersync="1" timeprediction="1500" jumpprediction="300" tag="7">
      <point x="0" y="0" tag="1" e="0.5"/>
      <point x="10000" y="0" e1="0.25" e2="0.75"/>
      <point x="5000" y="8000"><sub t="0.5" h="0.1"/></point>
    </segment>
    <segment type="hatch" profileid="1" partid="1">
      <hatch x1="0" y1="0" x2="10000" y2="0" f="1"/>
      <hatch x1="0" y1="-200" x2="10000" y2="-200"/>
    </segment>
    <segment type="polyline3d" profileid="1" partid="1">
      <point3d x="0" y="0" z="0"/>
      <point3d x="10000" y="0" z="500" g="0.3"/>
    </segment>
    <segment type="polyline6d" profileid="1" partid="1">
      <point6d x="0" y="0" z="0" i="0" j="0" k="0" w="1"/>
      <point6d x="10000" y="0" z="500" i="0" j="0.6" k="0" w="0.8"/>
    </segment>
  </segments>
</layer>"#
        )
    }

    fn segment(segmenttype: SegmentType) -> Segment {
        Segment {
            segmenttype,
            profileid: 1,
            partid: 1,
            laserindex: None,
            lasersync: None,
            timeprediction: None,
            jumpprediction: None,
            tag: None,
            point: vec![],
            point3d: vec![],
            point6d: vec![],
            hatch: vec![],
            point_any_extensions: Default::default(),
            point3d_any_extensions: Default::default(),
            point6d_any_extensions: Default::default(),
            hatch_any_extensions: Default::default(),
            any_extensions: Default::default(),
        }
    }

    fn expected_layer() -> Layer {
        let point6d = |x, z, j: f64, w: f64| Point6d {
            x,
            z,
            j: j.into(),
            w: w.into(),
            ..Default::default()
        };
        Layer {
            parts: Some(LayerParts {
                part: vec![LayerPart {
                    id: 1,
                    uuid: PART_UUID.into(),
                }],
            }),
            profiles: Some(LayerProfiles {
                profile: vec![LayerProfile {
                    id: 1,
                    uuid: PROFILE_UUID.into(),
                }],
            }),
            data: Some(LayerData::default()),
            segments: Some(Segments {
                segment: vec![
                    Segment {
                        laserindex: Some(2),
                        lasersync: Some(1),
                        timeprediction: Some(1500),
                        jumpprediction: Some(300),
                        tag: Some(7),
                        point: vec![
                            Point {
                                tag: Some(1),
                                e: Some(0.5.into()),
                                ..Default::default()
                            },
                            Point {
                                x: 10000,
                                e1: Some(0.25.into()),
                                e2: Some(0.75.into()),
                                ..Default::default()
                            },
                            Point {
                                x: 5000,
                                y: 8000,
                                sub: vec![Sub {
                                    t: 0.5.into(),
                                    h: Some(0.1.into()),
                                    ..Default::default()
                                }],
                                ..Default::default()
                            },
                        ],
                        ..segment(SegmentType::Loop)
                    },
                    Segment {
                        hatch: vec![
                            Hatch {
                                x2: 10000,
                                f: Some(1.0.into()),
                                ..Default::default()
                            },
                            Hatch {
                                y1: -200,
                                x2: 10000,
                                y2: -200,
                                ..Default::default()
                            },
                        ],
                        ..segment(SegmentType::Hatch)
                    },
                    Segment {
                        point3d: vec![
                            Point3d::default(),
                            Point3d {
                                x: 10000,
                                z: 500,
                                g: Some(0.3.into()),
                                ..Default::default()
                            },
                        ],
                        ..segment(SegmentType::Polyline3d)
                    },
                    Segment {
                        point6d: vec![point6d(0, 0, 0.0, 1.0), point6d(10000, 500, 0.6, 0.8)],
                        ..segment(SegmentType::Polyline6d)
                    },
                ],
                any_extensions: Default::default(),
            }),
            any_extensions: Default::default(),
        }
    }

    #[test]
    fn reads_every_layer_element() {
        let layer: Layer = xml_roundtrip(&layer_xml());
        assert_eq!(layer, expected_layer());
        assert_eq!(Layer::from_xml(&layer_xml()).unwrap().0, expected_layer());
    }

    #[test]
    fn writes_an_unprefixed_layer_document() {
        let xml = expected_layer().to_xml().unwrap();

        assert!(xml.starts_with(&format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<layer xmlns=\"{TOOLPATH_NS}\">"
        )));
        for expected in [
            r#"<part id="1" uuid="2f1d3c4b-5a6e-4d7c-8b9a-0c1d2e3f4a5b" />"#,
            r#"<segment type="loop" profileid="1" partid="1" laserindex="2" lasersync="1" timeprediction="1500" jumpprediction="300" tag="7">"#,
            r#"<point x="0" y="0" tag="1" e="0.5" />"#,
            r#"<point x="5000" y="8000"><sub t="0.5" h="0.1" /></point>"#,
            r#"<hatch x1="0" y1="-200" x2="10000" y2="-200" />"#,
            r#"<point6d x="10000" y="0" z="500" i="0" j="0.6" k="0" w="0.8" />"#,
        ] {
            assert!(xml.contains(expected), "missing {expected} in {xml}");
        }
        assert_eq!(xml.matches("xmlns").count(), 1, "{xml}");
        assert_eq!(
            Layer::from_xml_bytes(xml.as_bytes()).unwrap().0,
            expected_layer()
        );
    }

    #[test]
    fn rejects_an_unknown_segment_type() {
        let xml = format!(
            r#"<layer xmlns="{TOOLPATH_NS}"><segments><segment type="arc" profileid="1" partid="1"/></segments></layer>"#
        );
        assert!(Layer::from_xml(&xml).is_err());
        assert!(Layer::from_xml_bytes(&[0xff, 0xfe]).is_err());
        let xml = format!(
            r#"<layer xmlns="{TOOLPATH_NS}"><segments><segment type="hatch" profileid="1" partid="1"><hatch x1="1.5" y1="0" x2="0" y2="0"/></segment></segments></layer>"#
        );
        assert!(Layer::from_xml(&xml).is_err());
    }

    #[test]
    fn reports_the_dropped_foreign_content() {
        const SKY_NS: &str = "http://schemas.scanlab.com/skywriting/2023/01";
        const OTHER_NS: &str = "http://example.com/other";

        // `<part>` has no slot, so `o:` is always dropped; `sky:` on a segment, a hatch and in
        // `<data>` is kept with `any`.
        let xml = layer_xml()
            .replace(
                &format!(r#"<layer xmlns="{TOOLPATH_NS}">"#),
                &format!(
                    r#"<layer xmlns="{TOOLPATH_NS}" xmlns:sky="{SKY_NS}" xmlns:o="{OTHER_NS}">"#
                ),
            )
            .replace(r#"<part id="1""#, r#"<part o:source="cad" id="1""#)
            .replace(r#"type="hatch""#, r#"type="hatch" sky:mode="2""#)
            .replace(r#"f="1""#, r#"f="1" sky:delay="5""#)
            .replace("<data/>", r#"<data><sky:snapshot id="4"/></data>"#);

        let (_, skipped) = Layer::from_xml(&xml).unwrap();
        let expected = if cfg!(feature = "any") {
            vec![OTHER_NS]
        } else {
            vec![OTHER_NS, SKY_NS]
        };
        assert_eq!(skipped.namespaces().collect::<Vec<_>>(), expected);

        let (_, skipped) = Layer::from_xml(&layer_xml()).unwrap();
        assert!(skipped.is_empty());
    }

    #[cfg(feature = "any")]
    #[test]
    fn keeps_vendor_attributes_and_layer_data() {
        const SKY_NS: &str = "http://schemas.scanlab.com/skywriting/2023/01";

        let xml = layer_xml()
            .replace(
                &format!(r#"<layer xmlns="{TOOLPATH_NS}">"#),
                &format!(r#"<layer xmlns="{TOOLPATH_NS}" xmlns:sky="{SKY_NS}">"#),
            )
            .replace(r#"type="hatch""#, r#"type="hatch" sky:mode="2""#)
            .replace(r#"<point x="5000""#, r#"<point sky:power="9" x="5000""#)
            .replace(r#"f="1""#, r#"f="1" sky:delay="5""#)
            .replace("<data/>", r#"<data><sky:snapshot id="4"/></data>"#);
        let layer: Layer = xml_roundtrip(&xml);

        let segments = &layer.segments.as_ref().unwrap().segment;
        assert_eq!(
            segments[0]
                .point_any_extensions
                .get(2)
                .and_then(|attributes| attributes.get(SKY_NS, "power")),
            Some("9")
        );
        assert_eq!(segments[0].point[2].sub.len(), 1);
        assert_eq!(
            segments[1].any_extensions.attributes().get(SKY_NS, "mode"),
            Some("2")
        );
        assert_eq!(
            segments[1]
                .hatch_any_extensions
                .get(0)
                .and_then(|attributes| attributes.get(SKY_NS, "delay")),
            Some("5")
        );
        let data = layer.data.as_ref().unwrap().any_extensions.elements();
        assert_eq!(data.len(), 1);
        assert_eq!(data[0].attribute("", "id"), Some("4"));
    }

    #[cfg(all(feature = "package-read", feature = "package-write"))]
    mod package {
        use pretty_assertions::assert_eq;
        use std::io::Cursor;

        use std::io::Read;
        use threemf2::model::builder::ModelBuilder;
        use threemf2::model::domain::model::{Model, Unit};
        use threemf2::model::domain::toolpath::{ToolpathLayer, ToolpathLayers, ToolpathResource};
        use threemf2::model::domain::toolpath_layer::Layer;
        use threemf2::model::{PathResource, UuidResource};
        use threemf2::package::builder::PackageBuildError;
        use threemf2::package::domain::relationship::RelationshipType;
        use threemf2::package::query::get_toolpath_layer;
        use threemf2::package::{
            CachePolicy, ThreemfPackage, ThreemfPackageBuilder, ThreemfPackageLazyReader,
        };
        use threemf2::threemf_namespaces::TOOLPATH_LAYER_RELATIONSHIP_TYPE;

        use super::expected_layer;
        use crate::common::triangle_object;

        const LAYERS: [&str; 2] = ["/Toolpath/Layers/layer1.xml", "/Toolpath/Layers/layer2.xml"];

        /// A root model whose toolpath resource lists both layer parts.
        fn model() -> Model {
            let mut builder = ModelBuilder::new(Unit::Millimeter, true);
            let object = triangle_object(&mut builder, |_| Ok(()));
            builder.add_build(None).unwrap();
            builder.add_build_item(object).unwrap();
            let toolpathlayer = (1..)
                .zip(LAYERS)
                .map(|(ztop, path)| ToolpathLayer {
                    ztop: Some(ztop * 30),
                    path: PathResource::new(path, true).unwrap(),
                    any_extensions: Default::default(),
                })
                .collect();
            let id = builder.add_toolpath_resource(ToolpathResource {
                id: 10,
                uuid: UuidResource::from("22222222-2222-2222-2222-222222222222"),
                unitfactor: 0.001.into(),
                toolpathtype: None,
                lasersources: None,
                toolpathprofiles: None,
                toolpathlayers: Some(ToolpathLayers {
                    zbottom: None,
                    toolpathlayer,
                }),
                toolpathdata: None,
                any_extensions: Default::default(),
            });
            builder.build_toolpath_id(id).unwrap();
            builder.build().unwrap()
        }

        fn write(builder: ThreemfPackageBuilder) -> Vec<u8> {
            let mut buf = Cursor::new(Vec::new());
            builder.build().unwrap().write(&mut buf).unwrap();
            buf.into_inner()
        }

        #[test]
        fn builder_writes_layer_parts_with_their_relationships() {
            let mut second = expected_layer();
            second.data = None;

            let mut builder = ThreemfPackageBuilder::new();
            builder.set_root_model(model());
            builder
                .add_toolpath_layer(LAYERS[0], &expected_layer())
                .unwrap();
            builder.add_toolpath_layer(LAYERS[1], &second).unwrap();
            let bytes = write(builder);

            let package = ThreemfPackage::from_reader(Cursor::new(bytes.clone()), true).unwrap();
            assert_eq!(
                get_toolpath_layer(&package, LAYERS[0]).unwrap().0,
                expected_layer()
            );
            let (read, skipped) = get_toolpath_layer(&package, LAYERS[1]).unwrap();
            assert_eq!(read, second);
            assert!(skipped.is_empty());
            assert_eq!(package.toolpath_layers.len(), 2);
            assert!(package.unknown_parts.is_empty());
            let layer_rels = package
                .relationships
                .values()
                .flat_map(|rels| &rels.relationships)
                .filter(|rel| rel.relationship_type == RelationshipType::ToolpathLayer)
                .count();
            assert_eq!(layer_rels, 2);

            let mut archive = zip::ZipArchive::new(Cursor::new(bytes.clone())).unwrap();
            let mut rels = String::new();
            archive
                .by_name("3D/_rels/3Dmodel.model.rels")
                .unwrap()
                .read_to_string(&mut rels)
                .unwrap();
            assert_eq!(rels.matches(TOOLPATH_LAYER_RELATIONSHIP_TYPE).count(), 2);

            let lazy =
                ThreemfPackageLazyReader::from_reader(Cursor::new(bytes), CachePolicy::NoCache)
                    .unwrap();
            let mut paths = lazy.toolpath_layer_paths().collect::<Vec<_>>();
            paths.sort();
            assert_eq!(paths, LAYERS);
            assert_eq!(lazy.unknown_part_paths().count(), 0);
            let path = PathResource::new(LAYERS[1], true).unwrap();
            assert_eq!(lazy.toolpath_layer(&path).unwrap().0, second);
            let missing = PathResource::new("/Toolpath/Layers/other.xml", true).unwrap();
            assert!(lazy.toolpath_layer(&missing).is_err());
        }

        #[test]
        fn a_listed_layer_part_must_be_added() {
            let mut builder = ThreemfPackageBuilder::new();
            builder.set_root_model(model());
            builder
                .add_toolpath_layer(LAYERS[0], &Layer::default())
                .unwrap();
            assert_eq!(
                builder.build().err(),
                Some(PackageBuildError::MissingToolpathLayer(
                    LAYERS[1].to_owned()
                ))
            );
        }

        #[test]
        fn a_missing_layer_part_is_not_found() {
            let mut builder = ThreemfPackageBuilder::new();
            builder.set_root_model(model());
            for path in LAYERS {
                builder.add_toolpath_layer(path, &Layer::default()).unwrap();
            }
            let bytes = write(builder);
            let package = ThreemfPackage::from_reader(Cursor::new(bytes), true).unwrap();

            assert_eq!(
                get_toolpath_layer(&package, LAYERS[0]).unwrap().0,
                Layer::default()
            );
            assert!(get_toolpath_layer(&package, "/Toolpath/Layers/other.xml").is_err());
        }
    }
}
