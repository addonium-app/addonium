//! Any bytes as a TOC file: parsing and every accessor must never panic.
#![no_main]

use addonium_toc::{parse_toc, strip_escapes};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Ok(toc) = parse_toc(data) else { return };
    let _ = (toc.title(None), toc.title(Some("deDE")), toc.notes(None), toc.notes(Some("frFR")));
    let _ = (toc.version(), toc.author(), toc.interfaces(), toc.invalid_interfaces());
    let _ = (toc.dependencies(), toc.optional_dependencies());
    let _ = (toc.saved_variables(), toc.saved_variables_per_character());
    let _ = (toc.source_ids(), toc.part_of(), toc.allow_load_game_types(), toc.load_on_demand());
    for (key, value) in toc.fields() {
        let _ = (toc.get(key), strip_escapes(value));
    }
});
