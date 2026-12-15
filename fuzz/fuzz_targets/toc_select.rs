//! Game version strings and folder/file names from arbitrary bytes: version parsing, family
//! lookup and TOC choice must never panic, and a choice must be one of the given files.
#![no_main]

use addonium_toc::{ClientFamily, choose_toc, compatibility, interface_from_version, load_allowed, parse_toc};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let text = String::from_utf8_lossy(data);
    let mut parts = text.split('\n');
    let version = parts.next().unwrap_or_default();
    let folder = parts.next().unwrap_or_default();
    let files: Vec<String> = parts.map(str::to_owned).collect();

    let interface = interface_from_version(version);
    let family = interface.and_then(ClientFamily::for_interface);
    if let Some(choice) = choose_toc(folder, &files, family) {
        assert!(files.contains(&choice.file), "chose a file that wasn't offered");
    }
    if let Ok(toc) = parse_toc(data) {
        let _ = (compatibility(&toc, interface), load_allowed(&toc, family));
    }
});
