//! The sync folder (spec §10): each machine writes its own snapshot, `state-<machine id>.json`.
//! Exports arrive with the Sync and importers milestone; removing this machine's file is
//! available now.

use std::fs;
use std::io;
use std::path::Path;

/// This machine's snapshot file name.
#[must_use]
pub fn sync_file_name(machine_id: &str) -> String {
    format!("state-{machine_id}.json")
}

/// Removes this machine's snapshot from `folder`: `Ok(true)` if removed, `Ok(false)` if there
/// was none. Only that exact file is touched, and only if it's a regular file (never a folder or
/// a symbolic link); other machines' files are left alone.
///
/// # Errors
///
/// When the machine ID isn't a plain ID, the path isn't a regular file, or it can't be removed.
pub fn remove_sync_file(folder: &Path, machine_id: &str) -> io::Result<bool> {
    if machine_id.is_empty()
        || !machine_id
            .bytes()
            .all(|b| b.is_ascii_hexdigit() || b == b'-')
    {
        return Err(io::Error::other("not a machine ID"));
    }
    let path = folder.join(sync_file_name(machine_id));
    match fs::symlink_metadata(&path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
        Ok(meta) if meta.file_type().is_file() => {
            fs::remove_file(&path)?;
            Ok(true)
        }
        Ok(_) => Err(io::Error::other("the sync file isn't a regular file")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "0f8fad5b-d9cb-469f-a165-70867728950e";

    #[test]
    fn removes_only_this_machines_file() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mine = dir.path().join(sync_file_name(ID));
        let other = dir
            .path()
            .join(sync_file_name("7c9e6679-7425-40de-944b-e07fc1f90ae7"));
        fs::write(&mine, "{}").expect("write");
        fs::write(&other, "{}").expect("write");
        assert!(remove_sync_file(dir.path(), ID).expect("removes"));
        assert!(!mine.exists());
        assert!(other.exists(), "other machines' files are left alone");
        assert!(
            !remove_sync_file(dir.path(), ID).expect("nothing left"),
            "none there"
        );
    }

    #[test]
    fn refuses_odd_ids_and_non_files() {
        let dir = tempfile::tempdir().expect("tempdir");
        for bad in ["", "../secrets", "abc/def", "x y"] {
            assert!(remove_sync_file(dir.path(), bad).is_err(), "{bad:?}");
        }
        fs::create_dir(dir.path().join(sync_file_name(ID))).expect("a folder with that name");
        assert!(
            remove_sync_file(dir.path(), ID).is_err(),
            "a folder isn't removed"
        );
    }

    #[cfg(unix)]
    #[test]
    fn never_follows_a_symbolic_link() {
        let dir = tempfile::tempdir().expect("tempdir");
        let target = dir.path().join("precious.txt");
        fs::write(&target, "keep me").expect("write");
        std::os::unix::fs::symlink(&target, dir.path().join(sync_file_name(ID))).expect("link");
        assert!(remove_sync_file(dir.path(), ID).is_err());
        assert!(target.exists(), "the link's target is untouched");
    }
}
