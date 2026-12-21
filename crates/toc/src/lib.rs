//! TOC file parsing and addon folder grouping.
//!
//! Part of [Addonium](https://github.com/addonium-app/addonium).
//!
//! Rules that apply here:
//! - TOC files are parsed as data with a strict parser; never executed (hard rule 1).
//! - Malformed input degrades gracefully and never panics; every parser bug gets a fixture in
//!   `fixtures/toc/`.

mod cache;
mod decode;
mod escapes;
mod group;
mod scan;
mod select;
mod toc;

pub use cache::{ScanCache, addons_signature};
pub use decode::{TextEncoding, decode};
pub use escapes::strip_escapes;
pub use group::{FolderInput, Group, group_folders};
pub use scan::{is_source_url, scan_addons};
pub use select::{
    ClientFamily, Compatibility, TocChoice, choose_toc, compatibility, interface_from_version,
    load_allowed,
};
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
                            || ids.wowinterface.is_some()
                            || ids.tukui.is_some(),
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

    /// The app bundle's `CFBundleShortVersionString`, read from the XML `Info.plist` (test-only;
    /// the app itself uses the launcher crate).
    fn app_version(game_dir: &Path) -> Option<String> {
        let app = std::fs::read_dir(game_dir)
            .ok()?
            .filter_map(Result::ok)
            .find(|e| e.file_name().to_string_lossy().ends_with(".app"))?
            .path();
        let plist = std::fs::read_to_string(app.join("Contents/Info.plist")).ok()?;
        let after = plist
            .split("<key>CFBundleShortVersionString</key>")
            .nth(1)?;
        let value = after.split("<string>").nth(1)?.split("</string>").next()?;
        Some(value.trim().to_owned())
    }

    /// Chooses the TOC per folder for each installed game version on a real install.
    #[test]
    #[ignore = "needs a real WoW install (set ADDONIUM_WOW_ROOT)"]
    fn chooses_tocs_on_a_real_install() {
        let Some(root) = std::env::var_os("ADDONIUM_WOW_ROOT") else {
            return;
        };
        for version_dir in std::fs::read_dir(Path::new(&root)).expect("root") {
            let dir = version_dir.expect("entry").path();
            let Some(game_version) = app_version(&dir) else {
                continue;
            };
            let interface = interface_from_version(&game_version);
            let family = interface.and_then(ClientFamily::for_interface);
            let Ok(folders) = std::fs::read_dir(dir.join("Interface/AddOns")) else {
                continue;
            };
            let mut suffixes = std::collections::BTreeMap::<String, usize>::new();
            let mut other_versions = 0;
            let (mut current, mut out_of_date, mut unknown, mut blocked, mut none) =
                (0, 0, 0, 0, 0);
            for folder in folders {
                let folder = folder.expect("entry").path();
                if !folder.is_dir() {
                    continue;
                }
                let name = folder
                    .file_name()
                    .expect("name")
                    .to_string_lossy()
                    .into_owned();
                let files: Vec<String> = std::fs::read_dir(&folder)
                    .expect("folder")
                    .filter_map(Result::ok)
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .collect();
                let Some(choice) = choose_toc(&name, &files, family) else {
                    none += 1;
                    println!("  no loadable TOC: {name}");
                    continue;
                };
                *suffixes
                    .entry(
                        choice
                            .suffix
                            .clone()
                            .unwrap_or_else(|| "(plain)".to_owned()),
                    )
                    .or_default() += 1;
                let toc = parse_toc(&std::fs::read(folder.join(&choice.file)).expect("read"))
                    .expect("parses")
                    .for_family(family);
                match compatibility(&toc, interface) {
                    Compatibility::Current => current += 1,
                    Compatibility::OutOfDate => out_of_date += 1,
                    Compatibility::OtherVersions => other_versions += 1,
                    Compatibility::Unknown => unknown += 1,
                }
                if load_allowed(&toc, family) == Some(false) {
                    blocked += 1;
                    println!(
                        "  AllowLoadGameType excludes this game: {name} ({:?})",
                        toc.allow_load_game_types()
                    );
                }
            }
            println!(
                "{}: version {game_version}, interface {interface:?}, family {family:?}\n  chosen: {suffixes:?}\n  current {current}, out of date {out_of_date}, other versions {other_versions}, unknown {unknown}, blocked {blocked}, no TOC {none}",
                dir.file_name().expect("name").to_string_lossy()
            );
        }
    }

    /// Groups each installed game version's addons on a real install and prints the result.
    #[test]
    #[ignore = "needs a real WoW install (set ADDONIUM_WOW_ROOT)"]
    fn groups_addons_on_a_real_install() {
        let Some(root) = std::env::var_os("ADDONIUM_WOW_ROOT") else {
            return;
        };
        for version_dir in std::fs::read_dir(Path::new(&root)).expect("root") {
            let dir = version_dir.expect("entry").path();
            let Some(game_version) = app_version(&dir) else {
                continue;
            };
            let Ok(scan) = scan_addons(&dir.join("Interface/AddOns"), Some(&game_version)) else {
                continue;
            };
            let folders: usize = scan.addons.iter().map(|a| a.folders.len()).sum();
            println!(
                "{} ({game_version}): {} folders -> {} addons, {} unloadable",
                dir.file_name().expect("name").to_string_lossy(),
                folders + scan.unloadable.len(),
                scan.addons.len(),
                scan.unloadable.len()
            );
            for a in scan
                .addons
                .iter()
                .filter(|a| a.folders.len() > 1 || !a.ambiguous_with.is_empty())
            {
                let rest: Vec<String> = a
                    .folders
                    .iter()
                    .skip(1)
                    .map(|f| format!("{} ({:?})", f.name, f.reason))
                    .collect();
                println!("  {} [{}]: {}", a.title, a.id, rest.join(", "));
                if !a.ambiguous_with.is_empty() {
                    println!("    ambiguous with {:?}", a.ambiguous_with);
                }
            }
        }
    }
}
