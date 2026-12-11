//! Files of the archive that are not package parts (neither `[Content_Types].xml`, a
//! relationships file nor the target of a relationship), kept with the `package-any` feature.

#[cfg(all(feature = "package-read", feature = "package-write"))]
mod tests {
    #[cfg(not(feature = "package-any"))]
    use pretty_assertions::assert_eq;

    use threemf2::package::ThreemfPackage;

    use std::io::{Cursor, Write};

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

    /// A package with a root model, an attachment that the model part's relationships point to,
    /// two files no relationship points to and a folder entry.
    fn package_bytes() -> Vec<u8> {
        const CONTENT_TYPES: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="model" ContentType="application/vnd.ms-package.3dmanufacturing-3dmodel+xml"/>
</Types>"#;
        const ROOT_RELS: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Target="/3D/3dmodel.model" Id="rel0" Type="http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel"/>
</Relationships>"#;
        const MODEL_RELS: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Target="/Attachments/data.json" Id="rel1" Type="http://example.com/attachment"/>
</Relationships>"#;

        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default();
        let files: [(&str, &[u8]); 7] = [
            ("[Content_Types].xml", CONTENT_TYPES.as_bytes()),
            ("_rels/.rels", ROOT_RELS.as_bytes()),
            ("3D/3dmodel.model", MODEL.as_bytes()),
            ("3D/_rels/3dmodel.model.rels", MODEL_RELS.as_bytes()),
            ("Attachments/data.json", br#"{"a":1}"#),
            ("Metadata/printer.config", b"layer_height = 0.2"),
            ("Metadata/nested/notes.txt", b"\x00\x01binary"),
        ];
        for (name, content) in files {
            zip.start_file(name, options).unwrap();
            zip.write_all(content).unwrap();
        }
        zip.add_directory("Metadata/empty/", options).unwrap();
        zip.finish().unwrap().into_inner()
    }

    fn read(bytes: &[u8], process_sub_models: bool) -> ThreemfPackage {
        ThreemfPackage::from_reader(Cursor::new(bytes), process_sub_models).unwrap()
    }

    #[cfg(not(feature = "package-any"))]
    #[test]
    fn unrelated_files_are_dropped_without_package_any() {
        let package = read(&package_bytes(), true);
        assert_eq!(package.unknown_parts.len(), 1);

        let mut written = Cursor::new(Vec::new());
        package.write(&mut written).unwrap();
        let archive = zip::ZipArchive::new(written).unwrap();
        let mut names: Vec<String> = archive
            .file_names()
            .map(|name| name.unwrap().into_owned())
            .collect();
        names.sort();
        assert_eq!(
            names,
            [
                "3D/3dmodel.model",
                "3D/_rels/3dmodel.model.rels",
                "Attachments/data.json",
                "[Content_Types].xml",
                "_rels/.rels",
            ]
        );
    }

    #[cfg(feature = "package-any")]
    mod package_any {
        use pretty_assertions::assert_eq;

        use threemf2::model::PathResource;
        use threemf2::package::{
            CachePolicy, ThreemfPackageBuilder, ThreemfPackageLazyReader,
            query::get_unknown_unrelated_parts,
        };

        use std::io::Cursor;

        use super::{MODEL, package_bytes, read};

        fn write(package: &threemf2::package::ThreemfPackage) -> Vec<u8> {
            let mut written = Cursor::new(Vec::new());
            package.write(&mut written).unwrap();
            written.into_inner()
        }

        fn path(path: &str) -> PathResource {
            PathResource::new(path, true).unwrap()
        }

        /// The unrelated files of a package, sorted by path.
        fn unrelated(package: &threemf2::package::ThreemfPackage) -> Vec<(&str, &[u8])> {
            let mut parts: Vec<_> = get_unknown_unrelated_parts(package).collect();
            parts.sort();
            parts
        }

        const EXPECTED: [(&str, &[u8]); 2] = [
            ("/Metadata/nested/notes.txt", b"\x00\x01binary"),
            ("/Metadata/printer.config", b"layer_height = 0.2"),
        ];

        #[test]
        fn unrelated_files_survive_a_round_trip() {
            let package = read(&package_bytes(), true);
            assert_eq!(unrelated(&package), EXPECTED);
            // The attachment has a relationship, so it is an unknown part instead.
            assert_eq!(
                package
                    .unknown_parts
                    .keys()
                    .map(|p| p.as_str())
                    .collect::<Vec<_>>(),
                ["/Attachments/data.json"]
            );

            let reread = read(&write(&package), true);
            assert_eq!(unrelated(&reread), EXPECTED);
            assert_eq!(reread, package);
        }

        /// Without the sub-model relationships, their targets are still parts, not unrelated files.
        #[test]
        fn targets_of_unprocessed_relationships_are_not_unrelated() {
            let package = read(&package_bytes(), false);
            assert_eq!(unrelated(&package), EXPECTED);
            assert!(package.unknown_parts.is_empty());
        }

        #[test]
        fn lazy_reader_lists_and_reads_unrelated_files() {
            let bytes = package_bytes();
            for policy in [CachePolicy::NoCache, CachePolicy::CacheAll] {
                let package =
                    ThreemfPackageLazyReader::from_reader(Cursor::new(&bytes[..]), policy)
                        .expect("read package");
                assert_eq!(
                    package
                        .unknown_unrelated_part_paths()
                        .map(|p| p.as_str())
                        .collect::<Vec<_>>(),
                    EXPECTED.map(|(path, _)| path)
                );
                for (name, content) in EXPECTED {
                    for _ in 0..2 {
                        let read = package
                            .with_unknown_unrelated_part(&path(name), <[u8]>::to_vec)
                            .unwrap();
                        assert_eq!(read, content);
                    }
                }
                assert!(
                    package
                        .with_unknown_unrelated_part(&path("/Attachments/data.json"), |_| ())
                        .is_err()
                );
            }
        }

        #[test]
        fn writing_fails_when_an_unrelated_file_is_also_a_part() {
            let mut package = read(&package_bytes(), true);
            package
                .unknown_unrelated_parts
                .insert(path("/3D/3dmodel.model"), b"other".to_vec());
            let mut written = Cursor::new(Vec::new());
            assert!(package.write(&mut written).is_err());
        }

        #[test]
        fn builder_adds_unrelated_files() {
            let mut builder = ThreemfPackageBuilder::new();
            builder.set_root_model(instant_xml::from_str(MODEL).unwrap());
            builder
                .add_unknown_unrelated_part(
                    "/Metadata/printer.config",
                    b"layer_height = 0.2".to_vec(),
                )
                .unwrap();
            let package = builder.build().unwrap();

            let reread = read(&write(&package), true);
            assert_eq!(
                unrelated(&reread),
                [("/Metadata/printer.config", &b"layer_height = 0.2"[..])]
            );
        }
    }
}
