//! A part listed several times in the relationships is read once.

#[cfg(feature = "package-read")]
mod tests {
    use pretty_assertions::assert_eq;

    use threemf2::model::PathResource;
    use threemf2::package::ThreemfPackage;

    use std::io::{Cursor, Write};

    const MODEL_TYPE: &str = "http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel";
    const THUMBNAIL_TYPE: &str =
        "http://schemas.openxmlformats.org/package/2006/relationships/metadata/thumbnail";
    const ATTACHMENT_TYPE: &str = "http://example.com/attachment";

    const MODEL: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<model unit="millimeter" xmlns="http://schemas.microsoft.com/3dmanufacturing/core/2015/02">
  <resources>
    <object id="1" type="model">
      <mesh>
        <vertices><vertex x="0" y="0" z="0"/><vertex x="1" y="0" z="0"/><vertex x="0" y="1" z="0"/></vertices>
        <triangles><triangle v1="0" v2="1" v3="2"/></triangles>
      </mesh>
    </object>
  </resources>
  <build><item objectid="1"/></build>
</model>"#;

    /// A package whose root relationships list each (target, type) pair `times` times. The
    /// thumbnail is also listed as an attachment, a second relationship type.
    fn package_bytes(times: usize) -> Vec<u8> {
        const CONTENT_TYPES: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="model" ContentType="application/vnd.ms-package.3dmanufacturing-3dmodel+xml"/>
  <Default Extension="png" ContentType="image/png"/>
  <Default Extension="json" ContentType="application/json"/>
</Types>"#;
        let pairs = [
            ("/3D/3dmodel.model", MODEL_TYPE),
            ("/Metadata/thumbnail.png", THUMBNAIL_TYPE),
            ("/Metadata/thumbnail.png", ATTACHMENT_TYPE),
            ("/Attachments/data.json", ATTACHMENT_TYPE),
        ];
        let mut relationships = String::new();
        let mut id = 0;
        for _ in 0..times {
            for (target, kind) in pairs {
                relationships.push_str(&format!(
                    r#"<Relationship Target="{target}" Id="rel{id}" Type="{kind}"/>"#
                ));
                id += 1;
            }
        }
        let root_rels = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{relationships}</Relationships>"#
        );

        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default();
        let files: [(&str, &[u8]); 5] = [
            ("[Content_Types].xml", CONTENT_TYPES.as_bytes()),
            ("_rels/.rels", root_rels.as_bytes()),
            ("3D/3dmodel.model", MODEL.as_bytes()),
            ("Metadata/thumbnail.png", b"\x89PNG"),
            ("Attachments/data.json", br#"{"a":1}"#),
        ];
        for (name, content) in files {
            zip.start_file(name, options).unwrap();
            zip.write_all(content).unwrap();
        }
        zip.finish().unwrap().into_inner()
    }

    fn path(path: &str) -> PathResource {
        PathResource::try_from(path).unwrap()
    }

    fn sorted<'a>(paths: impl Iterator<Item = &'a PathResource>) -> Vec<&'a str> {
        let mut paths: Vec<_> = paths.map(PathResource::as_str).collect();
        paths.sort();
        paths
    }

    #[test]
    fn repeated_relationships_read_the_same_parts() {
        let once = ThreemfPackage::from_reader(Cursor::new(package_bytes(1)), true).unwrap();
        let repeated = ThreemfPackage::from_reader(Cursor::new(package_bytes(50)), true).unwrap();

        assert_eq!(repeated.root, once.root);
        assert_eq!(repeated.sub_models.len(), 0);
        assert_eq!(
            sorted(repeated.thumbnails.keys()),
            ["/Metadata/thumbnail.png"]
        );
        // The same target under a second relationship type is still read for that type.
        assert_eq!(
            sorted(repeated.unknown_parts.keys()),
            ["/Attachments/data.json", "/Metadata/thumbnail.png"]
        );
        assert_eq!(
            repeated.unknown_parts[&path("/Attachments/data.json")],
            br#"{"a":1}"#
        );
    }

    #[cfg(feature = "package-lazy-read")]
    #[test]
    fn lazy_reader_lists_each_path_once() {
        use threemf2::package::{CachePolicy, ThreemfPackageLazyReader};

        let package = ThreemfPackageLazyReader::from_reader(
            Cursor::new(package_bytes(3)),
            CachePolicy::NoCache,
        )
        .unwrap();

        assert_eq!(sorted(package.model_paths()), ["/3D/3dmodel.model"]);
        assert_eq!(
            sorted(package.thumbnail_paths()),
            ["/Metadata/thumbnail.png"]
        );
        let mut unknown: Vec<_> = package.unknown_part_paths().collect();
        unknown.sort();
        assert_eq!(
            unknown,
            ["/Attachments/data.json", "/Metadata/thumbnail.png"]
        );
    }
}
