//! Restores a game version's `WTF` folder from one of its backups (#195), atomically.
//!
//! 1. Leftovers of an interrupted restore are finished or undone ([`recover`]).
//! 2. The backup's `WTF/` folder is extracted into `<game_dir>/.addonium-restore/new/`, next to
//!    `WTF` and so on the same volume. Entries are checked like addon archives (no absolute
//!    paths, no `..`, no symbolic links, capped entries and bytes); nothing outside `WTF/` is
//!    written.
//!    The extracted files are written to disk (synced) before anything else happens.
//! 3. The current `WTF` is backed up, like before addon changes, but older backups are only
//!    rotated out once the restore has succeeded, and never the backup being restored.
//! 4. `WTF` is renamed to `.addonium-restore/old`, then `new` is renamed to `WTF`.
//! 5. The staging folder, with the previous `WTF` in it, is deleted.
//!
//! Refused before anything changes: a `WTF` that is a link, or that contains links (backups skip
//! links, so they would be lost), and a backup folder inside `WTF` (it would be moved away with
//! the previous `WTF`).
//!
//! A failure at any step leaves the current `WTF` as it was: before step 4 nothing has touched
//! it, and a failed step 4 renames it back. If the app stops between the two renames, or that
//! rename back fails too, it stays whole in the staging folder and the next restore (or the next
//! start) moves it back.
//!
//! The game should not be running: it rewrites `WTF` when it quits. There is no game detection
//! yet, so the app asks the user to quit it first.

use std::path::Path;

use crate::InstallError;
use crate::backup::{Backup, WTF_LOCK, is_inside, rotate, take_locked};
use crate::extract::{Limits, extract_folder};
use crate::swap::{Fault, SwapStop, hook_io};

/// The staging folder inside the game version's folder.
const STAGING: &str = ".addonium-restore";

/// A point in a restore where tests can inject a failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Step {
    Extract,
    BackUp,
    MoveAside,
    MoveIn,
    /// After the swap, before the staging folder is deleted. Only [`Fault::Crash`] applies:
    /// the restore has already succeeded.
    Finish,
}

/// Replaces `<game_dir>/WTF` with the `WTF` folder in `backup`, after backing up the current
/// one into `backups` (keeping the newest `keep` there, and `backup` itself). Returns the backup
/// it took, or `None` when there was no `WTF` to back up.
///
/// # Errors
///
/// Fails if the backup is unsafe or damaged ([`InstallError::BadBackup`]), if `WTF` is a link
/// ([`InstallError::WtfIsLink`]), if the current `WTF` can't be backed up, or if a folder can't
/// be moved. The current `WTF` is then still in place, except in one case: the backup couldn't
/// be moved in and the current `WTF` couldn't be moved back
/// ([`InstallError::RestoreIncomplete`]). It's then kept whole next to where it was.
pub fn restore_wtf(
    game_dir: &Path,
    backup: &Path,
    backups: &Path,
    keep: u8,
    now_secs: u64,
) -> Result<Option<Backup>, InstallError> {
    match restore_with(
        game_dir,
        backup,
        backups,
        keep,
        now_secs,
        Limits::default(),
        &|_| Fault::None,
    ) {
        Ok(taken) => Ok(taken),
        Err(SwapStop::Failed(e)) => Err(e),
        // Only test hooks crash.
        Err(SwapStop::Crashed) => Err(InstallError::io(
            "restoring the backup",
            &std::io::Error::other("interrupted"),
        )),
    }
}

pub(crate) fn restore_with(
    game_dir: &Path,
    backup: &Path,
    backups: &Path,
    keep: u8,
    now_secs: u64,
    limits: Limits,
    hook: &dyn Fn(Step) -> Fault,
) -> Result<Option<Backup>, SwapStop> {
    let _lock = WTF_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    recover_locked(game_dir).map_err(SwapStop::Failed)?;

    let wtf = game_dir.join("WTF");
    let had_wtf = match std::fs::symlink_metadata(&wtf) {
        Ok(meta) if meta.is_dir() => true,
        Ok(_) => return Err(SwapStop::Failed(InstallError::WtfIsLink)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
        Err(e) => return Err(SwapStop::Failed(InstallError::io("reading WTF", &e))),
    };
    let staging = game_dir.join(STAGING);
    if is_inside(backups, &wtf) || is_inside(backups, &staging) {
        return Err(SwapStop::Failed(InstallError::BackupInsideWtf));
    }
    if had_wtf
        && has_links(&wtf).map_err(|e| SwapStop::Failed(InstallError::io("reading WTF", &e)))?
    {
        return Err(SwapStop::Failed(InstallError::WtfHasLinks));
    }

    let new = staging.join("new");
    let old = staging.join("old");
    std::fs::create_dir(&staging)
        .and_then(|()| std::fs::create_dir(&new))
        .map_err(|e| {
            discard(&staging);
            SwapStop::Failed(InstallError::io("creating the restore folder", &e))
        })?;

    // Nothing has touched WTF until the swap: a failure here only removes the staging.
    let prepared = (|| {
        hook_io(hook(Step::Extract), "extracting the backup")?;
        extract_folder(backup, "WTF", &new, limits).map_err(|e| {
            SwapStop::Failed(match e {
                InstallError::BadArchive(why) => InstallError::BadBackup(why),
                other => other,
            })
        })?;
        sync_tree(&new)
            .map_err(|e| SwapStop::Failed(InstallError::io("saving the restored settings", &e)))?;
        hook_io(hook(Step::BackUp), "backing up WTF")?;
        take_locked(game_dir, backups, now_secs).map_err(SwapStop::Failed)
    })();
    let taken = match prepared {
        Ok(taken) => taken,
        Err(SwapStop::Crashed) => return Err(SwapStop::Crashed),
        Err(failed) => {
            discard(&staging);
            return Err(failed);
        }
    };

    if had_wtf {
        let aside = hook_io(hook(Step::MoveAside), "moving WTF aside").and_then(|()| {
            std::fs::rename(&wtf, &old)
                .map_err(|e| SwapStop::Failed(InstallError::io("moving WTF aside", &e)))
        });
        match aside {
            Ok(()) => {}
            Err(SwapStop::Crashed) => return Err(SwapStop::Crashed),
            Err(failed) => {
                discard(&staging);
                return Err(failed);
            }
        }
    }
    let moved_in = hook_io(hook(Step::MoveIn), "moving the backup in").and_then(|()| {
        std::fs::rename(&new, &wtf)
            .map_err(|e| SwapStop::Failed(InstallError::io("moving the backup in", &e)))
    });
    match moved_in {
        Ok(()) => {}
        Err(SwapStop::Crashed) => return Err(SwapStop::Crashed),
        Err(SwapStop::Failed(e)) => {
            if had_wtf && std::fs::rename(&old, &wtf).is_err() {
                // The previous WTF stays in the staging folder, where `recover` finds it.
                return Err(SwapStop::Failed(InstallError::RestoreIncomplete {
                    why: e.to_string(),
                    kept: old.display().to_string(),
                }));
            }
            discard(&staging);
            return Err(SwapStop::Failed(e));
        }
    }

    // The swap must reach the disk before the previous WTF is deleted. A failure here doesn't
    // undo the restore: the previous WTF is still in the staging folder until the next step.
    let _ = crate::sync_dir(game_dir);
    if hook(Step::Finish) == Fault::Crash {
        return Err(SwapStop::Crashed);
    }
    discard(&staging);
    // Only now that the restore succeeded may older backups make way for the one just taken.
    rotate(backups, keep, Some(backup));
    Ok(taken)
}

/// Whether anything inside `dir` is a symbolic link. Links are never followed.
fn has_links(dir: &Path) -> std::io::Result<bool> {
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        if kind.is_symlink() || (kind.is_dir() && has_links(&entry.path())?) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Writes every file and folder under `dir` to disk.
fn sync_tree(dir: &Path) -> std::io::Result<()> {
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        if kind.is_dir() {
            sync_tree(&entry.path())?;
        } else if kind.is_file() {
            std::fs::File::open(entry.path())?.sync_all()?;
        }
    }
    crate::sync_dir(dir)
}

/// Finishes or undoes a restore that was interrupted in `game_dir`. Returns whether the previous
/// `WTF` was moved back.
///
/// - The previous `WTF` is in `old/` and the backup still in `new/`: the app stopped between
///   the two renames, so `old/` goes back to `WTF`.
/// - `old/` is there but `new/` isn't: the restore finished, and only its cleanup was cut short.
/// - No `old/`: `WTF` was never moved.
///
/// In every case the staging folder is then deleted.
///
/// # Errors
///
/// Fails if a folder can't be moved or deleted. If something has created a new `WTF` while the
/// previous one is still in `old/`, nothing is changed: the staging folder is kept, with the
/// previous `WTF` in it.
pub fn recover(game_dir: &Path) -> Result<bool, InstallError> {
    let _lock = WTF_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    recover_locked(game_dir)
}

/// [`recover`] with [`WTF_LOCK`] already held.
fn recover_locked(game_dir: &Path) -> Result<bool, InstallError> {
    let staging = game_dir.join(STAGING);
    match std::fs::symlink_metadata(&staging) {
        Ok(meta) if meta.is_dir() => {}
        Ok(_) => {
            std::fs::remove_file(&staging)
                .map_err(|e| InstallError::io("removing a leftover restore", &e))?;
            return Ok(false);
        }
        Err(_) => return Ok(false),
    }
    let old = staging.join("old");
    let new = staging.join("new");
    let wtf = game_dir.join("WTF");
    let mut moved_back = false;
    if old.exists() && new.exists() {
        if std::fs::symlink_metadata(&wtf).is_ok() {
            return Err(InstallError::io(
                "finishing an interrupted restore",
                &std::io::Error::other(format!(
                    "a new WTF folder was created; your previous one is in {}",
                    old.display()
                )),
            ));
        }
        std::fs::rename(&old, &wtf)
            .map_err(|e| InstallError::io("finishing an interrupted restore", &e))?;
        moved_back = true;
    }
    std::fs::remove_dir_all(&staging)
        .map_err(|e| InstallError::io("removing a leftover restore", &e))?;
    Ok(moved_back)
}

fn discard(staging: &Path) {
    let _ = std::fs::remove_dir_all(staging);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backup::{back_up_wtf, list};
    use crate::extract::tests::zip_of;
    use std::cell::Cell;
    use std::collections::BTreeMap;
    use std::path::PathBuf;

    const NOW: u64 = 1_797_782_324; // 2026-12-20T15:58:44Z

    /// Every file and folder under `dir` (relative path → contents; folders end in `/`).
    fn snapshot(dir: &Path) -> BTreeMap<String, Vec<u8>> {
        fn walk(base: &Path, dir: &Path, out: &mut BTreeMap<String, Vec<u8>>) {
            for entry in std::fs::read_dir(dir).expect("read dir").flatten() {
                let path = entry.path();
                let rel = path
                    .strip_prefix(base)
                    .expect("inside")
                    .to_string_lossy()
                    .into_owned();
                if path.is_dir() {
                    out.insert(format!("{rel}/"), Vec::new());
                    walk(base, &path, out);
                } else {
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

    struct Setup {
        _dir: tempfile::TempDir,
        game: PathBuf,
        backups: PathBuf,
        /// A backup of the settings as they were first ("v1").
        chosen: PathBuf,
    }

    impl Setup {
        fn wtf(&self) -> PathBuf {
            self.game.join("WTF")
        }
    }

    /// A game version whose `WTF` was backed up ("v1"), then changed ("v2", a new file and an
    /// empty folder).
    fn setup() -> Setup {
        let dir = tempfile::tempdir().expect("tempdir");
        let game = dir.path().join("_retail_");
        let backups = dir.path().join("backups/_retail_");
        write(
            &game.join("WTF/Account/ME/SavedVariables/Meters.lua"),
            "MetersDB = { v = 1 }",
        );
        write(&game.join("WTF/Config.wtf"), "SET v \"1\"");
        let chosen = back_up_wtf(&game, &backups, 5, NOW - 3600)
            .expect("backup")
            .expect("has WTF")
            .path;
        write(
            &game.join("WTF/Account/ME/SavedVariables/Meters.lua"),
            "MetersDB = { v = 2 }",
        );
        write(
            &game.join("WTF/Account/ME/SavedVariables/New.lua"),
            "NewDB = {}",
        );
        std::fs::create_dir_all(game.join("WTF/Account/ME/Empty")).expect("mkdir");
        Setup {
            _dir: dir,
            game,
            backups,
            chosen,
        }
    }

    fn restore(s: &Setup, hook: &dyn Fn(Step) -> Fault) -> Result<Option<Backup>, SwapStop> {
        restore_with(
            &s.game,
            &s.chosen,
            &s.backups,
            5,
            NOW,
            Limits::default(),
            hook,
        )
    }

    fn v1() -> BTreeMap<String, Vec<u8>> {
        BTreeMap::from([
            ("Account/".to_owned(), Vec::new()),
            ("Account/ME/".to_owned(), Vec::new()),
            ("Account/ME/SavedVariables/".to_owned(), Vec::new()),
            (
                "Account/ME/SavedVariables/Meters.lua".to_owned(),
                b"MetersDB = { v = 1 }".to_vec(),
            ),
            ("Config.wtf".to_owned(), b"SET v \"1\"".to_vec()),
        ])
    }

    #[test]
    fn restores_the_backup_and_backs_up_the_current_settings_first() {
        let s = setup();
        let before = snapshot(&s.wtf());
        let taken = restore(&s, &|_| Fault::None)
            .expect("restore")
            .expect("WTF was backed up");

        assert_eq!(snapshot(&s.wtf()), v1(), "WTF is exactly the backup");
        assert!(!s.game.join(STAGING).exists(), "staging is cleaned up");
        assert_eq!(taken.taken_secs, NOW);
        assert!(s.chosen.exists(), "the restored backup is kept");

        // The backup taken first holds the settings as they were.
        let unpacked = tempfile::tempdir().expect("tempdir");
        extract_folder(&taken.path, "WTF", unpacked.path(), Limits::default()).expect("unpack");
        assert_eq!(snapshot(unpacked.path()), before);
    }

    #[test]
    fn rotation_keeps_the_backup_being_restored() {
        let s = setup();
        for i in 1..=2 {
            back_up_wtf(&s.game, &s.backups, 5, NOW - 3600 + i).expect("newer backup");
        }
        restore_with(
            &s.game,
            &s.chosen,
            &s.backups,
            2,
            NOW,
            Limits::default(),
            &|_| Fault::None,
        )
        .expect("restore");
        let kept: Vec<u64> = list(&s.backups).iter().map(|b| b.taken_secs).collect();
        assert_eq!(kept, vec![NOW, NOW - 3600 + 2, NOW - 3600]);
        assert_eq!(snapshot(&s.wtf()), v1());
    }

    /// Fails, then crashes, at every step in turn. Until the backup is moved in, the current
    /// `WTF` is byte for byte what it was (after recovery, for crashes); after, it's the backup.
    #[test]
    fn every_failure_or_interruption_leaves_the_current_settings() {
        let calls = Cell::new(Vec::new());
        restore(&setup(), &|step| {
            let mut seen = calls.take();
            seen.push(step);
            calls.set(seen);
            Fault::None
        })
        .expect("dry run");
        let steps = calls.take();
        assert_eq!(
            steps,
            vec![
                Step::Extract,
                Step::BackUp,
                Step::MoveAside,
                Step::MoveIn,
                Step::Finish
            ]
        );

        for fault in [Fault::Fail, Fault::Crash] {
            for (at, step) in steps.iter().enumerate() {
                let s = setup();
                let before = snapshot(&s.wtf());
                let n = Cell::new(0);
                let hook = |_: Step| {
                    let i = n.get();
                    n.set(i + 1);
                    if i == at { fault } else { Fault::None }
                };
                let result = restore(&s, &hook);
                let restored = *step == Step::Finish;
                match (fault, result) {
                    (Fault::Fail, Err(SwapStop::Failed(_))) if !restored => {}
                    (Fault::Fail, Ok(_)) if restored => {}
                    (Fault::Crash, Err(SwapStop::Crashed)) => {
                        recover(&s.game).expect("recover");
                    }
                    (_, other) => panic!("{fault:?} at {step:?}: {other:?}"),
                }
                let expected = if restored { v1() } else { before };
                assert_eq!(snapshot(&s.wtf()), expected, "{fault:?} at {step:?}");
                assert!(!s.game.join(STAGING).exists(), "{fault:?} at {step:?}");
            }
        }
    }

    #[test]
    fn a_move_in_that_cant_be_undone_keeps_the_previous_settings() {
        let s = setup();
        let before = snapshot(&s.wtf());
        // Something in the way of `new` → `WTF` after `WTF` is moved aside: the rename fails.
        let hook = |step: Step| {
            if step == Step::MoveIn {
                write(&s.wtf().join("blocker"), "in the way");
            }
            Fault::None
        };
        assert!(matches!(
            restore(&s, &hook),
            Err(SwapStop::Failed(InstallError::RestoreIncomplete { .. }))
        ));
        // The blocker made `WTF` exist again, so the previous one couldn't go back yet; recovery
        // keeps it rather than replace what's there.
        assert!(recover(&s.game).is_err());
        assert!(s.game.join(STAGING).join("old").exists());
        std::fs::remove_dir_all(s.wtf()).expect("remove blocker");
        assert!(recover(&s.game).expect("recover"));
        assert_eq!(snapshot(&s.wtf()), before);
        assert!(!s.game.join(STAGING).exists());
    }

    /// A zip's entries: (path, contents).
    type Entries<'a> = &'a [(&'a str, &'a [u8])];

    #[test]
    fn unsafe_or_foreign_archives_change_nothing() {
        let cases: &[(&str, Entries)] = &[
            ("outside", &[("WTF/", b""), ("WTF/../../evil.lua", b"x")]),
            ("outside", &[("/WTF/Config.wtf", b"x")]),
            (
                "no WTF",
                &[("Config.wtf", b"x"), ("Interface/AddOns/a", b"x")],
            ),
            (
                "twice",
                &[("WTF/Config.wtf", b"x"), ("WTF/config.WTF", b"y")],
            ),
            ("zip", &[]),
        ];
        for (why, entries) in cases {
            let s = setup();
            let before = snapshot(&s.wtf());
            let backups_before = list(&s.backups);
            let bad = s.backups.join("WTF-2026-01-01T00-00-00Z.zip");
            if entries.is_empty() {
                std::fs::write(&bad, b"not a zip").expect("write");
            } else {
                zip_of(&bad, entries);
            }
            let result = restore_with(
                &s.game,
                &bad,
                &s.backups,
                5,
                NOW,
                Limits::default(),
                &|_| Fault::None,
            );
            match result {
                Err(SwapStop::Failed(InstallError::BadBackup(msg))) => {
                    assert!(msg.contains(why), "{why}: {msg}");
                }
                other => panic!("{why}: {other:?}"),
            }
            assert_eq!(snapshot(&s.wtf()), before, "{why}");
            assert!(!s.game.join(STAGING).exists(), "{why}");
            assert!(!s.game.parent().expect("parent").join("evil.lua").exists());
            let mut backups_after = list(&s.backups);
            backups_after.retain(|b| b.path != bad);
            assert_eq!(backups_after, backups_before, "no backup is taken: {why}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn refuses_links_in_the_archive() {
        use std::io::Write;
        let s = setup();
        let before = snapshot(&s.wtf());
        let bad = s.backups.join("WTF-2026-01-01T00-00-00Z.zip");
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&bad).expect("create"));
        let options = zip::write::SimpleFileOptions::default();
        zip.start_file("WTF/Config.wtf", options).expect("file");
        zip.write_all(b"x").expect("data");
        zip.add_symlink("WTF/Account", "/", options).expect("link");
        zip.finish().expect("finish");
        let result = restore_with(
            &s.game,
            &bad,
            &s.backups,
            5,
            NOW,
            Limits::default(),
            &|_| Fault::None,
        );
        assert!(
            matches!(result, Err(SwapStop::Failed(InstallError::BadBackup(ref m))) if m.contains("link")),
            "{result:?}"
        );
        assert_eq!(snapshot(&s.wtf()), before);
    }

    #[test]
    fn only_wtf_is_written_and_caps_apply() {
        let s = setup();
        let mixed = s.backups.join("WTF-2026-01-01T00-00-00Z.zip");
        zip_of(
            &mixed,
            &[
                ("WTF/Config.wtf", b"SET v \"3\""),
                ("Interface/AddOns/Evil/Evil.toc", b"x"),
                ("Evil.txt", b"x"),
            ],
        );
        let run = |limits: Limits| {
            restore_with(&s.game, &mixed, &s.backups, 5, NOW, limits, &|_| {
                Fault::None
            })
        };
        let before = snapshot(&s.wtf());
        assert!(matches!(
            run(Limits {
                entries: 2,
                bytes: 1_000
            }),
            Err(SwapStop::Failed(InstallError::BadBackup(_)))
        ));
        assert!(matches!(
            run(Limits {
                entries: 10,
                bytes: 3
            }),
            Err(SwapStop::Failed(InstallError::BadBackup(_)))
        ));
        assert_eq!(
            snapshot(&s.wtf()),
            before,
            "refused archives change nothing"
        );

        run(Limits::default()).expect("restore");
        assert_eq!(
            snapshot(&s.wtf()),
            BTreeMap::from([("Config.wtf".to_owned(), b"SET v \"3\"".to_vec())])
        );
        assert!(!s.game.join("Interface").exists());
        assert!(!s.game.join("Evil.txt").exists());
    }

    #[test]
    fn restores_when_there_is_no_wtf() {
        let s = setup();
        std::fs::remove_dir_all(s.wtf()).expect("remove WTF");
        let taken = restore(&s, &|_| Fault::None).expect("restore");
        assert_eq!(taken, None, "nothing to back up");
        assert_eq!(snapshot(&s.wtf()), v1());
    }

    #[cfg(unix)]
    #[test]
    fn refuses_a_linked_wtf() {
        let s = setup();
        let elsewhere = s.game.parent().expect("parent").join("SyncedWTF");
        std::fs::rename(s.wtf(), &elsewhere).expect("move");
        std::os::unix::fs::symlink(&elsewhere, s.wtf()).expect("link");
        let before = snapshot(&elsewhere);
        assert!(matches!(
            restore(&s, &|_| Fault::None),
            Err(SwapStop::Failed(InstallError::WtfIsLink))
        ));
        assert!(
            std::fs::symlink_metadata(s.wtf())
                .expect("link")
                .is_symlink()
        );
        assert_eq!(snapshot(&elsewhere), before);
    }

    #[test]
    fn a_later_restore_recovers_an_interrupted_one_first() {
        let s = setup();
        let before = snapshot(&s.wtf());
        let crash = |step: Step| {
            if step == Step::MoveIn {
                Fault::Crash
            } else {
                Fault::None
            }
        };
        assert!(matches!(restore(&s, &crash), Err(SwapStop::Crashed)));
        assert!(!s.wtf().exists(), "stopped between the two renames");
        // The backup taken by the interrupted run holds `before`; restoring it gets it back.
        let taken = list(&s.backups)
            .into_iter()
            .find(|b| b.taken_secs == NOW)
            .expect("backup taken first");
        restore_with(
            &s.game,
            &taken.path,
            &s.backups,
            5,
            NOW + 60,
            Limits::default(),
            &|_| Fault::None,
        )
        .expect("restore");
        assert_eq!(snapshot(&s.wtf()), before);
        assert!(!s.game.join(STAGING).exists());
        assert!(!recover(&s.game).expect("nothing left"));
    }

    /// A restore that fails keeps every older backup: they're only rotated once a restore
    /// succeeds (review of #204).
    #[test]
    fn a_failed_restore_keeps_older_backups() {
        let s = setup();
        // Four more backups, to the limit of 5, each newer than the chosen one.
        for i in 1..=4 {
            back_up_wtf(&s.game, &s.backups, 5, NOW - 3600 + i * 60).expect("backup");
        }
        let before: Vec<_> = list(&s.backups).into_iter().map(|b| b.path).collect();
        assert_eq!(before.len(), 5);
        for _ in 0..3 {
            let failed = restore(&s, &|step| {
                if step == Step::MoveAside {
                    Fault::Fail
                } else {
                    Fault::None
                }
            });
            assert!(matches!(failed, Err(SwapStop::Failed(_))));
        }
        let after: Vec<_> = list(&s.backups).into_iter().map(|b| b.path).collect();
        assert!(
            before.iter().all(|b| after.contains(b)),
            "older backups kept"
        );
        // A successful restore then rotates down to the newest 5, plus the chosen backup (the
        // oldest) that was restored.
        restore(&s, &|_| Fault::None).expect("restores");
        let rotated: Vec<_> = list(&s.backups).into_iter().map(|b| b.path).collect();
        assert_eq!(rotated.len(), 6);
        assert!(rotated.contains(&s.chosen));
    }

    #[test]
    fn a_backup_folder_inside_wtf_is_refused() {
        let s = setup();
        let inside = s.wtf().join("Backups/_retail_");
        std::fs::create_dir_all(&inside).expect("mkdir");
        let chosen = inside.join(s.chosen.file_name().expect("name"));
        std::fs::copy(&s.chosen, &chosen).expect("copy");
        let before = snapshot(&s.wtf());
        let result = restore_with(
            &s.game,
            &chosen,
            &inside,
            5,
            NOW,
            Limits::default(),
            &|_| Fault::None,
        );
        assert!(matches!(
            result,
            Err(SwapStop::Failed(InstallError::BackupInsideWtf))
        ));
        assert_eq!(snapshot(&s.wtf()), before);
        // A plain backup refuses it too: it would back itself up.
        assert!(matches!(
            back_up_wtf(&s.game, &s.wtf().join("Other"), 5, NOW),
            Err(InstallError::BackupInsideWtf)
        ));
        assert!(!s.wtf().join("Other").exists());
    }

    #[cfg(unix)]
    #[test]
    fn a_link_inside_wtf_is_refused() {
        let s = setup();
        let elsewhere = s.game.parent().expect("parent").join("synced");
        std::fs::create_dir_all(&elsewhere).expect("mkdir");
        std::fs::write(elsewhere.join("Synced.lua"), "S = {}").expect("write");
        std::os::unix::fs::symlink(&elsewhere, s.wtf().join("Account/ME/Linked")).expect("link");
        let backups_before = list(&s.backups).len();
        let result = restore(&s, &|_| Fault::None);
        assert!(matches!(
            result,
            Err(SwapStop::Failed(InstallError::WtfHasLinks))
        ));
        let link = s.wtf().join("Account/ME/Linked");
        assert!(
            std::fs::symlink_metadata(&link)
                .expect("still there")
                .file_type()
                .is_symlink()
        );
        assert_eq!(list(&s.backups).len(), backups_before, "no backup taken");
        assert!(!s.game.join(STAGING).exists());
    }
}
