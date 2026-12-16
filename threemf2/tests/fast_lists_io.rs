//! With the `experimental-fast-read` feature, the package readers and `Layer::from_xml` read the
//! numerous lists with a fast path. Its result must be the same as reading the text with
//! instant-xml, for plain lists and for the lists it leaves to the generic reader.

#[cfg(all(
    feature = "experimental-fast-read",
    feature = "package-read",
    feature = "package-lazy-read"
))]
mod tests {
    use pretty_assertions::assert_eq;

    use threemf2::{
        model::{PathResource, domain::model::Model},
        package::{CachePolicy, ThreemfPackage, ThreemfPackageLazyReader},
    };

    use std::io::{Cursor, Write};

    /// Plain lists the fast path reads, in both entry forms, with optional triangle attributes.
    const PLAIN_MODEL: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<model unit="millimeter" xmlns="http://schemas.microsoft.com/3dmanufacturing/core/2015/02">
  <resources>
    <object id="1" type="model">
      <mesh>
        <vertices>
          <vertex x="0" y="0" z="0"/>
          <vertex x="1.5" y='-2e-3' z="0"></vertex>
          <vertex x=" 0" y="1 " z="	0"/>
        </vertices>
        <triangles><triangle v1="0" v2="1" v3="2" p1="4" pid="3"/></triangles>
      </mesh>
    </object>
    <object id="2" type="model">
      <mesh>
        <vertices><vertex x="5" y="5" z="5"/><vertex x="6" y="5" z="5"/><vertex x="5" y="6" z="5"/></vertices>
        <triangles><triangle v1="0" v2="1" v3="2"></triangle></triangles>
      </mesh>
    </object>
  </resources>
  <build><item objectid="1"/><item objectid="2"/></build>
</model>"#;

    /// Lists the fast path leaves to the generic reader: a foreign attribute on a vertex, a
    /// character reference, a comment, and a core `<vertices>` list inside foreign content, which must
    /// stay as it is.
    const MIXED_MODEL: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<model unit="millimeter" xmlns="http://schemas.microsoft.com/3dmanufacturing/core/2015/02"
    xmlns:x="http://example.com/x">
  <resources>
    <object id="1" type="model">
      <mesh>
        <vertices>
          <vertex x="0" y="0" z="0" x:tag="a"/>
          <vertex x="1" y="0" z="0"/>
          <vertex x="0" y="1" z="0"/>
        </vertices>
        <triangles><triangle v1="0" v2="1" v3="2"/></triangles>
        <x:copy><vertices><vertex x="9" y="9" z="9"/></vertices></x:copy>
      </mesh>
    </object>
    <object id="2" type="model">
      <mesh>
        <vertices><vertex x="&#49;" y="0" z="0"/><vertex x="1" y="0" z="0"/><vertex x="0" y="1" z="0"/></vertices>
        <triangles><!-- one --><triangle v1="0" v2="1" v3="2"/></triangles>
      </mesh>
    </object>
    <object id="3" type="model">
      <mesh>
        <vertices><vertex x="0" y="0" z="0"/><vertex x="1" y="0" z="0"/><vertex x="0" y="1" z="0"/></vertices>
        <triangles><triangle v1="0" v2="1" v3="2"/></triangles>
      </mesh>
    </object>
  </resources>
  <build><item objectid="1"/></build>
</model>"#;

    /// The lists of the slice, displacement and beam lattice extensions, with their usual prefixes
    /// and unusual ones (`sl`, `dm`, `lat`, `bb`), with list attributes and strict entries.
    const EXTENSIONS_MODEL: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<model unit="millimeter" xmlns="http://schemas.microsoft.com/3dmanufacturing/core/2015/02"
    xmlns:sl="http://schemas.microsoft.com/3dmanufacturing/slice/2015/07"
    xmlns:dm="http://schemas.3mf.io/3dmanufacturing/displacement/2023/10"
    xmlns:lat="http://schemas.microsoft.com/3dmanufacturing/beamlattice/2017/02"
    xmlns:bb="http://schemas.microsoft.com/3dmanufacturing/beamlattice/balls/2020/07">
  <resources>
    <sl:slicestack id="10" zbottom="0">
      <sl:slice ztop="0.1">
        <sl:vertices><sl:vertex x="0" y="0"/><sl:vertex x="1" y="0"></sl:vertex><sl:vertex x="1" y="1"/></sl:vertices>
        <sl:polygon startv="0"><sl:segment v2="1"/><sl:segment v2="2" p1="1" p2="2" pid="3"/><sl:segment v2="0"/></sl:polygon>
        <sl:polygon startv="1">
          <sl:segment v2="2"></sl:segment>
        </sl:polygon>
      </sl:slice>
    </sl:slicestack>
    <dm:normvectorgroup id="4"><dm:normvector x="0" y="0" z="1"/><dm:normvector x="1" y="0" z="0"/></dm:normvectorgroup>
    <dm:disp2dgroup id="5" dispid="3" nid="4" height="-0.5" offset="0.25">
      <dm:disp2dcoord u="0.5" v="1" n="0"/><dm:disp2dcoord u="1" v="0" n="1" f="2.5"/>
    </dm:disp2dgroup>
    <object id="20" type="model">
      <dm:displacementmesh>
        <dm:vertices><dm:vertex x="0" y="0" z="0"/><dm:vertex x="1" y="0" z="0"/><dm:vertex x="0" y="1" z="0"/></dm:vertices>
        <dm:triangles did="5"><dm:triangle v1="0" v2="1" v3="2" d1="0" d2="1" d3="0"/></dm:triangles>
      </dm:displacementmesh>
    </object>
    <object id="21" type="model">
      <mesh>
        <vertices><vertex x="0" y="0" z="0"/><vertex x="1" y="0" z="0"/><vertex x="0" y="1" z="0"/></vertices>
        <triangles/>
        <lat:beamlattice minlength="0.1" radius="1">
          <lat:beams>
            <lat:beam v1="0" v2="1" r1="0.5" cap1="butt"/>
            <lat:beam v1="1" v2="2" r2="0.25" p1="1" pid="2" cap2="hemisphere"></lat:beam>
          </lat:beams>
          <bb:balls><bb:ball vindex="0" r="1.5"/><bb:ball vindex="2" p="1" pid="2"/></bb:balls>
        </lat:beamlattice>
      </mesh>
    </object>
  </resources>
  <build><item objectid="20"/></build>
</model>"#;

    /// A slice list whose prefix is bound to another namespace on the list itself: it must stay
    /// with the generic reader, which keeps it out of the slice.
    const REBOUND_PREFIX_MODEL: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<model unit="millimeter" xmlns="http://schemas.microsoft.com/3dmanufacturing/core/2015/02"
    xmlns:s="http://schemas.microsoft.com/3dmanufacturing/slice/2015/07">
  <resources>
    <s:slicestack id="10">
      <s:slice ztop="0.1">
        <s:vertices><s:vertex x="0" y="0"/><s:vertex x="1" y="0"/></s:vertices>
      </s:slice>
      <s:slice ztop="0.2">
        <s:vertices xmlns:s="http://example.com/other"><s:vertex x="5" y="5"/></s:vertices>
      </s:slice>
    </s:slicestack>
  </resources>
  <build/>
</model>"#;

    /// Packs `model` as the root model part of a package.
    fn package(model: &str) -> Cursor<Vec<u8>> {
        const CONTENT_TYPES: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="model" ContentType="application/vnd.ms-package.3dmanufacturing-3dmodel+xml"/>
</Types>"#;
        const RELS: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Target="/3D/3dmodel.model" Id="rel0" Type="http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel"/>
</Relationships>"#;

        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default();
        for (name, content) in [
            ("[Content_Types].xml", CONTENT_TYPES),
            ("_rels/.rels", RELS),
            ("3D/3dmodel.model", model),
        ] {
            zip.start_file(name, options).unwrap();
            zip.write_all(content.as_bytes()).unwrap();
        }
        let mut cursor = zip.finish().unwrap();
        cursor.set_position(0);
        cursor
    }

    /// Reads `model` with the eager and the lazy reader and checks both against instant-xml.
    fn check(model: &str) {
        let expected = instant_xml::from_str::<Model>(model).unwrap();

        let eager = ThreemfPackage::from_reader(package(model), true).unwrap();
        assert_eq!(eager.root, expected);

        let lazy =
            ThreemfPackageLazyReader::from_reader(package(model), CachePolicy::NoCache).unwrap();
        let path = PathResource::new("/3D/3dmodel.model", false).unwrap();
        lazy.with_model(&path, |read| assert_eq!(read, &expected))
            .unwrap();
    }

    #[test]
    fn plain_lists_read_the_same() {
        check(PLAIN_MODEL);
    }

    #[test]
    fn extension_lists_read_the_same() {
        check(EXTENSIONS_MODEL);
    }

    #[test]
    fn rebound_prefixes_read_the_same() {
        check(REBOUND_PREFIX_MODEL);
    }

    #[test]
    fn lists_left_to_the_generic_reader_read_the_same() {
        check(MIXED_MODEL);
    }

    #[test]
    fn malformed_lists_fail_to_read() {
        for entry in [
            r#"<vertex x="abc" y="0" z="0"/>"#,
            r#"<vertex x="0" y="0"/>"#,
        ] {
            let model = PLAIN_MODEL.replace(r#"<vertex x="0" y="0" z="0"/>"#, entry);
            assert!(instant_xml::from_str::<Model>(&model).is_err(), "{entry}");
            assert!(
                ThreemfPackage::from_reader(package(&model), true).is_err(),
                "{entry}"
            );
            let lazy = ThreemfPackageLazyReader::from_reader(package(&model), CachePolicy::NoCache)
                .unwrap();
            let path = PathResource::new("/3D/3dmodel.model", false).unwrap();
            assert!(lazy.with_model(&path, |_| ()).is_err(), "{entry}");
        }
    }

    #[test]
    fn plain_lists_keep_their_values() {
        let package = ThreemfPackage::from_reader(package(PLAIN_MODEL), true).unwrap();
        let mesh = package.root.resources.object[0].get_mesh().unwrap();
        let vertex = &mesh.vertices.vertex[1];
        assert_eq!(
            (vertex.x.value(), vertex.y.value(), vertex.z.value()),
            (1.5, -0.002, 0.0)
        );
        let spaced = &mesh.vertices.vertex[2];
        assert_eq!(
            (spaced.x.value(), spaced.y.value(), spaced.z.value()),
            (0.0, 1.0, 0.0)
        );
        let triangle = &mesh.triangles.triangle[0];
        assert_eq!((triangle.v1, triangle.v2, triangle.v3), (0, 1, 2));
        assert_eq!(triangle.p1.get(), Some(4));
        assert_eq!(triangle.p2.get(), None);
        assert_eq!(triangle.pid.get(), Some(3));
    }
}

/// Layer parts read the entries of their segments with the same fast path.
#[cfg(feature = "experimental-fast-read")]
mod layer_tests {
    use pretty_assertions::assert_eq;

    use threemf2::model::domain::toolpath_layer::Layer;
    use threemf2::threemf_namespaces::TOOLPATH_NS;

    /// Segments of every kind with every attribute, in both entry forms, with surrounding
    /// whitespace in the values.
    fn plain_layer(prefix: &str) -> String {
        let p = match prefix {
            "" => String::new(),
            prefix => format!("{prefix}:"),
        };
        let declaration = match prefix {
            "" => format!(r#"xmlns="{TOOLPATH_NS}""#),
            prefix => format!(r#"xmlns:{prefix}="{TOOLPATH_NS}""#),
        };
        format!(
            r#"<{p}layer {declaration}>
  <{p}segments>
    <{p}segment type="loop" profileid="1" partid="1" tag="7">
      <{p}point x="0" y="0" tag="1" e="0.5" f="1" g="2" h="3" e1="0.1" e2="0.2" f1="0.3" f2="0.4" g1="0.5" g2="0.6" h1="0.7" h2="0.8"/>
      <{p}point x=" 10000" y="0 "></{p}point>
      <{p}point x="-5" y="8000"/>
    </{p}segment>
    <{p}segment type="hatch" profileid="1" partid="1">
      <{p}hatch x1="0" y1="0" x2="10000" y2="0" f="1"/>
      <{p}hatch x1="0" y1="-200" x2="10000" y2="-200"/>
    </{p}segment>
    <{p}segment type="polyline3d" profileid="1" partid="1">
      <{p}point3d x="0" y="0" z="0"/>
      <{p}point3d x="10000" y="0" z="500" g="0.3"/>
    </{p}segment>
    <{p}segment type="polyline6d" profileid="1" partid="1">
      <{p}point6d x="0" y="0" z="0" i="0" j="0" k="0" w="1"/>
      <{p}point6d x="10000" y="0" z="500" i="0" j="0.6" k="0" w="0.8" tag="3"/>
    </{p}segment>
    <{p}segment type="polyline" profileid="1" partid="1"></{p}segment>
  </{p}segments>
</{p}layer>"#
        )
    }

    /// Reads `layer` and checks it against instant-xml.
    fn check(layer: &str) -> Layer {
        let expected = instant_xml::from_str::<Layer>(layer).unwrap();
        let (read, _) = Layer::from_xml(layer).unwrap();
        assert_eq!(read, expected);
        read
    }

    #[test]
    fn plain_segments_read_the_same() {
        let layer = check(&plain_layer(""));
        let segments = layer.segments.unwrap().segment;
        assert_eq!(segments[0].point.len(), 3);
        assert_eq!((segments[0].point[1].x, segments[0].point[1].y), (10000, 0));
        assert_eq!(segments[0].point[0].h2.map(|h2| h2.value()), Some(0.8));
        assert_eq!(segments[1].hatch.len(), 2);
        assert_eq!(segments[2].point3d[1].z, 500);
        assert_eq!(segments[3].point6d[1].tag, Some(3));
        assert!(segments[4].point.is_empty());
    }

    #[test]
    fn prefixed_segments_read_the_same() {
        check(&plain_layer("tp"));
    }

    #[test]
    fn segments_left_to_the_generic_reader_read_the_same() {
        let layer = plain_layer("")
            // A `<sub>` child element.
            .replace(
                r#"<point x="-5" y="8000"/>"#,
                r#"<point x="-5" y="8000"><sub t="0.5" h="0.1"/></point>"#,
            )
            // A foreign attribute.
            .replace(
                r#"<hatch x1="0" y1="0" x2="10000" y2="0" f="1"/>"#,
                r#"<hatch x1="0" y1="0" x2="10000" y2="0" f="1" xmlns:v="http://example.com/v" v:a="1"/>"#,
            )
            // A comment.
            .replace(
                r#"<point3d x="0" y="0" z="0"/>"#,
                r#"<point3d x="0" y="0" z="0"/><!-- c -->"#,
            )
            // Entries of two kinds in one segment.
            .replace(
                r#"<point6d x="0" y="0" z="0" i="0" j="0" k="0" w="1"/>"#,
                r#"<point6d x="0" y="0" z="0" i="0" j="0" k="0" w="1"/><point x="1" y="1"/>"#,
            );
        let read = check(&layer);
        let segments = read.segments.unwrap().segment;
        assert_eq!(segments[0].point[2].sub.len(), 1);
    }

    #[test]
    fn malformed_segments_fail_to_read() {
        for entry in [
            r#"<point x="abc" y="8000"/>"#,
            r#"<point x="-5"/>"#,
            r#"<point x="-5" y="8000" e="x"/>"#,
        ] {
            let layer = plain_layer("").replace(r#"<point x="-5" y="8000"/>"#, entry);
            assert!(instant_xml::from_str::<Layer>(&layer).is_err(), "{entry}");
            assert!(Layer::from_xml(&layer).is_err(), "{entry}");
        }
    }
}
