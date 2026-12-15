//! Fingerprinting and the matching pipeline (TOC IDs, fingerprints, name search).
//!
//! Part of [Addonium](https://github.com/addonium-app/addonium).

mod fingerprint;

pub use fingerprint::{combine, file_hash, fingerprint_files, folder_fingerprint, murmur2};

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
