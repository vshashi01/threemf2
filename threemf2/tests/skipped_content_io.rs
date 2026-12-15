//! Reading reports the foreign (xs:any / xs:anyAttribute) content it drops: all of it without the
//! `any` feature, and with it only content the 3MF types have no place for.

#[cfg(all(feature = "package-read", feature = "package-lazy-read"))]
mod tests {
    use pretty_assertions::assert_eq;

    use threemf2::{
        model::PathResource,
        package::{
            CachePolicy, ThreemfPackage, ThreemfPackageLazyReader, query::get_skipped_content,
        },
    };

    use std::io::{Cursor, Write};

    const MODEL_PATH: &str = "/3D/3dmodel.model";

    /// A model with foreign content in a slot of every kind:
    /// - `a`: an attribute on `<model>`, kept with `any`
    /// - `b`: an attribute on `<metadata>`, kept with `any`
    /// - `c`: an element in `<metadata>`, which keeps only attributes (kept read-only with
    ///   `any-unbounded-read`)
    /// - `d`: an element in `<vertex>`, whose list keeps only attributes (kept read-only with
    ///   `any-unbounded-read`)
    const FOREIGN_MODEL: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<model unit="millimeter" xmlns="http://schemas.microsoft.com/3dmanufacturing/core/2015/02"
    xmlns:a="http://example.com/a" xmlns:b="http://example.com/b"
    xmlns:c="http://example.com/c" xmlns:d="http://example.com/d" a:flag="1">
  <metadata name="Title" b:note="x">Title<c:extra/></metadata>
  <resources>
    <object id="1" type="model">
      <mesh>
        <vertices>
          <vertex x="0" y="0" z="0"><d:extra/></vertex>
          <vertex x="1" y="0" z="0"/>
          <vertex x="0" y="1" z="0"/>
        </vertices>
        <triangles><triangle v1="0" v2="1" v3="2"/></triangles>
      </mesh>
    </object>
  </resources>
  <build><item objectid="1"/></build>
</model>"#;

    const PLAIN_MODEL: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<model unit="millimeter" xml:lang="en-US"
    xmlns="http://schemas.microsoft.com/3dmanufacturing/core/2015/02">
  <metadata name="Title">Title</metadata>
  <resources>
    <object id="1" type="model">
      <mesh>
        <vertices>
          <vertex x="0" y="0" z="0"/>
          <vertex x="1" y="0" z="0"/>
          <vertex x="0" y="1" z="0"/>
        </vertices>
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

    /// The namespaces the foreign model is expected to report.
    fn expected_namespaces() -> Vec<&'static str> {
        if cfg!(feature = "any-unbounded-read") {
            vec![]
        } else if cfg!(feature = "any") {
            vec!["http://example.com/c", "http://example.com/d"]
        } else {
            vec![
                "http://example.com/a",
                "http://example.com/b",
                "http://example.com/c",
                "http://example.com/d",
            ]
        }
    }

    #[test]
    fn package_reports_skipped_content() {
        let package = ThreemfPackage::from_reader(package(FOREIGN_MODEL), true).unwrap();

        let skipped = get_skipped_content(&package).collect::<Vec<_>>();
        if expected_namespaces().is_empty() {
            assert!(skipped.is_empty());
        } else {
            assert_eq!(skipped.len(), 1);
            let (path, content) = skipped[0];
            assert_eq!(path, MODEL_PATH);
            assert_eq!(
                content.namespaces().collect::<Vec<_>>(),
                expected_namespaces()
            );
        }

        // With `any-unbounded-read`, the vertex's element is kept read-only instead.
        #[cfg(feature = "any-unbounded-read")]
        assert!(
            package
                .root
                .unwritten_content()
                .contains("http://example.com/d")
        );

        // The model itself is still read.
        assert_eq!(package.root.resources.object.len(), 1);
    }

    #[test]
    fn package_without_foreign_content_reports_nothing() {
        let package = ThreemfPackage::from_reader(package(PLAIN_MODEL), true).unwrap();

        assert!(package.skipped_content.is_empty());
        assert_eq!(get_skipped_content(&package).count(), 0);
    }

    #[test]
    fn lazy_reader_reports_skipped_content() {
        let path = PathResource::new(MODEL_PATH, true).unwrap();
        for policy in [CachePolicy::NoCache, CachePolicy::CacheAll] {
            let package = ThreemfPackageLazyReader::from_reader(package(FOREIGN_MODEL), policy)
                .expect("read package");

            let skipped = package.skipped_content(&path).unwrap();
            assert_eq!(
                skipped.namespaces().collect::<Vec<_>>(),
                expected_namespaces()
            );
            assert_eq!(
                skipped.contains("http://example.com/d"),
                !cfg!(feature = "any-unbounded-read")
            );
        }

        let package =
            ThreemfPackageLazyReader::from_reader(package(PLAIN_MODEL), CachePolicy::NoCache)
                .expect("read package");
        assert!(package.skipped_content(&path).unwrap().is_empty());
    }

    #[cfg(feature = "any")]
    #[test]
    fn kept_content_is_not_reported() {
        let package = ThreemfPackage::from_reader(package(FOREIGN_MODEL), true).unwrap();

        let model = threemf2::package::query::get_models(&package)
            .next()
            .unwrap()
            .view;
        assert_eq!(
            model.any_attribute("http://example.com/a", "flag"),
            Some("1")
        );
    }
}
