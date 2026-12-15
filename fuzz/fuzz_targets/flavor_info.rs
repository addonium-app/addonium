//! `.flavor.info` text: never panics; a product, when found, is non-empty and trimmed.
#![no_main]

use addonium_launcher::parse_flavor_info;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let text = String::from_utf8_lossy(data);
    if let Some(product) = parse_flavor_info(&text) {
        assert!(!product.is_empty());
        assert_eq!(product, product.trim());
    }
});
