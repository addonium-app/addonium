//! Removing an addon: its folders go to the Trash, never deleted outright, so Finder's
//! **Put Back** returns them to `AddOns`.
//!
//! Each folder is moved to the Trash directly from `AddOns`, so Put Back knows where it came
//! from. Moving several items to the Trash can't be one atomic step: everything is checked
//! first, and if a move still fails part way, the error says which folders are already in the
//! Trash.

use std::io;
use std::path::Path;

use thiserror::Error;

/// Why an addon wasn't (fully) removed.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum RemoveError {
    /// A folder name that isn't a plain folder directly inside `AddOns`.
    #[error("“{0}” isn't an addon folder")]
    Invalid(String),
    /// A folder that's no longer there.
    #[error("“{0}” is no longer in the AddOns folder")]
    Missing(String),
    /// Moving a folder to the Trash failed. `moved` are already in the Trash.
    #[error("{}", failure_text(moved, folder, message))]
    Trash {
        moved: Vec<String>,
        folder: String,
        message: String,
    },
}

fn failure_text(moved: &[String], folder: &str, message: &str) -> String {
    let mut text = format!("couldn't move “{folder}” to the Trash: {message}");
    if !moved.is_empty() {
        text.push_str(&format!(
            ". Already in the Trash, where Put Back restores them: {}",
            moved.join(", ")
        ));
    }
    text
}

/// Moves the addon's `folders` (names inside `addons_dir`) to the Trash with `trash`
/// ([`to_trash`] in the app). Nothing moves unless every folder checks out.
///
/// # Errors
///
/// An invalid or missing folder (nothing moved), or a failed move (see [`RemoveError::Trash`]).
pub fn remove(
    addons_dir: &Path,
    folders: &[String],
    trash: &dyn Fn(&Path) -> io::Result<()>,
) -> Result<(), RemoveError> {
    for name in folders {
        let plain = !name.is_empty()
            && !name.starts_with('.')
            && !name.contains(['/', '\\', '\0'])
            && Path::new(name)
                .file_name()
                .is_some_and(|f| f == name.as_str());
        if !plain {
            return Err(RemoveError::Invalid(name.clone()));
        }
        // A link (an addon under development) goes to the Trash itself; its target stays.
        if std::fs::symlink_metadata(addons_dir.join(name)).is_err() {
            return Err(RemoveError::Missing(name.clone()));
        }
    }
    // Not while an install is checking or swapping folders.
    let _guard = crate::SWAP_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut moved = Vec::new();
    for name in folders {
        if let Err(e) = trash(&addons_dir.join(name)) {
            return Err(RemoveError::Trash {
                moved,
                folder: name.clone(),
                message: e.to_string(),
            });
        }
        moved.push(name.clone());
    }
    Ok(())
}

/// Moves `path` to the user's Trash (`NSFileManager trashItemAtURL`).
///
/// # Errors
///
/// What macOS reports, such as a folder that can't be moved.
#[cfg(target_os = "macos")]
pub fn to_trash(path: &Path) -> io::Result<()> {
    use objc2_foundation::{NSFileManager, NSString, NSURL};
    let path = path
        .to_str()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "the path isn't valid text"))?;
    let url = NSURL::fileURLWithPath(&NSString::from_str(path));
    NSFileManager::defaultManager()
        .trashItemAtURL_resultingItemURL_error(&url, None)
        .map_err(|e| io::Error::other(e.localizedDescription().to_string()))
}

/// Moves `path` to the Trash. Not built for this platform yet (Windows and Linux come later).
///
/// # Errors
///
/// Always [`io::ErrorKind::Unsupported`].
#[cfg(not(target_os = "macos"))]
pub fn to_trash(_path: &Path) -> io::Result<()> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "moving to the Trash isn't available on this system yet",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    /// A Trash in a temp dir, recording what it received.
    struct FakeTrash {
        dir: tempfile::TempDir,
        fail_on: Option<&'static str>,
        got: RefCell<Vec<String>>,
    }

    impl FakeTrash {
        fn new(fail_on: Option<&'static str>) -> Self {
            Self {
                dir: tempfile::tempdir().expect("trash"),
                fail_on,
                got: RefCell::new(vec![]),
            }
        }

        fn take(&self, path: &Path) -> io::Result<()> {
            let name = path
                .file_name()
                .expect("name")
                .to_string_lossy()
                .into_owned();
            if self.fail_on == Some(name.as_str()) {
                return Err(io::Error::other("in use"));
            }
            std::fs::rename(path, self.dir.path().join(&name))?;
            self.got.borrow_mut().push(name);
            Ok(())
        }
    }

    fn addons(names: &[&str]) -> tempfile::TempDir {
        let dir = tempfile::tempdir().expect("addons");
        for name in names {
            std::fs::create_dir(dir.path().join(name)).expect("folder");
            std::fs::write(dir.path().join(name).join(format!("{name}.toc")), "").expect("toc");
        }
        dir
    }

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn moves_every_folder_to_the_trash_and_nothing_else() {
        let dir = addons(&["Meters", "Meters_Config", "Other"]);
        let trash = FakeTrash::new(None);
        remove(dir.path(), &names(&["Meters", "Meters_Config"]), &|p| {
            trash.take(p)
        })
        .expect("removed");
        assert_eq!(*trash.got.borrow(), names(&["Meters", "Meters_Config"]));
        assert!(!dir.path().join("Meters").exists());
        assert!(dir.path().join("Other/Other.toc").exists());
        assert!(
            trash
                .dir
                .path()
                .join("Meters_Config/Meters_Config.toc")
                .exists()
        );
    }

    #[test]
    fn refuses_anything_but_plain_folders_before_moving_any() {
        let dir = addons(&["Meters"]);
        let trash = FakeTrash::new(None);
        for bad in ["", "..", ".", ".addonium", "../Meters", "a/b", "a\\b"] {
            assert_eq!(
                remove(dir.path(), &names(&["Meters", bad]), &|p| trash.take(p)),
                Err(RemoveError::Invalid(bad.to_owned())),
                "{bad:?}"
            );
        }
        assert_eq!(
            remove(dir.path(), &names(&["Meters", "Gone"]), &|p| trash.take(p)),
            Err(RemoveError::Missing("Gone".to_owned()))
        );
        assert!(trash.got.borrow().is_empty());
        assert!(dir.path().join("Meters").exists());
    }

    #[test]
    fn a_failed_move_says_what_is_already_in_the_trash() {
        let dir = addons(&["Meters", "Meters_Config"]);
        let trash = FakeTrash::new(Some("Meters_Config"));
        let err = remove(dir.path(), &names(&["Meters", "Meters_Config"]), &|p| {
            trash.take(p)
        })
        .expect_err("fails");
        assert_eq!(
            err,
            RemoveError::Trash {
                moved: names(&["Meters"]),
                folder: "Meters_Config".to_owned(),
                message: "in use".to_owned(),
            }
        );
        assert!(err.to_string().contains("Put Back restores them: Meters"));
        assert!(dir.path().join("Meters_Config").exists());
    }

    #[cfg(unix)]
    #[test]
    fn a_linked_folder_goes_to_the_trash_and_its_target_stays() {
        let dir = addons(&[]);
        let target = tempfile::tempdir().expect("target");
        std::fs::write(target.path().join("Dev.toc"), "").expect("toc");
        std::os::unix::fs::symlink(target.path(), dir.path().join("Dev")).expect("link");
        let trash = FakeTrash::new(None);
        remove(dir.path(), &names(&["Dev"]), &|p| trash.take(p)).expect("removed");
        assert!(target.path().join("Dev.toc").exists());
        assert!(std::fs::symlink_metadata(dir.path().join("Dev")).is_err());
    }
}
