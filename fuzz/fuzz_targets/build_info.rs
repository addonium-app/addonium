//! `.build.info` text: parsing must never panic, and every row must have a product.
#![no_main]

use addonium_launcher::parse_build_info;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let text = String::from_utf8_lossy(data);
    if let Ok(rows) = parse_build_info(&text) {
        assert!(rows.iter().all(|r| !r.product.is_empty()));
    }
});
