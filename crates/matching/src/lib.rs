//! Fingerprinting and the matching pipeline (TOC IDs, fingerprints, name search).
//!
//! Part of [Addonium](https://github.com/addonium-app/addonium).

mod fingerprint;

pub use fingerprint::{combine, file_hash, fingerprint_files, folder_fingerprint, murmur2};

#[cfg(test)]
mod live {
    use std::collections::BTreeMap;
    use std::path::PathBuf;

    use addonium_sources::{Http, Policy, Secret};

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
        let http = Http::new(
            "https://api.curseforge.com",
            Policy::default(),
            Some((
                reqwest::header::HeaderName::from_static("x-api-key"),
                Secret::new(key),
            )),
        )
        .expect("client");
        let fingerprints: Vec<u32> = by_fp.keys().copied().collect();
        let response: serde_json::Value = http
            .post_json(
                "/v1/fingerprints/1",
                &serde_json::json!({ "fingerprints": fingerprints }),
            )
            .await
            .expect("fingerprint lookup");
        // A folder is recognised when a returned **WoW** file (exact or partial match) has a
        // module with the folder's name and fingerprint. `exactFingerprints` alone isn't trusted:
        // the lookup also matches whole-file fingerprints from other games (#89).
        let mut modules: BTreeMap<(u64, String), (u64, String)> = BTreeMap::new();
        for m in ["exactMatches", "partialMatches"]
            .iter()
            .flat_map(|k| response["data"][k].as_array().into_iter().flatten())
            .filter(|m| m["file"]["gameId"].as_u64() == Some(1))
        {
            for module in m["file"]["modules"].as_array().into_iter().flatten() {
                if let (Some(fp), Some(name)) =
                    (module["fingerprint"].as_u64(), module["name"].as_str())
                {
                    modules.insert(
                        (fp, name.to_lowercase()),
                        (
                            m["id"].as_u64().unwrap_or(0),
                            m["file"]["displayName"].as_str().unwrap_or("").to_owned(),
                        ),
                    );
                }
            }
        }
        let mut hits = 0;
        for (fp, folders) in &by_fp {
            for folder in folders {
                let name = folder.rsplit('/').next().unwrap_or("").to_lowercase();
                let found = modules.get(&(u64::from(*fp), name));
                hits += usize::from(found.is_some());
                let note = found
                    .map(|(id, file)| format!("project {id}, file {file}"))
                    .unwrap_or_default();
                println!(
                    "{} {folder:<48} {fp:>10} {note}",
                    if found.is_some() { "MATCH" } else { "  -  " }
                );
            }
        }
        let total: usize = by_fp.values().map(Vec::len).sum();
        println!("{hits}/{total} folders recognised by CurseForge");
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
