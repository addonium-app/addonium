//! CurseForge-compatible folder fingerprints.
//!
//! CurseForge identifies an installed addon folder by a 32-bit fingerprint. The algorithm isn't
//! officially documented; this implementation follows public descriptions of it and is verified
//! against the live API (#89). It's written from those descriptions, not from other projects' code.
//!
//! 1. **File hash:** MurmurHash2 (32-bit, seed 1) of the file's bytes with every tab, line feed,
//!    carriage return and space removed.
//! 2. **Which files:** the folder's own TOC files and `Bindings.xml`, then everything they load:
//!    file entries in TOCs, and `<Script file="…">` / `<Include file="…">` in XML files, followed
//!    recursively. Paths are relative to the referencing file, `\` is a separator, and matching is
//!    case-insensitive (as on the game's file system). Missing files are skipped; each file
//!    counts once. CurseForge reads XML references more narrowly than the game does; see
//!    `xml_references`.
//! 3. **Folder fingerprint:** the file hashes sorted numerically, written in decimal, concatenated
//!    without separators, and hashed with MurmurHash2 (seed 1).

use std::collections::{BTreeMap, BTreeSet, HashSet, VecDeque};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use addonium_toc::{decode, parse_toc};

/// The seed CurseForge uses.
const SEED: u32 = 1;

/// Folders with more files than this aren't walked (no real addon comes close).
const MAX_FILES: usize = 50_000;

/// How deep to walk inside an addon folder.
const MAX_DEPTH: usize = 16;

/// Files larger than this aren't hashed (they can't be addon code; skipping keeps scans fast).
const MAX_FILE_BYTES: u64 = 512 * 1024 * 1024;

/// MurmurHash2, 32-bit, as published by Austin Appleby (public domain).
#[must_use]
pub fn murmur2(data: &[u8], seed: u32) -> u32 {
    const M: u32 = 0x5bd1_e995;
    const R: u32 = 24;
    // The length is mixed in as 32 bits; files over 4 GiB never reach here.
    #[allow(clippy::cast_possible_truncation)]
    let mut h = seed ^ (data.len() as u32);
    let (chunks, tail) = data.as_chunks::<4>();
    for chunk in chunks {
        let mut k = u32::from_le_bytes(*chunk);
        k = k.wrapping_mul(M);
        k ^= k >> R;
        k = k.wrapping_mul(M);
        h = h.wrapping_mul(M);
        h ^= k;
    }
    if !tail.is_empty() {
        if tail.len() >= 3 {
            h ^= u32::from(tail[2]) << 16;
        }
        if tail.len() >= 2 {
            h ^= u32::from(tail[1]) << 8;
        }
        h ^= u32::from(tail[0]);
        h = h.wrapping_mul(M);
    }
    h ^= h >> 13;
    h = h.wrapping_mul(M);
    h ^= h >> 15;
    h
}

/// The hash of one file's contents, whitespace removed.
#[must_use]
pub fn file_hash(bytes: &[u8]) -> u32 {
    let normalized: Vec<u8> = bytes
        .iter()
        .copied()
        .filter(|b| !matches!(b, b'\t' | b'\n' | b'\r' | b' '))
        .collect();
    murmur2(&normalized, SEED)
}

/// Combines file hashes into a folder fingerprint.
#[must_use]
pub fn combine(mut hashes: Vec<u32>) -> u32 {
    hashes.sort_unstable();
    let joined: String = hashes.iter().map(u32::to_string).collect();
    murmur2(joined.as_bytes(), SEED)
}

/// Every file in `folder`, keyed by its lower-cased relative path with `/` separators.
/// Symbolic links aren't followed.
fn index_files(folder: &Path) -> io::Result<BTreeMap<String, PathBuf>> {
    let mut index = BTreeMap::new();
    let mut stack = vec![(folder.to_path_buf(), 0_usize)];
    while let Some((dir, depth)) = stack.pop() {
        for entry in fs::read_dir(&dir)? {
            let entry = entry?;
            let kind = entry.file_type()?;
            let path = entry.path();
            if kind.is_dir() && depth < MAX_DEPTH {
                stack.push((path, depth + 1));
            } else if kind.is_file() {
                let Ok(relative) = path.strip_prefix(folder) else {
                    continue;
                };
                let key = relative.to_string_lossy().replace('\\', "/").to_lowercase();
                index.insert(key, path);
                if index.len() > MAX_FILES {
                    return Err(io::Error::other("too many files in the addon folder"));
                }
            }
        }
    }
    Ok(index)
}

/// The version of the hashing rules in this file. Bump it whenever a change alters what
/// [`folder_hashes`] returns for the same files: hashes kept from older rules then count as
/// stale and are computed again (#166).
pub const HASH_RULES: u32 = 1;

/// Nanoseconds since the Unix epoch (negative before it), saturating.
fn epoch_ns(time: std::time::SystemTime) -> i64 {
    match time.duration_since(std::time::UNIX_EPOCH) {
        Ok(after) => i64::try_from(after.as_nanos()).unwrap_or(i64::MAX),
        Err(before) => i64::try_from(before.duration().as_nanos()).map_or(i64::MIN, |n| -n),
    }
}

/// The status-change time, where the platform has one.
#[cfg(unix)]
fn ctime_ns(meta: &fs::Metadata) -> Option<i64> {
    use std::os::unix::fs::MetadataExt;
    Some(
        meta.ctime()
            .saturating_mul(1_000_000_000)
            .saturating_add(meta.ctime_nsec()),
    )
}

#[cfg(not(unix))]
fn ctime_ns(_meta: &fs::Metadata) -> Option<i64> {
    None
}

#[cfg(unix)]
fn inode(meta: &fs::Metadata) -> u64 {
    std::os::unix::fs::MetadataExt::ino(meta)
}

#[cfg(not(unix))]
fn inode(_meta: &fs::Metadata) -> u64 {
    0
}

/// The [`FolderSignature`](addonium_core::FolderSignature) of an addon folder: its files are
/// listed and `stat`ed the way [`folder_hashes`] walks them (same depth, symbolic links not
/// followed), but never read. The folders inside count towards the newest times too, so a
/// rename shows.
///
/// # Errors
///
/// When the folder can't be read, or holds more files than hashing would walk.
pub fn folder_signature(folder: &Path) -> io::Result<addonium_core::FolderSignature> {
    let top = fs::metadata(folder)?;
    let mut signature = addonium_core::FolderSignature {
        file_count: 0,
        total_size: 0,
        newest_mtime_ns: top.modified().map_or(i64::MIN, epoch_ns),
        newest_ctime_ns: ctime_ns(&top),
        inode: inode(&top),
    };
    let note_times = |meta: &fs::Metadata, signature: &mut addonium_core::FolderSignature| {
        if let Ok(modified) = meta.modified() {
            signature.newest_mtime_ns = signature.newest_mtime_ns.max(epoch_ns(modified));
        }
        signature.newest_ctime_ns = match (signature.newest_ctime_ns, ctime_ns(meta)) {
            (Some(a), Some(b)) => Some(a.max(b)),
            _ => None,
        };
    };
    let mut stack = vec![(folder.to_path_buf(), 0_usize)];
    while let Some((dir, depth)) = stack.pop() {
        for entry in fs::read_dir(&dir)? {
            let entry = entry?;
            let kind = entry.file_type()?;
            if kind.is_dir() && depth < MAX_DEPTH {
                note_times(&entry.metadata()?, &mut signature);
                stack.push((entry.path(), depth + 1));
            } else if kind.is_file() {
                let meta = entry.metadata()?;
                signature.file_count += 1;
                signature.total_size = signature.total_size.saturating_add(meta.len());
                note_times(&meta, &mut signature);
                if signature.file_count > MAX_FILES as u64 {
                    return Err(io::Error::other("too many files in the addon folder"));
                }
            }
        }
    }
    Ok(signature)
}

/// Resolves `reference` (as written in a TOC or XML file) against the directory `base`
/// (lower-cased, relative to the addon folder, `""` for the root). `..` is honoured but can't
/// leave the addon folder.
fn resolve(base: &str, reference: &str) -> Option<String> {
    let mut parts: Vec<&str> = base.split('/').filter(|p| !p.is_empty()).collect();
    let reference = reference.trim().replace('\\', "/").to_lowercase();
    for part in reference.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            other => parts.push(other),
        }
    }
    let joined = parts.join("/");
    (!joined.is_empty()).then_some(joined)
}

/// The directory part of a relative key.
fn parent(key: &str) -> &str {
    key.rfind('/').map_or("", |i| &key[..i])
}

/// The `file` references of every `<Script>` and `<Include>` element in an XML document,
/// read the way CurseForge's fingerprinting reads them, which is narrower than what the game
/// accepts. Verified against the live API (#89):
///
/// - the attribute must be written `file="…"` (or `'…'`) with **no whitespace around `=`**;
///   `file = "x.lua"` loads in game but isn't counted by CurseForge;
/// - a reference containing **`..`** is ignored, even though the game resolves it.
///
/// Unverified assumptions (no installed addon in the sample distinguishes them): references
/// inside XML comments are counted (the reader behaves like a text pattern, not an XML parser),
/// tag names are case-insensitive, and `file` needn't be the first attribute.
fn xml_references(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find('<') {
        rest = &rest[start + 1..];
        let name_end = rest
            .find(|c: char| c.is_whitespace() || c == '>' || c == '/')
            .unwrap_or(rest.len());
        let name = &rest[..name_end];
        if !(name.eq_ignore_ascii_case("script") || name.eq_ignore_ascii_case("include")) {
            continue;
        }
        let tag_end = rest.find('>').unwrap_or(rest.len());
        if let Some(value) = file_attribute(&rest[name_end..tag_end])
            && !value.contains("..")
        {
            out.push(value);
        }
        rest = &rest[tag_end..];
    }
    out
}

/// The value of a `file="…"` attribute inside a tag: preceded by whitespace, `=` directly after
/// the name and the opening quote directly after `=`.
fn file_attribute(tag: &str) -> Option<String> {
    let lower = tag.to_ascii_lowercase();
    let mut from = 0;
    while let Some(found) = lower[from..].find("file=") {
        let at = from + found;
        from = at + "file=".len();
        if !lower[..at].ends_with(|c: char| c.is_whitespace()) {
            continue;
        }
        let value = &tag[from..];
        let quote = value.chars().next()?;
        if quote != '"' && quote != '\'' {
            continue;
        }
        let end = value[1..].find(quote)?;
        return Some(value[1..=end].to_owned());
    }
    None
}

/// The files that make up the fingerprint of `folder`, as lower-cased relative keys.
///
/// # Errors
///
/// When the folder can't be read.
pub fn fingerprint_files(folder: &Path) -> io::Result<Vec<(String, PathBuf)>> {
    let index = index_files(folder)?;
    let folder_name = folder
        .file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default();

    let mut queue: VecDeque<String> = VecDeque::new();
    for key in index.keys() {
        if key.contains('/') {
            continue;
        }
        let is_own_toc = key.strip_suffix(".toc").is_some_and(|stem| {
            stem == folder_name
                || stem
                    .strip_prefix(folder_name.as_str())
                    .is_some_and(|suffix| suffix.starts_with(['_', '-']))
        });
        if is_own_toc || key == "bindings.xml" {
            queue.push_back(key.clone());
        }
    }

    let mut seen: HashSet<String> = HashSet::new();
    let mut included: BTreeSet<String> = BTreeSet::new();
    while let Some(key) = queue.pop_front() {
        if !seen.insert(key.clone()) {
            continue;
        }
        let Some(path) = index.get(&key) else {
            continue;
        };
        included.insert(key.clone());
        let references = if key.ends_with(".toc") {
            fs::read(path)
                .ok()
                .and_then(|bytes| parse_toc(&bytes).ok())
                .map(|toc| toc.files)
                .unwrap_or_default()
        } else if key.ends_with(".xml") {
            fs::read(path)
                .map(|bytes| xml_references(&decode(&bytes).0))
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        let base = parent(&key).to_owned();
        for reference in references {
            if let Some(target) = resolve(&base, &reference) {
                queue.push_back(target);
            }
        }
    }
    Ok(included
        .into_iter()
        .filter_map(|key| index.get(&key).map(|p| (key, p.clone())))
        .collect())
}

/// Both sources' identifiers for one folder.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FolderHashes {
    /// CurseForge fingerprint.
    pub curseforge: Option<u32>,
    /// Wago hash.
    pub wago: Option<String>,
}

/// The CurseForge fingerprint and the Wago hash of a folder, reading each counted file once.
///
/// # Errors
///
/// When the folder or one of its counted files can't be read.
pub fn folder_hashes(folder: &Path) -> io::Result<FolderHashes> {
    use md5::{Digest, Md5};
    let files = fingerprint_files(folder)?;
    if files.is_empty() {
        return Ok(FolderHashes::default());
    }
    let mut fingerprints = Vec::with_capacity(files.len());
    let mut digests = Vec::with_capacity(files.len());
    for (_, path) in files {
        if fs::metadata(&path)?.len() > MAX_FILE_BYTES {
            continue;
        }
        let bytes = fs::read(&path)?;
        fingerprints.push(file_hash(&bytes));
        digests.push(hex(&Md5::digest(&bytes)));
    }
    digests.sort_unstable();
    Ok(FolderHashes {
        curseforge: Some(combine(fingerprints)),
        wago: Some(hex(&Md5::digest(digests.concat().as_bytes()))),
    })
}

/// The CurseForge fingerprint of an addon folder, or `None` if nothing in it counts (no TOC).
///
/// # Errors
///
/// When the folder or one of its counted files can't be read.
pub fn folder_fingerprint(folder: &Path) -> io::Result<Option<u32>> {
    let files = fingerprint_files(folder)?;
    if files.is_empty() {
        return Ok(None);
    }
    let mut hashes = Vec::with_capacity(files.len());
    for (_, path) in files {
        if fs::metadata(&path)?.len() > MAX_FILE_BYTES {
            continue;
        }
        hashes.push(file_hash(&fs::read(&path)?));
    }
    Ok(Some(combine(hashes)))
}

/// The Wago Addons hash of an addon folder (lower-case hex), or `None` if nothing in it counts.
///
/// Verified against Wago's match endpoint (#91): the **same files** as [`folder_fingerprint`],
/// each hashed with MD5 over its raw bytes (no whitespace removed), the hex digests sorted and
/// joined, then MD5 of that text.
///
/// # Errors
///
/// When the folder or one of its counted files can't be read.
pub fn wago_hash(folder: &Path) -> io::Result<Option<String>> {
    use md5::{Digest, Md5};
    let files = fingerprint_files(folder)?;
    if files.is_empty() {
        return Ok(None);
    }
    let mut digests = Vec::with_capacity(files.len());
    for (_, path) in files {
        if fs::metadata(&path)?.len() > MAX_FILE_BYTES {
            continue;
        }
        digests.push(hex(&Md5::digest(fs::read(&path)?)));
    }
    digests.sort_unstable();
    Ok(Some(hex(&Md5::digest(digests.concat().as_bytes()))))
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    bytes
        .iter()
        .fold(String::with_capacity(bytes.len() * 2), |mut out, b| {
            let _ = write!(out, "{b:02x}");
            out
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn murmur2_known_values() {
        // Empty input exercises only the final mix: seed 0 stays 0; seed 1 worked by hand.
        assert_eq!(murmur2(b"", 0), 0);
        assert_eq!(murmur2(b"", 1), 0x5bd1_5e36);
        assert_ne!(murmur2(b"abcd", 1), murmur2(b"abce", 1));
    }

    #[test]
    fn whitespace_does_not_change_a_file_hash() {
        assert_eq!(file_hash(b"local x = 1\r\n"), file_hash(b"localx=1"));
        assert_eq!(file_hash(b"\tprint( 1 )\n"), file_hash(b"print(1)"));
        assert_ne!(file_hash(b"print(1)"), file_hash(b"print(2)"));
    }

    #[test]
    fn combining_is_order_independent() {
        assert_eq!(combine(vec![3, 1, 2]), combine(vec![1, 2, 3]));
        assert_eq!(combine(vec![1, 2, 3]), murmur2(b"123", 1));
    }

    #[test]
    fn resolves_relative_references() {
        assert_eq!(
            resolve("", "Core\\Init.lua").as_deref(),
            Some("core/init.lua")
        );
        assert_eq!(
            resolve("libs/foo", "..\\Bar.xml").as_deref(),
            Some("libs/bar.xml")
        );
        assert_eq!(resolve("", "../escape.lua"), None);
        assert_eq!(resolve("", "  "), None);
    }

    #[test]
    fn scans_xml_references() {
        let xml = r#"<Ui xmlns="x">
            <Script file="a.lua"/>
            <include FILE='Sub\b.xml' />
            <!-- <Script file="commented.lua"/> -->
            <Frame name="NotAFile" file="nope.lua"/>
            <Script file="c.lua"></Script>
            <Script name="x" file="d.lua"/>
        </Ui>"#;
        assert_eq!(
            xml_references(xml),
            vec!["a.lua", "Sub\\b.xml", "commented.lua", "c.lua", "d.lua"]
        );
    }

    /// Both quirks were found by comparing with CurseForge's own fingerprints (#89): WeakAuras
    /// (`file = "…"` in LibCustomGlow) and HandyNotes plugins (`..` in XML includes).
    #[test]
    fn ignores_references_curseforge_does_not_count() {
        let xml = r#"<Ui>
            <Script file = "spaced.lua"/>
            <Script file ="spaced-before.lua"/>
            <Script file= "spaced-after.lua"/>
            <Include file="..\Shared\Up.xml"/>
            <Script file="ok.lua"/>
        </Ui>"#;
        assert_eq!(xml_references(xml), vec!["ok.lua"]);
    }

    fn write(root: &Path, rel: &str, body: &str) {
        let path = root.join(rel);
        fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        fs::write(path, body).expect("write");
    }

    #[test]
    fn follows_tocs_and_xml_and_ignores_unreferenced_files() {
        let dir = tempfile::tempdir().expect("tempdir");
        let addon = dir.path().join("MyAddon");
        write(
            &addon,
            "MyAddon.toc",
            "## Interface: 11507\n## Title: My Addon\nEmbeds.xml\nCore.lua\nUI\\Frames.xml\nMissing.lua\n",
        );
        write(
            &addon,
            "MyAddon_Mainline.toc",
            "## Interface: 120000\nCore.lua\n",
        );
        write(&addon, "Other.toc", "## Interface: 11507\nStray.lua\n");
        write(&addon, "Bindings.xml", "<Bindings/>");
        write(
            &addon,
            "Embeds.xml",
            "<Ui><Include file=\"Libs\\Lib.xml\"/></Ui>",
        );
        write(&addon, "Core.lua", "print(1)");
        write(
            &addon,
            "UI/frames.xml",
            // The `..` include is ignored (CurseForge doesn't count it); Lib.xml still counts
            // because Embeds.xml includes it directly.
            "<Ui><Script file=\"Frames.lua\"/><Include file=\"..\\Other\\Up.xml\"/></Ui>",
        );
        write(&addon, "UI/Frames.lua", "print(2)");
        write(
            &addon,
            "Libs/Lib.xml",
            "<Ui><Script file=\"Lib.lua\"/></Ui>",
        );
        write(&addon, "Libs/Lib.lua", "print(3)");
        write(&addon, "Other/Up.xml", "<Ui><Script file=\"Up.lua\"/></Ui>");
        write(&addon, "Other/Up.lua", "print(7)");
        write(&addon, "Stray.lua", "print(4)");
        write(&addon, "README.md", "docs");

        let keys: Vec<String> = fingerprint_files(&addon)
            .expect("files")
            .into_iter()
            .map(|(k, _)| k)
            .collect();
        assert_eq!(
            keys,
            vec![
                "bindings.xml",
                "core.lua",
                "embeds.xml",
                "libs/lib.lua",
                "libs/lib.xml",
                "myaddon.toc",
                "myaddon_mainline.toc",
                "ui/frames.lua",
                "ui/frames.xml",
            ]
        );
        let before = folder_fingerprint(&addon).expect("fp").expect("some");
        write(&addon, "README.md", "changed docs");
        write(&addon, "Stray.lua", "print(5)");
        assert_eq!(
            folder_fingerprint(&addon).expect("fp"),
            Some(before),
            "unreferenced files don't count"
        );
        write(&addon, "Core.lua", "print( 1 )\r\n");
        assert_eq!(
            folder_fingerprint(&addon).expect("fp"),
            Some(before),
            "whitespace doesn't count"
        );
        write(&addon, "Libs/Lib.lua", "print(6)");
        assert_ne!(
            folder_fingerprint(&addon).expect("fp"),
            Some(before),
            "referenced code counts"
        );
    }

    #[test]
    fn wago_hash_is_md5_of_sorted_file_md5s() {
        let dir = tempfile::tempdir().expect("tempdir");
        let addon = dir.path().join("Hashed");
        write(&addon, "Hashed.toc", "## Interface: 11507\nCore.lua\n");
        write(&addon, "Core.lua", "print(1)");
        write(&addon, "README.md", "not counted");
        // Checks the combination rule; the MD5 primitive itself is checked against RFC 1321's
        // empty-string vector at the end.
        use md5::{Digest, Md5};
        let toc = hex(&Md5::digest(b"## Interface: 11507\nCore.lua\n"));
        let core = hex(&Md5::digest(b"print(1)"));
        let mut parts = [toc, core];
        parts.sort();
        let expected = hex(&Md5::digest(parts.concat().as_bytes()));
        assert_eq!(wago_hash(&addon).expect("hash"), Some(expected.clone()));
        assert_eq!(expected.len(), 32);
        // Unlike CurseForge's fingerprint, whitespace counts.
        write(&addon, "Core.lua", "print( 1 )");
        assert_ne!(wago_hash(&addon).expect("hash"), Some(expected));
        assert_eq!(
            hex(&Md5::digest(b"")),
            "d41d8cd98f00b204e9800998ecf8427e",
            "RFC 1321"
        );
    }

    #[test]
    fn one_pass_hashes_equal_the_separate_ones() {
        let dir = tempfile::tempdir().expect("tempdir");
        let addon = dir.path().join("Both");
        write(&addon, "Both.toc", "## Interface: 11507\nA.lua\nB.xml\n");
        write(&addon, "A.lua", "print( 1 )\r\n");
        write(&addon, "B.xml", "<Ui><Script file=\"C.lua\"/></Ui>");
        write(&addon, "C.lua", "print(3)");
        let both = folder_hashes(&addon).expect("hashes");
        assert_eq!(both.curseforge, folder_fingerprint(&addon).expect("fp"));
        assert_eq!(both.wago, wago_hash(&addon).expect("wago"));
        assert!(both.curseforge.is_some() && both.wago.is_some());
        let empty = dir.path().join("Empty");
        fs::create_dir_all(&empty).expect("mkdir");
        assert_eq!(folder_hashes(&empty).expect("ok"), FolderHashes::default());
    }

    #[test]
    fn folder_without_toc_has_no_fingerprint() {
        let dir = tempfile::tempdir().expect("tempdir");
        write(dir.path(), "Loose/file.lua", "x");
        assert_eq!(
            folder_fingerprint(&dir.path().join("Loose")).expect("fp"),
            None
        );
    }
}
