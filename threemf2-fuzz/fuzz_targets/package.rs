//! Reads arbitrary bytes as a package with the eager and the lazy reader: they must fail or
//! succeed, never panic, and never unpack more than the limits allow.
#![no_main]

use std::io::Cursor;

use libfuzzer_sys::fuzz_target;
use threemf2::package::{CachePolicy, ReadLimits, ThreemfPackage, ThreemfPackageLazyReader};

fuzz_target!(|bytes: &[u8]| {
    // Small limits keep each run fast, and a zip bomb must stop at them.
    let limits = ReadLimits::new(1 << 20, 4 << 20);

    let _ = ThreemfPackage::from_reader_with_limits(Cursor::new(bytes), true, limits);

    if let Ok(lazy) = ThreemfPackageLazyReader::from_reader_with_limits(
        Cursor::new(bytes),
        CachePolicy::CacheAll,
        limits,
    ) {
        let _ = lazy.root_model();
    }
});
