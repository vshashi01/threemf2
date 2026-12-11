//! A PrusaSlicer 2.9.7 package with painted supports and seams: the `<triangle>` entries carry
//! `slic3rpe:custom_supports` / `slic3rpe:custom_seam` attributes, the model has `slic3rpe:`
//! metadata names, and `Metadata/` holds files that no relationship points to.

#[cfg(test)]
mod tests {
    use instant_xml::FromXml;
    use pretty_assertions::assert_eq;
    use std::io::Cursor;
    use std::path::PathBuf;

    use threemf2::model::PathResource;
    use threemf2::model::domain::{mesh::Triangles, model::Model, object::ObjectKind};
    use threemf2::package::{CachePolicy, ThreemfPackage, ThreemfPackageLazyReader};
    use threemf2::threemf_namespaces::CORE_NS;

    const FILE: &str = "tests/data/third-party/prusa-pyramid_triangle_painted_extension.3mf";
    const SLIC3RPE_NS: &str = "http://schemas.slic3r.org/3mf/2017/06";

    /// The support and seam painting PrusaSlicer stores on a `<triangle>`.
    #[derive(Debug, Default, Clone, PartialEq, FromXml)]
    #[xml(ns(CORE_NS, slic3rpe = SLIC3RPE_NS), rename = "triangle")]
    struct Painting {
        #[xml(attribute, ns(SLIC3RPE_NS))]
        custom_supports: Option<String>,
        #[xml(attribute, ns(SLIC3RPE_NS))]
        custom_seam: Option<String>,
    }

    impl Painting {
        /// Parses the painting of every `<triangle>` in a raw model document, independently of
        /// the crate's reader.
        fn all_in(xml: &str) -> Vec<Self> {
            xml.split("<triangle ")
                .skip(1)
                .map(|rest| {
                    let attributes = &rest[..rest.find("/>").unwrap()];
                    instant_xml::from_str(&format!(
                        r#"<triangle xmlns="{CORE_NS}" xmlns:slic3rpe="{SLIC3RPE_NS}" {attributes}/>"#
                    ))
                    .unwrap()
                })
                .collect()
        }

        /// The painting the crate kept for each triangle of the model's mesh, decoded from the
        /// foreign attributes of each `<triangle>` entry.
        #[cfg(feature = "any")]
        fn all_kept(model: &Model) -> Vec<Self> {
            let triangles = triangles(model);
            (0..triangles.triangle.len())
                .map(|index| match triangles.triangle_any_extensions.get(index) {
                    Some(attributes) => attributes.decode(CORE_NS, "triangle").unwrap(),
                    None => Self::default(),
                })
                .collect()
        }
    }

    fn original() -> Vec<u8> {
        std::fs::read(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(FILE)).unwrap()
    }

    fn read(bytes: &[u8]) -> ThreemfPackage {
        ThreemfPackage::from_reader(Cursor::new(bytes), true).unwrap()
    }

    fn lazy(bytes: &[u8]) -> ThreemfPackageLazyReader<Cursor<&[u8]>> {
        ThreemfPackageLazyReader::from_reader(Cursor::new(bytes), CachePolicy::NoCache).unwrap()
    }

    fn write(package: &ThreemfPackage) -> Vec<u8> {
        let mut written = Cursor::new(Vec::new());
        package.write(&mut written).unwrap();
        written.into_inner()
    }

    fn model_path() -> PathResource {
        PathResource::new("/3D/3dmodel.model", true).unwrap()
    }

    fn model_xml(bytes: &[u8]) -> String {
        lazy(bytes)
            .with_model_xml(&model_path(), str::to_owned)
            .unwrap()
    }

    fn triangles(model: &Model) -> &Triangles {
        match &model.resources.object[0].kind {
            Some(ObjectKind::Mesh(mesh)) => &mesh.triangles,
            other => panic!("expected a mesh, found {other:?}"),
        }
    }

    /// The `(value, namespace)` of the model metadata entry `name`.
    fn metadata<'a>(model: &'a Model, name: &str) -> (Option<&'a str>, Option<&'a str>) {
        let entry = model.metadata.iter().find(|m| m.name.as_ref() == name);
        let entry = entry.unwrap_or_else(|| panic!("no metadata {name}"));
        (entry.value.as_deref(), entry.namespace.as_deref())
    }

    #[test]
    fn reads_the_core_model() {
        let package = read(&original());
        let model = &package.root;

        assert_eq!(model.resources.object.len(), 1);
        assert_eq!(triangles(model).triangle.len(), 4);
        assert_eq!(model.build.item.len(), 1);
        assert_eq!(package.thumbnails.len(), 1);
        // Vendor names resolve their prefix; the names of the core specification have none.
        assert_eq!(
            metadata(model, "slic3rpe:Version3mf"),
            (Some("1"), Some(SLIC3RPE_NS))
        );
        assert_eq!(
            metadata(model, "Application"),
            (Some("PrusaSlicer-2.9.7"), None)
        );
    }

    /// The `Metadata/*.config` and wipe tower files have no relationship, so they are not
    /// package parts: they are kept as unrelated files with `package-any`, and dropped without it.
    #[test]
    fn files_without_a_relationship() {
        let bytes = original();
        let package = read(&bytes);
        assert!(package.unknown_parts.is_empty());
        assert_eq!(lazy(&bytes).unknown_part_paths().count(), 0);

        #[cfg(not(feature = "package-any"))]
        assert!(package.unknown_unrelated_parts.is_empty());

        #[cfg(feature = "package-any")]
        {
            let mut paths: Vec<_> = package
                .unknown_unrelated_parts
                .keys()
                .map(|p| p.as_str())
                .collect();
            paths.sort();
            assert_eq!(
                paths,
                [
                    "/Metadata/Prusa_Slicer_wipe_tower_information.xml",
                    "/Metadata/Slic3r_PE.config",
                    "/Metadata/Slic3r_PE_model.config",
                ]
            );
            let config = PathResource::new("/Metadata/Slic3r_PE.config", true).unwrap();
            assert!(
                package.unknown_unrelated_parts[&config].starts_with(b"; generated by PrusaSlicer")
            );
            assert_eq!(lazy(&bytes).unknown_unrelated_part_paths().count(), 3);

            let reread = read(&write(&package));
            assert_eq!(
                reread.unknown_unrelated_parts,
                package.unknown_unrelated_parts
            );
        }
    }

    /// Without `any` the painting is reported as skipped and dropped; with it, it is kept and
    /// written back. Either way `xmlns:slic3rpe` is declared once, on `<model>`, as the metadata
    /// names require (3MF core 3.4.1), and the triangles reuse it.
    #[test]
    fn painting_round_trip() {
        let bytes = original();
        let painting = Painting::all_in(&model_xml(&bytes));
        assert_eq!(painting.len(), 4);
        assert_eq!(painting[1], Painting::default());

        let package = read(&bytes);
        let written = write(&package);
        let xml = model_xml(&written);

        let model_start = &xml[xml.find("<model").unwrap()..];
        let model_start = &model_start[..model_start.find('>').unwrap()];
        assert!(model_start.contains(&format!(r#"xmlns:slic3rpe="{SLIC3RPE_NS}""#)));
        assert_eq!(xml.matches(SLIC3RPE_NS).count(), 1);
        let reread = read(&written);
        assert_eq!(
            metadata(&reread.root, "slic3rpe:Version3mf").1,
            Some(SLIC3RPE_NS)
        );

        #[cfg(not(feature = "any"))]
        {
            let skipped = &package.skipped_content[&model_path()];
            assert_eq!(skipped.namespaces().collect::<Vec<_>>(), vec![SLIC3RPE_NS]);
            let lazy_skipped = lazy(&bytes).skipped_content(&model_path()).unwrap();
            assert_eq!(&lazy_skipped, skipped);
            assert_eq!(Painting::all_in(&xml), vec![Painting::default(); 4]);
        }

        #[cfg(feature = "any")]
        {
            assert!(package.skipped_content.is_empty());
            assert_eq!(Painting::all_kept(&package.root), painting);
            assert_eq!(Painting::all_in(&xml), painting);
            assert_eq!(Painting::all_kept(&reread.root), painting);
        }
    }
}
