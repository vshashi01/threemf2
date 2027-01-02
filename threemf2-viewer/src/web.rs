//! The bindings for JavaScript, see `web/main.js` for a page that uses them.
//!
//! [`Loader`](loader::Loader) reads and changes files, and runs in a web worker. [`Viewer`](viewer::Viewer) draws them
//! and runs on the page. What they share goes through the page as typed arrays.

mod loader;
mod viewer;

use wasm_bindgen::prelude::*;

use crate::units::unit_with_name;
use crate::{Error, empty_package, save_package};

/// Returns a 3MF file without objects and with an empty build, for the `Loader`. The unit is `micron`,
/// `millimeter`, `centimeter`, `inch`, `foot` or `meter`.
#[wasm_bindgen(js_name = emptyFile)]
pub fn empty_file(unit: &str) -> Result<Vec<u8>, JsValue> {
    let unit = unit_with_name(unit).ok_or_else(|| js_sys::Error::new("there is no such unit"))?;
    Ok(save_package(&empty_package(unit)?)?)
}

/// Returns the version of this crate.
#[wasm_bindgen]
pub fn version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}

impl From<Error> for JsValue {
    fn from(error: Error) -> Self {
        JsError::new(&error.to_string()).into()
    }
}

#[wasm_bindgen(start)]
fn start() {
    std::panic::set_hook(Box::new(|info| {
        web_sys::console::error_1(&info.to_string().into());
    }));
}

/// Creates a JavaScript object.
fn js_object<const N: usize>(fields: [(&str, JsValue); N]) -> js_sys::Object {
    let result = js_sys::Object::new();
    for (key, value) in fields {
        // This cannot fail for a new object
        let _ = js_sys::Reflect::set(&result, &key.into(), &value);
    }
    result
}
