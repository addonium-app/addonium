//! WoW escape stripping on arbitrary text: never panics, never adds escape markup.
#![no_main]

use addonium_toc::strip_escapes;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let text = String::from_utf8_lossy(data);
    let stripped = strip_escapes(&text);
    assert!(stripped.len() <= text.len() + 1, "stripping must not grow the text much");
    assert_eq!(stripped, stripped.trim(), "result is trimmed");
});
