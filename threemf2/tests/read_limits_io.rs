//! The package readers stop once a file or the whole package unpacks to more bytes than allowed.

#[cfg(feature = "package-read")]
mod tests {
    use pretty_assertions::assert_eq;

    use threemf2::model::PathResource;
    use threemf2::package::{Error, ReadLimits, ThreemfPackage};

    use std::io::{Cursor, Write};

    const MIB: u64 = 1 << 20;
    /// The unpacked size of the attachment, which deflates to a few kilobytes.
    const BOMB_SIZE: u64 = 8 * MIB;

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

    /// A package with a model and an attachment of [BOMB_SIZE] zero bytes.
    fn package_bytes() -> Vec<u8> {
        const CONTENT_TYPES: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="model" ContentType="application/vnd.ms-package.3dmanufacturing-3dmodel+xml"/>
  <Default Extension="bin" ContentType="application/octet-stream"/>
</Types>"#;
        const ROOT_RELS: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Target="/3D/3dmodel.model" Id="rel0" Type="http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel"/>
  <Relationship Target="/Attachments/bomb.bin" Id="rel1" Type="http://example.com/attachment"/>
</Relationships>"#;

        let bomb = vec![0u8; BOMB_SIZE as usize];
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        let files: [(&str, &[u8]); 4] = [
            ("[Content_Types].xml", CONTENT_TYPES.as_bytes()),
            ("_rels/.rels", ROOT_RELS.as_bytes()),
            ("3D/3dmodel.model", MODEL.as_bytes()),
            ("Attachments/bomb.bin", &bomb),
        ];
        for (name, content) in files {
            zip.start_file(name, options).unwrap();
            zip.write_all(content).unwrap();
        }
        zip.finish().unwrap().into_inner()
    }

    fn limit_message(result: Result<impl Sized, Error>) -> String {
        match result {
            Err(Error::ReadLimitExceeded(message)) => message,
            Err(other) => panic!("expected ReadLimitExceeded, got {other:?}"),
            Ok(_) => panic!("expected ReadLimitExceeded, got Ok"),
        }
    }

    #[test]
    fn the_attachment_unpacks_to_far_more_than_the_archive() {
        assert!((package_bytes().len() as u64) < BOMB_SIZE / 100);
    }

    #[test]
    fn default_limits_read_the_package() {
        let package = ThreemfPackage::from_reader(Cursor::new(package_bytes()), true).unwrap();
        let bomb = PathResource::try_from("/Attachments/bomb.bin").unwrap();
        assert_eq!(package.unknown_parts[&bomb].len() as u64, BOMB_SIZE);
    }

    #[test]
    fn unlimited_reads_the_package() {
        ThreemfPackage::from_reader_with_limits(
            Cursor::new(package_bytes()),
            true,
            ReadLimits::UNLIMITED,
        )
        .unwrap();
    }

    #[test]
    fn eager_reader_stops_past_the_part_limit() {
        let result = ThreemfPackage::from_reader_with_limits(
            Cursor::new(package_bytes()),
            true,
            ReadLimits::new(MIB, u64::MAX),
        );
        assert_eq!(
            limit_message(result),
            format!("reading Attachments/bomb.bin passes the file limit of {MIB} bytes")
        );
    }

    #[test]
    fn eager_reader_stops_past_the_package_limit() {
        // Each file fits the part limit, but all of them together do not fit the package limit.
        let result = ThreemfPackage::from_reader_with_limits(
            Cursor::new(package_bytes()),
            true,
            ReadLimits::new(BOMB_SIZE, BOMB_SIZE),
        );
        assert!(limit_message(result).contains("passes the package limit of"));
    }

    #[cfg(feature = "package-lazy-read")]
    mod lazy {
        use pretty_assertions::assert_eq;

        use super::*;

        use threemf2::package::{CachePolicy, ThreemfPackageLazyReader};

        #[test]
        fn opening_stops_past_the_package_limit() {
            let result = ThreemfPackageLazyReader::from_reader_with_limits(
                Cursor::new(package_bytes()),
                CachePolicy::NoCache,
                ReadLimits::new(u64::MAX, 100),
            );
            assert_eq!(
                limit_message(result),
                "reading [Content_Types].xml passes the package limit of 100 bytes"
            );
        }

        #[test]
        fn kept_reads_count_against_the_package_limit() {
            // Opening reads a few hundred bytes, so the attachment no longer fits the package
            // limit, though it fits the file limit.
            let package = ThreemfPackageLazyReader::from_reader_with_limits(
                Cursor::new(package_bytes()),
                CachePolicy::CacheAll,
                ReadLimits::new(BOMB_SIZE, BOMB_SIZE),
            )
            .unwrap();

            let model = package.root_model_path().clone();
            for _ in 0..3 {
                package.with_model_xml(&model, |xml| xml.len()).unwrap();
            }
            package.root_model().unwrap();

            let bomb = PathResource::try_from("/Attachments/bomb.bin").unwrap();
            assert!(
                limit_message(package.with_unknown_part(&bomb, |bytes| bytes.len()))
                    .contains("passes the package limit of")
            );
        }

        /// A package with a sub-model, a thumbnail and an attachment of `size` unpacked bytes each.
        fn parts_package(size: usize) -> Vec<u8> {
            const CONTENT_TYPES: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="model" ContentType="application/vnd.ms-package.3dmanufacturing-3dmodel+xml"/>
  <Default Extension="png" ContentType="image/png"/>
  <Default Extension="bin" ContentType="application/octet-stream"/>
</Types>"#;
            const ROOT_RELS: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Target="/3D/3dmodel.model" Id="rel0" Type="http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel"/>
  <Relationship Target="/Metadata/thumbnail.png" Id="rel1" Type="http://schemas.openxmlformats.org/package/2006/relationships/metadata/thumbnail"/>
  <Relationship Target="/Attachments/data.bin" Id="rel2" Type="http://example.com/attachment"/>
</Relationships>"#;
            const MODEL_RELS: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Target="/3D/sub.model" Id="rel0" Type="http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel"/>
</Relationships>"#;

            // The sub-model is padded to `size` bytes with a comment.
            let sub_model = MODEL.replace(
                "<resources>",
                &format!("<!--{}--><resources>", " ".repeat(size - MODEL.len() - 7)),
            );
            assert_eq!(sub_model.len(), size);
            let filler = vec![0u8; size];

            let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
            let options = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Deflated);
            let files: [(&str, &[u8]); 7] = [
                ("[Content_Types].xml", CONTENT_TYPES.as_bytes()),
                ("_rels/.rels", ROOT_RELS.as_bytes()),
                ("3D/_rels/3dmodel.model.rels", MODEL_RELS.as_bytes()),
                ("3D/3dmodel.model", MODEL.as_bytes()),
                ("3D/sub.model", sub_model.as_bytes()),
                ("Metadata/thumbnail.png", &filler),
                ("Attachments/data.bin", &filler),
            ];
            for (name, content) in files {
                zip.start_file(name, options).unwrap();
                zip.write_all(content).unwrap();
            }
            zip.finish().unwrap().into_inner()
        }

        /// Reads the sub-model, the thumbnail and the attachment `times` times each.
        fn read_parts(
            package: &ThreemfPackageLazyReader<Cursor<Vec<u8>>>,
            times: usize,
        ) -> Result<(), Error> {
            let sub_model = PathResource::try_from("/3D/sub.model").unwrap();
            let thumbnail = PathResource::try_from("/Metadata/thumbnail.png").unwrap();
            let attachment = PathResource::try_from("/Attachments/data.bin").unwrap();
            for _ in 0..times {
                package.with_model(&sub_model, |model| {
                    assert_eq!(model.resources.object.len(), 1)
                })?;
                package.with_thumbnail(&thumbnail, |image| {
                    assert_eq!(image.data.len() as u64, 2 * MIB)
                })?;
                package.with_unknown_part(&attachment, |bytes| {
                    assert_eq!(bytes.len() as u64, 2 * MIB)
                })?;
            }
            Ok(())
        }

        #[test]
        fn no_cache_reads_count_only_against_the_part_limit() {
            // The package limit fits one 2 MiB part, but not two: with `NoCache` nothing is kept, so
            // every part can be read again and again.
            let limits = ReadLimits::new(3 * MIB, 4 * MIB);
            let package = ThreemfPackageLazyReader::from_reader_with_limits(
                Cursor::new(parts_package(2 * MIB as usize)),
                CachePolicy::NoCache,
                limits,
            )
            .unwrap();
            package.root_model().unwrap();
            read_parts(&package, 3).unwrap();

            // The dropped foreign content of the sub-model is still reported.
            let sub_model = PathResource::try_from("/3D/sub.model").unwrap();
            package.skipped_content(&sub_model).unwrap();
        }

        #[test]
        fn cache_all_keeps_the_parts_it_reads() {
            let package = ThreemfPackageLazyReader::from_reader_with_limits(
                Cursor::new(parts_package(2 * MIB as usize)),
                CachePolicy::CacheAll,
                ReadLimits::new(3 * MIB, 4 * MIB),
            )
            .unwrap();
            assert!(limit_message(read_parts(&package, 1)).contains("passes the package limit of"));

            // With room for all three, they are read once and then come from the cache.
            let package = ThreemfPackageLazyReader::from_reader_with_limits(
                Cursor::new(parts_package(2 * MIB as usize)),
                CachePolicy::CacheAll,
                ReadLimits::new(3 * MIB, 7 * MIB),
            )
            .unwrap();
            read_parts(&package, 3).unwrap();
        }

        #[test]
        fn each_read_stops_past_the_part_limit() {
            let package = ThreemfPackageLazyReader::from_reader_with_limits(
                Cursor::new(package_bytes()),
                CachePolicy::NoCache,
                ReadLimits::new(MIB, 4 * MIB),
            )
            .unwrap();

            // Reads that are not kept do not count against the package limit.
            let model = package.root_model_path().clone();
            for _ in 0..3 {
                package.with_model_xml(&model, |xml| xml.len()).unwrap();
            }

            let bomb = PathResource::try_from("/Attachments/bomb.bin").unwrap();
            assert_eq!(
                limit_message(package.with_unknown_part(&bomb, |bytes| bytes.len())),
                format!("reading Attachments/bomb.bin passes the file limit of {MIB} bytes")
            );
        }
    }
}
