//! Hashing addon folders only when they changed (#166).
//!
//! Hashing reads every counted file of a folder, which takes seconds for big addons such as
//! QuestieDB. A check therefore starts from what's known:
//!
//! - **Installed by Addonium and untouched since:** a confirmed addon whose installed record
//!   still describes its folders (the TOC version recorded at install, the same folders, and no
//!   file or folder inside changed after the install) isn't hashed at all. The record says which
//!   release it is.
//! - **Everything else** is hashed through a [`HashCache`]: a folder whose
//!   [`FolderSignature`] (file count, total size, newest modification and status-change times,
//!   inode) is the one its kept hashes were computed for keeps them, and any other folder is
//!   hashed again.
//!
//! When in doubt (no signature, no kept hashes, other hashing rules), the folder is hashed.

use std::collections::{HashMap, HashSet};
use std::io;
use std::path::Path;
use std::sync::Mutex;

use addonium_core::{CachedHashes, FolderSignature, InstalledAddon, InstalledRelease, Mapping};

use crate::fingerprint::{FolderHashes, HASH_RULES, folder_signature};
use crate::{AddonInput, FolderInput};

/// Computes a folder's hashes: [`crate::folder_hashes`] in the app, a counting stand-in in tests.
pub type Hasher<'a> = dyn Fn(&Path) -> io::Result<FolderHashes> + Sync + 'a;

/// A folder that changed this recently isn't kept: on file systems with coarse timestamps, a
/// write in the same tick as the hashing wouldn't change the signature.
const SETTLE_NS: i64 = 3_000_000_000;

/// One addon as a check sees it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckAddon {
    /// Its folders, hashed unless `unchanged_since_install`.
    pub input: AddonInput,
    /// The main folder's TOC version.
    pub toc_version: Option<String>,
    /// Confirmed, installed by Addonium, and untouched since: its installed record says what it
    /// is, and its folders weren't hashed.
    pub unchanged_since_install: bool,
    /// Installed by Addonium and untouched since ([`unchanged_since_install()`]), confirmed or not.
    /// Only then does its installed record name the files' release; while the TOC still shows the
    /// recorded version but the files changed, they're modified locally (#215).
    pub matches_installed_record: bool,
}

/// Folder hashes kept from earlier checks, and the ones this check computed.
#[derive(Debug)]
pub struct HashCache {
    known: Mutex<HashMap<String, CachedHashes>>,
    fresh: Mutex<HashSet<String>>,
    /// See [`SETTLE_NS`].
    settle_ns: i64,
}

impl HashCache {
    /// A cache holding the hashes kept for one game version (see `Store::folder_hashes`).
    #[must_use]
    pub fn new(kept: Vec<CachedHashes>) -> Self {
        Self {
            known: Mutex::new(kept.into_iter().map(|c| (c.folder.clone(), c)).collect()),
            fresh: Mutex::default(),
            settle_ns: SETTLE_NS,
        }
    }

    /// A cache that keeps hashes of folders however recently they changed: tests write their
    /// folders just before hashing them.
    #[cfg(test)]
    pub(crate) fn keeping_recent(kept: Vec<CachedHashes>) -> Self {
        Self {
            settle_ns: 0,
            ..Self::new(kept)
        }
    }

    /// The hashes of `folder` in `addons_dir`: the kept ones while its signature is unchanged,
    /// otherwise computed with `hasher` (and kept). A folder that can't be hashed gets none, and
    /// nothing is kept for it.
    pub fn hashes(&self, addons_dir: &Path, folder: &str, hasher: &Hasher<'_>) -> FolderHashes {
        let path = addons_dir.join(folder);
        // Taken before hashing: a change during hashing then shows next time.
        let Ok(signature) = folder_signature(&path) else {
            return hasher(&path).unwrap_or_default();
        };
        if let Some(kept) = self.known.lock().ok().and_then(|known| {
            known
                .get(folder)
                .filter(|k| k.signature == signature && k.algorithm == HASH_RULES)
                .cloned()
        }) {
            return FolderHashes {
                curseforge: kept.fingerprint,
                wago: kept.wago_hash,
            };
        }
        let Ok(hashes) = hasher(&path) else {
            return FolderHashes::default();
        };
        if settled(&signature, self.settle_ns)
            && let (Ok(mut known), Ok(mut fresh)) = (self.known.lock(), self.fresh.lock())
        {
            known.insert(
                folder.to_owned(),
                CachedHashes {
                    folder: folder.to_owned(),
                    signature,
                    algorithm: HASH_RULES,
                    fingerprint: hashes.curseforge,
                    wago_hash: hashes.wago.clone(),
                },
            );
            fresh.insert(folder.to_owned());
        }
        hashes
    }

    /// The hashes computed since the cache was made, to keep (see `Store::save_folder_hashes`).
    #[must_use]
    pub fn fresh(&self) -> Vec<CachedHashes> {
        let (Ok(known), Ok(fresh)) = (self.known.lock(), self.fresh.lock()) else {
            return Vec::new();
        };
        let mut out: Vec<CachedHashes> =
            fresh.iter().filter_map(|f| known.get(f).cloned()).collect();
        out.sort_by(|a, b| a.folder.cmp(&b.folder));
        out
    }
}

/// Whether nothing in the folder changed within `settle_ns` of now.
fn settled(signature: &FolderSignature, settle_ns: i64) -> bool {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()
        .and_then(|d| i64::try_from(d.as_nanos()).ok())
        .unwrap_or(i64::MAX);
    let newest = signature
        .newest_ctime_ns
        .map_or(signature.newest_mtime_ns, |c| {
            c.max(signature.newest_mtime_ns)
        });
    newest <= now.saturating_sub(settle_ns)
}

impl AddonInput {
    /// The input for a scanned addon, hashing its folders through `cache`. Reads files: call it
    /// off the async runtime.
    #[must_use]
    pub fn with_cache(
        addons_dir: &Path,
        addon: &InstalledAddon,
        cache: &HashCache,
        hasher: &Hasher<'_>,
    ) -> Self {
        Self {
            addon: addon.id.clone(),
            title: addon.title.clone(),
            folders: addon
                .folders
                .iter()
                .map(|f| {
                    let hashes = cache.hashes(addons_dir, &f.name, hasher);
                    FolderInput {
                        name: f.name.clone(),
                        fingerprint: hashes.curseforge,
                        wago_hash: hashes.wago,
                    }
                })
                .collect(),
            ids: addon.source_ids.clone(),
        }
    }

    /// The input for a scanned addon without hashes.
    fn unhashed(addon: &InstalledAddon) -> Self {
        Self {
            addon: addon.id.clone(),
            title: addon.title.clone(),
            folders: addon
                .folders
                .iter()
                .map(|f| FolderInput {
                    name: f.name.clone(),
                    fingerprint: None,
                    wago_hash: None,
                })
                .collect(),
            ids: addon.source_ids.clone(),
        }
    }
}

/// Whether `record` still describes `addon`'s files: the main TOC still shows the version
/// recorded at install, every folder of the addon came with the install, and every installed
/// folder is there with nothing inside changed since the install (by status-change time, which
/// no program can set back). Platforms without status-change times never qualify.
#[must_use]
pub fn unchanged_since_install(
    addons_dir: &Path,
    addon: &InstalledAddon,
    record: &InstalledRelease,
) -> bool {
    let same_toc = record.toc_version.is_some() && record.toc_version == addon.version;
    let same_folders = addon.folders.iter().all(|f| {
        record
            .folders
            .iter()
            .any(|r| r.eq_ignore_ascii_case(&f.name))
    });
    #[allow(clippy::cast_precision_loss)]
    let untouched = |folder: &String| {
        folder_signature(&addons_dir.join(folder))
            .ok()
            .and_then(|s| s.newest_ctime_ns)
            .is_some_and(|ctime| ctime as f64 / 1_000_000.0 <= record.installed_ms)
    };
    same_toc && same_folders && !record.folders.is_empty() && record.folders.iter().all(untouched)
}

/// Whether `addon`'s files changed since Addonium installed them although its main TOC still
/// shows the version `record` noted, so the record would otherwise pass for them: some folder
/// changed after the install (or the platform can't tell), went missing, or didn't come with
/// it. Such files are modified locally, and replacing them needs the user's go-ahead (#215).
#[must_use]
pub fn changed_since_install(
    addons_dir: &Path,
    addon: &InstalledAddon,
    record: &InstalledRelease,
) -> bool {
    let same_toc = record.toc_version.is_some() && record.toc_version == addon.version;
    same_toc && !unchanged_since_install(addons_dir, addon, record)
}

/// The check's inputs for `addons`, in the same order. Confirmed addons that
/// [`unchanged_since_install`] are left unhashed; the others are hashed through `cache`, in
/// parallel across the CPU's cores. Reads files: call it off the async runtime.
#[must_use]
pub fn prepare_check(
    addons_dir: &Path,
    addons: &[InstalledAddon],
    mappings: &[Mapping],
    installed: &[InstalledRelease],
    cache: &HashCache,
    hasher: &Hasher<'_>,
) -> Vec<CheckAddon> {
    let prepare = |addon: &InstalledAddon| {
        let confirmed = mappings.iter().any(|m| m.addon == addon.id && m.confirmed);
        let as_recorded = installed
            .iter()
            .find(|r| r.addon == addon.id)
            .is_some_and(|r| unchanged_since_install(addons_dir, addon, r));
        let unchanged = confirmed && as_recorded;
        CheckAddon {
            input: if unchanged {
                AddonInput::unhashed(addon)
            } else {
                AddonInput::with_cache(addons_dir, addon, cache, hasher)
            },
            toc_version: addon.version.clone(),
            unchanged_since_install: unchanged,
            matches_installed_record: as_recorded,
        }
    };
    in_parallel(addons, &prepare)
}

/// `f` over `items` on a few threads, keeping their order.
pub(crate) fn in_parallel<T: Sync, R: Send>(items: &[T], f: &(dyn Fn(&T) -> R + Sync)) -> Vec<R> {
    let threads = std::thread::available_parallelism()
        .map_or(4, std::num::NonZeroUsize::get)
        .clamp(1, 8);
    let chunk = items.len().div_ceil(threads).max(1);
    std::thread::scope(|scope| {
        let handles: Vec<_> = items
            .chunks(chunk)
            .map(|part| scope.spawn(move || part.iter().map(f).collect::<Vec<_>>()))
            .collect();
        handles
            .into_iter()
            .flat_map(|h| h.join().unwrap_or_else(|e| std::panic::resume_unwind(e)))
            .collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use addonium_core::{Channel, MatchedBy, Source, Store};

    const GAME: &str = "_classic_era_";

    fn write_addon(dir: &Path, name: &str, version: &str, code: &str) {
        let folder = dir.join(name);
        std::fs::create_dir_all(&folder).expect("folder");
        std::fs::write(
            folder.join(format!("{name}.toc")),
            format!("## Interface: 11509\n## Title: {name}\n## Version: {version}\n{name}.lua\n"),
        )
        .expect("toc");
        std::fs::write(folder.join(format!("{name}.lua")), code).expect("lua");
    }

    fn scan(dir: &Path) -> Vec<InstalledAddon> {
        addonium_toc::scan_addons(dir, Some("1.15.9"))
            .expect("scan")
            .addons
    }

    fn confirmed(addon: &str) -> Mapping {
        Mapping {
            game_folder: GAME.to_owned(),
            addon: addon.to_owned(),
            source: Source::Curseforge,
            project_id: "7".to_owned(),
            channel: Channel::Stable,
            matched_by: MatchedBy::User,
            confirmed: true,
        }
    }

    fn record(addon: &str, toc_version: &str, installed_ms: f64) -> InstalledRelease {
        InstalledRelease {
            game_folder: GAME.to_owned(),
            addon: addon.to_owned(),
            source: Source::Curseforge,
            project_id: "7".to_owned(),
            release_id: "70".to_owned(),
            version: toc_version.to_owned(),
            folders: vec![addon.to_owned()],
            toc_version: Some(toc_version.to_owned()),
            installed_ms,
            previous_release_id: None,
            previous_version: None,
        }
    }

    fn now_ms() -> f64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("clock")
            .as_secs_f64()
            * 1000.0
    }

    /// Counts the folders it hashes: each one means reading the folder's files.
    struct Counting(AtomicUsize);

    impl Counting {
        fn new() -> Self {
            Self(AtomicUsize::new(0))
        }

        fn hash(&self, path: &Path) -> io::Result<FolderHashes> {
            self.0.fetch_add(1, Ordering::SeqCst);
            crate::folder_hashes(path)
        }

        fn take(&self) -> usize {
            self.0.swap(0, Ordering::SeqCst)
        }
    }

    /// One check as the app runs it: hashes kept in the state database between checks.
    fn check_once(
        store: &Store,
        dir: &Path,
        mappings: &[Mapping],
        installed: &[InstalledRelease],
        counting: &Counting,
    ) -> Vec<CheckAddon> {
        let addons = scan(dir);
        let cache = HashCache::keeping_recent(store.folder_hashes(GAME).expect("kept"));
        let out = prepare_check(dir, &addons, mappings, installed, &cache, &|p| {
            counting.hash(p)
        });
        let present: Vec<String> = addons
            .iter()
            .flat_map(|a| a.folders.iter().map(|f| f.name.clone()))
            .collect();
        store
            .save_folder_hashes(GAME, &cache.fresh(), &present)
            .expect("keep");
        out
    }

    #[test]
    fn a_second_check_reads_no_files_when_nothing_changed() {
        let dir = tempfile::tempdir().expect("tempdir");
        write_addon(dir.path(), "Alpha", "1.0", "print('alpha')");
        write_addon(dir.path(), "Beta", "2.0", "print('beta')");
        let store = Store::open_in_memory().expect("store");
        let counting = Counting::new();

        let first = check_once(&store, dir.path(), &[], &[], &counting);
        assert_eq!(counting.take(), 2, "both folders hashed the first time");
        assert!(
            first
                .iter()
                .all(|a| a.input.folders[0].fingerprint.is_some())
        );
        assert_eq!(store.folder_hashes(GAME).expect("kept").len(), 2);

        let second = check_once(&store, dir.path(), &[], &[], &counting);
        assert_eq!(counting.take(), 0, "no file read the second time");
        assert_eq!(second, first, "the same hashes, from the database");
    }

    #[test]
    fn a_changed_file_is_hashed_again() {
        let dir = tempfile::tempdir().expect("tempdir");
        write_addon(dir.path(), "Alpha", "1.0", "print('alpha')");
        write_addon(dir.path(), "Beta", "2.0", "print('beta')");
        let store = Store::open_in_memory().expect("store");
        let counting = Counting::new();
        let before = check_once(&store, dir.path(), &[], &[], &counting);
        counting.take();

        // A local edit that grows the file.
        let lua = dir.path().join("Alpha/Alpha.lua");
        std::fs::write(&lua, "print('alpha, edited')").expect("edit");
        let after = check_once(&store, dir.path(), &[], &[], &counting);
        assert_eq!(counting.take(), 1, "only the changed folder");
        assert_ne!(
            after[0].input.folders[0].fingerprint,
            before[0].input.folders[0].fingerprint
        );
        assert_eq!(after[1], before[1]);

        // An edit of the same size: its modification time gives it away.
        std::fs::write(&lua, "print('alpha, EDITED')").expect("edit");
        let old = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000);
        std::fs::File::options()
            .write(true)
            .open(&lua)
            .and_then(|f| f.set_modified(old))
            .expect("set time");
        let again = check_once(&store, dir.path(), &[], &[], &counting);
        assert_eq!(counting.take(), 1);
        assert_ne!(
            again[0].input.folders[0].fingerprint,
            after[0].input.folders[0].fingerprint
        );

        // A new file in the folder.
        std::fs::write(dir.path().join("Beta/extra.lua"), "x").expect("add");
        check_once(&store, dir.path(), &[], &[], &counting);
        assert_eq!(counting.take(), 1);
    }

    #[test]
    fn hashes_from_other_rules_or_a_replaced_folder_are_not_used() {
        let dir = tempfile::tempdir().expect("tempdir");
        write_addon(dir.path(), "Alpha", "1.0", "print('alpha')");
        let store = Store::open_in_memory().expect("store");
        let counting = Counting::new();
        check_once(&store, dir.path(), &[], &[], &counting);
        counting.take();

        let mut kept = store.folder_hashes(GAME).expect("kept");
        kept[0].algorithm = HASH_RULES + 1;
        store
            .save_folder_hashes(GAME, &kept, &["Alpha".to_owned()])
            .expect("save");
        check_once(&store, dir.path(), &[], &[], &counting);
        assert_eq!(counting.take(), 1, "other hashing rules");

        let mut kept = store.folder_hashes(GAME).expect("kept");
        kept[0].signature.inode = kept[0].signature.inode.wrapping_add(1);
        store
            .save_folder_hashes(GAME, &kept, &["Alpha".to_owned()])
            .expect("save");
        check_once(&store, dir.path(), &[], &[], &counting);
        assert_eq!(counting.take(), 1, "another folder under the same name");
    }

    #[test]
    fn recently_changed_folders_are_hashed_but_not_kept() {
        let dir = tempfile::tempdir().expect("tempdir");
        write_addon(dir.path(), "Alpha", "1.0", "print('alpha')");
        let addons = scan(dir.path());
        let cache = HashCache::new(Vec::new());
        let counting = Counting::new();
        let out = prepare_check(dir.path(), &addons, &[], &[], &cache, &|p| counting.hash(p));
        assert_eq!(counting.take(), 1);
        assert!(out[0].input.folders[0].fingerprint.is_some());
        assert!(cache.fresh().is_empty(), "written just now: not kept");
    }

    #[cfg(unix)]
    #[test]
    fn untouched_installs_are_not_hashed() {
        let dir = tempfile::tempdir().expect("tempdir");
        write_addon(dir.path(), "Alpha", "1.0", "print('alpha')");
        write_addon(dir.path(), "Beta", "2.0", "print('beta')");
        let installed_at = now_ms();
        let store = Store::open_in_memory().expect("store");
        let counting = Counting::new();
        let mappings = [confirmed("Alpha"), confirmed("Beta")];
        let installed = [
            record("Alpha", "1.0", installed_at),
            record("Beta", "2.0", installed_at),
        ];

        // Even the first check: the record says what's there.
        let out = check_once(&store, dir.path(), &mappings, &installed, &counting);
        assert_eq!(counting.take(), 0);
        assert!(out.iter().all(|a| a.unchanged_since_install));
        assert!(out.iter().all(|a| a.input.folders[0].fingerprint.is_none()));

        // Unconfirmed, or the TOC shows another version: hashed.
        let out = check_once(
            &store,
            dir.path(),
            &mappings[..1],
            &[
                record("Alpha", "0.9", installed_at),
                record("Beta", "2.0", installed_at),
            ],
            &counting,
        );
        assert_eq!(counting.take(), 2);
        assert!(out.iter().all(|a| !a.unchanged_since_install));

        // Edited after the install: hashed, so a local edit still shows.
        std::thread::sleep(std::time::Duration::from_millis(50));
        std::fs::write(dir.path().join("Beta/Beta.lua"), "print('mine')").expect("edit");
        let out = check_once(&store, dir.path(), &mappings, &installed, &counting);
        assert_eq!(counting.take(), 1, "only the edited addon");
        assert!(out[0].unchanged_since_install);
        assert!(!out[1].unchanged_since_install);
        assert!(out[1].input.folders[0].fingerprint.is_some());

        // A folder the install didn't bring.
        let mut other = record("Alpha", "1.0", installed_at);
        other.folders = vec!["Alpha_Old".to_owned()];
        assert!(!unchanged_since_install(
            dir.path(),
            &scan(dir.path())[0],
            &other
        ));
    }

    /// Sources without fingerprints can't tell an edit from the release: the install's record
    /// can, for confirmed and unconfirmed addons alike, at the check and just before an update
    /// (#215).
    #[cfg(unix)]
    #[test]
    fn edits_since_the_install_are_noticed_without_fingerprints() {
        let dir = tempfile::tempdir().expect("tempdir");
        write_addon(dir.path(), "Alpha", "1.0", "print('alpha')");
        write_addon(dir.path(), "Beta", "2.0", "print('beta')");
        let installed_at = now_ms();
        let installed = [
            record("Alpha", "1.0", installed_at),
            record("Beta", "2.0", installed_at),
        ];
        std::thread::sleep(std::time::Duration::from_millis(50));
        // Edited without touching the TOC: the version still says 2.0.
        std::fs::write(dir.path().join("Beta/Beta.lua"), "print('mine')").expect("edit");
        let addons = scan(dir.path());
        let counting = Counting::new();
        let out = prepare_check(
            dir.path(),
            &addons,
            &[confirmed("Beta")],
            &installed,
            &HashCache::new(Vec::new()),
            &|p| counting.hash(p),
        );
        assert!(
            out[0].matches_installed_record,
            "untouched, though unconfirmed"
        );
        assert!(!out[0].unchanged_since_install, "unconfirmed: still hashed");
        assert!(!out[1].matches_installed_record);
        assert!(!out[1].unchanged_since_install);

        // The same answer for the update's last look.
        assert!(!changed_since_install(
            dir.path(),
            &addons[0],
            &installed[0]
        ));
        assert!(changed_since_install(dir.path(), &addons[1], &installed[1]));
        // Another TOC version: the record doesn't pass for the files, so nothing to protect.
        assert!(!changed_since_install(
            dir.path(),
            &addons[1],
            &record("Beta", "1.9", installed_at)
        ));
        // A folder the install didn't bring.
        let mut other = record("Alpha", "1.0", installed_at);
        other.folders = vec!["Alpha_Old".to_owned()];
        assert!(changed_since_install(dir.path(), &addons[0], &other));
        // A folder that was there at the install went missing.
        let mut more = record("Alpha", "1.0", installed_at);
        more.folders.push("Alpha_Options".to_owned());
        assert!(changed_since_install(dir.path(), &addons[0], &more));
    }
}
