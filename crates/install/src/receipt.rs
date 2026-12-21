//! Receipts of finished swaps, so the app's install records catch up with the disk after an
//! interruption (#217, ADR-0013).
//!
//! When a swap that the app will record has moved every folder, and before the swap is
//! committed, a receipt is written to `AddOns/.addonium/receipts/<op>.json` (atomically, synced).
//! It holds exactly what the app records about the install. The app deletes it once its database
//! record has committed. A receipt still there at the next start describes an install the
//! database may not know about, and the app records it then ([`apply_pending`]).
//!
//! - Recovery deletes the receipt of a swap it undoes ([`crate::recover`]).
//! - A receipt whose operation still has a journal is never applied: that swap wasn't committed.
//! - Receipts hold no URLs or other source API data (ADR-0010), and no keys.

use std::io::Write;
use std::path::{Path, PathBuf};

use addonium_core::Source;
use serde::{Deserialize, Serialize};

use crate::swap::{JOURNAL, STAGING};
use crate::{InstallError, is_folder_name, sync_dir};

/// The folder inside the staging folder that holds receipts.
pub(crate) const RECEIPTS: &str = "receipts";

/// What the caller knows about an install that the install itself doesn't, for its receipt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Origin {
    /// The addon's main folder before the change.
    pub addon: String,
    pub source: Source,
    pub project_id: String,
    /// Whether this puts back an earlier release (a rollback) rather than updating.
    pub rolled_back: bool,
    /// Whether the addon wasn't installed before (#253): the app confirms its source when it
    /// records the install. Its `addon` is then ignored; the receipt names the new main folder.
    pub new: bool,
}

/// A finished swap, as the app records it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Receipt {
    /// The addon's main folder before the change.
    pub addon: String,
    pub source: Source,
    pub project_id: String,
    pub release_id: String,
    /// The version as the source showed it.
    pub version: String,
    /// The addon's main folder now.
    pub main: String,
    /// The release's folders, sorted.
    pub folders: Vec<String>,
    /// The main folder's `## Version`.
    pub toc_version: Option<String>,
    /// When the swap finished, in milliseconds since 1970.
    pub installed_ms: f64,
    pub rolled_back: bool,
    /// A new addon, not an update (#253); older receipts have no such field.
    #[serde(default)]
    pub new: bool,
}

impl Receipt {
    /// A receipt for `origin`'s addon, now at `release_id` and `version` with these folders,
    /// finished now.
    #[must_use]
    pub fn new(
        origin: &Origin,
        (release_id, version): (&str, &str),
        main: &str,
        folders: &[String],
        toc_version: Option<String>,
    ) -> Self {
        let mut folders = folders.to_vec();
        folders.sort();
        Self {
            addon: if origin.new {
                main.to_owned()
            } else {
                origin.addon.clone()
            },
            source: origin.source,
            project_id: origin.project_id.clone(),
            release_id: release_id.to_owned(),
            version: version.to_owned(),
            main: main.to_owned(),
            folders,
            toc_version,
            installed_ms: now_ms(),
            rolled_back: origin.rolled_back,
            new: origin.new,
        }
    }

    /// Whether every folder name in it is a plain folder name. Receipts are read back from
    /// disk, so one that fails this is corrupt.
    fn is_sane(&self) -> bool {
        is_folder_name(&self.addon)
            && is_folder_name(&self.main)
            && self.folders.iter().all(|f| is_folder_name(f))
    }
}

fn now_ms() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64() * 1000.0)
}

fn receipts_dir(addons_dir: &Path) -> PathBuf {
    addons_dir.join(STAGING).join(RECEIPTS)
}

/// The receipt file of operation `id`, if `id` is a plain name.
fn path_of(addons_dir: &Path, id: &str) -> Option<PathBuf> {
    is_folder_name(id).then(|| receipts_dir(addons_dir).join(format!("{id}.json")))
}

/// Writes operation `id`'s receipt durably: a temporary file, synced, renamed into place, then
/// the receipts folder (and the staging folder holding it) synced.
pub(crate) fn write(addons_dir: &Path, id: &str, receipt: &Receipt) -> Result<(), InstallError> {
    let io = |e: &std::io::Error| InstallError::io("writing the install receipt", e);
    let path = path_of(addons_dir, id)
        .ok_or_else(|| io(&std::io::Error::other("the operation's name isn't plain")))?;
    let dir = receipts_dir(addons_dir);
    std::fs::create_dir_all(&dir).map_err(|e| io(&e))?;
    let text = serde_json::to_vec(receipt).map_err(|e| io(&std::io::Error::other(e)))?;
    let tmp = dir.join(format!(".{id}.tmp"));
    let result = (|| {
        let mut file = std::fs::File::create(&tmp)?;
        file.write_all(&text)?;
        file.sync_all()?;
        drop(file);
        std::fs::rename(&tmp, &path)?;
        sync_dir(&dir)?;
        sync_dir(&addons_dir.join(STAGING))
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result.map_err(|e| io(&e))
}

/// Deletes operation `id`'s receipt, once the app has recorded it (or its swap was undone). A
/// receipt that's already gone is fine.
///
/// # Errors
///
/// When it exists but can't be deleted. The app then records it again at the next start, which
/// changes nothing.
pub fn remove(addons_dir: &Path, id: &str) -> Result<(), InstallError> {
    let Some(path) = path_of(addons_dir, id) else {
        return Ok(());
    };
    match std::fs::remove_file(&path) {
        Ok(()) => {
            // Only succeed once they're empty.
            let _ = std::fs::remove_dir(receipts_dir(addons_dir));
            let _ = std::fs::remove_dir(addons_dir.join(STAGING));
            Ok(())
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(InstallError::io("deleting the install receipt", &e)),
    }
}

/// Receipts left from an earlier run, by operation, whose swaps were committed. Receipts of
/// operations that still have a journal are skipped (left for recovery). Corrupt receipts and
/// leftover temporary files are deleted: they hold nothing that can be recorded.
#[must_use]
pub fn pending(addons_dir: &Path) -> Vec<(String, Receipt)> {
    let dir = receipts_dir(addons_dir);
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        if name.starts_with('.') && name.ends_with(".tmp") {
            let _ = std::fs::remove_file(&path);
            continue;
        }
        let Some(id) = name.strip_suffix(".json").filter(|id| is_folder_name(id)) else {
            continue;
        };
        if addons_dir.join(STAGING).join(id).join(JOURNAL).exists() {
            continue;
        }
        let Ok(bytes) = std::fs::read(&path) else {
            continue;
        };
        match serde_json::from_slice::<Receipt>(&bytes) {
            Ok(receipt) if receipt.is_sane() => out.push((id.to_owned(), receipt)),
            _ => {
                let _ = std::fs::remove_file(&path);
            }
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

/// Hands each [`pending`] receipt to `record` (the app's database write), oldest first, and
/// deletes it once `record` succeeds. A receipt whose `record` fails stays for the next start.
/// Returns how many were recorded, and the errors.
pub fn apply_pending(
    addons_dir: &Path,
    record: &mut dyn FnMut(&Receipt) -> Result<(), String>,
) -> (usize, Vec<String>) {
    let mut recorded = 0;
    let mut errors = Vec::new();
    for (id, receipt) in pending(addons_dir) {
        match record(&receipt) {
            Ok(()) => {
                recorded += 1;
                if let Err(e) = remove(addons_dir, &id) {
                    errors.push(e.to_string());
                }
            }
            Err(e) => errors.push(e),
        }
    }
    (recorded, errors)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn receipt(addon: &str) -> Receipt {
        Receipt::new(
            &Origin {
                addon: addon.to_owned(),
                source: Source::Wowinterface,
                project_id: "90001".to_owned(),
                rolled_back: false,
                new: false,
            },
            ("r2", "2.0"),
            addon,
            &[format!("{addon}_Data"), addon.to_owned()],
            Some("2.0".to_owned()),
        )
    }

    #[test]
    fn writes_lists_and_removes_receipts() {
        let dir = tempfile::tempdir().expect("tempdir");
        let addons = dir.path();
        write(addons, "op1", &receipt("Meters")).expect("write");
        write(addons, "op2", &receipt("Pins")).expect("write");
        let found = pending(addons);
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].0, "op1");
        assert_eq!(found[0].1, {
            let mut r = receipt("Meters");
            r.installed_ms = found[0].1.installed_ms;
            r
        });
        assert_eq!(found[0].1.folders, vec!["Meters", "Meters_Data"], "sorted");
        remove(addons, "op1").expect("remove");
        remove(addons, "op1").expect("already gone");
        remove(addons, "op2").expect("remove");
        assert!(pending(addons).is_empty());
        assert!(!addons.join(STAGING).exists(), "empty folders go too");
    }

    #[test]
    fn receipts_hold_no_urls() {
        let text = serde_json::to_string(&receipt("Meters")).expect("json");
        assert!(!text.contains("http"), "{text}");
    }

    #[test]
    fn a_receipt_of_an_uncommitted_swap_isnt_applied() {
        let dir = tempfile::tempdir().expect("tempdir");
        let addons = dir.path();
        write(addons, "op1", &receipt("Meters")).expect("write");
        let op = addons.join(STAGING).join("op1");
        std::fs::create_dir_all(&op).expect("op");
        std::fs::write(op.join(JOURNAL), b"not json").expect("journal");
        assert!(pending(addons).is_empty());
        assert!(path_of(addons, "op1").expect("path").is_file(), "kept");
        std::fs::remove_file(op.join(JOURNAL)).expect("commit");
        assert_eq!(pending(addons).len(), 1);
    }

    #[test]
    fn corrupt_receipts_and_temporary_files_are_dropped() {
        let dir = tempfile::tempdir().expect("tempdir");
        let addons = dir.path();
        let receipts = receipts_dir(addons);
        std::fs::create_dir_all(&receipts).expect("dir");
        std::fs::write(receipts.join("a.json"), b"{\"addon\":").expect("truncated");
        let mut bad = receipt("Meters");
        bad.folders.push("../Outside".to_owned());
        std::fs::write(
            receipts.join("b.json"),
            serde_json::to_vec(&bad).expect("json"),
        )
        .expect("unsafe");
        std::fs::write(receipts.join(".c.tmp"), b"{").expect("tmp");
        assert!(pending(addons).is_empty());
        assert_eq!(std::fs::read_dir(&receipts).expect("dir").count(), 0);
    }

    #[test]
    fn applying_deletes_only_what_was_recorded() {
        let dir = tempfile::tempdir().expect("tempdir");
        let addons = dir.path();
        write(addons, "op1", &receipt("Meters")).expect("write");
        write(addons, "op2", &receipt("Pins")).expect("write");
        // The database refuses Pins.
        let mut seen = Vec::new();
        let (recorded, errors) = apply_pending(addons, &mut |r| {
            seen.push(r.addon.clone());
            if r.addon == "Pins" {
                Err("the database is locked".to_owned())
            } else {
                Ok(())
            }
        });
        assert_eq!(seen, vec!["Meters", "Pins"]);
        assert_eq!(recorded, 1);
        assert_eq!(errors, vec!["the database is locked"]);
        let left = pending(addons);
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].1.addon, "Pins");
        // The next start records it.
        let (recorded, errors) = apply_pending(addons, &mut |_| Ok(()));
        assert_eq!((recorded, errors.len()), (1, 0));
        assert!(pending(addons).is_empty());
    }
}
