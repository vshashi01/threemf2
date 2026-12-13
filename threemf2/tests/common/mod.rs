//! Helpers shared by the integration tests. Each test crate uses only some of them.
#![allow(dead_code)]

use threemf2::model::builder::{MeshObjectBuilder, MeshObjectError, ModelBuilder, ObjectId};

/// Namespace of the foreign content used in the tests.
pub const ACME_NS: &str = "http://acme.example/3mf/2026";

/// The value of the attribute `acme:name`.
#[cfg(feature = "any")]
pub fn acme<'a>(
    attributes: &'a threemf2::model::domain::any::AnyAttributes,
    name: &str,
) -> Option<&'a str> {
    attributes.get(ACME_NS, name)
}

/// Adds a mesh object with one triangle, set up further by `f`.
pub fn triangle_object(
    builder: &mut ModelBuilder,
    f: impl FnOnce(&mut MeshObjectBuilder) -> Result<(), MeshObjectError>,
) -> ObjectId {
    builder
        .add_mesh_object(|obj| {
            obj.add_vertices(&[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]])
                .add_triangle(&[0, 1, 2]);
            f(obj)
        })
        .expect("mesh object")
}

/// A root model builder with the Production extension required and a triangle object (id 1) in
/// its build, all with UUIDs, as the Toolpath extension needs.
pub fn production_builder() -> ModelBuilder {
    let mut builder = ModelBuilder::new(threemf2::model::builder::Unit::Millimeter, true);
    builder
        .make_production_extension_required()
        .expect("production");
    let object = triangle_object(&mut builder, |obj| {
        obj.uuid("11111111-1111-1111-1111-111111111111");
        Ok(())
    });
    builder
        .add_build(Some("55555555-5555-5555-5555-555555555555".into()))
        .expect("build");
    builder
        .add_build_item_advanced(object, |item| {
            item.uuid("66666666-6666-6666-6666-666666666666");
            Ok(())
        })
        .expect("build item");
    builder
}

/// Reads `xml`, writes it back and reads it again; returns the first read value after
/// checking the round trip.
#[cfg(all(feature = "read", feature = "write"))]
pub fn xml_roundtrip<T>(xml: &str) -> T
where
    T: for<'xml> instant_xml::FromXml<'xml> + instant_xml::ToXml + PartialEq + std::fmt::Debug,
{
    let value = instant_xml::from_str::<T>(xml).expect("read");
    let written = instant_xml::to_string(&value).expect("write");
    let reread = instant_xml::from_str::<T>(&written).expect("read back");
    assert_eq!(
        reread, value,
        "round trip changed the value; written: {written}"
    );
    value
}

/// Writes `model` as the root model of a package.
#[cfg(feature = "package-write")]
pub fn write_package(model: threemf2::model::domain::model::Model) -> Vec<u8> {
    let mut builder = threemf2::package::ThreemfPackageBuilder::new();
    builder.set_root_model(model);
    let mut buf = std::io::Cursor::new(Vec::new());
    builder
        .build()
        .expect("package")
        .write(&mut buf)
        .expect("write package");
    buf.into_inner()
}

/// Writes `model` as the root model of a package and reads the package back.
#[cfg(all(feature = "package-read", feature = "package-write"))]
pub fn package_roundtrip(
    model: threemf2::model::domain::model::Model,
) -> threemf2::package::ThreemfPackage {
    let bytes = write_package(model);
    threemf2::package::ThreemfPackage::from_reader(std::io::Cursor::new(bytes), false)
        .expect("read package")
}
