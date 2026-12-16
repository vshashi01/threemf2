//! Reads arbitrary text as a model with instant-xml: it must fail or succeed, never panic.
#![no_main]

use libfuzzer_sys::fuzz_target;
use threemf2::model::domain::model::Model;

fuzz_target!(|text: &str| {
    let _ = instant_xml::from_str::<Model>(text);
});
