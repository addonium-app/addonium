//! Fingerprinting and the matching pipeline (TOC IDs, fingerprints, name search).
//!
//! Part of [Addonium](https://github.com/addonium-app/addonium).

mod confirmed;
pub mod find;
mod fingerprint;
mod groups;
mod hashing;
pub mod import;
mod pipeline;
mod review;
pub mod update;
pub mod updates;

pub use fingerprint::{
    FolderHashes, HASH_RULES, combine, file_hash, fingerprint_files, folder_fingerprint,
    folder_hashes, folder_signature, murmur2, wago_hash,
};
pub use groups::{ReleaseGroup, release_groups};
pub use hashing::{
    CheckAddon, HashCache, Hasher, changed_since_install, prepare_check, unchanged_since_install,
};
pub use pipeline::{
    AddonInput, AddonMatch, Candidate, Clients, Evidence, FolderInput, LocalState, MatchReport,
    decide, gather, match_addons, match_addons_progressively,
};
pub use review::{
    CheckRun, CheckScope, SourceChoice, attach_updates, check, current_reviews, review, reviews,
    usable_sources,
};

#[cfg(test)]
mod live {
    use std::collections::BTreeMap;
    use std::path::PathBuf;

    use addonium_sources::Secret;
    use addonium_sources::curseforge::{Curseforge, FolderFingerprint};

    /// Fingerprints every folder of every game version in a real install and asks CurseForge for
    /// exact matches. Opt-in (#89):
    /// `ADDONIUM_WOW_ROOT="/Applications/World of Warcraft" \
    ///  ADDONIUM_CF_KEY="$(op read 'op://Addonium/Addonium CF API key/password')" \
    ///  cargo test -p addonium-matching -- --ignored --nocapture`
    #[tokio::test]
    #[ignore = "needs a real install and a CurseForge key"]
    async fn curseforge_exact_matches_for_installed_folders() {
        let (Ok(root), Ok(key)) = (
            std::env::var("ADDONIUM_WOW_ROOT"),
            std::env::var("ADDONIUM_CF_KEY"),
        ) else {
            return;
        };
        let mut by_fp: BTreeMap<u32, Vec<String>> = BTreeMap::new();
        for version in std::fs::read_dir(&root).expect("root").flatten() {
            let addons: PathBuf = version.path().join("Interface/AddOns");
            let Ok(entries) = std::fs::read_dir(&addons) else {
                continue;
            };
            for entry in entries.flatten().filter(|e| e.path().is_dir()) {
                let label = format!(
                    "{}/{}",
                    version.file_name().to_string_lossy(),
                    entry.file_name().to_string_lossy()
                );
                if let Ok(Some(fp)) = crate::folder_fingerprint(&entry.path()) {
                    by_fp.entry(fp).or_default().push(label);
                }
            }
        }
        let cf = Curseforge::new(Secret::new(key)).expect("client");
        let folders: Vec<FolderFingerprint> = by_fp
            .iter()
            .flat_map(|(fp, labels)| {
                labels.iter().map(|label| FolderFingerprint {
                    folder: label.rsplit('/').next().unwrap_or_default().to_owned(),
                    fingerprint: *fp,
                })
            })
            .collect();
        // The client only accepts a WoW file with a module of the folder's name and fingerprint.
        let hits = cf
            .match_fingerprints(&folders)
            .await
            .expect("fingerprint lookup");
        let mut matched = 0;
        for (fp, labels) in &by_fp {
            for label in labels {
                let name = label.rsplit('/').next().unwrap_or_default();
                let hit = hits
                    .iter()
                    .find(|h| h.fingerprint == *fp && h.folder == name);
                matched += usize::from(hit.is_some());
                let note = hit
                    .map(|h| format!("project {}, file {}", h.project_id, h.release.version))
                    .unwrap_or_default();
                println!(
                    "{} {label:<48} {fp:>10} {note}",
                    if hit.is_some() { "MATCH" } else { "  -  " }
                );
            }
        }
        let total: usize = by_fp.values().map(Vec::len).sum();
        println!("{matched}/{total} folders recognised by CurseForge");
    }
}

#[cfg(test)]
mod live_pipeline {
    use std::path::Path;

    use addonium_core::{Confidence, DEFAULT_SOURCE_ORDER};
    use addonium_sources::Secret;
    use addonium_sources::curseforge::Curseforge;
    use addonium_sources::wago::Wago;
    use addonium_sources::wowinterface::Wowinterface;
    use addonium_toc::{ClientFamily, scan_addons};

    use crate::{AddonInput, Clients, LocalState, match_addons};

    /// The whole pipeline against a real install, CurseForge and WoWInterface. Opt-in:
    /// `ADDONIUM_WOW_ROOT="/Applications/World of Warcraft" \
    ///  ADDONIUM_CF_KEY="$(op read 'op://Addonium/Addonium CF API key/password')" \
    ///  cargo test -p addonium-matching live_matching -- --ignored --nocapture`
    #[tokio::test]
    #[ignore = "needs a real install and a CurseForge key"]
    async fn live_matching() {
        let (Ok(root), Ok(key)) = (
            std::env::var("ADDONIUM_WOW_ROOT"),
            std::env::var("ADDONIUM_CF_KEY"),
        ) else {
            return;
        };
        let clients = Clients {
            github: None,
            tukui: None,
            curseforge: Some(Curseforge::new(Secret::new(key)).expect("cf")),
            wowinterface: Some(Wowinterface::new().expect("wowi")),
            // Optional: ADDONIUM_WAGO_KEY="$(op read 'op://Addonium/Addonium Wago API key/password')"
            wago: std::env::var("ADDONIUM_WAGO_KEY")
                .ok()
                .map(|k| Wago::new(&Secret::new(k)).expect("wago")),
            gitlab: None,
        };
        // Scan with each client's version, as the app does: it decides which flavour TOC
        // (`_Vanilla`, `-Vanilla`, …) the game loads.
        for (folder, version, family) in [
            ("_classic_era_", "1.15.9", ClientFamily::Vanilla),
            ("_forever_", "1.60.1", ClientFamily::Forever),
            ("_retail_", "12.1.0", ClientFamily::Retail),
        ] {
            let dir = Path::new(&root).join(folder).join("Interface/AddOns");
            let Ok(scan) = scan_addons(&dir, Some(version)) else {
                continue;
            };
            let hashing = std::time::Instant::now();
            let inputs = AddonInput::from_installed_all(&dir, &scan.addons);
            let home = std::env::var("HOME")
                .map(std::path::PathBuf::from)
                .unwrap_or_default();
            let (imported, import_failures) =
                crate::import::records_for(&home, &Path::new(&root).join(folder));
            println!(
                "   imported records: {} (failures {import_failures:?})",
                imported.len()
            );
            let hashed_in = hashing.elapsed();
            let matching = std::time::Instant::now();
            let report =
                match_addons(&clients, family, &inputs, &imported, &DEFAULT_SOURCE_ORDER).await;
            println!(
                "   timing: scan + fingerprints {hashed_in:.1?}, sources {:.1?}",
                matching.elapsed()
            );
            println!(
                "== {folder}: {} addons, failures {:?}",
                inputs.len(),
                report.failures
            );
            let mut confident = 0;
            for m in &report.matches {
                confident += usize::from(m.confident().is_some());
                let best = m.candidates.first().map_or("-".to_owned(), |c| {
                    format!(
                        "{:?} {} \"{}\" {:?}/{:?}{}",
                        c.source,
                        c.project.id,
                        c.project.name,
                        c.matched_by,
                        c.confidence,
                        if c.withheld() { " withheld" } else { "" }
                    )
                });
                let local = match &m.local {
                    LocalState::Unknown => String::new(),
                    LocalState::Release {
                        source, version, ..
                    } => {
                        format!(" = {source:?} release {version}")
                    }
                    LocalState::ModifiedLocally { .. } => " MODIFIED LOCALLY".to_owned(),
                };
                let others = m.proposals().len().saturating_sub(1);
                println!(
                    "  {:<28} {best}{local}{}",
                    m.addon,
                    if others > 0 {
                        format!(" (+{others} other source)")
                    } else {
                        String::new()
                    }
                );
            }
            println!(
                "  {confident}/{} confident ({} at Certain)",
                report.matches.len(),
                report
                    .matches
                    .iter()
                    .filter(|m| m
                        .confident()
                        .is_some_and(|c| c.confidence == Confidence::Certain))
                    .count()
            );
        }
    }
}

#[cfg(test)]
mod print {
    /// Prints the fingerprint of every folder in a directory, e.g. an unpacked release zip, to
    /// compare with CurseForge's module fingerprints. Opt-in:
    /// `ADDONIUM_FP_DIR=path/to/AddOns cargo test -p addonium-matching print_fingerprints -- --ignored --nocapture`
    #[test]
    #[ignore = "needs ADDONIUM_FP_DIR"]
    fn print_fingerprints() {
        let Ok(dir) = std::env::var("ADDONIUM_FP_DIR") else {
            return;
        };
        let mut entries: Vec<_> = std::fs::read_dir(dir)
            .expect("dir")
            .flatten()
            .filter(|e| e.path().is_dir())
            .collect();
        entries.sort_by_key(std::fs::DirEntry::file_name);
        for entry in entries {
            let fp = crate::folder_fingerprint(&entry.path()).expect("readable");
            println!(
                "{:<40} {}",
                entry.file_name().to_string_lossy(),
                fp.map_or("-".to_owned(), |f| f.to_string())
            );
        }
    }
}
