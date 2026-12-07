//! A PrusaSlicer 2.9.7 package with painted supports and seams: the `<triangle>` entries carry
//! `slic3rpe:custom_supports` / `slic3rpe:custom_seam` attributes, and `Metadata/` holds files
//! that no relationship points to.

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;
    use std::fs::File;
    use std::io::Cursor;
    use std::path::PathBuf;

    use threemf2::model::PathResource;
    use threemf2::model::domain::{mesh::Triangles, model::Model, object::ObjectKind};
    use threemf2::package::{CachePolicy, ThreemfPackage, ThreemfPackageLazyReader};

    const FILE: &str = "tests/data/third-party/prusa-pyramid_triangle_painted_extension.3mf";
    const MODEL_PATH: &str = "/3D/3dmodel.model";
    const SLIC3RPE_NS: &str = "http://schemas.slic3r.org/3mf/2017/06";

    fn open() -> File {
        File::open(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(FILE)).unwrap()
    }

    fn model_path() -> PathResource {
        PathResource::new(MODEL_PATH, true).unwrap()
    }

    fn triangles(model: &Model) -> &Triangles {
        match &model.resources.object[0].kind {
            Some(ObjectKind::Mesh(mesh)) => &mesh.triangles,
            other => panic!("expected a mesh, found {other:?}"),
        }
    }

    /// The raw model XML of the package in `bytes`.
    fn model_xml(bytes: impl std::io::Read + std::io::Seek) -> String {
        let reader = ThreemfPackageLazyReader::from_reader(bytes, CachePolicy::NoCache).unwrap();
        reader.with_model_xml(&model_path(), str::to_owned).unwrap()
    }

    /// The `slic3rpe:custom_supports` and `slic3rpe:custom_seam` values of each `<triangle>` in
    /// the raw XML, read with plain string search so that the test does not depend on the reader.
    fn raw_painting(xml: &str) -> Vec<(Option<String>, Option<String>)> {
        fn value(tag: &str, name: &str) -> Option<String> {
            let start = tag.find(&format!(" {name}=\""))? + name.len() + 3;
            let end = start + tag[start..].find('"')?;
            Some(tag[start..end].to_owned())
        }
        xml.split("<triangle ")
            .skip(1)
            .map(|rest| {
                let tag = &rest[..rest.find("/>").unwrap()];
                (
                    value(tag, "slic3rpe:custom_supports"),
                    value(tag, "slic3rpe:custom_seam"),
                )
            })
            .collect()
    }

    /// The model reads the same with and without `any`, apart from the foreign attributes.
    #[test]
    fn reads_the_core_model() {
        let package = ThreemfPackage::from_reader(open(), true).unwrap();
        let model = &package.root;

        assert_eq!(model.resources.object.len(), 1);
        assert_eq!(triangles(model).triangle.len(), 4);
        assert_eq!(model.build.item.len(), 1);

        let metadata = |name: &str| {
            model
                .metadata
                .iter()
                .find(|m| m.name.as_ref() == name)
                .and_then(|m| m.value.as_ref())
                .map(|v| v.as_ref().to_owned())
        };
        assert_eq!(metadata("slic3rpe:Version3mf").as_deref(), Some("1"));
        assert_eq!(
            metadata("Application").as_deref(),
            Some("PrusaSlicer-2.9.7")
        );

        // Vendor names resolve their prefix; the names of the core specification have none.
        let namespace = |name: &str| {
            model
                .metadata
                .iter()
                .find(|m| m.name.as_ref() == name)
                .and_then(|m| m.namespace.as_deref())
        };
        assert_eq!(namespace("slic3rpe:Version3mf"), Some(SLIC3RPE_NS));
        assert_eq!(namespace("Application"), None);

        assert_eq!(package.thumbnails.len(), 1);
    }

    /// The `Metadata/*.config` and wipe tower files have no relationship, so they are not OPC
    /// parts and are not kept: a known limitation.
    #[test]
    fn files_without_a_relationship_are_not_kept() {
        let package = ThreemfPackage::from_reader(open(), true).unwrap();
        assert!(package.unknown_parts.is_empty());

        let reader = ThreemfPackageLazyReader::from_reader(open(), CachePolicy::NoCache).unwrap();
        assert_eq!(reader.unknown_part_paths().count(), 0);
    }

    #[cfg(not(feature = "any"))]
    #[test]
    fn without_any_the_painting_is_reported_as_skipped() {
        let package = ThreemfPackage::from_reader(open(), true).unwrap();

        let skipped = &package.skipped_content[&model_path()];
        assert_eq!(skipped.namespaces().collect::<Vec<_>>(), vec![SLIC3RPE_NS]);

        let reader = ThreemfPackageLazyReader::from_reader(open(), CachePolicy::NoCache).unwrap();
        assert!(
            reader
                .skipped_content(&model_path())
                .unwrap()
                .contains(SLIC3RPE_NS)
        );

        // Writing drops the attributes; the namespace stays declared for the metadata names.
        let mut written = Cursor::new(Vec::new());
        package.write(&mut written).unwrap();
        let xml = model_xml(written);
        assert_declared_once_on_model(&xml);
        assert!(!xml.contains("slic3rpe:custom_"));
    }

    /// The metadata names `slic3rpe:Version3mf`, ... need `xmlns:slic3rpe` on `<model>` (3MF core
    /// 3.4.1); the namespace is declared there only, and is read back for the names.
    fn assert_declared_once_on_model(xml: &str) {
        let model_start = &xml[xml.find("<model").unwrap()..];
        let model_start = &model_start[..model_start.find('>').unwrap()];
        assert!(
            model_start.contains(&format!("xmlns:slic3rpe=\"{SLIC3RPE_NS}\"")),
            "{model_start}"
        );
        assert_eq!(xml.matches(&format!("=\"{SLIC3RPE_NS}\"")).count(), 1);

        let model = instant_xml::from_str::<Model>(xml).unwrap();
        let version = model
            .metadata
            .iter()
            .find(|m| m.name.as_ref() == "slic3rpe:Version3mf")
            .unwrap();
        assert_eq!(version.namespace.as_deref(), Some(SLIC3RPE_NS));
    }

    #[cfg(feature = "any")]
    #[test]
    fn with_any_the_painting_is_kept_and_written_back() {
        let original = raw_painting(&model_xml(open()));
        assert_eq!(original.len(), 4);
        assert!(original[0].0.is_some() && original[0].1.is_some());
        assert_eq!(original[1], (None, None));
        assert!(original[2].0.is_none() && original[2].1.is_some());
        assert!(original[3].0.is_some() && original[3].1.is_some());

        let package = ThreemfPackage::from_reader(open(), true).unwrap();
        assert!(package.skipped_content.is_empty());

        let kept = |model: &Model| {
            let table = &triangles(model).triangle_any_extensions;
            (0..4)
                .map(|index| {
                    let get = |name| {
                        table
                            .get(index)
                            .and_then(|attributes| attributes.get(SLIC3RPE_NS, name))
                            .map(str::to_owned)
                    };
                    (get("custom_supports"), get("custom_seam"))
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(kept(&package.root), original);
        assert_eq!(triangles(&package.root).triangle_any_extensions.len(), 3);

        let mut written = Cursor::new(Vec::new());
        package.write(&mut written).unwrap();

        let xml = model_xml(Cursor::new(written.get_ref().clone()));
        assert_eq!(raw_painting(&xml), original);
        // The triangles reuse the prefix that `<model>` declares for the metadata names.
        assert_declared_once_on_model(&xml);
        assert!(xml.contains("<triangles><triangle "));

        written.set_position(0);
        let reread = ThreemfPackage::from_reader(written, true).unwrap();
        assert!(reread.skipped_content.is_empty());
        assert_eq!(kept(&reread.root), original);
    }
}
