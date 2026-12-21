//! Extracts a release archive into a staging folder, refusing anything unsafe (ADR-0013).
//!
//! - Entries must be plain relative paths: no absolute paths, no `..`, no symlinks.
//! - The number of entries and the bytes actually written are capped.
//! - Names that differ only in case are refused (macOS volumes usually ignore case).
//! - Every top-level folder must be an addon (contain its own TOC). A single wrapper folder
//!   around the addons is unwrapped; loose top-level files, `__MACOSX` and dot-folders are
//!   ignored.
//!
//! [`extract_folder`] unpacks one folder of a `WTF` backup with the same checks, for restoring
//! it (#195).

use std::collections::{BTreeMap, HashSet};
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};

use crate::InstallError;

/// Caps on what an archive may unpack to.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Limits {
    pub entries: usize,
    pub bytes: u64,
}

impl Default for Limits {
    fn default() -> Self {
        // Some addons are several GB of audio; nothing legitimate comes close to these.
        Self {
            entries: 100_000,
            bytes: 16 * 1024 * 1024 * 1024,
        }
    }
}

fn bad(why: impl Into<String>) -> InstallError {
    InstallError::BadArchive(why.into())
}

/// One file to write, by its path inside the archive and its path after unwrapping.
struct Planned {
    index: usize,
    parts: Vec<String>,
}

/// Unpacks the addon folders in `archive` into `dest` (which must exist and be empty) and
/// returns their names, sorted.
pub(crate) fn extract(
    archive: &Path,
    dest: &Path,
    limits: Limits,
) -> Result<Vec<String>, InstallError> {
    let file =
        std::fs::File::open(archive).map_err(|e| InstallError::io("opening the download", &e))?;
    let mut zip = zip::ZipArchive::new(file).map_err(|_| bad("it isn't a zip archive"))?;
    if zip.len() > limits.entries {
        return Err(bad(format!("it has more than {} entries", limits.entries)));
    }

    // 1. Every entry's path, checked.
    let mut files: Vec<Planned> = Vec::new();
    for index in 0..zip.len() {
        let entry = zip
            .by_index(index)
            .map_err(|_| bad("an entry can't be read"))?;
        let parts = checked_parts(&entry)?;
        if parts.is_empty() || entry.is_dir() {
            continue;
        }
        if parts
            .first()
            .is_some_and(|p| p == "__MACOSX" || p.starts_with('.'))
        {
            continue;
        }
        files.push(Planned { index, parts });
    }

    // 2. Unwrap one wrapper folder if the addons are inside it.
    if !has_addon_folders(&files, 0) && has_addon_folders(&files, 1) {
        let roots: HashSet<&str> = files
            .iter()
            .filter(|f| f.parts.len() > 1)
            .map(|f| f.parts[0].as_str())
            .collect();
        if roots.len() == 1 {
            files.retain(|f| f.parts.len() > 1);
            for f in &mut files {
                f.parts.remove(0);
            }
        }
    }

    // 3. Top-level folders, each of which must be an addon. Loose files are dropped.
    files.retain(|f| f.parts.len() > 1);
    let mut folders: BTreeMap<String, String> = BTreeMap::new();
    for f in &files {
        let name = &f.parts[0];
        if let Some(seen) = folders.insert(name.to_lowercase(), name.clone())
            && seen != *name
        {
            return Err(bad(format!(
                "it has folders named {seen} and {name}, which differ only in case"
            )));
        }
    }
    if folders.is_empty() {
        return Err(InstallError::NoAddons);
    }
    let without_toc: Vec<&String> = folders
        .values()
        .filter(|name| !folder_has_toc(&files, name))
        .collect();
    if !without_toc.is_empty() {
        let names: Vec<&str> = without_toc.iter().map(|s| s.as_str()).collect();
        return Err(bad(format!(
            "these folders aren't addons (no TOC file): {}",
            names.join(", ")
        )));
    }
    refuse_case_twins(&files)?;
    write_files(&mut zip, &files, dest, limits)?;
    Ok(folders.into_values().collect())
}

/// Unpacks the `top` folder of a backup archive into `dest` (which must exist and be empty):
/// `top/a/b` is written to `dest/a/b`. Entries outside `top` are ignored and never written.
/// Refuses what [`extract`] refuses: absolute paths, `..`, symbolic links, too many entries or
/// bytes, and names that differ only in case.
pub(crate) fn extract_folder(
    archive: &Path,
    top: &str,
    dest: &Path,
    limits: Limits,
) -> Result<(), InstallError> {
    let file =
        std::fs::File::open(archive).map_err(|e| InstallError::io("opening the backup", &e))?;
    let mut zip = zip::ZipArchive::new(file).map_err(|_| bad("it isn't a zip archive"))?;
    if zip.len() > limits.entries {
        return Err(bad(format!("it has more than {} entries", limits.entries)));
    }
    let mut files: Vec<Planned> = Vec::new();
    let mut dirs: Vec<Vec<String>> = Vec::new();
    let mut found = false;
    for index in 0..zip.len() {
        let entry = zip
            .by_index(index)
            .map_err(|_| bad("an entry can't be read"))?;
        let mut parts = checked_parts(&entry)?;
        if parts.first().map(String::as_str) != Some(top) {
            continue;
        }
        found = true;
        parts.remove(0);
        if parts.is_empty() {
            continue;
        }
        if entry.is_dir() {
            dirs.push(parts);
        } else {
            files.push(Planned { index, parts });
        }
    }
    if !found {
        return Err(bad(format!("it has no {top} folder")));
    }
    refuse_case_twins(&files)?;
    for dir in &dirs {
        std::fs::create_dir_all(under(dest, dir))
            .map_err(|e| InstallError::io("extracting", &e))?;
    }
    write_files(&mut zip, &files, dest, limits)
}

/// An entry's path as plain parts (empty for the archive's root), refusing symbolic links,
/// absolute paths and `..`.
fn checked_parts<R: Read + ?Sized>(
    entry: &zip::read::ZipFile<'_, R>,
) -> Result<Vec<String>, InstallError> {
    if entry.is_symlink() {
        return Err(bad("it contains a symbolic link"));
    }
    let raw = entry
        .name()
        .map_err(|_| bad("a file name isn't valid text"))?
        .replace('\\', "/");
    let path = PathBuf::from(&raw);
    let mut parts = Vec::new();
    for component in path.components() {
        match component {
            Component::Normal(part) => parts.push(
                part.to_str()
                    .ok_or_else(|| bad("a file name isn't valid text"))?
                    .to_owned(),
            ),
            Component::CurDir => {}
            _ => return Err(bad("a path points outside the archive")),
        }
    }
    if entry.enclosed_name().is_none() {
        return Err(bad("a path points outside the archive"));
    }
    Ok(parts)
}

/// Refuses two files whose paths differ only in case: macOS volumes usually ignore case.
fn refuse_case_twins(files: &[Planned]) -> Result<(), InstallError> {
    let mut seen_paths = HashSet::new();
    for f in files {
        if !seen_paths.insert(f.parts.join("/").to_lowercase()) {
            return Err(bad(format!(
                "it lists {} twice (ignoring case)",
                f.parts.join("/")
            )));
        }
    }
    Ok(())
}

fn under(dest: &Path, parts: &[String]) -> PathBuf {
    parts
        .iter()
        .fold(dest.to_path_buf(), |p, part| p.join(part))
}

/// Writes `files` under `dest`, counting the bytes actually produced against the cap.
fn write_files(
    zip: &mut zip::ZipArchive<std::fs::File>,
    files: &[Planned],
    dest: &Path,
    limits: Limits,
) -> Result<(), InstallError> {
    let mut written: u64 = 0;
    let mut buf = vec![0_u8; 64 * 1024];
    for f in files {
        let target = under(dest, &f.parts);
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent).map_err(|e| InstallError::io("extracting", &e))?;
        }
        let mut entry = zip
            .by_index(f.index)
            .map_err(|_| bad("an entry can't be read"))?;
        let mut out = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&target)
            .map_err(|e| InstallError::io("extracting", &e))?;
        loop {
            let n = entry
                .read(&mut buf)
                .map_err(|_| bad("an entry is damaged"))?;
            if n == 0 {
                break;
            }
            written = written.saturating_add(n as u64);
            if written > limits.bytes {
                return Err(bad(format!(
                    "it unpacks to more than {} bytes",
                    limits.bytes
                )));
            }
            out.write_all(&buf[..n])
                .map_err(|e| InstallError::io("extracting", &e))?;
        }
    }
    Ok(())
}

/// Whether some folder at `depth` contains its own TOC (`<Folder>/<Folder>….toc`).
fn has_addon_folders(files: &[Planned], depth: usize) -> bool {
    files
        .iter()
        .any(|f| f.parts.len() == depth + 2 && is_own_toc(&f.parts[depth], &f.parts[depth + 1]))
}

fn folder_has_toc(files: &[Planned], folder: &str) -> bool {
    files
        .iter()
        .any(|f| f.parts.len() == 2 && f.parts[0] == folder && is_own_toc(folder, &f.parts[1]))
}

/// `Folder.toc`, `Folder_Mainline.toc`, `Folder-Classic.toc`, … (case-insensitive).
fn is_own_toc(folder: &str, file: &str) -> bool {
    let file = file.to_lowercase();
    let folder = folder.to_lowercase();
    file.strip_suffix(".toc").is_some_and(|stem| {
        stem == folder
            || stem
                .strip_prefix(&folder)
                .is_some_and(|rest| rest.starts_with('_') || rest.starts_with('-'))
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use zip::write::SimpleFileOptions;

    /// Builds a zip from (path, contents) pairs; a path ending in `/` is a directory.
    pub(crate) fn zip_of(path: &Path, entries: &[(&str, &[u8])]) {
        let file = std::fs::File::create(path).expect("create zip");
        let mut zip = zip::ZipWriter::new(file);
        let options =
            SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        for (name, data) in entries {
            if name.ends_with('/') {
                zip.add_directory(*name, options).expect("dir");
            } else {
                zip.start_file(*name, options).expect("file");
                zip.write_all(data).expect("data");
            }
        }
        zip.finish().expect("finish");
    }

    fn run(entries: &[(&str, &[u8])]) -> (tempfile::TempDir, Result<Vec<String>, InstallError>) {
        run_with(entries, Limits::default())
    }

    fn run_with(
        entries: &[(&str, &[u8])],
        limits: Limits,
    ) -> (tempfile::TempDir, Result<Vec<String>, InstallError>) {
        let dir = tempfile::tempdir().expect("tempdir");
        let archive = dir.path().join("a.zip");
        zip_of(&archive, entries);
        let dest = dir.path().join("new");
        std::fs::create_dir(&dest).expect("dest");
        let result = extract(&archive, &dest, limits);
        (dir, result)
    }

    #[test]
    fn extracts_addon_folders_and_ignores_loose_files() {
        let (dir, result) = run(&[
            ("Meters/", b""),
            ("Meters/Meters.toc", b"## Version: 1.0\n"),
            ("Meters/core.lua", b"print()"),
            ("Meters_Options/Meters_Options_Mainline.toc", b""),
            ("README.md", b"loose"),
            ("__MACOSX/Meters/._core.lua", b"junk"),
        ]);
        assert_eq!(result.expect("ok"), vec!["Meters", "Meters_Options"]);
        let new = dir.path().join("new");
        assert_eq!(
            std::fs::read(new.join("Meters/core.lua")).expect("read"),
            b"print()"
        );
        assert!(!new.join("README.md").exists());
        assert!(!new.join("__MACOSX").exists());
    }

    #[test]
    fn unwraps_one_wrapper_folder() {
        let (dir, result) = run(&[
            ("Meters-v1.0/Meters/Meters.toc", b""),
            ("Meters-v1.0/Meters/core.lua", b"x"),
            ("Meters-v1.0/LICENSE", b"text"),
        ]);
        assert_eq!(result.expect("ok"), vec!["Meters"]);
        assert!(dir.path().join("new/Meters/core.lua").exists());
    }

    #[test]
    fn refuses_unsafe_or_odd_archives() {
        let refused = |entries: &[(&str, &[u8])]| {
            let (_dir, result) = run(entries);
            match result {
                Err(InstallError::BadArchive(why)) => why,
                other => panic!("{entries:?} gave {other:?}"),
            }
        };
        assert!(refused(&[("../evil/evil.toc", b"")]).contains("outside"));
        assert!(refused(&[("/abs/abs.toc", b"")]).contains("outside"));
        assert!(refused(&[("Meters/Meters.toc", b""), ("Stray/file.lua", b"")]).contains("Stray"));
        assert!(refused(&[("Meters/Meters.toc", b""), ("meters/x.lua", b"")]).contains("case"));
        let (_dir, result) = run(&[("README.md", b"only")]);
        assert!(matches!(result, Err(InstallError::NoAddons)));
        let dir = tempfile::tempdir().expect("tempdir");
        let not_zip = dir.path().join("x.zip");
        std::fs::write(&not_zip, b"not a zip").expect("write");
        assert!(matches!(
            extract(&not_zip, dir.path(), Limits::default()),
            Err(InstallError::BadArchive(_))
        ));
    }

    #[test]
    fn caps_entries_and_unpacked_bytes() {
        let big = vec![0_u8; 10_000];
        let (_dir, result) = run_with(
            &[("Meters/Meters.toc", b""), ("Meters/big.bin", &big)],
            Limits {
                entries: 10,
                bytes: 5_000,
            },
        );
        assert!(
            matches!(result, Err(InstallError::BadArchive(ref why)) if why.contains("bytes")),
            "{result:?}"
        );
        let (_dir, result) = run_with(
            &[("Meters/Meters.toc", b""), ("Meters/a.lua", b"")],
            Limits {
                entries: 1,
                bytes: 5_000,
            },
        );
        assert!(
            matches!(result, Err(InstallError::BadArchive(ref why)) if why.contains("entries"))
        );
    }

    #[test]
    fn knows_an_addons_own_toc() {
        assert!(is_own_toc("Meters", "Meters.toc"));
        assert!(is_own_toc("Meters", "meters_Mainline.TOC"));
        assert!(is_own_toc("Meters", "Meters-Classic.toc"));
        assert!(!is_own_toc("Meters", "MetersExtra.toc"));
        assert!(!is_own_toc("Meters", "Other.toc"));
    }
}
