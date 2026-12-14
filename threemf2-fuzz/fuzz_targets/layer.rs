//! Reads arbitrary text as a toolpath layer. `Layer::from_xml` must give the same result as
//! instant-xml alone (it uses the byte scanner with `experimental-fast-read`), and never panic.
#![no_main]

use libfuzzer_sys::fuzz_target;
use threemf2::model::domain::toolpath_layer::Layer;

fuzz_target!(|text: &str| {
    let expected = instant_xml::from_str::<Layer>(text).ok();
    let read = Layer::from_xml(text).ok().map(|(layer, _)| layer);
    assert_eq!(read, expected);
});
