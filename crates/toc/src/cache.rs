//! Re-scan a game version's addons only when they change.
//!
//! A full scan reads every chosen TOC, which can be hundreds of MB: some addons generate huge
//! TOCs. The signature only lists folders and `stat`s their TOC files, so checking for changes
//! is cheap.

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};

use addonium_core::AddonScan;

use crate::scan::scan_addons;

/// One TOC file's name, size and modification time.
type TocStat = (String, u64, Option<std::time::SystemTime>);

/// Hash of every folder name and its TOC files' names, sizes and modification times.
///
/// # Errors
///
/// Fails if `addons_dir` can't be read.
pub fn addons_signature(addons_dir: &Path) -> std::io::Result<u64> {
    let mut entries: Vec<(String, Vec<TocStat>)> = Vec::new();
    for dir in std::fs::read_dir(addons_dir)?.filter_map(Result::ok) {
        if !dir.file_type().is_ok_and(|t| t.is_dir()) {
            continue;
        }
        let mut tocs: Vec<TocStat> = std::fs::read_dir(dir.path())
            .map(|rd| {
                rd.filter_map(Result::ok)
                    .filter(|f| {
                        f.file_name()
                            .to_string_lossy()
                            .to_ascii_lowercase()
                            .ends_with(".toc")
                    })
                    .map(|f| {
                        let meta = f.metadata().ok();
                        (
                            f.file_name().to_string_lossy().into_owned(),
                            meta.as_ref().map_or(0, std::fs::Metadata::len),
                            meta.and_then(|m| m.modified().ok()),
                        )
                    })
                    .collect()
            })
            .unwrap_or_default();
        tocs.sort();
        entries.push((dir.file_name().to_string_lossy().into_owned(), tocs));
    }
    entries.sort();
    let mut hasher = DefaultHasher::new();
    entries.hash(&mut hasher);
    Ok(hasher.finish())
}

/// Remembers the last scan per (AddOns folder, game version).
#[derive(Debug, Default)]
pub struct ScanCache {
    entries: HashMap<(PathBuf, Option<String>), (u64, AddonScan)>,
}

impl ScanCache {
    /// Returns the cached scan if nothing changed since, otherwise scans again.
    ///
    /// # Errors
    ///
    /// Fails if `addons_dir` can't be read.
    pub fn scan(
        &mut self,
        addons_dir: &Path,
        game_version: Option<&str>,
    ) -> std::io::Result<AddonScan> {
        let key = (addons_dir.to_path_buf(), game_version.map(str::to_owned));
        let signature = addons_signature(addons_dir)?;
        if let Some((cached, scan)) = self.entries.get(&key)
            && *cached == signature
        {
            return Ok(scan.clone());
        }
        let scan = scan_addons(addons_dir, game_version)?;
        self.entries.insert(key, (signature, scan.clone()));
        Ok(scan)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn addon(root: &Path, name: &str, title: &str) {
        fs::create_dir_all(root.join(name)).expect("mkdir");
        fs::write(
            root.join(name).join(format!("{name}.toc")),
            format!("## Interface: 11509\n## Title: {title}\n"),
        )
        .expect("write");
    }

    #[test]
    fn signature_changes_when_addons_change() {
        let tmp = tempfile::tempdir().expect("tempdir");
        addon(tmp.path(), "One", "One");
        let first = addons_signature(tmp.path()).expect("sig");
        assert_eq!(first, addons_signature(tmp.path()).expect("sig"), "stable");
        addon(tmp.path(), "Two", "Two");
        let second = addons_signature(tmp.path()).expect("sig");
        assert_ne!(first, second, "new folder");
        fs::write(
            tmp.path().join("One/One.toc"),
            "## Interface: 11509\n## Title: One, longer now\n",
        )
        .expect("write");
        assert_ne!(
            second,
            addons_signature(tmp.path()).expect("sig"),
            "edited TOC (size)"
        );
    }

    #[test]
    fn cache_reuses_until_something_changes() {
        let tmp = tempfile::tempdir().expect("tempdir");
        addon(tmp.path(), "One", "One");
        let mut cache = ScanCache::default();
        let first = cache.scan(tmp.path(), Some("1.15.9")).expect("scan");
        assert_eq!(first.addons.len(), 1);
        // Same signature: served from the cache even if we sneak in a change that doesn't
        // touch any TOC (a non-TOC file).
        fs::write(tmp.path().join("One/readme.txt"), "x").expect("write");
        assert_eq!(cache.scan(tmp.path(), Some("1.15.9")).expect("scan"), first);
        addon(tmp.path(), "Two", "Two");
        assert_eq!(
            cache
                .scan(tmp.path(), Some("1.15.9"))
                .expect("scan")
                .addons
                .len(),
            2
        );
        // A different game version is cached separately.
        assert_eq!(cache.scan(tmp.path(), None).expect("scan").addons.len(), 2);
    }
}
