//! Kept copies of an addon's previous version, for rolling back on sources that don't list
//! older releases (#177, ADR-0014).
//!
//! A kept copy lives in `AddOns/.addonium-previous/<addon>/`: `folders/` holds the addon's
//! folders as they were before the last update, and `kept.json` says which release they are.
//! It sits on the same volume as the addon, so keeping and restoring are renames. WoW and the
//! scanner skip dot folders.

use std::path::{Path, PathBuf};

use addonium_core::Source;
use serde::{Deserialize, Serialize};

use crate::InstallError;

/// The folder inside `Interface/AddOns` that holds kept copies.
pub const KEPT: &str = ".addonium-previous";
const META: &str = "kept.json";
const FOLDERS: &str = "folders";

/// Which release a kept copy is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeptRelease {
    pub source: Source,
    pub project_id: String,
    pub release_id: String,
    pub version: String,
}

/// A kept copy: its release and folders.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Kept {
    pub release: KeptRelease,
    pub folders: Vec<String>,
}

/// Whether `name` is a plain addon folder name: one path component that isn't hidden, so joining
/// it to a folder can't leave that folder. Names read back from disk are checked with it too.
pub(crate) fn is_folder_name(name: &str) -> bool {
    !name.is_empty() && !name.starts_with('.') && !name.contains(['/', '\\', '\0'])
}

fn kept_dir(addons_dir: &Path, addon: &str) -> Option<PathBuf> {
    is_folder_name(addon).then(|| addons_dir.join(KEPT).join(addon))
}

/// The kept copy of `addon` (its main folder), if there is a complete one.
#[must_use]
pub fn kept(addons_dir: &Path, addon: &str) -> Option<Kept> {
    let dir = kept_dir(addons_dir, addon)?;
    let kept: Kept = serde_json::from_slice(&std::fs::read(dir.join(META)).ok()?).ok()?;
    // kept.json is read back from disk: a folder name that could leave the copy makes it unusable.
    kept.folders
        .iter()
        .all(|f| is_folder_name(f) && dir.join(FOLDERS).join(f).is_dir())
        .then_some(kept)
}

/// Deletes `addon`'s kept copy, if any. It's Addonium's own copy: the installed addon isn't
/// touched.
///
/// # Errors
///
/// When it exists but can't be deleted.
pub fn forget(addons_dir: &Path, addon: &str) -> Result<(), InstallError> {
    let Some(dir) = kept_dir(addons_dir, addon) else {
        return Ok(());
    };
    match std::fs::remove_dir_all(&dir) {
        Ok(()) => {
            let _ = std::fs::remove_dir(addons_dir.join(KEPT));
            Ok(())
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(InstallError::io("deleting a kept version", &e)),
    }
}

/// Every kept copy in `addons_dir`, by addon, including incomplete ones (as `None`).
fn all(addons_dir: &Path) -> Vec<(String, Option<Kept>)> {
    let Ok(entries) = std::fs::read_dir(addons_dir.join(KEPT)) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter(|e| e.path().is_dir())
        .filter_map(|e| e.file_name().to_str().map(str::to_owned))
        .filter(|name| !name.starts_with('.'))
        .map(|name| {
            let k = kept(addons_dir, &name);
            (name, k)
        })
        .collect()
}

/// Deletes the kept copies of addons from `source` (when the user stops keeping them), and any
/// incomplete or leftover ones. Returns how many were deleted.
///
/// # Errors
///
/// When one can't be deleted; the others are still tried.
pub fn forget_source(addons_dir: &Path, source: Source) -> Result<usize, InstallError> {
    let mut deleted = 0;
    let mut first_error = None;
    for (addon, k) in all(addons_dir) {
        if k.is_none_or(|k| k.release.source == source) {
            match forget(addons_dir, &addon) {
                Ok(()) => deleted += 1,
                Err(e) => {
                    first_error.get_or_insert(e);
                }
            }
        }
    }
    // Temporary folders of a keep that was interrupted.
    if let Ok(entries) = std::fs::read_dir(addons_dir.join(KEPT)) {
        for e in entries.flatten() {
            if e.file_name().to_str().is_some_and(|n| n.starts_with('.')) {
                let _ = std::fs::remove_dir_all(e.path());
            }
        }
    }
    let _ = std::fs::remove_dir(addons_dir.join(KEPT));
    first_error.map_or(Ok(deleted), Err)
}

/// Bytes used by the kept copies of addons from `source`.
#[must_use]
pub fn size_of_source(addons_dir: &Path, source: Source) -> u64 {
    fn walk(dir: &Path) -> u64 {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return 0;
        };
        entries
            .flatten()
            .map(|e| match e.file_type() {
                Ok(t) if t.is_dir() => walk(&e.path()),
                Ok(t) if t.is_file() => e.metadata().map_or(0, |m| m.len()),
                _ => 0,
            })
            .sum()
    }
    all(addons_dir)
        .into_iter()
        .filter_map(|(addon, k)| (k?.release.source == source).then_some(addon))
        .filter_map(|addon| kept_dir(addons_dir, &addon))
        .map(|dir| walk(&dir))
        .sum()
}

/// Makes the folders `names` in `from` the kept copy of `addon`, replacing any older one. Moves
/// (renames) only: `from` must be on the same volume (it's the staging folder).
///
/// Built in a temporary folder and renamed into place, so a kept copy is either complete or
/// absent. On failure the folders still in the temporary folder are moved back to `from`.
pub(crate) fn keep(
    addons_dir: &Path,
    addon: &str,
    release: KeptRelease,
    from: &Path,
    names: &[String],
) -> Result<(), InstallError> {
    let io = |e: &std::io::Error| InstallError::io("keeping the previous version", e);
    let dir = kept_dir(addons_dir, addon).ok_or_else(|| {
        io(&std::io::Error::other(
            "the addon's name isn't a folder name",
        ))
    })?;
    let root = addons_dir.join(KEPT);
    std::fs::create_dir_all(&root).map_err(|e| io(&e))?;
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let tmp = root.join(format!(".{addon}-{nanos:x}"));
    std::fs::create_dir_all(tmp.join(FOLDERS)).map_err(|e| io(&e))?;
    let mut moved: Vec<&String> = Vec::new();
    let result = (|| {
        for name in names {
            std::fs::rename(from.join(name), tmp.join(FOLDERS).join(name)).map_err(|e| io(&e))?;
            moved.push(name);
        }
        let meta = Kept {
            release,
            folders: names.to_vec(),
        };
        let text = serde_json::to_vec(&meta).map_err(|e| io(&std::io::Error::other(e)))?;
        std::fs::write(tmp.join(META), text).map_err(|e| io(&e))?;
        if dir.exists() {
            std::fs::remove_dir_all(&dir).map_err(|e| io(&e))?;
        }
        std::fs::rename(&tmp, &dir).map_err(|e| io(&e))
    })();
    if result.is_err() {
        for name in moved {
            let _ = std::fs::rename(tmp.join(FOLDERS).join(name), from.join(name));
        }
        let _ = std::fs::remove_dir_all(&tmp);
    }
    result
}

/// Moves `addon`'s kept folders into `to` (a staging folder) and deletes the rest of the kept
/// copy. On failure, what was moved goes back.
pub(crate) fn take(addons_dir: &Path, addon: &str, to: &Path) -> Result<Kept, InstallError> {
    let io = |e: &std::io::Error| InstallError::io("restoring the kept version", e);
    let kept = kept(addons_dir, addon)
        .ok_or_else(|| io(&std::io::Error::other("there's no kept version")))?;
    let dir = kept_dir(addons_dir, addon).ok_or_else(|| io(&std::io::Error::other("bad name")))?;
    let mut moved: Vec<&String> = Vec::new();
    for name in &kept.folders {
        if let Err(e) = std::fs::rename(dir.join(FOLDERS).join(name), to.join(name)) {
            for back in moved {
                let _ = std::fs::rename(to.join(back), dir.join(FOLDERS).join(back));
            }
            return Err(io(&e));
        }
        moved.push(name);
    }
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir(addons_dir.join(KEPT));
    Ok(kept)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release(version: &str) -> KeptRelease {
        KeptRelease {
            source: Source::Wago,
            project_id: "exBags02".into(),
            release_id: format!("r-{version}"),
            version: version.into(),
        }
    }

    fn folder(base: &Path, name: &str, text: &str) {
        std::fs::create_dir_all(base.join(name)).expect("mkdir");
        std::fs::write(base.join(name).join(format!("{name}.toc")), text).expect("write");
    }

    #[test]
    fn keeps_takes_and_forgets() {
        let dir = tempfile::tempdir().expect("tempdir");
        let addons = dir.path().join("AddOns");
        let staging = addons.join(".addonium/op/old");
        std::fs::create_dir_all(&staging).expect("mkdir");
        folder(&staging, "Bags", "1.0");
        folder(&staging, "Bags_Old", "1.0");
        let names = vec!["Bags".to_owned(), "Bags_Old".to_owned()];
        keep(&addons, "Bags", release("1.0"), &staging, &names).expect("kept");
        assert!(!staging.join("Bags").exists(), "moved, not copied");
        let k = kept(&addons, "Bags").expect("there");
        assert_eq!(k.release, release("1.0"));
        assert_eq!(k.folders, names);
        assert!(size_of_source(&addons, Source::Wago) > 0);
        assert_eq!(size_of_source(&addons, Source::Curseforge), 0);

        // A newer keep replaces it.
        folder(&staging, "Bags", "2.0");
        keep(
            &addons,
            "Bags",
            release("2.0"),
            &staging,
            &["Bags".to_owned()],
        )
        .expect("kept");
        assert_eq!(
            kept(&addons, "Bags").expect("there").release,
            release("2.0")
        );

        let to = addons.join(".addonium/op2/new");
        std::fs::create_dir_all(&to).expect("mkdir");
        let taken = take(&addons, "Bags", &to).expect("taken");
        assert_eq!(taken.folders, vec!["Bags".to_owned()]);
        assert_eq!(
            std::fs::read_to_string(to.join("Bags/Bags.toc")).expect("read"),
            "2.0"
        );
        assert!(kept(&addons, "Bags").is_none());
        assert!(!addons.join(KEPT).exists(), "empty kept folder is removed");
    }

    #[test]
    fn a_failed_keep_puts_the_folders_back() {
        let dir = tempfile::tempdir().expect("tempdir");
        let addons = dir.path().join("AddOns");
        let staging = addons.join(".addonium/op/old");
        std::fs::create_dir_all(&staging).expect("mkdir");
        folder(&staging, "Bags", "1.0");
        let err = keep(
            &addons,
            "Bags",
            release("1.0"),
            &staging,
            &["Bags".to_owned(), "Missing".to_owned()],
        );
        assert!(err.is_err());
        assert!(staging.join("Bags/Bags.toc").exists(), "moved back");
        assert!(kept(&addons, "Bags").is_none());
    }

    #[test]
    fn forgetting_a_source_deletes_only_its_copies() {
        let dir = tempfile::tempdir().expect("tempdir");
        let addons = dir.path().join("AddOns");
        let staging = addons.join(".addonium/op/old");
        std::fs::create_dir_all(&staging).expect("mkdir");
        folder(&staging, "Bags", "1.0");
        folder(&staging, "Map", "1.0");
        keep(
            &addons,
            "Bags",
            release("1.0"),
            &staging,
            &["Bags".to_owned()],
        )
        .expect("kept");
        let mut other = release("1.0");
        other.source = Source::Wowinterface;
        keep(&addons, "Map", other, &staging, &["Map".to_owned()]).expect("kept");
        assert_eq!(forget_source(&addons, Source::Wago).expect("forgot"), 1);
        assert!(kept(&addons, "Bags").is_none());
        assert!(kept(&addons, "Map").is_some());
        forget(&addons, "Map").expect("forgot");
        assert!(!addons.join(KEPT).exists());
    }

    #[test]
    fn names_that_leave_the_kept_folder_are_refused() {
        let dir = tempfile::tempdir().expect("tempdir");
        for bad in ["", "..", "../x", ".hidden", "a/b"] {
            assert!(kept_dir(dir.path(), bad).is_none(), "{bad}");
            assert!(kept(dir.path(), bad).is_none());
            forget(dir.path(), bad).expect("nothing to do");
        }
    }

    #[test]
    fn a_kept_copy_naming_a_folder_outside_it_is_ignored() {
        let dir = tempfile::tempdir().expect("tempdir");
        let addons = dir.path().join("AddOns");
        std::fs::create_dir_all(addons.join("Outside")).expect("mkdir");
        let copy = addons.join(KEPT).join("Meters");
        std::fs::create_dir_all(copy.join(FOLDERS)).expect("mkdir");
        let kept = Kept {
            release: KeptRelease {
                source: Source::Wago,
                project_id: "p".to_owned(),
                release_id: "r".to_owned(),
                version: "1".to_owned(),
            },
            folders: vec!["../../Outside".to_owned()],
        };
        std::fs::write(copy.join(META), serde_json::to_vec(&kept).expect("json")).expect("write");
        assert!(super::kept(&addons, "Meters").is_none());
        let to = dir.path().join("to");
        std::fs::create_dir_all(&to).expect("mkdir");
        assert!(take(&addons, "Meters", &to).is_err());
        assert!(addons.join("Outside").is_dir());
    }
}
