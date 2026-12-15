//! TOC file parsing and addon folder grouping.
//!
//! Part of [Addonium](https://github.com/addonium-app/addonium).
//!
//! Rules that apply here:
//! - TOC files are parsed as data with a strict parser; never executed (hard rule 1).
//! - Malformed input degrades gracefully and never panics; every parser bug gets a fixture in
//!   `fixtures/toc/`.

mod decode;
mod escapes;
mod toc;

pub use decode::{TextEncoding, decode};
pub use escapes::strip_escapes;
pub use toc::{MAX_TOC_BYTES, SourceIds, Toc, TocError, parse_toc};

#[cfg(test)]
mod real_install {
    use super::*;
    use std::path::Path;

    /// Parses every TOC on a real install (read-only) when `ADDONIUM_WOW_ROOT` is set:
    /// `ADDONIUM_WOW_ROOT="/Applications/World of Warcraft" cargo test -p addonium-toc -- --ignored --nocapture`
    #[test]
    #[ignore = "needs a real WoW install (set ADDONIUM_WOW_ROOT)"]
    fn parses_every_toc_on_a_real_install() {
        let Some(root) = std::env::var_os("ADDONIUM_WOW_ROOT") else {
            return;
        };
        let started = std::time::Instant::now();
        let mut bytes = 0_usize;
        let (mut total, mut no_title, mut no_interface, mut bad_interface, mut non_utf8) =
            (0, 0, 0, 0, 0);
        let mut with_ids = 0;
        for version in std::fs::read_dir(Path::new(&root)).expect("root") {
            let addons = version.expect("entry").path().join("Interface/AddOns");
            let Ok(folders) = std::fs::read_dir(&addons) else {
                continue;
            };
            for folder in folders {
                let folder = folder.expect("entry").path();
                let Ok(files) = std::fs::read_dir(&folder) else {
                    continue;
                };
                for file in files {
                    let path = file.expect("entry").path();
                    if !path
                        .extension()
                        .is_some_and(|e| e.eq_ignore_ascii_case("toc"))
                    {
                        continue;
                    }
                    let data = std::fs::read(&path).expect("read");
                    bytes += data.len();
                    let toc = parse_toc(&data).expect("parses");
                    total += 1;
                    no_title += usize::from(toc.title(None).is_none());
                    no_interface += usize::from(toc.interfaces().is_empty());
                    if !toc.invalid_interfaces().is_empty() {
                        bad_interface += 1;
                        println!(
                            "invalid interface in {}: {:?}",
                            path.display(),
                            toc.invalid_interfaces()
                        );
                    }
                    non_utf8 += usize::from(!matches!(
                        toc.encoding,
                        TextEncoding::Utf8 | TextEncoding::Utf8Bom
                    ));
                    let ids = toc.source_ids();
                    with_ids += usize::from(
                        ids.curseforge.is_some()
                            || ids.wago.is_some()
                            || ids.wowinterface.is_some(),
                    );
                }
            }
        }
        println!(
            "{} MB of TOCs parsed in {:?}",
            bytes / 1_000_000,
            started.elapsed()
        );
        println!(
            "TOCs: {total}, without title: {no_title}, without interface: {no_interface}, \
             with invalid interface entries: {bad_interface}, not UTF-8: {non_utf8}, with a source ID: {with_ids}"
        );
        assert!(total > 0);
    }
}
