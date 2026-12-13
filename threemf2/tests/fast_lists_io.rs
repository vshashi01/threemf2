//! The package readers read the plain `<vertices>` and `<triangles>` lists with a fast path. Its
//! result must be the same as reading the model text with instant-xml, for plain lists and for the
//! lists it leaves to the generic reader.

#[cfg(all(feature = "package-read", feature = "package-lazy-read"))]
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
          <vertex x="0" y="1"/>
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

    /// Lists the fast path leaves to the generic reader: a foreign attribute on a vertex, an
    /// invalid number, a comment, and a core `<vertices>` list inside foreign content, which must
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
        <vertices><vertex x="abc" y="0" z="0"/><vertex x="1" y="0" z="0"/><vertex x="0" y="1" z="0"/></vertices>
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
    fn lists_left_to_the_generic_reader_read_the_same() {
        check(MIXED_MODEL);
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
        let missing = &mesh.vertices.vertex[2];
        assert_eq!(missing.z.value(), 0.0);
        let triangle = &mesh.triangles.triangle[0];
        assert_eq!((triangle.v1, triangle.v2, triangle.v3), (0, 1, 2));
        assert_eq!(triangle.p1.get(), Some(4));
        assert_eq!(triangle.p2.get(), None);
        assert_eq!(triangle.pid.get(), Some(3));
    }
}
