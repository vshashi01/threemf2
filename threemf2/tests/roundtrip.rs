#[cfg(all(feature = "package-read", feature = "package-write"))]
#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use threemf2::{
        model::{
            OptionalResourceId,
            domain::{
                build::{Build, Item},
                mesh::{Mesh, Triangle, Triangles, Vertex, Vertices},
                model::{Model, ThreemfExtensions, Unit},
                object::{Object, ObjectKind, ObjectType},
                resources::Resources,
                types::OptionalResourceIndex,
            },
        },
        package::{ThreemfPackage, ThreemfPackageBuilder},
    };

    use std::io::Cursor;

    #[test]
    fn roundtrip_threemfpackage_test() {
        let vertices = Vertices {
            vertex: vec![
                Vertex::new(0.0, 0.0, 0.0),
                Vertex::new(0.0, 2.0, 0.0),
                Vertex::new(0.0, 1.0, 1.0),
            ],
            any_extensions: Default::default(),
            vertex_any_extensions: Default::default(),
        };

        let triangles = Triangles {
            triangle: vec![Triangle {
                v1: 0,
                v2: 1,
                v3: 2,
                p1: OptionalResourceIndex::none(),
                p2: OptionalResourceIndex::none(),
                p3: OptionalResourceIndex::none(),
                pid: OptionalResourceId::none(),
            }],
            any_extensions: Default::default(),
            triangle_any_extensions: Default::default(),
        };

        let mesh = Mesh {
            triangles,
            vertices,
            trianglesets: None,
            beamlattice: None,
            any_extensions: Default::default(),
        };

        let model = Model {
            lang: None,
            unit: Some(Unit::Millimeter),
            requiredextensions: ThreemfExtensions::default(),
            recommendedextensions: ThreemfExtensions::default(),
            metadata: vec![],
            resources: Resources {
                object: vec![Object {
                    id: 1,
                    objecttype: Some(ObjectType::Model),
                    thumbnail: None,
                    partnumber: None,
                    name: Some("Mesh".into()),
                    pid: OptionalResourceId::none(),
                    pindex: OptionalResourceIndex::none(),
                    uuid: None,
                    kind: Some(ObjectKind::Mesh(mesh.clone())),
                    slicestackid: OptionalResourceId::none(),
                    slicepath: None,
                    meshresolution: None,
                    any_extensions: Default::default(),
                    metadatagroup: Default::default(),
                }],
                basematerials: vec![],
                slicestack: vec![],
                colorgroup: Vec::new(),
                texture2dgroup: Vec::new(),
                compositematerials: Vec::new(),
                multiproperties: Vec::new(),
                texture2d: Vec::new(),
                displacement2d: Vec::new(),
                normvectorgroup: Vec::new(),
                disp2dgroup: Vec::new(),
                any_extensions: Default::default(),
            },
            build: Build {
                uuid: None,
                item: vec![Item {
                    objectid: 1,
                    transform: None,
                    partnumber: None,
                    path: None,
                    uuid: None,
                    ..Default::default()
                }],
                any_extensions: Default::default(),
            },
            any_extensions: Default::default(),
        };

        let mut builder = ThreemfPackageBuilder::new();
        builder.set_root_model(model);
        let write_package = builder.build().expect("Error building package");

        let mut buf = Cursor::new(Vec::new());
        write_package
            .write(&mut buf)
            .expect("Error writing package");
        #[cfg(feature = "package-read")]
        {
            let package =
                ThreemfPackage::from_reader(&mut buf, false).expect("Error reading package");
            assert_eq!(package, write_package);

            let ns = package.get_namespaces_on_model(None).unwrap();
            assert_eq!(ns.len(), 1);
        }
        #[cfg(feature = "package-lazy-read")]
        {
            use threemf2::package::{CachePolicy, ThreemfPackageLazyReader};

            buf.set_position(0); // Reset cursor position
            let lazy_package =
                ThreemfPackageLazyReader::from_reader(&mut buf, CachePolicy::NoCache)
                    .expect("Error reading package with lazy reader");

            // Verify basic structure
            assert_eq!(lazy_package.relationships().len(), 1);
            assert!(
                lazy_package
                    .root_model_path()
                    .as_str()
                    .contains("3Dmodel.model")
            );

            // Verify root model content
            let root_model = lazy_package.root_model().unwrap();
            assert_eq!(root_model.resources.object.len(), 1);
            assert_eq!(root_model.build.item.len(), 1);
            assert_eq!(root_model.used_namespaces().len(), 1);

            let obj = &root_model.resources.object[0];
            assert_eq!(obj.id, 1);
            assert_eq!(obj.name.as_deref(), Some("Mesh"));
            assert!(obj.get_mesh().is_some());
        }
    }

    #[test]
    fn text_with_xml_special_characters_roundtrips() {
        use threemf2::model::builder::ModelBuilder;

        const TEXT: &str = r#"a & b < c > d "e" 'f'"#;

        let mut builder = ModelBuilder::new(Unit::Millimeter, true);
        builder.add_metadata(TEXT, Some(TEXT));
        builder.add_base_materials(|materials| {
            materials.add_base(TEXT, "#FF0000");
        });
        let object = builder
            .add_mesh_object(|obj| {
                obj.name(TEXT)
                    .part_number(TEXT)
                    // Not a UUID, so it is kept as free text.
                    .uuid(TEXT)
                    .thumbnail("/Metadata/a&b's.png")
                    .unwrap();
                obj.add_metadata(TEXT, Some(TEXT));
                obj.add_vertices(&[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]])
                    .add_triangle(&[0, 1, 2]);
                obj.add_triangle_sets(|sets| {
                    sets.add_set(TEXT, TEXT, &[0], &[]);
                });
                Ok(())
            })
            .unwrap();
        builder.add_build(None).unwrap();
        builder
            .add_build_item_advanced(object, |item| {
                item.partnumber(TEXT);
                Ok(())
            })
            .unwrap();
        let model = builder.build().unwrap();

        // Every special character is written escaped.
        let xml = instant_xml::to_string(&model).expect("write model");
        assert!(!xml.contains(TEXT), "{xml}");
        assert!(
            xml.contains("a &amp; b &lt; c &gt; d &quot;e&quot; &apos;f&apos;"),
            "{xml}"
        );

        let mut package_builder = ThreemfPackageBuilder::new();
        package_builder.set_root_model(model.clone());
        let package = package_builder.build().expect("package");
        let mut buf = Cursor::new(Vec::new());
        package.write(&mut buf).expect("write package");
        buf.set_position(0);

        let read = ThreemfPackage::from_reader(&mut buf, false).expect("read package");
        assert_eq!(read.root, model);
    }

    #[test]
    fn listed_extensions_are_declared() {
        use threemf2::model::builder::ModelBuilder;

        // Base materials are core elements, but the builder lists the material extension as
        // required, so its prefix must be declared.
        let mut builder = ModelBuilder::new(Unit::Millimeter, true);
        builder.add_base_materials(|materials| {
            materials.add_base("Red", "#FF0000");
        });
        builder.add_build(None).unwrap();
        let model = builder.build().unwrap();
        assert!(
            model
                .requiredextensions
                .get()
                .contains(&threemf2::threemf_namespaces::ThreemfNamespace::Material)
        );

        let xml = instant_xml::to_string(&model).expect("write model");
        assert!(xml.contains(r#"requiredextensions="m""#), "{xml}");
        assert!(
            xml.contains(
                r#"xmlns:m="http://schemas.microsoft.com/3dmanufacturing/material/2015/02""#
            ),
            "{xml}"
        );

        let mut package_builder = ThreemfPackageBuilder::new();
        package_builder.set_root_model(model.clone());
        let package = package_builder.build().expect("package");
        let mut buf = Cursor::new(Vec::new());
        package.write(&mut buf).expect("write package");
        buf.set_position(0);

        let read = ThreemfPackage::from_reader(&mut buf, false).expect("read package");
        assert_eq!(read.root.requiredextensions, model.requiredextensions);
    }

    #[test]
    fn beam_lattice_balls_prefix_is_declared_on_model() {
        use threemf2::model::builder::{BallMode, ModelBuilder};

        let mut builder = ModelBuilder::new(Unit::Millimeter, true);
        let id = builder
            .add_mesh_object(|obj| {
                obj.add_vertices(&[[0.0, 0.0, 0.0], [10.0, 0.0, 0.0]]);
                obj.add_beam_lattice(|bl| {
                    bl.minlength(0.001)
                        .radius(1.0)
                        .ballmode(BallMode::Mixed)
                        .ballradius(0.5);
                    bl.add_beam(0, 1).add_ball(0);
                });
                Ok(())
            })
            .unwrap();
        builder.add_build(None).unwrap();
        builder.add_build_item(id).unwrap();
        let model = builder.build().unwrap();

        let xml = instant_xml::to_string(&model).expect("write model");
        let b2 =
            r#"xmlns:b2="http://schemas.microsoft.com/3dmanufacturing/beamlattice/balls/2020/07""#;
        let model_start = &xml[..xml.find('>').unwrap()];
        assert!(model_start.contains(b2), "{xml}");
        assert_eq!(xml.matches("xmlns:b2=").count(), 1, "{xml}");

        let read: Model = instant_xml::from_str(&xml).expect("read model");
        assert_eq!(read, model);
    }
}
