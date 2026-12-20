//! Download, verify, atomic install, rollback and WTF backups.
//!
//! Part of [Addonium](https://github.com/addonium-app/addonium). How installs stay atomic is
//! decided in ADR-0013:
//!
//! 1. Download the release into `Interface/AddOns/.addonium/<op>/`.
//! 2. Verify its size and hash when the source lists them.
//! 3. Extract it into `new/`, refusing unsafe archives.
//! 4. Swap the addon's folders with renames, under a journal.
//! 5. Delete the staging.
//!
//! Any failure leaves the previous version in place. [`recover`] undoes a swap that a crash
//! interrupted.
//!
//! Rules that apply here:
//! - Writes only inside `Interface/AddOns` and our own backup locations (hard rule 2).
//! - Atomic writes: temp, verify, rename. Interrupted operations leave the previous version
//!   intact (hard rule 7).
//! - Download URLs are used once and never stored or logged (ADR-0010).

pub mod backup;
mod extract;
pub mod remove;
mod swap;
mod verify;

use std::io::Write;
use std::path::Path;

use addonium_sources::Release;
use addonium_sources::download::{DownloadAuth, DownloadError, Downloader};
use addonium_toc::{ClientFamily, choose_toc, parse_toc};
use thiserror::Error;

pub use swap::recover;

/// Held from the conflict check through the swap, so two installs running at once (in one batch
/// or two) can't both decide a folder is free and then both claim it. Downloads and extraction
/// run outside it.
static SWAP_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Largest download accepted when the source doesn't list the size.
const MAX_DOWNLOAD: u64 = 16 * 1024 * 1024 * 1024;

/// Why an install didn't happen. The previous version is always still in place.
#[derive(Debug, Error)]
pub enum InstallError {
    #[error("the author doesn't allow downloads from this source in other apps")]
    Withheld,
    #[error("the download failed: {0}")]
    Download(#[from] DownloadError),
    #[error("the download is damaged: {0}")]
    Corrupt(String),
    #[error("the download can't be installed safely: {0}")]
    BadArchive(String),
    #[error("the download contains no addon folders")]
    NoAddons,
    #[error("the release includes {}, which is already in your AddOns folder and isn't part of this addon; nothing was changed", .folders.join(", "))]
    Conflict { folders: Vec<String> },
    /// The release's folders don't fit the addon: it may be a different addon (a wrong match).
    #[error(
        "the download doesn't contain {main}, so it may be a different addon; nothing was changed"
    )]
    NotThisAddon { main: String },
    /// The release no longer has some of the addon's folders; updating would remove them.
    #[error("this release no longer includes {}; nothing was changed", .folders.join(", "))]
    WouldRemove { folders: Vec<String> },
    #[error("{what} failed: {message}")]
    Io { what: String, message: String },
}

impl InstallError {
    pub(crate) fn io(what: &str, e: &std::io::Error) -> Self {
        Self::Io {
            what: what.to_owned(),
            message: e.to_string(),
        }
    }
}

/// What to install, and where.
#[derive(Debug, Clone, Copy)]
pub struct Plan<'a> {
    /// The game version's `Interface/AddOns`.
    pub addons_dir: &'a Path,
    pub release: &'a Release,
    /// The addon's folders now (empty for a new install). They're all replaced: folders the
    /// release no longer has are removed.
    pub current: &'a [String],
    /// The addon's main folder now, kept as the main folder if the release still has it.
    pub current_main: Option<&'a str>,
    /// The game version's client family, to read the right TOC afterwards.
    pub family: Option<ClientFamily>,
    /// The source's key, when its own site serves the download (Wago). Sent to that site only.
    pub auth: Option<&'a DownloadAuth>,
    /// Whether folders the release no longer has may go to the Trash: the user agreed, or
    /// Addonium installed the current folders itself. Without it, such a release is refused
    /// ([`InstallError::WouldRemove`]).
    pub remove_dropped: bool,
    /// Moves a dropped folder to the Trash: [`remove::to_trash`] when `None` (tests pass a
    /// stand-in).
    pub trash: Option<fn(&Path) -> std::io::Result<()>>,
}

/// How far an install got, for progress display.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    Downloading { received: u64, total: Option<u64> },
    Installing,
}

/// A finished install.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Installed {
    /// The release's folders, sorted.
    pub folders: Vec<String>,
    /// The addon's main folder now.
    pub main: String,
    /// The main folder's `## Version`.
    pub toc_version: Option<String>,
    /// Folders the addon had that the release no longer has, moved to the Trash.
    pub dropped: Vec<String>,
    /// Dropped folders that couldn't be moved to the Trash: still in `AddOns`.
    pub left_in_place: Vec<String>,
}

/// Downloads, verifies and installs `plan.release` over the addon's current folders.
///
/// # Errors
///
/// See [`InstallError`]. Whatever happens, the addon's previous folders are still in place
/// unless this returns `Ok`.
pub async fn install(
    downloader: &Downloader,
    plan: Plan<'_>,
    progress: &(dyn Fn(Stage) + Sync),
) -> Result<Installed, InstallError> {
    install_with(downloader, plan, progress, &|_| swap::Fault::None).await
}

async fn install_with(
    downloader: &Downloader,
    plan: Plan<'_>,
    progress: &(dyn Fn(Stage) + Sync),
    hook: &dyn Fn(swap::Step) -> swap::Fault,
) -> Result<Installed, InstallError> {
    let url = plan
        .release
        .download_url
        .as_deref()
        .ok_or(InstallError::Withheld)?;
    let op = swap::Operation::create(plan.addons_dir)?;
    let result = async {
        let archive = op.dir.join("download.zip");
        download(downloader, url, plan.auth, &archive, plan.release, progress).await?;
        progress(Stage::Installing);
        verify::check(&archive, plan.release.size, plan.release.hash.as_ref())?;
        let folders = extract::extract(&archive, &op.new_dir(), extract::Limits::default())?;
        let _ = std::fs::remove_file(&archive);
        fits_the_addon(plan.current, plan.current_main, &folders)?;
        let dropped = dropped_folders(plan.current, &folders);
        if !dropped.is_empty() && !plan.remove_dropped {
            return Err(InstallError::WouldRemove { folders: dropped });
        }
        // Dropped folders stay out of the swap; they go to the Trash once it succeeded.
        let kept: Vec<String> = plan
            .current
            .iter()
            .filter(|c| !dropped.contains(c))
            .cloned()
            .collect();
        // A poisoned lock only means another install panicked; the disk state is still checked.
        let _guard = SWAP_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let conflicts = outside_the_addon(plan.addons_dir, plan.current, &folders);
        if !conflicts.is_empty() {
            return Err(InstallError::Conflict { folders: conflicts });
        }
        match swap::swap(plan.addons_dir, &op, &kept, &folders, hook) {
            Ok(()) => Ok((folders, dropped)),
            Err(swap::SwapStop::Failed(e)) => Err(e),
            // Only tests crash on purpose; leave everything for `recover`.
            Err(swap::SwapStop::Crashed) => Err(InstallError::io(
                "installing",
                &std::io::Error::other("interrupted"),
            )),
        }
    }
    .await;
    match result {
        Ok((folders, dropped)) => {
            op.discard();
            let main = main_folder(&folders, plan.current_main);
            let toc_version = toc_version(&plan.addons_dir.join(&main), &main, plan.family);
            let trash = plan.trash.unwrap_or(remove::to_trash);
            let (moved, left_in_place) = dropped
                .into_iter()
                .partition(|name| trash(&plan.addons_dir.join(name)).is_ok());
            Ok(Installed {
                folders,
                main,
                toc_version,
                dropped: moved,
                left_in_place,
            })
        }
        Err(e) => {
            if !hook_crashed(&e) {
                op.discard();
            }
            Err(e)
        }
    }
}

/// The addon's `current` folders that the release's `folders` don't include.
fn dropped_folders(current: &[String], folders: &[String]) -> Vec<String> {
    current
        .iter()
        .filter(|c| !folders.iter().any(|f| f.eq_ignore_ascii_case(c)))
        .cloned()
        .collect()
}

/// Whether a release's `folders` can replace the addon's `current` ones: it must bring the
/// addon's main folder (or, without one, share a folder with it). Otherwise it's likely another
/// addon, and installing it would swap the user's addon for something else. A new install
/// (`current` empty) always fits. Case is ignored: a folder's case may differ between a source's
/// archive and a case-insensitive disk.
fn fits_the_addon(
    current: &[String],
    current_main: Option<&str>,
    folders: &[String],
) -> Result<(), InstallError> {
    let has = |name: &str| folders.iter().any(|f| f.eq_ignore_ascii_case(name));
    let fits = match current_main {
        _ if current.is_empty() => true,
        Some(main) => has(main),
        None => current.iter().any(|c| has(c)),
    };
    if fits {
        Ok(())
    } else {
        Err(InstallError::NotThisAddon {
            main: current_main
                .or_else(|| current.first().map(String::as_str))
                .unwrap_or_default()
                .to_owned(),
        })
    }
}

fn hook_crashed(e: &InstallError) -> bool {
    matches!(e, InstallError::Io { message, .. } if message == "interrupted")
}

async fn download(
    downloader: &Downloader,
    url: &str,
    auth: Option<&DownloadAuth>,
    archive: &Path,
    release: &Release,
    progress: &(dyn Fn(Stage) + Sync),
) -> Result<(), InstallError> {
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(archive)
        .map_err(|e| InstallError::io("saving the download", &e))?;
    let total = release.size;
    // Report about every 1% (at least every 256 KiB), not every chunk.
    let step = total.map_or(256 * 1024, |t| (t / 100).max(256 * 1024));
    let mut received: u64 = 0;
    let mut reported: u64 = 0;
    progress(Stage::Downloading { received: 0, total });
    let mut sink = |chunk: &[u8]| {
        file.write_all(chunk)?;
        received += chunk.len() as u64;
        if received - reported >= step {
            reported = received;
            progress(Stage::Downloading { received, total });
        }
        Ok(())
    };
    downloader
        .fetch_with(url, auth, release.size.unwrap_or(MAX_DOWNLOAD), &mut sink)
        .await?;
    file.sync_all()
        .map_err(|e| InstallError::io("saving the download", &e))
}

/// Whether `name` is a plain addon folder name: one path component that isn't hidden, so joining
/// it to a folder can't leave that folder. Names read back from disk are checked with it.
pub(crate) fn is_folder_name(name: &str) -> bool {
    !name.is_empty() && !name.starts_with('.') && !name.contains(['/', '\\', '\0'])
}

/// Release folders that already exist in `addons_dir` but aren't one of the addon's `current`
/// folders. They belong to another addon (or are strays), so the install must not replace them.
///
/// Compared by what's on disk, not by name: macOS volumes ignore case and Unicode
/// normalisation, so two names that differ as text can be the same folder (ADR-0013).
fn outside_the_addon(addons_dir: &Path, current: &[String], folders: &[String]) -> Vec<String> {
    let ours: Vec<FolderId> = current
        .iter()
        .filter_map(|c| folder_id(&addons_dir.join(c)))
        .collect();
    folders
        .iter()
        .filter(|f| folder_id(&addons_dir.join(f)).is_some_and(|id| !ours.contains(&id)))
        .cloned()
        .collect()
}

#[cfg(unix)]
type FolderId = (u64, u64);

/// The folder's identity on disk (device and inode), if it exists.
#[cfg(unix)]
fn folder_id(path: &Path) -> Option<FolderId> {
    use std::os::unix::fs::MetadataExt;
    let meta = std::fs::metadata(path).ok()?;
    Some((meta.dev(), meta.ino()))
}

// Other platforms come later (ADR-0006); until then, the canonical path stands in.
#[cfg(not(unix))]
type FolderId = std::path::PathBuf;

#[cfg(not(unix))]
fn folder_id(path: &Path) -> Option<FolderId> {
    std::fs::canonicalize(path).ok()
}

/// The addon's main folder after the install: the current one if the release still has it,
/// else the folder the others are named after (`DBM-Core` for `DBM-Core_Options`…), else the
/// first by name.
fn main_folder(folders: &[String], current: Option<&str>) -> String {
    if let Some(current) = current
        && let Some(f) = folders.iter().find(|f| f.eq_ignore_ascii_case(current))
    {
        return f.clone();
    }
    let prefixed = |f: &String| {
        let lower = f.to_lowercase();
        folders
            .iter()
            .filter(|o| *o != f && o.to_lowercase().starts_with(&lower))
            .count()
    };
    folders
        .iter()
        .max_by(|a, b| {
            prefixed(a)
                .cmp(&prefixed(b))
                .then_with(|| b.len().cmp(&a.len()))
                .then_with(|| b.cmp(a))
        })
        .cloned()
        .unwrap_or_default()
}

/// The `## Version` of the TOC the game loads from `folder`.
fn toc_version(folder: &Path, name: &str, family: Option<ClientFamily>) -> Option<String> {
    let files: Vec<String> = std::fs::read_dir(folder)
        .ok()?
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .collect();
    let choice = choose_toc(name, &files, family).or_else(|| choose_toc(name, &files, None))?;
    let bytes = std::fs::read(folder.join(choice.file)).ok()?;
    parse_toc(&bytes).ok()?.version().map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;
    use addonium_sources::{Channel, FileHash, HashAlgorithm};
    use sha1::Digest;
    use wiremock::matchers::path;
    use wiremock::{Mock, MockServer, ResponseTemplate};

    fn release(url: Option<String>, bytes: &[u8]) -> Release {
        let sha1: String = sha1::Sha1::digest(bytes)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        Release {
            project_id: "1".to_owned(),
            id: "11".to_owned(),
            version: "2.0".to_owned(),
            file_name: "Meters-2.0.zip".to_owned(),
            channel: Channel::Stable,
            released_ms: None,
            download_url: url,
            game_versions: vec![],
            modules: vec![],
            size: Some(bytes.len() as u64),
            hash: FileHash::new(HashAlgorithm::Sha1, &sha1),
        }
    }

    fn zip_bytes(dir: &Path, entries: &[(&str, &[u8])]) -> Vec<u8> {
        let path = dir.join("release.zip");
        extract::tests::zip_of(&path, entries);
        std::fs::read(path).expect("zip")
    }

    struct World {
        _dir: tempfile::TempDir,
        addons: std::path::PathBuf,
        server: MockServer,
        bytes: Vec<u8>,
    }

    async fn world(entries: &[(&str, &[u8])]) -> World {
        let dir = tempfile::tempdir().expect("tempdir");
        let addons = dir.path().join("AddOns");
        for (rel, text) in [
            ("Meters/Meters.toc", "## Version: 1.0\n"),
            ("Meters_Old/Meters_Old.toc", ""),
            ("Other/Other.toc", ""),
        ] {
            let p = addons.join(rel);
            std::fs::create_dir_all(p.parent().expect("parent")).expect("mkdir");
            std::fs::write(p, text).expect("write");
        }
        let bytes = zip_bytes(dir.path(), entries);
        let server = MockServer::start().await;
        Mock::given(path("/f.zip"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(bytes.clone()))
            .mount(&server)
            .await;
        World {
            _dir: dir,
            addons,
            server,
            bytes,
        }
    }

    /// Stands in for the Trash: deletes the folder (tests run in temp dirs).
    fn fake_trash(path: &Path) -> std::io::Result<()> {
        std::fs::remove_dir_all(path)
    }

    const RELEASE: &[(&str, &[u8])] = &[
        ("Meters/Meters.toc", b"## Version: 2.0\n"),
        ("Meters/core.lua", b"print('v2')"),
        ("Meters_Config/Meters_Config.toc", b""),
    ];

    fn current() -> Vec<String> {
        vec!["Meters".to_owned(), "Meters_Old".to_owned()]
    }

    #[tokio::test]
    async fn installs_a_release_over_the_old_folders() {
        let w = world(RELEASE).await;
        let release = release(Some(format!("{}/f.zip", w.server.uri())), &w.bytes);
        let stages = std::sync::Mutex::new(Vec::new());
        let downloader = Downloader::for_local_tests().expect("downloader");
        let done = install(
            &downloader,
            Plan {
                addons_dir: &w.addons,
                release: &release,
                current: &current(),
                current_main: Some("Meters"),
                family: Some(ClientFamily::Retail),
                auth: None,
                remove_dropped: true,
                trash: Some(fake_trash),
            },
            &|s| stages.lock().expect("lock").push(s),
        )
        .await
        .expect("installs");
        assert_eq!(
            done,
            Installed {
                folders: vec!["Meters".to_owned(), "Meters_Config".to_owned()],
                main: "Meters".to_owned(),
                toc_version: Some("2.0".to_owned()),
                dropped: vec!["Meters_Old".to_owned()],
                left_in_place: vec![],
            }
        );
        assert_eq!(
            std::fs::read(w.addons.join("Meters/core.lua")).expect("new file"),
            b"print('v2')"
        );
        assert!(
            !w.addons.join("Meters_Old").exists(),
            "dropped folder removed"
        );
        assert!(
            w.addons.join("Other/Other.toc").exists(),
            "other addon untouched"
        );
        assert!(!w.addons.join(".addonium").exists(), "no staging left");
        let stages = stages.lock().expect("lock");
        assert!(matches!(stages[0], Stage::Downloading { received: 0, .. }));
        assert_eq!(stages.last(), Some(&Stage::Installing));
    }

    async fn refused(
        w: &World,
        release: &Release,
        hook: &dyn Fn(swap::Step) -> swap::Fault,
    ) -> InstallError {
        let downloader = Downloader::for_local_tests().expect("downloader");
        install_with(
            &downloader,
            Plan {
                addons_dir: &w.addons,
                release,
                current: &current(),
                current_main: Some("Meters"),
                family: None,
                auth: None,
                remove_dropped: true,
                trash: Some(fake_trash),
            },
            &|_| {},
            hook,
        )
        .await
        .expect_err("refused")
    }

    fn assert_untouched(addons: &Path) {
        assert_eq!(
            std::fs::read_to_string(addons.join("Meters/Meters.toc")).expect("old"),
            "## Version: 1.0\n"
        );
        assert!(addons.join("Meters_Old/Meters_Old.toc").exists());
        assert!(!addons.join("Meters_Config").exists());
        assert!(!addons.join(".addonium").exists(), "staging removed");
    }

    #[tokio::test]
    async fn every_failure_before_or_during_the_swap_leaves_the_old_version() {
        let w = world(RELEASE).await;
        let url = format!("{}/f.zip", w.server.uri());
        let none = |_: swap::Step| swap::Fault::None;

        let withheld = release(None, &w.bytes);
        assert!(matches!(
            refused(&w, &withheld, &none).await,
            InstallError::Withheld
        ));
        assert_untouched(&w.addons);

        let missing = Release {
            download_url: Some(format!("{}/missing.zip", w.server.uri())),
            ..release(None, &w.bytes)
        };
        assert!(matches!(
            refused(&w, &missing, &none).await,
            InstallError::Download(_)
        ));
        assert_untouched(&w.addons);

        let tampered = Release {
            hash: FileHash::new(HashAlgorithm::Sha1, &"0".repeat(40)),
            ..release(Some(url.clone()), &w.bytes)
        };
        assert!(matches!(
            refused(&w, &tampered, &none).await,
            InstallError::Corrupt(_)
        ));
        assert_untouched(&w.addons);

        let good = release(Some(url.clone()), &w.bytes);
        // A folder of the same name that isn't part of this addon is never replaced.
        let stray = w.addons.join("Meters_Config");
        std::fs::create_dir(&stray).expect("stray");
        std::fs::write(stray.join("keep.txt"), "mine").expect("stray file");
        let err = refused(&w, &good, &none).await;
        assert!(
            matches!(err, InstallError::Conflict { ref folders } if folders == &["Meters_Config"]),
            "{err:?}"
        );
        assert_eq!(
            std::fs::read_to_string(stray.join("keep.txt")).expect("kept"),
            "mine"
        );
        std::fs::remove_dir_all(&stray).expect("cleanup");
        assert_untouched(&w.addons);

        let fail_moving_in = |step: swap::Step| {
            if step == swap::Step::MoveIn {
                swap::Fault::Fail
            } else {
                swap::Fault::None
            }
        };
        assert!(matches!(
            refused(&w, &good, &fail_moving_in).await,
            InstallError::Io { .. }
        ));
        assert_untouched(&w.addons);

        let crash_moving_in = |step: swap::Step| {
            if step == swap::Step::MoveIn {
                swap::Fault::Crash
            } else {
                swap::Fault::None
            }
        };
        refused(&w, &good, &crash_moving_in).await;
        assert!(
            w.addons.join(".addonium").exists(),
            "a crash leaves staging"
        );
        assert_eq!(recover(&w.addons).expect("recover"), 1);
        assert_untouched(&w.addons);
    }

    /// Two installs at once that both bring the same new folders: one wins, the other is refused
    /// as a conflict, never half-applied over the winner.
    #[test]
    fn simultaneous_installs_never_claim_the_same_folder() {
        let runtime = tokio::runtime::Runtime::new().expect("runtime");
        let w = runtime.block_on(world(&[
            ("Fresh/Fresh.toc", b"## Version: 1\n"),
            ("Fresh_Data/Fresh_Data.toc", b""),
        ]));
        let release = release(Some(format!("{}/f.zip", w.server.uri())), &w.bytes);
        let results: Vec<Result<Installed, InstallError>> = std::thread::scope(|scope| {
            let handles: Vec<_> = (0..2)
                .map(|_| {
                    scope.spawn(|| {
                        let rt = tokio::runtime::Runtime::new().expect("runtime");
                        let downloader = Downloader::for_local_tests().expect("downloader");
                        rt.block_on(install(
                            &downloader,
                            Plan {
                                addons_dir: &w.addons,
                                release: &release,
                                current: &[],
                                current_main: None,
                                family: None,
                                auth: None,
                                remove_dropped: true,
                                trash: Some(fake_trash),
                            },
                            &|_| {},
                        ))
                    })
                })
                .collect();
            handles
                .into_iter()
                .map(|h| h.join().expect("thread"))
                .collect()
        });
        let won = results.iter().filter(|r| r.is_ok()).count();
        let refused = results
            .iter()
            .filter(|r| matches!(r, Err(InstallError::Conflict { .. })))
            .count();
        assert_eq!((won, refused), (1, 1), "{results:?}");
        assert!(w.addons.join("Fresh/Fresh.toc").exists());
        assert!(!w.addons.join(".addonium").exists());
    }

    /// A release without the addon's main folder is probably another addon (a wrong match):
    /// refused after the download, with the addon untouched (#168).
    #[tokio::test]
    async fn a_release_without_the_main_folder_is_refused() {
        let w = world(&[("Gauges/Gauges.toc", b"## Version: 9\n")]).await;
        let release = release(Some(format!("{}/f.zip", w.server.uri())), &w.bytes);
        let downloader = Downloader::for_local_tests().expect("downloader");
        for (current_main, expected) in [(Some("Meters"), "Meters"), (None, "Meters")] {
            let err = install(
                &downloader,
                Plan {
                    addons_dir: &w.addons,
                    release: &release,
                    current: &current(),
                    current_main,
                    family: None,
                    auth: None,
                    remove_dropped: true,
                    trash: Some(fake_trash),
                },
                &|_| {},
            )
            .await
            .expect_err("refused");
            assert!(
                matches!(&err, InstallError::NotThisAddon { main } if main == expected),
                "{err:?}"
            );
            assert!(err.to_string().contains("nothing was changed"));
        }
        assert!(w.addons.join("Meters/Meters.toc").exists());
        assert!(w.addons.join("Meters_Old").exists());
        assert!(!w.addons.join("Gauges").exists());
        assert!(!w.addons.join(".addonium").exists());
    }

    /// A release without one of the addon's folders (Questie from CurseForge has no
    /// `QuestieDB`) is refused unless the user agreed; then the folder goes to the Trash (#171).
    #[tokio::test]
    async fn dropped_folders_need_consent_and_go_to_the_trash() {
        let w = world(RELEASE).await;
        let release = release(Some(format!("{}/f.zip", w.server.uri())), &w.bytes);
        let downloader = Downloader::for_local_tests().expect("downloader");
        let plan = |remove_dropped, trash: fn(&Path) -> std::io::Result<()>| Plan {
            addons_dir: &w.addons,
            release: &release,
            current: &[],
            current_main: Some("Meters"),
            family: None,
            auth: None,
            remove_dropped,
            trash: Some(trash),
        };
        let current = current();
        let err = install(
            &downloader,
            Plan {
                current: &current,
                ..plan(false, fake_trash)
            },
            &|_| {},
        )
        .await
        .expect_err("refused");
        assert!(
            matches!(&err, InstallError::WouldRemove { folders } if folders == &["Meters_Old".to_owned()]),
            "{err:?}"
        );
        assert!(
            err.to_string()
                .contains("no longer includes Meters_Old; nothing was changed")
        );
        assert!(w.addons.join("Meters_Old").exists());
        assert_eq!(
            std::fs::read(w.addons.join("Meters/Meters.toc")).expect("old"),
            b"## Version: 1.0\n"
        );

        // The Trash refuses: the update still happens, the folder stays and is reported.
        fn refuse(_: &Path) -> std::io::Result<()> {
            Err(std::io::Error::other("no Trash"))
        }
        let done = install(
            &downloader,
            Plan {
                current: &current,
                ..plan(true, refuse)
            },
            &|_| {},
        )
        .await
        .expect("installs");
        assert_eq!(done.dropped, Vec::<String>::new());
        assert_eq!(done.left_in_place, vec!["Meters_Old".to_owned()]);
        assert!(
            w.addons.join("Meters_Old/Meters_Old.toc").exists(),
            "left, not deleted"
        );
        assert_eq!(
            std::fs::read(w.addons.join("Meters/Meters.toc")).expect("new"),
            b"## Version: 2.0\n"
        );
    }

    #[test]
    fn what_fits_the_addon() {
        let s = |l: &[&str]| l.iter().map(|x| (*x).to_owned()).collect::<Vec<_>>();
        let fits = |current: &[&str], main, folders: &[&str]| {
            fits_the_addon(&s(current), main, &s(folders)).is_ok()
        };
        assert!(fits(&[], None, &["Anything"]), "a new install");
        assert!(
            fits(&["A", "A_Old"], Some("A"), &["A", "A_New"]),
            "modules come and go"
        );
        assert!(
            fits(&["Meters"], Some("Meters"), &["meters"]),
            "case differs"
        );
        assert!(
            !fits(&["A", "A_Data"], Some("A"), &["A_Data", "B"]),
            "main folder missing"
        );
        assert!(
            fits(&["A", "A_Data"], None, &["A_Data", "B"]),
            "no main: one shared folder"
        );
        assert!(!fits(&["A"], None, &["B"]), "nothing shared");
    }

    #[test]
    fn conflicts_are_found_by_folder_identity_not_spelling() {
        let dir = tempfile::tempdir().expect("tempdir");
        for name in ["Meters", "Other"] {
            std::fs::create_dir(dir.path().join(name)).expect("folder");
        }
        let names = |v: &[&str]| v.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        assert!(
            outside_the_addon(dir.path(), &names(&["Meters"]), &names(&["Meters", "New"]))
                .is_empty(),
            "the addon's own folder and a new folder are fine"
        );
        // Where case doesn't matter, the release may spell the addon's own folder differently.
        if dir.path().join("METERS").exists() {
            assert!(
                outside_the_addon(dir.path(), &names(&["Meters"]), &names(&["METERS"])).is_empty()
            );
        }
        assert_eq!(
            outside_the_addon(dir.path(), &names(&["Meters"]), &names(&["Other"])),
            vec!["Other"]
        );
        // On a volume that ignores case (macOS by default), `OTHER` is the same folder as
        // `Other` and must be refused; where case matters it's a different, new folder.
        let differently_cased =
            outside_the_addon(dir.path(), &names(&["Meters"]), &names(&["OTHER"]));
        if dir.path().join("OTHER").exists() {
            assert_eq!(differently_cased, vec!["OTHER"]);
        } else {
            assert!(differently_cased.is_empty());
        }
    }

    #[test]
    fn picks_the_main_folder() {
        let names = |v: &[&str]| v.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        let dbm = names(&["DBM-Core", "DBM-Core_Options", "DBM-StatusBarTimers"]);
        assert_eq!(main_folder(&dbm, Some("dbm-core")), "DBM-Core");
        assert_eq!(main_folder(&dbm, Some("Gone")), "DBM-Core");
        assert_eq!(
            main_folder(&names(&["Meters_Options", "Meters"]), None),
            "Meters"
        );
        assert_eq!(main_folder(&names(&["Bravo", "Alpha"]), None), "Alpha");
        assert_eq!(
            main_folder(&names(&["Alpha", "Bee"]), None),
            "Bee",
            "shortest first"
        );
    }
}
