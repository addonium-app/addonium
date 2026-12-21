//! Backups of a game version's `WTF` folder (addon settings), taken before each batch of
//! addon changes (spec §6.2, #24).
//!
//! - One zip per backup: `<backup folder>/<game folder>/WTF-<UTC time>.zip`.
//! - Written atomically: to `….zip.partial`, synced, then renamed. An interrupted backup never
//!   counts as a backup, and its leftover is removed the next time.
//! - After each backup, only the newest `keep` are kept.
//! - Symbolic links inside `WTF` are skipped, never followed.
//! - Nothing in `WTF` is changed; we only read it. Restoring a backup is [`crate::restore`],
//!   which changes `WTF` only because the user asked (hard rule 2, ADR-0015).

use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use zip::write::SimpleFileOptions;

use crate::InstallError;

const PREFIX: &str = "WTF-";
const SUFFIX: &str = ".zip";
const PARTIAL: &str = ".partial";

/// Held while a game version's `WTF` is backed up or restored, so a backup never reads a `WTF`
/// that a restore is swapping.
pub(crate) static WTF_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// One backup on disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Backup {
    pub path: PathBuf,
    /// When it was taken, in seconds since the Unix epoch (from its name).
    pub taken_secs: u64,
    /// Its size in bytes.
    pub bytes: u64,
}

/// The folder a game version's backups go in.
#[must_use]
pub fn folder_for(backup_root: &Path, game_folder: &str) -> PathBuf {
    backup_root.join(game_folder)
}

/// Backs up `<game_dir>/WTF` into `dest`, then keeps only the newest `keep` backups there.
/// Returns the new backup, or `None` when the game version has no `WTF` folder yet.
///
/// # Errors
///
/// Fails if `WTF` can't be read or the backup can't be written. A failed backup leaves no file
/// that looks like a backup.
pub fn back_up_wtf(
    game_dir: &Path,
    dest: &Path,
    keep: u8,
    now_secs: u64,
) -> Result<Option<Backup>, InstallError> {
    let _lock = WTF_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    back_up_locked(game_dir, dest, keep, now_secs)
}

/// Whether `path` is `folder` or inside it, once links are resolved. `path` needn't exist yet.
/// Compared without regard to case, as macOS volumes usually are.
pub(crate) fn is_inside(path: &Path, folder: &Path) -> bool {
    fn resolved(path: &Path) -> Option<PathBuf> {
        let mut probe = path.to_path_buf();
        let mut rest = Vec::new();
        loop {
            if let Ok(found) = probe.canonicalize() {
                return Some(rest.iter().rev().fold(found, |p: PathBuf, n| p.join(n)));
            }
            rest.push(probe.file_name()?.to_owned());
            probe = probe.parent()?.to_path_buf();
        }
    }
    let (Some(path), Some(folder)) = (resolved(path), resolved(folder)) else {
        return false;
    };
    let mut inner = path.components();
    folder.components().all(|f| {
        inner.next().is_some_and(|p| {
            p.as_os_str()
                .to_string_lossy()
                .eq_ignore_ascii_case(&f.as_os_str().to_string_lossy())
        })
    })
}

/// [`back_up_wtf`] with [`WTF_LOCK`] already held.
fn back_up_locked(
    game_dir: &Path,
    dest: &Path,
    keep: u8,
    now_secs: u64,
) -> Result<Option<Backup>, InstallError> {
    let taken = take_locked(game_dir, dest, now_secs)?;
    rotate(dest, keep, None);
    Ok(taken)
}

/// Backs up `<game_dir>/WTF` into `dest` without removing older backups, with [`WTF_LOCK`]
/// already held. A restore rotates only once it has succeeded, so failed attempts never cost
/// older backups. Returns `None` when there's no `WTF`.
pub(crate) fn take_locked(
    game_dir: &Path,
    dest: &Path,
    now_secs: u64,
) -> Result<Option<Backup>, InstallError> {
    let wtf = game_dir.join("WTF");
    if !wtf.is_dir() {
        return Ok(None);
    }
    // A backup folder inside WTF would back itself up, and a restore would move it away with
    // the WTF it replaces.
    if is_inside(dest, &wtf) {
        return Err(InstallError::BackupInsideWtf);
    }
    std::fs::create_dir_all(dest)
        .map_err(|e| InstallError::io("creating the backup folder", &e))?;
    remove_partials(dest);

    let mut secs = now_secs;
    let final_path = loop {
        let candidate = dest.join(name_for(secs));
        if !candidate.exists() {
            break candidate;
        }
        // Two backups in the same second: name the second one a second later.
        secs += 1;
    };
    let partial = final_path.with_extension(format!("zip{PARTIAL}"));
    let result = write_zip(&wtf, &partial).and_then(|()| {
        std::fs::rename(&partial, &final_path)
            .map_err(|e| InstallError::io("saving the backup", &e))
    });
    if let Err(e) = result {
        let _ = std::fs::remove_file(&partial);
        return Err(e);
    }
    // The rename must reach the disk before anything relies on the backup.
    crate::sync_dir(dest).map_err(|e| InstallError::io("saving the backup", &e))?;
    let bytes = std::fs::metadata(&final_path).map_or(0, |m| m.len());
    Ok(Some(Backup {
        path: final_path,
        taken_secs: secs,
        bytes,
    }))
}

/// The backups in `dest`, newest first. Partial files and anything else are ignored.
#[must_use]
pub fn list(dest: &Path) -> Vec<Backup> {
    let Ok(entries) = std::fs::read_dir(dest) else {
        return Vec::new();
    };
    let mut out: Vec<Backup> = entries
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            let taken_secs = secs_from_name(&name)?;
            let meta = e.metadata().ok().filter(std::fs::Metadata::is_file)?;
            Some(Backup {
                path: e.path(),
                taken_secs,
                bytes: meta.len(),
            })
        })
        .collect();
    out.sort_by_key(|b| std::cmp::Reverse(b.taken_secs));
    out
}

/// The backup in `dest` with this file name (for example `WTF-2026-12-20T15-58-44Z.zip`), if
/// there is one. Only names this module writes are found, so the name can't point elsewhere.
#[must_use]
pub fn find(dest: &Path, file_name: &str) -> Option<Backup> {
    list(dest)
        .into_iter()
        .find(|b| b.path.file_name().is_some_and(|n| n == file_name))
}

/// Keeps the newest `keep` backups in `dest`, and `protect` (the one being restored) too.
pub(crate) fn rotate(dest: &Path, keep: u8, protect: Option<&Path>) {
    for old in list(dest).into_iter().skip(usize::from(keep.max(1))) {
        if protect.is_some_and(|p| p == old.path) {
            continue;
        }
        let _ = std::fs::remove_file(old.path);
    }
}

fn remove_partials(dest: &Path) {
    let Ok(entries) = std::fs::read_dir(dest) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with(PREFIX) && name.ends_with(PARTIAL) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

fn write_zip(wtf: &Path, partial: &Path) -> Result<(), InstallError> {
    let file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(partial)
        .map_err(|e| InstallError::io("writing the backup", &e))?;
    let mut zip = zip::ZipWriter::new(file);
    let options = SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .large_file(true);
    let mut buf = vec![0_u8; 64 * 1024];
    add_dir(&mut zip, wtf, "WTF", options, &mut buf)?;
    let file = zip
        .finish()
        .map_err(|e| InstallError::io("writing the backup", &std::io::Error::other(e)))?;
    file.sync_all()
        .map_err(|e| InstallError::io("writing the backup", &e))
}

fn add_dir(
    zip: &mut zip::ZipWriter<std::fs::File>,
    dir: &Path,
    prefix: &str,
    options: SimpleFileOptions,
    buf: &mut [u8],
) -> Result<(), InstallError> {
    let zip_err = |e: zip::result::ZipError| {
        InstallError::io("writing the backup", &std::io::Error::other(e))
    };
    zip.add_directory(format!("{prefix}/"), options)
        .map_err(zip_err)?;
    let mut entries: Vec<_> = std::fs::read_dir(dir)
        .map_err(|e| InstallError::io("reading WTF", &e))?
        .flatten()
        .collect();
    entries.sort_by_key(std::fs::DirEntry::file_name);
    for entry in entries {
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        // `file_type` doesn't follow links, so a link is neither a file nor a folder here.
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        let path = entry.path();
        let inner = format!("{prefix}/{name}");
        if kind.is_dir() {
            add_dir(zip, &path, &inner, options, buf)?;
        } else if kind.is_file() {
            zip.start_file(inner, options).map_err(zip_err)?;
            let mut f =
                std::fs::File::open(&path).map_err(|e| InstallError::io("reading WTF", &e))?;
            loop {
                let n = f
                    .read(buf)
                    .map_err(|e| InstallError::io("reading WTF", &e))?;
                if n == 0 {
                    break;
                }
                zip.write_all(&buf[..n])
                    .map_err(|e| InstallError::io("writing the backup", &e))?;
            }
        }
    }
    Ok(())
}

/// `WTF-2026-12-20T15-58-44Z.zip` for the given time (UTC).
fn name_for(secs: u64) -> String {
    let (y, mo, d, h, mi, s) = civil(secs);
    format!("{PREFIX}{y:04}-{mo:02}-{d:02}T{h:02}-{mi:02}-{s:02}Z{SUFFIX}")
}

fn secs_from_name(name: &str) -> Option<u64> {
    let stamp = name.strip_prefix(PREFIX)?.strip_suffix(SUFFIX)?;
    let (date, time) = stamp.strip_suffix('Z')?.split_once('T')?;
    let mut d = date.split('-').map(|p| p.parse::<u64>().ok());
    let mut t = time.split('-').map(|p| p.parse::<u64>().ok());
    let (y, mo, day) = (d.next()??, d.next()??, d.next()??);
    let (h, mi, s) = (t.next()??, t.next()??, t.next()??);
    if d.next().is_some()
        || t.next().is_some()
        || !(1..=12).contains(&mo)
        || !(1..=31).contains(&day)
    {
        return None;
    }
    let secs = days_from_civil(y, mo, day)? * 86_400 + h * 3600 + mi * 60 + s;
    // Only names this module writes count.
    (name_for(secs) == name).then_some(secs)
}

/// UTC calendar fields for seconds since the epoch (Howard Hinnant's civil-from-days).
fn civil(secs: u64) -> (u64, u64, u64, u64, u64, u64) {
    let days = secs / 86_400;
    let rem = secs % 86_400;
    let z = days + 719_468;
    let era = z / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + u64::from(month <= 2);
    (year, month, day, rem / 3600, rem % 3600 / 60, rem % 60)
}

fn days_from_civil(y: u64, m: u64, d: u64) -> Option<u64> {
    let y = if m <= 2 { y.checked_sub(1)? } else { y };
    let era = y / 400;
    let yoe = y - era * 400;
    let mp = if m > 2 { m - 3 } else { m + 9 };
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    (era * 146_097 + doe).checked_sub(719_468)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DEC_20_2026: u64 = 1_797_782_324; // 2026-12-20T15:58:44Z

    fn game() -> tempfile::TempDir {
        let dir = tempfile::tempdir().expect("tempdir");
        let sv = dir.path().join("WTF/Account/ME/SavedVariables");
        std::fs::create_dir_all(&sv).expect("mkdir");
        std::fs::write(sv.join("Meters.lua"), "MetersDB = {}").expect("write");
        std::fs::write(dir.path().join("WTF/Config.wtf"), "SET x \"1\"").expect("write");
        dir
    }

    #[test]
    fn names_round_trip() {
        assert_eq!(name_for(DEC_20_2026), "WTF-2026-12-20T15-58-44Z.zip");
        assert_eq!(name_for(0), "WTF-1970-01-01T00-00-00Z.zip");
        assert_eq!(name_for(951_782_400), "WTF-2000-02-29T00-00-00Z.zip");
        for secs in [0, 951_782_400, DEC_20_2026, 4_102_444_799] {
            assert_eq!(secs_from_name(&name_for(secs)), Some(secs));
        }
        assert_eq!(secs_from_name("WTF-2026-13-01T00-00-00Z.zip"), None);
        assert_eq!(secs_from_name("WTF-2026-12-20T15-58-44Z.zip.partial"), None);
        assert_eq!(secs_from_name("notes.txt"), None);
    }

    #[test]
    fn backs_up_every_file_and_rotates() {
        let game = game();
        let backups = tempfile::tempdir().expect("tempdir");
        let dest = folder_for(backups.path(), "_retail_");
        std::fs::create_dir_all(&dest).expect("dest");
        std::fs::write(dest.join("keep-me.txt"), "not a backup").expect("other file");

        let first = back_up_wtf(game.path(), &dest, 2, DEC_20_2026)
            .expect("backup")
            .expect("has WTF");
        let mut zip =
            zip::ZipArchive::new(std::fs::File::open(&first.path).expect("open")).expect("zip");
        let mut text = String::new();
        zip.by_name("WTF/Account/ME/SavedVariables/Meters.lua")
            .expect("entry")
            .read_to_string(&mut text)
            .expect("read");
        assert_eq!(text, "MetersDB = {}");
        assert!(zip.by_name("WTF/Config.wtf").is_ok());

        let second = back_up_wtf(game.path(), &dest, 2, DEC_20_2026).expect("same second");
        assert_eq!(
            second.map(|b| b.taken_secs),
            Some(DEC_20_2026 + 1),
            "a second backup in the same second gets the next name"
        );
        back_up_wtf(game.path(), &dest, 2, DEC_20_2026 + 60).expect("third");
        let kept: Vec<u64> = list(&dest).iter().map(|b| b.taken_secs).collect();
        assert_eq!(
            kept,
            vec![DEC_20_2026 + 60, DEC_20_2026 + 1],
            "newest two kept"
        );
        assert!(
            dest.join("keep-me.txt").exists(),
            "other files are left alone"
        );
        assert!(game.path().join("WTF/Config.wtf").exists(), "WTF untouched");
    }

    #[test]
    fn no_wtf_means_no_backup() {
        let empty = tempfile::tempdir().expect("tempdir");
        let dest = empty.path().join("backups");
        assert_eq!(
            back_up_wtf(empty.path(), &dest, 5, DEC_20_2026).expect("ok"),
            None
        );
        assert!(!dest.exists());
    }

    #[test]
    fn an_interrupted_backup_never_counts_and_is_cleaned_up() {
        let game = game();
        let dest = tempfile::tempdir().expect("tempdir");
        let leftover = dest.path().join("WTF-2026-12-20T15-00-00Z.zip.partial");
        std::fs::write(&leftover, "half a zip").expect("leftover");
        assert!(
            list(dest.path()).is_empty(),
            "a partial file isn't a backup"
        );

        back_up_wtf(game.path(), dest.path(), 5, DEC_20_2026).expect("backup");
        assert!(!leftover.exists(), "leftovers are removed");
        assert_eq!(list(dest.path()).len(), 1);

        // A backup that can't be written leaves nothing behind that looks like a backup.
        let unreadable = game.path().join("WTF/Account");
        let blocked = dest.path().join("blocked");
        std::fs::write(&blocked, "a file where the folder should be").expect("file");
        assert!(back_up_wtf(game.path(), &blocked.join("x"), 5, DEC_20_2026).is_err());
        assert!(unreadable.exists());
        assert_eq!(list(dest.path()).len(), 1);
    }

    #[cfg(unix)]
    #[test]
    fn links_inside_wtf_are_skipped() {
        let game = game();
        let outside = tempfile::tempdir().expect("tempdir");
        std::fs::write(outside.path().join("secret.txt"), "private").expect("write");
        std::os::unix::fs::symlink(outside.path(), game.path().join("WTF/link")).expect("link");
        let dest = tempfile::tempdir().expect("tempdir");
        let backup = back_up_wtf(game.path(), dest.path(), 5, DEC_20_2026)
            .expect("backup")
            .expect("has WTF");
        let zip =
            zip::ZipArchive::new(std::fs::File::open(&backup.path).expect("open")).expect("zip");
        assert!(
            zip.file_names()
                .all(|n| n.is_ok_and(|n| !n.starts_with("WTF/link")))
        );
    }
}
