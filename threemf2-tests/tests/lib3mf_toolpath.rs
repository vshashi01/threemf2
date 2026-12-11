//! A lib3mf toolpath sample: `<resources>` holds a `<tp:toolpathresource>` of the Toolpath
//! extension, which threemf2 does not model, with vendor content (`mycompany:`, `skywriting:`)
//! inside it. The model requires the `mycompany` extension, and the model part's relationships
//! point to five toolpath layer parts and a custom JSON attachment.

#[cfg(test)]
mod tests {
    #[cfg(feature = "any")]
    use instant_xml::FromXml;
    use pretty_assertions::assert_eq;
    use std::io::Cursor;
    use std::path::PathBuf;

    use threemf2::model::PathResource;
    use threemf2::model::domain::{model::Model, object::ObjectKind};
    use threemf2::package::{CachePolicy, ThreemfPackage, ThreemfPackageLazyReader};
    use threemf2::threemf_namespaces::ThreemfNamespace;

    const FILE: &str = "tests/data/third-party/lib3mf-toolpath-sample-dummy.3mf";
    const TOOLPATH_NS: &str = "http://schemas.microsoft.com/3dmanufacturing/toolpath/2019/05";

    fn original() -> Vec<u8> {
        std::fs::read(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(FILE)).unwrap()
    }

    fn read(bytes: &[u8]) -> ThreemfPackage {
        ThreemfPackage::from_reader(Cursor::new(bytes), true).unwrap()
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
        ThreemfPackageLazyReader::from_reader(Cursor::new(bytes), CachePolicy::NoCache)
            .unwrap()
            .with_model_xml(&model_path(), str::to_owned)
            .unwrap()
    }

    /// The paths of the parts that are neither models nor thumbnails, sorted.
    fn unknown_part_paths(package: &ThreemfPackage) -> Vec<&str> {
        let mut paths: Vec<_> = package.unknown_parts.keys().map(|p| p.as_str()).collect();
        paths.sort();
        paths
    }

    fn requires_mycompany(model: &Model) -> bool {
        model.requiredextensions.get().iter().any(|ns| {
            matches!(ns, ThreemfNamespace::Unknown { prefix, uri }
                if &**prefix == "mycompany" && &**uri == "http://mycompany.com/mycustomdata")
        })
    }

    #[test]
    fn reads_the_core_model() {
        let package = read(&original());
        let model = &package.root;

        assert_eq!(model.resources.object.len(), 1);
        match &model.resources.object[0].kind {
            Some(ObjectKind::Mesh(mesh)) => assert_eq!(mesh.triangles.triangle.len(), 12),
            other => panic!("expected a mesh, found {other:?}"),
        }
        assert_eq!(model.build.item.len(), 1);
        assert!(requires_mycompany(model));
    }

    /// The layer parts and the attachment have relationships of unknown types, so they are kept
    /// as unknown parts and written back unchanged.
    #[test]
    fn related_parts_are_kept() {
        let package = read(&original());
        assert_eq!(
            unknown_part_paths(&package),
            [
                "/Toolpath/layer1.xml",
                "/Toolpath/layer2.xml",
                "/Toolpath/layer3.xml",
                "/Toolpath/layer4.xml",
                "/Toolpath/layer5.xml",
                "/mycompanydata/attachment.json",
            ]
        );
        let attachment = PathResource::new("/mycompanydata/attachment.json", true).unwrap();
        assert_eq!(package.unknown_parts[&attachment], br#"{ "test": 1234 }"#);
        // Every file of the archive is a part, so there is no unrelated file to keep.
        #[cfg(feature = "package-any")]
        assert!(package.unknown_unrelated_parts.is_empty());

        let reread = read(&write(&package));
        assert_eq!(reread.unknown_parts, package.unknown_parts);
    }

    /// Without `any` the toolpath resource is reported as skipped and dropped; with it, it is
    /// kept and written back with the vendor content inside it. Either way the core model and
    /// the required `mycompany` extension survive.
    #[test]
    fn toolpath_resource_round_trip() {
        let package = read(&original());
        let written = write(&package);
        let xml = model_xml(&written);
        let reread = read(&written);

        assert_eq!(reread.root, package.root);
        assert!(requires_mycompany(&reread.root));
        assert!(xml.contains(r#"xmlns:mycompany="http://mycompany.com/mycustomdata""#));

        #[cfg(not(feature = "any"))]
        {
            let skipped = &package.skipped_content[&model_path()];
            assert_eq!(skipped.namespaces().collect::<Vec<_>>(), vec![TOOLPATH_NS]);
            assert!(!xml.contains(TOOLPATH_NS));
        }

        #[cfg(feature = "any")]
        {
            assert!(package.skipped_content.is_empty());
            let elements = package.root.resources.any_extensions.elements();
            assert_eq!(elements.len(), 1);
            let resource = &elements[0];
            assert!(resource.is(TOOLPATH_NS, "toolpathresource"));
            assert_eq!(resource.attribute("", "unitfactor"), Some("0.001"));

            // Vendor content nested in the foreign element is kept with it.
            let info = resource
                .child(TOOLPATH_NS, "toolpathdata")
                .and_then(|data| data.child("http://mycompany.com/mycustomdata", "testmetadata"))
                .and_then(|meta| meta.child("http://mycompany.com/mycustomdata", "toolpathinfo"))
                .expect("toolpath info");
            assert_eq!(info.attribute("", "machine_model"), Some("SLM500"));

            let profiles = resource.child(TOOLPATH_NS, "toolpathprofiles").unwrap();
            let profiles: Vec<Profile> = profiles
                .child_elements()
                .map(|profile| profile.decode().unwrap())
                .collect();
            assert_eq!(
                profiles.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(),
                ["contour_profile", "additional_profile", "hatch_profile"]
            );
            assert_eq!(profiles[0].laserpower, 125.0);
            assert_eq!(profiles[0].skywriting_nprev, 170);
            assert_eq!(profiles[0].modifier.len(), 2);
            assert_eq!(profiles[0].modifier[0].kind, "nonlinear");
            assert!(profiles[1].modifier.is_empty());

            assert!(xml.contains(TOOLPATH_NS));
            assert_eq!(
                reread.root.resources.any_extensions,
                package.root.resources.any_extensions
            );
        }
    }

    #[cfg(feature = "any")]
    const SKYWRITING_NS: &str = "http://schemas.scanlab.com/skywriting/2023/01";

    /// A `<tp:toolpathprofile>`, with the `skywriting:` attributes of ScanLab.
    #[cfg(feature = "any")]
    #[derive(Debug, PartialEq, FromXml)]
    #[xml(ns(TOOLPATH_NS, skywriting = SKYWRITING_NS), rename = "toolpathprofile")]
    struct Profile {
        #[xml(attribute)]
        name: String,
        #[xml(attribute)]
        laserpower: f64,
        #[xml(attribute, rename = "nprev", ns(SKYWRITING_NS))]
        skywriting_nprev: u32,
        modifier: Vec<Modifier>,
    }

    #[cfg(feature = "any")]
    #[derive(Debug, PartialEq, FromXml)]
    #[xml(ns(TOOLPATH_NS), rename = "modifier")]
    struct Modifier {
        #[xml(attribute)]
        attribute: String,
        #[xml(attribute, rename = "type")]
        kind: String,
    }
}
