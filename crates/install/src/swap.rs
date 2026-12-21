//! Swaps an addon's folders for a release's, atomically per folder, with a journal so an
//! interrupted swap is undone at the next start (ADR-0013).
//!
//! An operation lives in `AddOns/.addonium/<op>/`: `new/` holds the extracted release, `old/`
//! receives the folders it replaces, and `journal.json` lists both sets. Every move is a
//! `rename` within one volume. A swap the app will record writes its receipt
//! (`AddOns/.addonium/receipts/<op>.json`, see [`crate::receipt`]) after the last move, before
//! the swap is committed.
//!
//! The journal is synced to disk, with its folder, before the first move, and recovery deletes
//! an operation only when doing so can't lose an addon: never one whose `old/` holds folders
//! unless a readable journal says how to put them back.

use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::receipt::{self, RECEIPTS, Receipt};
use crate::{InstallError, is_folder_name, sync_dir};

/// The staging folder inside `Interface/AddOns`.
pub(crate) const STAGING: &str = ".addonium";
pub(crate) const JOURNAL: &str = "journal.json";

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
    /// Writing the receipt, after the last move (only when there is one).
    Receipt,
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

    /// The operation's folder name, which also names its receipt.
    pub(crate) fn id(&self) -> String {
        self.dir
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default()
            .to_owned()
    }

    /// Marks a finished swap as done: without its journal, [`recover`] no longer undoes it, so
    /// `old/` can be moved elsewhere safely. The deletion is synced before anything leaves
    /// `old/`.
    pub(crate) fn commit(&self) -> Result<(), InstallError> {
        match std::fs::remove_file(self.dir.join(JOURNAL)) {
            Ok(()) => {
                sync_dir(&self.dir).map_err(|e| InstallError::io("finishing the install", &e))
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(InstallError::io("finishing the install", &e)),
        }
    }

    /// Deletes the operation folder (after a committed success, or after undoing a failure).
    ///
    /// An uncommitted swap whose `old/` still holds folders (undoing a failure couldn't move
    /// them all back) is left for [`recover`] instead: those folders may be the only copy of the
    /// addon.
    pub(crate) fn discard(self) {
        if self.dir.join(JOURNAL).exists() && !is_empty_or_absent(&self.dir.join("old")) {
            return;
        }
        let _ = std::fs::remove_dir_all(&self.dir);
        if let Some(staging) = self.dir.parent() {
            // Only succeeds once it's empty.
            let _ = std::fs::remove_dir(staging);
        }
    }
}

/// Whether `dir` doesn't exist or has no entries. A folder that can't be read counts as not
/// empty, so nothing is deleted on a guess.
fn is_empty_or_absent(dir: &Path) -> bool {
    match std::fs::read_dir(dir) {
        Ok(mut entries) => entries.next().is_none(),
        Err(e) => e.kind() == std::io::ErrorKind::NotFound,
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
/// the release's `new` folders from `op`, then writes `receipt`, if any. On failure, everything
/// moved is put back.
pub(crate) fn swap(
    addons_dir: &Path,
    op: &Operation,
    current: &[String],
    new: &[String],
    receipt: Option<&Receipt>,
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
        if let Some(receipt) = receipt {
            hook_io(hook(Step::Receipt), "writing the install receipt")?;
            receipt::write(addons_dir, &op.id(), receipt).map_err(SwapStop::Failed)?;
        }
        Ok(())
    })();
    match result {
        Ok(()) => Ok(()),
        Err(SwapStop::Crashed) => Err(SwapStop::Crashed),
        Err(SwapStop::Failed(e)) => {
            let _ = receipt::remove(addons_dir, &op.id());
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

/// Writes the journal durably: to a temporary file, synced, renamed into place, then the
/// operation folder (holding the new name) and the staging folder (holding the operation) are
/// synced. Only then may live folders move, so after a power loss a moved folder always has a
/// complete journal saying where it came from.
fn write_journal(dir: &Path, journal: &Journal) -> Result<(), InstallError> {
    let io = |e: &std::io::Error| InstallError::io("writing the install journal", e);
    let text = serde_json::to_vec(journal).map_err(|e| io(&std::io::Error::other(e)))?;
    let tmp = dir.join(format!("{JOURNAL}.tmp"));
    let mut file = std::fs::File::create(&tmp).map_err(|e| io(&e))?;
    file.write_all(&text).map_err(|e| io(&e))?;
    file.sync_all().map_err(|e| io(&e))?;
    drop(file);
    std::fs::rename(&tmp, dir.join(JOURNAL)).map_err(|e| io(&e))?;
    sync_dir(dir).map_err(|e| io(&e))?;
    if let Some(staging) = dir.parent() {
        sync_dir(staging).map_err(|e| io(&e))?;
    }
    Ok(())
}

/// What [`recover`] did.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Recovery {
    /// Interrupted swaps that were undone.
    pub undone: usize,
    /// Operation folders left exactly as they were, because acting on them could lose an addon:
    /// a journal that can't be read, isn't valid or names something other than a plain folder,
    /// or no journal while `old/` holds folders. They may hold the only copy of an addon's
    /// previous version; the app tells the user where they are.
    pub left_alone: Vec<PathBuf>,
}

/// An operation's journal, as found on disk.
enum Found {
    Journal(Journal),
    Missing,
    /// It exists but can't be read, isn't valid, or names something unsafe.
    Unusable,
}

fn read_journal(dir: &Path) -> Found {
    let bytes = match std::fs::read(dir.join(JOURNAL)) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Found::Missing,
        Err(_) => return Found::Unusable,
    };
    match serde_json::from_slice::<Journal>(&bytes) {
        // Only Addonium writes journals, so names other than plain folder names mean it's corrupt
        // or was edited. They could point outside AddOns: never act on them.
        Ok(journal)
            if journal
                .old
                .iter()
                .chain(&journal.new)
                .all(|n| is_folder_name(n)) =>
        {
            Found::Journal(journal)
        }
        _ => Found::Unusable,
    }
}

/// Undoes interrupted swaps and removes leftover staging in `addons_dir`.
///
/// - An operation with a journal had started swapping: every folder in `old/` goes back,
///   replacing whatever is in `AddOns` under that name (the new version, half-swapped). Release
///   folders that didn't exist before (not in the journal's `old`) are removed, and the swap's
///   receipt, if any, is deleted.
/// - An operation without a journal either never started swapping (`old/` absent or empty) and
///   is deleted, or finished and was committed but its cleanup was cut short (`old/` holds the
///   replaced version). The second kind is left alone and reported, since a journal lost any
///   other way would look the same and its `old/` could be the only copy of the addon.
/// - A journal that exists but can't be read or parsed, or names anything but plain folder
///   names, leaves its operation untouched and reported.
///
/// # Errors
///
/// Fails if a folder can't be moved back. The operation folder is then kept, so a later start
/// can try again and nothing is lost.
pub fn recover(addons_dir: &Path) -> Result<Recovery, InstallError> {
    let staging = addons_dir.join(STAGING);
    let Ok(entries) = std::fs::read_dir(&staging) else {
        return Ok(Recovery::default());
    };
    let mut recovery = Recovery::default();
    for entry in entries.flatten() {
        let dir = entry.path();
        if entry.file_name() == RECEIPTS {
            continue;
        }
        if !dir.is_dir() {
            let _ = std::fs::remove_file(&dir);
            continue;
        }
        match read_journal(&dir) {
            Found::Unusable => {
                recovery.left_alone.push(dir);
                continue;
            }
            Found::Missing => {
                if !is_empty_or_absent(&dir.join("old")) {
                    recovery.left_alone.push(dir);
                    continue;
                }
            }
            Found::Journal(journal) => {
                undo(addons_dir, &dir, &journal)?;
                // The swap didn't happen after all: its receipt, if it got that far, is void.
                if let Some(id) = dir.file_name().and_then(|n| n.to_str()) {
                    receipt::remove(addons_dir, id)?;
                }
                recovery.undone += 1;
            }
        }
        std::fs::remove_dir_all(&dir)
            .map_err(|e| InstallError::io("removing leftover staging", &e))?;
    }
    let _ = std::fs::remove_dir(&staging);
    Ok(recovery)
}

/// Puts an interrupted swap's `old/` folders back and removes the release folders it added.
fn undo(addons_dir: &Path, dir: &Path, journal: &Journal) -> Result<(), InstallError> {
    let io = |e: &std::io::Error| InstallError::io("recovering an interrupted install", e);
    let old_dir = dir.join("old");
    for name in &journal.old {
        let saved = old_dir.join(name);
        if saved.exists() {
            let live = addons_dir.join(name);
            if live.exists() {
                std::fs::remove_dir_all(&live).map_err(|e| io(&e))?;
            }
            std::fs::rename(&saved, &live).map_err(|e| io(&e))?;
        }
    }
    for name in &journal.new {
        let existed = journal.old.iter().any(|o| o.eq_ignore_ascii_case(name));
        let live = addons_dir.join(name);
        if !existed && live.exists() {
            std::fs::remove_dir_all(&live).map_err(|e| io(&e))?;
        }
    }
    Ok(())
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
        swap(&addons, &op, &current(), &release(), None, &|_| Fault::None).expect("swap");
        op.commit().expect("commit");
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
        swap(&addons, &op, &current(), &release(), None, &|_| {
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
                let result = swap(&addons, &op, &current(), &release(), None, &hook);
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
            let dir = op.dir.clone();
            let recovery = recover(&addons).expect("recover");
            assert_eq!(recovery.undone, 0, "{bad:?}");
            assert_eq!(recovery.left_alone, vec![dir.clone()], "{bad:?}");
            assert_eq!(snapshot(&addons), before, "{bad:?}");
            assert!(dir.join(JOURNAL).is_file(), "{bad:?}");
            assert!(outside.join("keep.txt").is_file());
        }
    }

    #[test]
    fn recovery_ignores_staging_without_a_journal() {
        let (_d, addons, op) = setup();
        let before = snapshot(&addons);
        drop(op);
        assert_eq!(recover(&addons).expect("recover"), Recovery::default());
        assert_eq!(snapshot(&addons), before);
        assert!(!addons.join(STAGING).exists());
        assert_eq!(
            recover(&addons).expect("nothing to do"),
            Recovery::default()
        );
    }

    /// Crashes a swap after it moved everything, so `old/` holds the previous version, then
    /// replaces the journal with `damage` (or deletes it, for `None`).
    fn crashed_swap(damage: Option<&[u8]>) -> (tempfile::TempDir, PathBuf, PathBuf) {
        let (d, addons, op) = setup();
        let hook = |step: Step| {
            if step == Step::MoveIn {
                Fault::Crash
            } else {
                Fault::None
            }
        };
        assert!(matches!(
            swap(&addons, &op, &current(), &release(), None, &hook),
            Err(SwapStop::Crashed)
        ));
        let journal = op.dir.join(JOURNAL);
        match damage {
            Some(bytes) => std::fs::write(&journal, bytes).expect("damage journal"),
            None => std::fs::remove_file(&journal).expect("delete journal"),
        }
        let dir = op.dir.clone();
        (d, addons, dir)
    }

    /// Every file under the operation's `old/`.
    fn saved(dir: &Path) -> BTreeMap<String, Vec<u8>> {
        snapshot(&dir.join("old"))
    }

    #[test]
    fn a_damaged_journal_leaves_the_saved_version_alone() {
        let truncated: &[u8] = br#"{"old":["Meters","Meters_"#;
        for damage in [truncated, b"not json at all", b"", b"{\"old\":1}"] {
            let (_d, addons, dir) = crashed_swap(Some(damage));
            let before = saved(&dir);
            assert!(
                before.contains_key("Meters/Meters.toc"),
                "the swap moved it"
            );
            let live = snapshot(&addons);
            let recovery = recover(&addons).expect("recover");
            assert_eq!(recovery.undone, 0);
            assert_eq!(recovery.left_alone, vec![dir.clone()]);
            assert_eq!(saved(&dir), before, "{damage:?}");
            assert_eq!(snapshot(&addons), live, "{damage:?}");
            assert_eq!(std::fs::read(dir.join(JOURNAL)).expect("kept"), damage);
            // Still there on the next start.
            assert_eq!(
                recover(&addons).expect("again").left_alone,
                vec![dir.clone()]
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn an_unreadable_journal_leaves_the_saved_version_alone() {
        use std::os::unix::fs::PermissionsExt;
        let (_d, addons, dir) = crashed_swap(Some(b"{}"));
        let journal = dir.join(JOURNAL);
        std::fs::set_permissions(&journal, std::fs::Permissions::from_mode(0o000)).expect("chmod");
        if std::fs::read(&journal).is_ok() {
            // Running as root: permissions don't stop reading, so there's nothing to test.
            return;
        }
        let before = saved(&dir);
        let recovery = recover(&addons).expect("recover");
        std::fs::set_permissions(&journal, std::fs::Permissions::from_mode(0o600))
            .expect("chmod back");
        assert_eq!(recovery.left_alone, vec![dir.clone()]);
        assert_eq!(saved(&dir), before);
        assert!(journal.is_file());
    }

    #[test]
    fn a_missing_journal_with_saved_folders_leaves_them_alone() {
        let (_d, addons, dir) = crashed_swap(None);
        let before = saved(&dir);
        assert!(!before.is_empty());
        let recovery = recover(&addons).expect("recover");
        assert_eq!(recovery.undone, 0);
        assert_eq!(recovery.left_alone, vec![dir.clone()]);
        assert_eq!(saved(&dir), before);
    }

    #[test]
    fn a_missing_journal_with_an_empty_or_absent_old_folder_is_cleaned_up() {
        for make_old in [false, true] {
            let (_d, addons, op) = setup();
            if make_old {
                std::fs::create_dir(op.dir.join("old")).expect("old");
            }
            // A journal write cut short leaves only its temporary file.
            std::fs::write(op.dir.join(format!("{JOURNAL}.tmp")), b"{").expect("tmp");
            let before = snapshot(&addons);
            assert_eq!(recover(&addons).expect("recover"), Recovery::default());
            assert_eq!(snapshot(&addons), before);
            assert!(!addons.join(STAGING).exists(), "old/ made: {make_old}");
        }
    }

    #[test]
    fn the_journal_is_on_disk_before_anything_moves() {
        let (_d, addons, op) = setup();
        let hook = |step: Step| {
            if step == Step::MoveOut {
                // Nothing has moved yet; the journal must be complete and valid already.
                let journal: Journal =
                    serde_json::from_slice(&std::fs::read(op.dir.join(JOURNAL)).expect("read"))
                        .expect("valid");
                assert_eq!(journal.new, release());
                assert!(!op.dir.join(format!("{JOURNAL}.tmp")).exists());
            }
            Fault::None
        };
        swap(&addons, &op, &current(), &release(), None, &hook).expect("swap");
    }

    fn a_receipt() -> Receipt {
        Receipt::new(
            &receipt::Origin {
                addon: "Meters".to_owned(),
                source: addonium_core::Source::Wowinterface,
                project_id: "7".to_owned(),
                rolled_back: false,
                new: false,
            },
            ("r2", "2.0"),
            "Meters",
            &release(),
            Some("2.0".to_owned()),
        )
    }

    /// The receipt is on disk once the folders have moved and before the commit. A crash before
    /// the commit undoes the swap and voids the receipt; after it, the receipt survives.
    #[test]
    fn the_receipt_comes_before_the_commit_and_dies_with_an_undo() {
        let (_d, addons, op) = setup();
        let before = snapshot(&addons);
        swap(
            &addons,
            &op,
            &current(),
            &release(),
            Some(&a_receipt()),
            &|_| Fault::None,
        )
        .expect("swap");
        assert!(op.dir.join(JOURNAL).is_file(), "not committed yet");
        assert_eq!(
            receipt::pending(&addons).len(),
            0,
            "uncommitted: not applied"
        );
        assert!(
            addons
                .join(STAGING)
                .join(RECEIPTS)
                .join(format!("{}.json", op.id()))
                .is_file()
        );
        // Crash before the commit.
        assert_eq!(recover(&addons).expect("recover").undone, 1);
        assert_eq!(snapshot(&addons), before);
        assert!(
            !addons.join(STAGING).exists(),
            "receipt deleted with the undo"
        );

        let (_d, addons, op) = setup();
        swap(
            &addons,
            &op,
            &current(),
            &release(),
            Some(&a_receipt()),
            &|_| Fault::None,
        )
        .expect("swap");
        op.commit().expect("commit");
        // Crash before the cleanup: the new version stays, and so does its receipt.
        let after = snapshot(&addons);
        let recovery = recover(&addons).expect("recover");
        assert_eq!(recovery.left_alone, vec![op.dir.clone()]);
        assert_eq!(snapshot(&addons), after);
        let pending = receipt::pending(&addons);
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].0, op.id());
        assert_eq!(pending[0].1.release_id, "r2");
    }

    /// Undoing a failed swap that couldn't move the old version back never deletes it.
    #[test]
    fn discarding_an_uncommitted_swap_keeps_saved_folders() {
        let (_d, addons, dir) = crashed_swap(Some(
            br#"{"old":["Meters","Meters_Old"],"new":["Meters","Meters_New"]}"#,
        ));
        let before = saved(&dir);
        Operation { dir: dir.clone() }.discard();
        assert_eq!(saved(&dir), before, "left for recover");
        assert_eq!(recover(&addons).expect("recover").undone, 1);
        assert!(!addons.join(STAGING).exists());

        // Once committed, discarding deletes it.
        let (_d, _addons, op) = setup();
        write_journal(
            &op.dir,
            &Journal {
                old: current(),
                new: release(),
            },
        )
        .expect("journal");
        write(&op.dir.join("old/Meters/Meters.toc"), "replaced");
        op.commit().expect("commit");
        let dir = op.dir.clone();
        op.discard();
        assert!(!dir.exists());
    }
}
