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
        // A missing coordinate fails as well.
        let xml = format!(
            r#"<layer xmlns="{TOOLPATH_NS}"><segments><segment type="hatch" profileid="1" partid="1"><hatch x1="0" y1="0" x2="10"/></segment></segments></layer>"#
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

    #[test]
    fn builder_builds_a_planar_layer() {
        use threemf2::model::builder::LayerBuilder;
        use threemf2::model::domain::toolpath::ToolpathType;

        let mut builder = LayerBuilder::new(ToolpathType::Planar);
        let part = builder.add_part(PART_UUID);
        let profile = builder.add_profile(PROFILE_UUID);
        builder
            .add_segment(SegmentType::Loop, profile, part, |s| {
                s.laser_index(2)
                    .laser_sync(1)
                    .time_prediction(1500)
                    .jump_prediction(300)
                    .tag(7)
                    .add_point(Point {
                        tag: Some(1),
                        e: Some(0.5.into()),
                        ..Default::default()
                    })
                    .add_point(Point {
                        x: 10000,
                        e1: Some(0.25.into()),
                        e2: Some(0.75.into()),
                        ..Default::default()
                    })
                    .add_point(Point {
                        x: 5000,
                        y: 8000,
                        sub: vec![Sub {
                            t: 0.5.into(),
                            h: Some(0.1.into()),
                            ..Default::default()
                        }],
                        ..Default::default()
                    });
            })
            .unwrap()
            .add_segment(SegmentType::Hatch, profile, part, |s| {
                s.add_hatch(Hatch {
                    x2: 10000,
                    f: Some(1.0.into()),
                    ..Default::default()
                })
                .hatch(0, -200, 10000, -200);
            })
            .unwrap();

        let mut expected = expected_layer();
        expected.data = None;
        expected.segments.as_mut().unwrap().segment.truncate(2);
        assert_eq!(builder.build(), expected);
    }

    #[test]
    fn builder_builds_non_planar_layers() {
        use threemf2::model::builder::LayerBuilder;
        use threemf2::model::domain::toolpath::ToolpathType;

        let mut builder = LayerBuilder::new(ToolpathType::ThreeAxis);
        let (part, profile) = (
            builder.add_part(PART_UUID),
            builder.add_profile(PROFILE_UUID),
        );
        builder
            .add_segment(SegmentType::Polyline3d, profile, part, |s| {
                s.point3d(0, 0, 0).point3d(10000, 0, 500);
            })
            .unwrap();
        let layer = builder.build();
        assert_eq!(layer.segments.unwrap().segment[0].point3d.len(), 2);

        let mut builder = LayerBuilder::new(ToolpathType::SixAxis);
        let (part, profile) = (
            builder.add_part(PART_UUID),
            builder.add_profile(PROFILE_UUID),
        );
        builder
            .add_segment(SegmentType::Polyline6d, profile, part, |s| {
                s.point6d(0, 0, 0, [0.0, 0.0, 0.0, 1.0]).point6d(
                    10000,
                    0,
                    500,
                    [0.0, 0.6, 0.0, 0.8],
                );
            })
            .unwrap();
        let mut expected = expected_layer();
        expected.data = None;
        let segments = expected.segments.as_mut().unwrap();
        segments.segment.drain(..3);
        assert_eq!(builder.build(), expected);
    }
    #[test]
    fn segment_builder_adds_geometry_in_bulk() {
        use threemf2::model::builder::{LayerBuilder, SegmentBuilder};
        use threemf2::model::domain::toolpath::ToolpathType;

        /// The segment one `add` call builds.
        fn segment(
            toolpath: ToolpathType,
            segment: SegmentType,
            add: impl FnOnce(&mut SegmentBuilder),
        ) -> Segment {
            let mut builder = LayerBuilder::new(toolpath);
            let (part, profile) = (
                builder.add_part(PART_UUID),
                builder.add_profile(PROFILE_UUID),
            );
            builder.add_segment(segment, profile, part, add).unwrap();
            builder.build().segments.unwrap().segment.remove(0)
        }
        let planar = ToolpathType::Planar;

        let one_by_one = segment(planar, SegmentType::Polyline, |s| {
            s.point(0, 0).point(10, 0).point(10, 5);
        });
        let slice = segment(planar, SegmentType::Polyline, |s| {
            s.points(&[[0, 0], [10, 0], [10, 5]]);
        });
        // The trailing 7 is not a whole point and is ignored.
        let flat = segment(planar, SegmentType::Polyline, |s| {
            s.points_flat(&[0, 0, 10, 0, 10, 5, 7]);
        });
        assert_eq!(slice, one_by_one);
        assert_eq!(flat, one_by_one);

        let one_by_one = segment(planar, SegmentType::Hatch, |s| {
            s.hatch(0, 0, 10, 0).hatch(0, 2, 10, 2);
        });
        let slice = segment(planar, SegmentType::Hatch, |s| {
            s.hatches(&[[0, 0, 10, 0], [0, 2, 10, 2]]);
        });
        let flat = segment(planar, SegmentType::Hatch, |s| {
            s.hatches_flat(&[0, 0, 10, 0, 0, 2, 10, 2, 1, 2]);
        });
        assert_eq!(slice, one_by_one);
        assert_eq!(flat, one_by_one);

        let three = ToolpathType::ThreeAxis;
        let one_by_one = segment(three, SegmentType::Polyline3d, |s| {
            s.point3d(0, 0, 0).point3d(10, 0, 5);
        });
        let slice = segment(three, SegmentType::Polyline3d, |s| {
            s.points3d(&[[0, 0, 0], [10, 0, 5]]);
        });
        let flat = segment(three, SegmentType::Polyline3d, |s| {
            s.points3d_flat(&[0, 0, 0, 10, 0, 5, 1, 1]);
        });
        assert_eq!(slice, one_by_one);
        assert_eq!(flat, one_by_one);

        let six = ToolpathType::SixAxis;
        let one_by_one = segment(six, SegmentType::Polyline6d, |s| {
            s.point6d(0, 0, 0, [0.0, 0.0, 0.0, 1.0])
                .point6d(10, 0, 5, [0.0, 0.6, 0.0, 0.8]);
        });
        let slice = segment(six, SegmentType::Polyline6d, |s| {
            s.points6d(&[
                ([0, 0, 0], [0.0, 0.0, 0.0, 1.0]),
                ([10, 0, 5], [0.0, 0.6, 0.0, 0.8]),
            ]);
        });
        assert_eq!(slice, one_by_one);
    }

    #[test]
    fn builder_checks_the_segments() {
        use threemf2::model::builder::{LayerBuilder, LayerError};
        use threemf2::model::domain::toolpath::ToolpathType;

        let add = |toolpath: ToolpathType,
                   segment: SegmentType,
                   ids: (u32, u32),
                   f: fn(&mut threemf2::model::builder::SegmentBuilder)| {
            let mut builder = LayerBuilder::new(toolpath);
            builder.add_part(PART_UUID);
            builder.add_profile(PROFILE_UUID);
            builder.add_segment(segment, ids.0, ids.1, f).err()
        };
        let planar = ToolpathType::Planar;
        let triangle: fn(&mut threemf2::model::builder::SegmentBuilder) = |s| {
            s.point(0, 0).point(1, 0).point(0, 1);
        };

        assert_eq!(add(planar, SegmentType::Loop, (1, 1), triangle), None);
        assert_eq!(
            add(planar, SegmentType::Loop, (2, 1), triangle),
            Some(LayerError::UnknownProfile(2))
        );
        assert_eq!(
            add(planar, SegmentType::Loop, (1, 3), triangle),
            Some(LayerError::UnknownPart(3))
        );
        assert_eq!(
            add(planar, SegmentType::Polyline3d, (1, 1), |s| {
                s.point3d(0, 0, 0).point3d(1, 0, 0);
            }),
            Some(LayerError::SegmentTypeNotAllowed {
                segment: SegmentType::Polyline3d,
                toolpath: ToolpathType::Planar,
            })
        );
        assert_eq!(
            add(ToolpathType::ThreeAxis, SegmentType::Loop, (1, 1), triangle),
            Some(LayerError::SegmentTypeNotAllowed {
                segment: SegmentType::Loop,
                toolpath: ToolpathType::ThreeAxis,
            })
        );
        assert_eq!(
            add(planar, SegmentType::Loop, (1, 1), |s| {
                s.point(0, 0).point(1, 0).point(0, 1).hatch(0, 0, 1, 1);
            }),
            Some(LayerError::WrongGeometry(SegmentType::Loop))
        );
        assert_eq!(
            add(planar, SegmentType::Loop, (1, 1), |s| {
                s.point(0, 0).point(1, 0);
            }),
            Some(LayerError::TooFewEntries {
                segment: SegmentType::Loop,
                count: 2,
                min: 3,
            })
        );
        assert_eq!(
            add(planar, SegmentType::Hatch, (1, 1), |_| {}),
            Some(LayerError::TooFewEntries {
                segment: SegmentType::Hatch,
                count: 0,
                min: 1,
            })
        );
        assert_eq!(
            add(
                ToolpathType::SixAxis,
                SegmentType::Polyline6d,
                (1, 1),
                |s| {
                    s.point6d(0, 0, 0, [0.0; 4])
                        .point6d(1, 0, 0, [0.0, 0.0, 0.0, 1.0]);
                }
            ),
            Some(LayerError::InvalidQuaternion)
        );
    }

    #[cfg(feature = "any")]
    #[test]
    fn builder_carries_the_foreign_content() {
        use threemf2::model::builder::LayerBuilder;
        use threemf2::model::domain::any::AnyElement;
        use threemf2::model::domain::toolpath::ToolpathType;

        const SKY_NS: &str = "http://schemas.scanlab.com/skywriting/2023/01";

        let mut builder = LayerBuilder::new(ToolpathType::Planar);
        let (part, profile) = (
            builder.add_part(PART_UUID),
            builder.add_profile(PROFILE_UUID),
        );
        builder
            .add_segment(SegmentType::Hatch, profile, part, |s| {
                s.hatch(0, 0, 10, 0).hatch(0, 5, 10, 5);
                s.any_extensions_mut()
                    .attributes_mut()
                    .set(SKY_NS, "mode", "2")
                    .unwrap();
                s.entry_any_extensions_mut()
                    .entry(1)
                    .set(SKY_NS, "delay", "5")
                    .unwrap();
            })
            .unwrap();
        builder
            .any_extensions_mut()
            .attributes_mut()
            .set(SKY_NS, "machine", "m1")
            .unwrap();
        builder
            .segments_any_extensions_mut()
            .attributes_mut()
            .set(SKY_NS, "count", "1")
            .unwrap();
        builder
            .data_any_extensions_mut()
            .push_element(AnyElement::new(SKY_NS, "snapshot").unwrap())
            .unwrap();

        let (layer, skipped) = Layer::from_xml(&builder.build().to_xml().unwrap()).unwrap();
        assert!(skipped.is_empty());
        assert_eq!(
            layer.any_extensions.attributes().get(SKY_NS, "machine"),
            Some("m1")
        );
        let segments = layer.segments.as_ref().unwrap();
        assert_eq!(
            segments.any_extensions.attributes().get(SKY_NS, "count"),
            Some("1")
        );
        let segment = &segments.segment[0];
        assert_eq!(
            segment.any_extensions.attributes().get(SKY_NS, "mode"),
            Some("2")
        );
        assert_eq!(
            segment
                .hatch_any_extensions
                .get(1)
                .and_then(|attributes| attributes.get(SKY_NS, "delay")),
            Some("5")
        );
        assert!(segment.hatch_any_extensions.get(0).is_none());
        let data = layer.data.as_ref().unwrap().any_extensions.elements();
        assert_eq!(data[0].name(), "snapshot");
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

    const OTHER_PROFILE_UUID: &str = "77777777-7777-7777-7777-777777777777";

    /// A root model whose toolpath resource (id 2, unit factor 0.001, default laser 1) has the
    /// layer's profile on laser 0 and another profile without a laser.
    fn model_with_resource() -> threemf2::model::domain::model::Model {
        let mut builder = super::common::production_builder();
        builder
            .add_toolpath_resource(|tp| {
                tp.uuid("22222222-2222-2222-2222-222222222222")
                    .unit_factor(0.001)
                    .add_laser_source(0, "left", |_| {})
                    .add_laser_source(1, "right", |_| {})
                    .default_laser(1)
                    .add_profile(PROFILE_UUID, "contour", |p| {
                        p.laser_index(0);
                    })
                    .add_profile(OTHER_PROFILE_UUID, "plain", |_| {});
                Ok(())
            })
            .unwrap();
        builder.build().unwrap()
    }

    fn close(left: &[f64], right: &[f64]) -> bool {
        left.len() == right.len() && left.iter().zip(right).all(|(a, b)| (a - b).abs() < 1e-9)
    }

    #[test]
    fn layer_view_reads_the_layer() {
        use threemf2::model::query::LayerView;

        let layer = expected_layer();
        let view = LayerView::new(&layer);
        assert!(view.resource().is_none());
        assert_eq!(view.part_count(), 1);
        assert_eq!(
            view.parts().collect::<Vec<_>>(),
            vec![(1, Some(PART_UUID.to_owned()))]
        );
        assert_eq!(view.part_uuid(1).as_deref(), Some(PART_UUID));
        assert_eq!(view.part_uuid(2), None);
        assert_eq!(view.profile_count(), 1);
        assert_eq!(
            view.profiles().collect::<Vec<_>>(),
            vec![(1, Some(PROFILE_UUID.to_owned()))]
        );
        assert_eq!(view.profile_uuid(1).as_deref(), Some(PROFILE_UUID));
        assert!(view.profile(1).is_none());
        assert_eq!(view.segment_count(), 4);

        let segments = view.segments().collect::<Vec<_>>();
        let contour = segments[0];
        assert_eq!(contour.segment_type(), SegmentType::Loop);
        assert_eq!((contour.profile_id(), contour.part_id()), (1, 1));
        assert_eq!(contour.laser_index(), Some(2));
        assert_eq!(contour.laser_sync(), Some(1));
        assert_eq!(contour.time_prediction(), Some(1500));
        assert_eq!(contour.jump_prediction(), Some(300));
        assert_eq!(contour.tag(), Some(7));
        assert_eq!(contour.part_uuid().as_deref(), Some(PART_UUID));
        assert_eq!(contour.profile_uuid().as_deref(), Some(PROFILE_UUID));
        assert_eq!(contour.points().len(), 3);
        assert_eq!(contour.effective_laser_index(), Some(2));
        assert!(contour.profile().is_none());
        assert!(contour.points_scaled().is_none());

        assert_eq!(segments[1].hatches().len(), 2);
        assert_eq!(segments[1].effective_laser_index(), None);
        assert_eq!(segments[2].points3d().len(), 2);
        assert_eq!(segments[3].points6d().len(), 2);
    }

    #[test]
    fn layer_view_resolves_with_the_resource() {
        use threemf2::model::query::get_toolpath_resource_from_model;

        let model = model_with_resource();
        let resource = get_toolpath_resource_from_model(2, &model).unwrap();
        let mut layer = expected_layer();
        // A quaternion of length 2, normalized by the view.
        layer.segments.as_mut().unwrap().segment[3].point6d[0].w = 2.0.into();
        let view = resource.layer_view(&layer);
        assert_eq!(view.resource().map(|r| r.id()), Some(2));
        assert_eq!(view.profile(1).map(|p| p.name()), Some("contour"));
        assert!(view.profile(9).is_none());

        let segments = view.segments().collect::<Vec<_>>();
        // Its own laser, then the profile's.
        assert_eq!(segments[0].effective_laser_index(), Some(2));
        assert_eq!(segments[1].effective_laser_index(), Some(0));
        assert_eq!(segments[1].profile().map(|p| p.name()), Some("contour"));

        let points = segments[0]
            .points_scaled()
            .unwrap()
            .flatten()
            .collect::<Vec<_>>();
        assert!(close(&points, &[0.0, 0.0, 10.0, 0.0, 5.0, 8.0]));
        let hatches = segments[1]
            .hatches_scaled()
            .unwrap()
            .flatten()
            .collect::<Vec<_>>();
        assert!(close(
            &hatches,
            &[0.0, 0.0, 10.0, 0.0, 0.0, -0.2, 10.0, -0.2]
        ));
        let points3d = segments[2]
            .points3d_scaled()
            .unwrap()
            .flatten()
            .collect::<Vec<_>>();
        assert!(close(&points3d, &[0.0, 0.0, 0.0, 10.0, 0.0, 0.5]));
        let points6d = segments[3].points6d_scaled().unwrap().collect::<Vec<_>>();
        assert!(close(&points6d[0].1, &[0.0, 0.0, 0.0, 1.0]));
        assert!(close(&points6d[1].0, &[10.0, 0.0, 0.5]));
        assert!(close(&points6d[1].1, &[0.0, 0.6, 0.0, 0.8]));

        // A profile without a laser falls back to the default laser of the resource.
        layer.profiles.as_mut().unwrap().profile[0].uuid = OTHER_PROFILE_UUID.into();
        let view = resource.layer_view(&layer);
        let hatch = view.segments().nth(1).unwrap();
        assert_eq!(hatch.profile().map(|p| p.name()), Some("plain"));
        assert_eq!(hatch.effective_laser_index(), Some(1));
    }

    #[cfg(feature = "any")]
    #[test]
    fn layer_view_reads_the_foreign_content() {
        use threemf2::model::query::LayerView;

        const SKY_NS: &str = "http://schemas.scanlab.com/skywriting/2023/01";

        let xml = layer_xml()
            .replace(
                &format!(r#"<layer xmlns="{TOOLPATH_NS}">"#),
                &format!(r#"<layer xmlns="{TOOLPATH_NS}" xmlns:sky="{SKY_NS}" sky:machine="m1">"#),
            )
            .replace("<segments>", r#"<segments sky:count="4">"#)
            .replace(r#"type="hatch""#, r#"type="hatch" sky:mode="2""#)
            .replace(r#"f="1""#, r#"f="1" sky:delay="5""#)
            .replace("<data/>", r#"<data><sky:snapshot id="4"/></data>"#);
        let (layer, _) = Layer::from_xml(&xml).unwrap();
        let view = LayerView::new(&layer);

        assert_eq!(
            view.any_extensions().attributes().get(SKY_NS, "machine"),
            Some("m1")
        );
        assert_eq!(
            view.segments_any_extensions()
                .and_then(|slot| slot.attributes().get(SKY_NS, "count")),
            Some("4")
        );
        assert_eq!(
            view.data_any_extensions().unwrap().elements()[0].name(),
            "snapshot"
        );
        let hatch = view.segments().nth(1).unwrap();
        assert_eq!(hatch.any_attribute(SKY_NS, "mode"), Some("2"));
        assert_eq!(
            hatch
                .entry_any_extensions()
                .get(0)
                .and_then(|attributes| attributes.get(SKY_NS, "delay")),
            Some("5")
        );
    }

    #[cfg(all(feature = "package-read", feature = "package-write"))]
    mod package {
        use pretty_assertions::assert_eq;
        use std::io::Cursor;

        use std::io::Read;
        use threemf2::model::PathResource;
        use threemf2::model::domain::model::Model;
        use threemf2::model::domain::toolpath_layer::Layer;
        use threemf2::package::builder::PackageBuildError;
        use threemf2::package::domain::relationship::RelationshipType;
        use threemf2::package::query::get_toolpath_layer;
        use threemf2::package::{
            CachePolicy, ThreemfPackage, ThreemfPackageBuilder, ThreemfPackageLazyReader,
        };
        use threemf2::threemf_namespaces::TOOLPATH_LAYER_RELATIONSHIP_TYPE;

        use super::expected_layer;
        use crate::common::production_builder;

        const LAYERS: [&str; 2] = ["/Toolpath/Layers/layer1.xml", "/Toolpath/Layers/layer2.xml"];

        /// A root model whose toolpath resource lists both layer parts.
        fn model() -> Model {
            let mut builder = production_builder();
            let id = builder
                .add_toolpath_resource(|tp| {
                    tp.uuid("22222222-2222-2222-2222-222222222222")
                        .unit_factor(0.001);
                    for (ztop, path) in (1..).zip(LAYERS) {
                        tp.add_layer(path, Some(ztop * 30))?;
                    }
                    Ok(())
                })
                .unwrap();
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
