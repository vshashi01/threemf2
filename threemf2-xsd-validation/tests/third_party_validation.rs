//! XSD validation of third-party 3MF files rewritten by threemf2.
//!
//! The file is read and written back, and the rewritten root model is validated. With the `any`
//! feature the foreign content is written back too and validated laxly (`processContents="lax"`).

use std::io::Cursor;
use threemf2::{
    package::ThreemfPackage,
    threemf_namespaces::{CORE_NS, PROD_NS},
};

mod validation_utils;
use validation_utils::validation::{extract_model_xml, validate_or_panic};

const CORE_XSD: &str = include_str!("data/xsd/3mf-core-1.3.0.xsd");
const PRODUCTION_XSD: &str = include_str!("data/xsd/3mf-production-1.2.0.xsd");

const THIRD_PARTY: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../threemf2-tests/tests/data/third-party/"
);

/// Reads the third-party file `name`, writes it back and returns the rewritten root model.
fn rewritten_root_model(name: &str) -> String {
    let bytes = std::fs::read(format!("{THIRD_PARTY}{name}")).unwrap();
    let package = ThreemfPackage::from_reader(Cursor::new(bytes), true).unwrap();
    let mut written = Cursor::new(Vec::new());
    package.write(&mut written).unwrap();
    extract_model_xml(written.get_ref()).unwrap()
}

/// lib3mf toolpath sample: a `<tp:toolpathresource>` (not modelled) with vendor content in
/// `<resources>`, an unknown required extension and Production UUIDs.
#[test]
fn validate_rewritten_lib3mf_toolpath_sample() {
    let xml = rewritten_root_model("lib3mf-toolpath-sample-dummy.3mf");
    assert_eq!(
        xml.contains("http://schemas.microsoft.com/3dmanufacturing/toolpath/2019/05"),
        cfg!(feature = "any")
    );
    validate_or_panic(
        &xml,
        &[
            (CORE_NS, CORE_XSD.as_bytes()),
            (PROD_NS, PRODUCTION_XSD.as_bytes()),
        ],
        "lib3mf toolpath sample",
    );
}
