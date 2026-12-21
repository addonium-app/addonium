//! Swaps an addon's folders for a release's, atomically per folder, with a journal so an
//! interrupted swap is undone at the next start (ADR-0013).
//!
//! An operation lives in `AddOns/.addonium/<op>/`: `new/` holds the extracted release, `old/`
//! receives the folders it replaces, and `journal.json` lists both sets. Every move is a
//! `rename` within one volume.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::{InstallError, is_folder_name};

/// The staging folder inside `Interface/AddOns`.
pub(crate) const STAGING: &str = ".addonium";
const JOURNAL: &str = "journal.json";

/// What a swap moves, written before the first move.
#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
struct Journal {
    /// Folders that may be moved out of `AddOns` into `old/`.
    old: Vec<String>,
    /// Folders moved from `new/` into `AddOns`.
    new: Vec<String>,
}

/// A point in a swap where tests can inject a failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Step {
    Journal,
    MoveOut,
    MoveIn,
}

/// What a test hook asks for at a [`Step`]. The app only ever uses [`Fault::None`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) enum Fault {
    None,
    /// The step fails with an error; the swap undoes what it did.
    Fail,
    /// The process stops here: nothing more happens until [`recover`] runs.
    Crash,
}

/// One install's staging folder.
#[derive(Debug)]
pub(crate) struct Operation {
    pub dir: PathBuf,
}

impl Operation {
    /// Creates a fresh operation folder with an empty `new/`.
    pub(crate) fn create(addons_dir: &Path) -> Result<Self, InstallError> {
        let staging = addons_dir.join(STAGING);
        std::fs::create_dir_all(&staging)
            .map_err(|e| InstallError::io("creating the staging folder", &e))?;
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let mut n = 0_u32;
        loop {
            let dir = staging.join(format!("{nanos:x}-{}-{n}", std::process::id()));
            match std::fs::create_dir(&dir) {
                Ok(()) => {
                    std::fs::create_dir(dir.join("new"))
                        .map_err(|e| InstallError::io("creating the staging folder", &e))?;
                    return Ok(Self { dir });
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && n < 100 => n += 1,
                Err(e) => return Err(InstallError::io("creating the staging folder", &e)),
            }
        }
    }

    pub(crate) fn new_dir(&self) -> PathBuf {
        self.dir.join("new")
    }

    /// Marks a finished swap as done: without its journal, [`recover`] no longer undoes it, so
    /// `old/` can be moved elsewhere safely.
    pub(crate) fn commit(&self) -> Result<(), InstallError> {
        match std::fs::remove_file(self.dir.join(JOURNAL)) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(InstallError::io("finishing the install", &e)),
        }
    }

    /// Deletes the operation folder (after success, or after undoing a failure).
    pub(crate) fn discard(self) {
        let _ = std::fs::remove_dir_all(&self.dir);
        if let Some(staging) = self.dir.parent() {
            // Only succeeds once it's empty.
            let _ = std::fs::remove_dir(staging);
        }
    }
}

pub(crate) fn hook_io(fault: Fault, what: &str) -> Result<(), SwapStop> {
    match fault {
        Fault::None => Ok(()),
        Fault::Fail => Err(SwapStop::Failed(InstallError::io(
            what,
            &std::io::Error::other("injected failure"),
        ))),
        Fault::Crash => Err(SwapStop::Crashed),
    }
}

/// How a swap ended early.
#[derive(Debug)]
pub(crate) enum SwapStop {
    Failed(InstallError),
    /// Test-only: the simulated process died mid-swap.
    Crashed,
}

/// Replaces `current` (the addon's folders now) and any existing folder of the release with
/// the release's `new` folders from `op`. On failure, everything moved is put back.
pub(crate) fn swap(
    addons_dir: &Path,
    op: &Operation,
    current: &[String],
    new: &[String],
    hook: &dyn Fn(Step) -> Fault,
) -> Result<(), SwapStop> {
    let mut old: Vec<String> = current.to_vec();
    for name in new {
        if !old.iter().any(|o| o.eq_ignore_ascii_case(name)) && addons_dir.join(name).exists() {
            old.push(name.clone());
        }
    }
    let journal = Journal {
        old: old.clone(),
        new: new.to_vec(),
    };
    hook_io(hook(Step::Journal), "writing the install journal")?;
    write_journal(&op.dir, &journal).map_err(SwapStop::Failed)?;
    std::fs::create_dir_all(op.dir.join("old"))
        .map_err(|e| SwapStop::Failed(InstallError::io("staging the old version", &e)))?;

    let mut moved_out: Vec<&str> = Vec::new();
    let mut moved_in: Vec<&str> = Vec::new();
    let result = (|| {
        for name in &old {
            let from = addons_dir.join(name);
            if !from.exists() {
                continue;
            }
            hook_io(hook(Step::MoveOut), "moving the old version aside")?;
            std::fs::rename(&from, op.dir.join("old").join(name)).map_err(|e| {
                SwapStop::Failed(InstallError::io("moving the old version aside", &e))
            })?;
            moved_out.push(name);
        }
        for name in new {
            hook_io(hook(Step::MoveIn), "moving the new version in")?;
            std::fs::rename(op.new_dir().join(name), addons_dir.join(name))
                .map_err(|e| SwapStop::Failed(InstallError::io("moving the new version in", &e)))?;
            moved_in.push(name);
        }
        Ok(())
    })();
    match result {
        Ok(()) => Ok(()),
        Err(SwapStop::Crashed) => Err(SwapStop::Crashed),
        Err(SwapStop::Failed(e)) => {
            // Undo in reverse: new folders back to staging, old folders back in place.
            for name in moved_in.iter().rev() {
                let _ = std::fs::rename(addons_dir.join(name), op.new_dir().join(name));
            }
            for name in moved_out.iter().rev() {
                let _ = std::fs::rename(op.dir.join("old").join(name), addons_dir.join(name));
            }
            Err(SwapStop::Failed(e))
        }
    }
}

fn write_journal(dir: &Path, journal: &Journal) -> Result<(), InstallError> {
    let text = serde_json::to_vec(journal)
        .map_err(|e| InstallError::io("writing the install journal", &std::io::Error::other(e)))?;
    let tmp = dir.join(format!("{JOURNAL}.tmp"));
    std::fs::write(&tmp, text).map_err(|e| InstallError::io("writing the install journal", &e))?;
    std::fs::rename(&tmp, dir.join(JOURNAL))
        .map_err(|e| InstallError::io("writing the install journal", &e))
}

/// Undoes interrupted swaps and removes leftover staging in `addons_dir`. Returns how many
/// interrupted swaps were undone.
///
/// For each operation with a journal: every folder in `old/` goes back, replacing whatever is
/// in `AddOns` under that name (the new version, half-swapped). Release folders that didn't
/// exist before (not in the journal's `old`) are removed. Operations without a journal never
/// started swapping; they're simply deleted.
///
/// # Errors
///
/// Fails if a folder can't be moved back. The operation folder is then kept, so a later start
/// can try again and nothing is lost.
pub fn recover(addons_dir: &Path) -> Result<usize, InstallError> {
    let staging = addons_dir.join(STAGING);
    let Ok(entries) = std::fs::read_dir(&staging) else {
        return Ok(0);
    };
    let mut undone = 0;
    for entry in entries.flatten() {
        let dir = entry.path();
        if !dir.is_dir() {
            let _ = std::fs::remove_file(&dir);
            continue;
        }
        let journal: Option<Journal> = std::fs::read(dir.join(JOURNAL))
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok());
        if let Some(journal) = &journal
            && !journal
                .old
                .iter()
                .chain(&journal.new)
                .all(|n| is_folder_name(n))
        {
            // Only Addonium writes journals, so this one is corrupt or was edited. Its names could
            // point outside AddOns: leave the operation exactly as it is rather than act on them.
            continue;
        }
        if let Some(journal) = journal {
            let old_dir = dir.join("old");
            for name in &journal.old {
                let saved = old_dir.join(name);
                if saved.exists() {
                    let live = addons_dir.join(name);
                    if live.exists() {
                        std::fs::remove_dir_all(&live).map_err(|e| {
                            InstallError::io("recovering an interrupted install", &e)
                        })?;
                    }
                    std::fs::rename(&saved, &live)
                        .map_err(|e| InstallError::io("recovering an interrupted install", &e))?;
                }
            }
            for name in &journal.new {
                let existed = journal.old.iter().any(|o| o.eq_ignore_ascii_case(name));
                let live = addons_dir.join(name);
                if !existed && live.exists() {
                    std::fs::remove_dir_all(&live)
                        .map_err(|e| InstallError::io("recovering an interrupted install", &e))?;
                }
            }
            undone += 1;
        }
        std::fs::remove_dir_all(&dir)
            .map_err(|e| InstallError::io("removing leftover staging", &e))?;
    }
    let _ = std::fs::remove_dir(&staging);
    Ok(undone)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::collections::BTreeMap;

    /// Every file under `dir` (relative path → contents), skipping staging.
    fn snapshot(dir: &Path) -> BTreeMap<String, Vec<u8>> {
        fn walk(base: &Path, dir: &Path, out: &mut BTreeMap<String, Vec<u8>>) {
            for entry in std::fs::read_dir(dir).expect("read dir").flatten() {
                let path = entry.path();
                if path.file_name().and_then(|n| n.to_str()) == Some(STAGING) {
                    continue;
                }
                if path.is_dir() {
                    walk(base, &path, out);
                } else {
                    let rel = path
                        .strip_prefix(base)
                        .expect("inside")
                        .to_string_lossy()
                        .into_owned();
                    out.insert(rel, std::fs::read(&path).expect("read"));
                }
            }
        }
        let mut out = BTreeMap::new();
        walk(dir, dir, &mut out);
        out
    }

    fn write(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        std::fs::write(path, text).expect("write");
    }

    /// AddOns with the addon `Meters` (two folders), another addon, and a staged release that
    /// drops `Meters_Old`, keeps `Meters` and adds `Meters_New`.
    fn setup() -> (tempfile::TempDir, PathBuf, Operation) {
        let dir = tempfile::tempdir().expect("tempdir");
        let addons = dir.path().join("AddOns");
        write(&addons.join("Meters/Meters.toc"), "## Version: 1.0");
        write(&addons.join("Meters_Old/Meters_Old.toc"), "old");
        write(&addons.join("Other/Other.toc"), "other");
        let op = Operation::create(&addons).expect("op");
        write(&op.new_dir().join("Meters/Meters.toc"), "## Version: 2.0");
        write(&op.new_dir().join("Meters_New/Meters_New.toc"), "new");
        (dir, addons, op)
    }

    fn current() -> Vec<String> {
        vec!["Meters".to_owned(), "Meters_Old".to_owned()]
    }

    fn release() -> Vec<String> {
        vec!["Meters".to_owned(), "Meters_New".to_owned()]
    }

    #[test]
    fn swaps_the_folders() {
        let (_dir, addons, op) = setup();
        swap(&addons, &op, &current(), &release(), &|_| Fault::None).expect("swap");
        op.discard();
        let after = snapshot(&addons);
        assert_eq!(
            after.keys().map(String::as_str).collect::<Vec<_>>(),
            vec![
                "Meters/Meters.toc",
                "Meters_New/Meters_New.toc",
                "Other/Other.toc"
            ]
        );
        assert_eq!(after["Meters/Meters.toc"], b"## Version: 2.0");
        assert!(!addons.join(STAGING).exists(), "staging is cleaned up");
    }

    /// Fails, then crashes, at every hook call in turn: the old version is always intact
    /// afterwards (after recovery, for crashes).
    #[test]
    fn every_failure_or_crash_leaves_the_old_version() {
        let (_d, addons, op) = setup();
        let before = snapshot(&addons);
        let calls = Cell::new(0);
        swap(&addons, &op, &current(), &release(), &|_| {
            calls.set(calls.get() + 1);
            Fault::None
        })
        .expect("dry run");
        let total = calls.get();
        assert!(total >= 4, "journal, two moves out, two moves in");

        for fault in [Fault::Fail, Fault::Crash] {
            for at in 0..total {
                let (_d, addons, op) = setup();
                let n = Cell::new(0);
                let hook = |_: Step| {
                    let i = n.get();
                    n.set(i + 1);
                    if i == at { fault } else { Fault::None }
                };
                let result = swap(&addons, &op, &current(), &release(), &hook);
                match (fault, result) {
                    (Fault::Fail, Err(SwapStop::Failed(_))) => op.discard(),
                    (Fault::Crash, Err(SwapStop::Crashed)) => {
                        recover(&addons).expect("recover");
                    }
                    (_, other) => panic!("{fault:?} at {at}: {other:?}"),
                }
                assert_eq!(snapshot(&addons), before, "{fault:?} at step {at}");
                assert!(!addons.join(STAGING).exists(), "{fault:?} at step {at}");
            }
        }
    }

    #[test]
    fn recovery_leaves_a_journal_with_unsafe_names_alone() {
        for bad in ["", "..", "../Outside", ".addonium", "a/b"] {
            let (_d, addons, op) = setup();
            let outside = addons.parent().expect("parent").join("Outside");
            write(&outside.join("keep.txt"), "mine");
            let journal = Journal {
                old: vec!["Meters".to_owned(), bad.to_owned()],
                new: vec!["Meters".to_owned()],
            };
            write_journal(&op.dir, &journal).expect("journal");
            let before = snapshot(&addons);
            drop(op);
            assert_eq!(recover(&addons).expect("recover"), 0, "{bad:?}");
            assert_eq!(snapshot(&addons), before, "{bad:?}");
            assert!(outside.join("keep.txt").is_file());
        }
    }

    #[test]
    fn recovery_ignores_staging_without_a_journal() {
        let (_d, addons, op) = setup();
        let before = snapshot(&addons);
        drop(op);
        assert_eq!(recover(&addons).expect("recover"), 0);
        assert_eq!(snapshot(&addons), before);
        assert!(!addons.join(STAGING).exists());
        assert_eq!(recover(&addons).expect("nothing to do"), 0);
    }
}
