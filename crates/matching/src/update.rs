//! Updating confirmed addons (#25): for each one, ask its source for the newest release on the
//! addon's channel, then install it with `addonium-install` (ADR-0013). Rolling one back
//! ([`roll_back`], #23) works the same way with the release Addonium installed before.
//!
//! - Only the user's confirmed mapping decides the source. A withheld release isn't worked
//!   around (hard rule 6).
//! - Download URLs come fresh from the source here and are used once (ADR-0010).
//! - A few installs run at once; each source's own rate limit still applies to its requests.
//! - Deciding whether an update may overwrite local changes, backing up `WTF` and recording
//!   the results are the caller's job. Each install writes a receipt the caller deletes once it
//!   has recorded it (#217); `update_addons` hands each finished update to the caller at once.

use std::path::Path;

use addonium_core::{Mapping, Source, UpdateProgress};
use addonium_install::keep::KeptRelease;
use addonium_install::receipt::{Origin, Receipt};
use addonium_install::{Installed, Plan, Stage};
use addonium_sources::Release;
use addonium_sources::download::Downloader;
use addonium_sources::wago::Wago;
use addonium_toc::ClientFamily;

use crate::Clients;

/// Installs running at once.
const CONCURRENCY: usize = 3;

/// One addon to update.
#[derive(Debug, Clone)]
pub struct UpdateItem {
    /// The addon's main folder.
    pub addon: String,
    /// Every folder of the addon now.
    pub folders: Vec<String>,
    /// Its confirmed mapping.
    pub mapping: Mapping,
    /// Whether folders the new release no longer has may go to the Trash: the user agreed, or
    /// Addonium installed the current folders from this source itself.
    pub remove_dropped: bool,
    /// Keep the version being replaced, as this release, for rolling back (#177).
    pub keep: Option<KeptRelease>,
}

/// A finished update.
#[derive(Debug, Clone)]
pub struct Updated {
    /// The main folder before the update.
    pub addon: String,
    pub source: Source,
    pub project_id: String,
    pub release_id: String,
    pub version: String,
    pub installed: Installed,
    /// A new addon ([`install_new`]), not an update.
    pub new: bool,
}

impl Updated {
    /// What the app records about it, as in its receipt: `rolled_back` for a rollback.
    #[must_use]
    pub fn record(&self, rolled_back: bool) -> Receipt {
        Receipt::new(
            &Origin {
                addon: self.addon.clone(),
                source: self.source,
                project_id: self.project_id.clone(),
                rolled_back,
                new: self.new,
            },
            (&self.release_id, &self.version),
            &self.installed.main,
            &self.installed.folders,
            self.installed.toc_version.clone(),
        )
    }
}

/// An update that didn't happen; the previous version is still in place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotUpdated {
    pub addon: String,
    pub message: String,
    /// When the update was refused because the release no longer has these folders: the user
    /// may allow moving them to the Trash and try again (#171).
    pub would_remove: Vec<String>,
}

/// Updates `items` in `addons_dir`. `on_progress` hears about each addon as it goes, and
/// `on_done` gets each finished update as soon as its folders are swapped, so the caller can
/// record it while the others continue. Returns one result per item, in no particular order.
pub async fn update_addons(
    clients: &Clients,
    downloader: &Downloader,
    addons_dir: &Path,
    family: ClientFamily,
    items: &[UpdateItem],
    on_progress: &(dyn Fn(UpdateProgress) + Sync),
    on_done: &(dyn Fn(&Updated) + Sync),
) -> Vec<Result<Updated, NotUpdated>> {
    use futures_util::stream::{self, StreamExt};

    // The same addon twice would race with itself.
    let mut unique: Vec<UpdateItem> = Vec::new();
    for item in items {
        if !unique.iter().any(|u| u.addon == item.addon) {
            unique.push(item.clone());
        }
    }
    stream::iter(unique)
        .map(|item| async move {
            let result =
                update_one(clients, downloader, addons_dir, family, &item, on_progress).await;
            if let Ok(done) = &result {
                on_done(done);
            }
            report(&result, on_progress);
            result
        })
        .buffer_unordered(CONCURRENCY)
        .collect()
        .await
}

/// The release to roll an addon back to: the one Addonium installed before the current one.
#[derive(Debug, Clone)]
pub struct Previous {
    pub release_id: String,
    /// The version as the source showed it, for messages.
    pub version: String,
}

/// Rolls one addon back to `previous`, a release Addonium installed before (spec §6.2). A kept
/// copy of it (#177, ADR-0014) is put back without downloading; otherwise it's downloaded again
/// from the confirmed source. If the source no longer lists that release, nothing changes.
/// `on_progress` hears about it as it goes.
///
/// # Errors
///
/// [`NotUpdated`] when it didn't happen; the current version is still in place.
pub async fn roll_back(
    clients: &Clients,
    downloader: &Downloader,
    addons_dir: &Path,
    family: ClientFamily,
    (item, previous): (&UpdateItem, &Previous),
    on_progress: &(dyn Fn(UpdateProgress) + Sync),
) -> Result<Updated, NotUpdated> {
    let source = item.mapping.source;
    let mapping = &item.mapping;
    if addonium_install::keep::kept(addons_dir, &item.addon).is_some_and(|k| {
        k.release.source == source
            && k.release.project_id == mapping.project_id
            && k.release.release_id == previous.release_id
    }) {
        on_progress(UpdateProgress::Installing {
            addon: item.addon.clone(),
        });
        let result = addonium_install::restore_kept(
            addons_dir,
            &item.addon,
            &item.folders,
            Some(family),
            item.keep.as_ref(),
            None,
            Some(&origin(item, true)),
        )
        .map(|(release, installed)| Updated {
            addon: item.addon.clone(),
            source,
            project_id: mapping.project_id.clone(),
            release_id: release.release_id,
            version: release.version,
            installed,
            new: false,
        })
        .map_err(|e| NotUpdated {
            addon: item.addon.clone(),
            message: e.to_string(),
            would_remove: vec![],
        });
        report(&result, on_progress);
        return result;
    }
    let pick = |releases: &[Release]| -> Result<Release, String> {
        releases
            .iter()
            .find(|r| r.id == previous.release_id)
            .cloned()
            .ok_or_else(|| {
                format!(
                    "{} no longer offers {}; nothing was changed",
                    addonium_sources::setup::display_name(source),
                    previous.version
                )
            })
    };
    let result = install_one(
        clients,
        downloader,
        addons_dir,
        family,
        (item, true),
        &pick,
        on_progress,
    )
    .await;
    report(&result, on_progress);
    result
}

/// Installs an addon that isn't installed yet (#253): `mapping`'s project, its newest release
/// on `mapping.channel`, into empty folders. `mapping.addon` only names it in progress messages
/// and failures; the install decides its main folder. Folders of the release already in
/// `AddOns` stop it (`InstallError::Conflict`), as does a withheld release (hard rule 6).
///
/// # Errors
///
/// [`NotUpdated`] when it didn't happen; nothing in `AddOns` changed.
pub async fn install_new(
    clients: &Clients,
    downloader: &Downloader,
    addons_dir: &Path,
    family: ClientFamily,
    mapping: &Mapping,
    on_progress: &(dyn Fn(UpdateProgress) + Sync),
) -> Result<Updated, NotUpdated> {
    let item = UpdateItem {
        addon: mapping.addon.clone(),
        folders: Vec::new(),
        mapping: mapping.clone(),
        remove_dropped: false,
        keep: None,
    };
    let result = update_one(clients, downloader, addons_dir, family, &item, on_progress).await;
    report(&result, on_progress);
    result
}

/// Who an item's install is for, for its receipt.
fn origin(item: &UpdateItem, rolled_back: bool) -> Origin {
    Origin {
        addon: item.addon.clone(),
        source: item.mapping.source,
        project_id: item.mapping.project_id.clone(),
        rolled_back,
        new: item.folders.is_empty(),
    }
}

/// Tells `on_progress` how an addon's update or rollback ended.
fn report(result: &Result<Updated, NotUpdated>, on_progress: &(dyn Fn(UpdateProgress) + Sync)) {
    on_progress(match result {
        Ok(done) => UpdateProgress::Updated {
            addon: done.addon.clone(),
            version: done.version.clone(),
        },
        Err(failed) => UpdateProgress::Failed {
            addon: failed.addon.clone(),
            message: failed.message.clone(),
        },
    });
}

async fn update_one(
    clients: &Clients,
    downloader: &Downloader,
    addons_dir: &Path,
    family: ClientFamily,
    item: &UpdateItem,
    on_progress: &(dyn Fn(UpdateProgress) + Sync),
) -> Result<Updated, NotUpdated> {
    let channel = item.mapping.channel;
    let pick = |releases: &[Release]| -> Result<Release, String> {
        crate::updates::latest_on_channel(releases, channel)
            .cloned()
            .ok_or_else(|| "the source has no release of it for this game version".to_owned())
    };
    install_one(
        clients,
        downloader,
        addons_dir,
        family,
        (item, false),
        &pick,
        on_progress,
    )
    .await
}

/// Asks the confirmed source for the addon's releases, takes the one `pick` chooses (or its
/// message) and installs it over the addon. `rolled_back` goes into the install's receipt.
async fn install_one(
    clients: &Clients,
    downloader: &Downloader,
    addons_dir: &Path,
    family: ClientFamily,
    (item, rolled_back): (&UpdateItem, bool),
    pick: &(dyn Fn(&[Release]) -> Result<Release, String> + Sync),
    on_progress: &(dyn Fn(UpdateProgress) + Sync),
) -> Result<Updated, NotUpdated> {
    let refused = |message: String, would_remove: Vec<String>| NotUpdated {
        addon: item.addon.clone(),
        message,
        would_remove,
    };
    let failed = |message: String| refused(message, vec![]);
    let mapping = &item.mapping;
    if !crate::updates::can_fetch(clients, mapping.source) {
        return Err(failed(format!(
            "{} is turned off or has no key, so Addonium can't download from it",
            addonium_sources::setup::display_name(mapping.source)
        )));
    }
    let mut ignore = |_: Source, _: &str, _: &[addonium_sources::Release]| {};
    let (mut found, failures) =
        crate::updates::fetch_releases(clients, family, std::slice::from_ref(mapping), &mut ignore)
            .await;
    if let Some((_, e)) = failures.into_iter().next() {
        return Err(failed(format!(
            "couldn't ask the source for its releases: {e}"
        )));
    }
    let releases = found
        .remove(&(mapping.source, mapping.project_id.clone()))
        .unwrap_or_default();
    let release = &pick(&releases).map_err(failed)?;
    // When the source lists the release's folders, a missing one is known before downloading.
    // The install checks again against what the download really holds.
    if !item.remove_dropped && !release.modules.is_empty() {
        let missing: Vec<String> = item
            .folders
            .iter()
            .filter(|f| {
                !release
                    .modules
                    .iter()
                    .any(|m| m.folder.eq_ignore_ascii_case(f))
            })
            .cloned()
            .collect();
        if !missing.is_empty() {
            let err = addonium_install::InstallError::WouldRemove {
                folders: missing.clone(),
            };
            return Err(refused(err.to_string(), missing));
        }
    }
    let addon = item.addon.clone();
    let progress = |stage: Stage| {
        on_progress(match stage {
            #[allow(clippy::cast_precision_loss)] // Byte counts for display.
            Stage::Downloading { received, total } => UpdateProgress::Downloading {
                addon: addon.clone(),
                received: received as f64,
                total: total.map(|t| t as f64),
            },
            Stage::Installing => UpdateProgress::Installing {
                addon: addon.clone(),
            },
        });
    };
    let auth = match mapping.source {
        Source::Wago => clients.wago.as_ref().and_then(Wago::download_auth),
        _ => None,
    };
    let installed = addonium_install::install(
        downloader,
        Plan {
            addons_dir,
            release,
            current: &item.folders,
            // A new addon has no folders yet, so no main folder either.
            current_main: (!item.folders.is_empty()).then_some(item.addon.as_str()),
            family: Some(family),
            auth: auth.as_ref(),
            remove_dropped: item.remove_dropped,
            trash: None,
            keep: item.keep.as_ref(),
            origin: Some(&origin(item, rolled_back)),
        },
        &progress,
    )
    .await
    .map_err(|e| match e {
        addonium_install::InstallError::WouldRemove { ref folders } => {
            refused(e.to_string(), folders.clone())
        }
        e => failed(e.to_string()),
    })?;
    Ok(Updated {
        addon: item.addon.clone(),
        source: mapping.source,
        project_id: mapping.project_id.clone(),
        release_id: release.id.clone(),
        version: release.version.clone(),
        installed,
        new: item.folders.is_empty(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use addonium_core::{Channel, MatchedBy};
    use addonium_sources::wowinterface::Wowinterface;
    use std::io::Write;
    use wiremock::matchers::path;
    use wiremock::{Mock, MockServer, ResponseTemplate};

    fn release_zip() -> Vec<u8> {
        let mut out = std::io::Cursor::new(Vec::new());
        {
            let mut zip = zip::ZipWriter::new(&mut out);
            let options = zip::write::SimpleFileOptions::default();
            for (name, data) in [
                ("ExampleMapPins/ExampleMapPins.toc", "## Version: 2.4.0\n"),
                ("ExampleMapPins/core.lua", "print('v2')"),
                ("ExampleMapPins_Data/ExampleMapPins_Data.toc", ""),
            ] {
                zip.start_file(name, options).expect("file");
                zip.write_all(data.as_bytes()).expect("data");
            }
            zip.finish().expect("finish");
        }
        out.into_inner()
    }

    fn fixture(name: &str) -> serde_json::Value {
        let path = format!(
            "{}/../../fixtures/sources/wowinterface/{name}",
            env!("CARGO_MANIFEST_DIR")
        );
        serde_json::from_str(&std::fs::read_to_string(path).expect("fixture")).expect("json")
    }

    /// WoWInterface's synthetic fixtures, with the download pointing at the mock server.
    async fn wowi_server() -> MockServer {
        let server = MockServer::start().await;
        let mut details = fixture("filedetails.json");
        details[0]["downloadUri"] = format!("{}/dl/pins.zip", server.uri()).into();
        Mock::given(path("/v4/game/WOW/filelist.json"))
            .respond_with(ResponseTemplate::new(200).set_body_json(fixture("filelist.json")))
            .mount(&server)
            .await;
        Mock::given(path("/v4/game/WOW/filedetails/90001.json"))
            .respond_with(ResponseTemplate::new(200).set_body_json(details))
            .mount(&server)
            .await;
        Mock::given(path("/dl/pins.zip"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(release_zip()))
            .mount(&server)
            .await;
        server
    }

    fn item() -> UpdateItem {
        UpdateItem {
            addon: "ExampleMapPins".into(),
            folders: vec!["ExampleMapPins".into(), "ExampleMapPins_Old".into()],
            remove_dropped: false,
            keep: None,
            mapping: Mapping {
                game_folder: "_retail_".into(),
                addon: "ExampleMapPins".into(),
                source: Source::Wowinterface,
                project_id: "90001".into(),
                channel: Channel::Stable,
                matched_by: MatchedBy::User,
                confirmed: true,
            },
        }
    }

    fn addons_dir() -> tempfile::TempDir {
        let dir = tempfile::tempdir().expect("tempdir");
        for (rel, text) in [
            ("ExampleMapPins/ExampleMapPins.toc", "## Version: 1.0\n"),
            ("ExampleMapPins_Old/ExampleMapPins_Old.toc", ""),
        ] {
            let p = dir.path().join(rel);
            std::fs::create_dir_all(p.parent().expect("parent")).expect("mkdir");
            std::fs::write(p, text).expect("write");
        }
        dir
    }

    #[tokio::test]
    async fn updates_from_the_confirmed_source() {
        let server = wowi_server().await;
        let clients = Clients {
            curseforge: None,
            wago: None,
            wowinterface: Some(Wowinterface::with_base_url(&server.uri()).expect("wowi")),
            github: None,
            tukui: None,
            gitlab: None,
        };
        let dir = addons_dir();
        let downloader = Downloader::for_local_tests().expect("downloader");
        // The release no longer has `ExampleMapPins_Old`: refused until the user agrees (#171).
        let refused = update_addons(
            &clients,
            &downloader,
            dir.path(),
            ClientFamily::Retail,
            &[item()],
            &|_| {},
            &|_| panic!("nothing was updated"),
        )
        .await;
        let refused = refused
            .into_iter()
            .next()
            .expect("one")
            .expect_err("refused");
        assert_eq!(refused.would_remove, vec!["ExampleMapPins_Old".to_owned()]);
        assert!(
            refused
                .message
                .contains("no longer includes ExampleMapPins_Old")
        );
        assert!(dir.path().join("ExampleMapPins_Old").exists());

        // Once that folder is gone, the update goes through.
        std::fs::remove_dir_all(dir.path().join("ExampleMapPins_Old")).expect("rm");
        let mut item = item();
        item.folders.retain(|f| f != "ExampleMapPins_Old");
        let seen = std::sync::Mutex::new(Vec::new());
        let recorded = std::sync::Mutex::new(Vec::new());
        let results = update_addons(
            &clients,
            &downloader,
            dir.path(),
            ClientFamily::Retail,
            &[item],
            &|p| seen.lock().expect("lock").push(p),
            // Handed over as soon as it's swapped, before the batch reports it, with its
            // receipt already on disk (#217).
            &|done| {
                assert!(
                    !seen
                        .lock()
                        .expect("lock")
                        .iter()
                        .any(|p| matches!(p, UpdateProgress::Updated { .. })),
                    "before the progress report"
                );
                let id = done.installed.receipt.clone().expect("a receipt");
                let pending = addonium_install::receipt::pending(dir.path());
                assert_eq!(pending.len(), 1);
                assert_eq!(pending[0].0, id);
                let mut expected = done.record(false);
                expected.installed_ms = pending[0].1.installed_ms;
                assert_eq!(pending[0].1, expected);
                recorded.lock().expect("lock").push(done.addon.clone());
            },
        )
        .await;
        assert_eq!(recorded.into_inner().expect("lock"), vec!["ExampleMapPins"]);
        let done = results
            .into_iter()
            .next()
            .expect("one result")
            .expect("updated");
        assert_eq!(done.version, "2.4.0");
        assert_eq!(done.release_id, "0123456789abcdef0123456789abcdef");
        assert_eq!(
            done.installed.folders,
            vec!["ExampleMapPins", "ExampleMapPins_Data"]
        );
        assert_eq!(done.installed.toc_version.as_deref(), Some("2.4.0"));
        assert_eq!(
            std::fs::read_to_string(dir.path().join("ExampleMapPins/core.lua")).expect("new"),
            "print('v2')"
        );
        let seen = seen.into_inner().expect("lock");
        assert!(matches!(
            seen.first(),
            Some(UpdateProgress::Downloading { .. })
        ));
        assert_eq!(
            seen.last(),
            Some(&UpdateProgress::Updated {
                addon: "ExampleMapPins".into(),
                version: "2.4.0".into()
            })
        );
    }

    /// A kept copy of the previous release (#177) is put back without asking any source: every
    /// client here is off. The version rolled back from is kept in turn.
    #[tokio::test]
    async fn installs_a_new_addon_into_empty_folders() {
        let server = wowi_server().await;
        let clients = Clients {
            curseforge: None,
            wago: None,
            wowinterface: Some(Wowinterface::with_base_url(&server.uri()).expect("wowi")),
            github: None,
            tukui: None,
            gitlab: None,
        };
        let dir = tempfile::tempdir().expect("tempdir");
        let downloader = Downloader::for_local_tests().expect("downloader");
        let mut mapping = item().mapping;
        mapping.addon = "Example Map Pins".into();
        let done = install_new(
            &clients,
            &downloader,
            dir.path(),
            ClientFamily::Retail,
            &mapping,
            &|_| {},
        )
        .await
        .expect("installed");
        assert!(done.new);
        assert_eq!(done.installed.main, "ExampleMapPins");
        assert_eq!(
            done.installed.folders,
            vec![
                "ExampleMapPins".to_owned(),
                "ExampleMapPins_Data".to_owned()
            ]
        );
        // Its receipt names the new main folder and says it's new, so a restart that records
        // it also confirms its source.
        let receipt = done.record(false);
        assert!(receipt.new);
        assert_eq!(receipt.addon, "ExampleMapPins");
        assert!(dir.path().join("ExampleMapPins/core.lua").exists());

        // Installing it again finds its folders there: nothing changes.
        let again = install_new(
            &clients,
            &downloader,
            dir.path(),
            ClientFamily::Retail,
            &mapping,
            &|_| {},
        )
        .await
        .expect_err("conflict");
        assert_eq!(again.addon, "Example Map Pins");
        assert!(
            again.message.contains("ExampleMapPins"),
            "{}",
            again.message
        );
        assert!(dir.path().join("ExampleMapPins/core.lua").exists());
    }

    #[tokio::test]
    async fn rolling_back_to_a_kept_copy_needs_no_source() {
        use addonium_install::keep::{KEPT, Kept};
        let clients = Clients {
            curseforge: None,
            wago: None,
            wowinterface: None,
            github: None,
            tukui: None,
            gitlab: None,
        };
        let dir = addons_dir();
        let kept_dir = dir.path().join(KEPT).join("ExampleMapPins");
        let old = kept_dir.join("folders/ExampleMapPins");
        std::fs::create_dir_all(&old).expect("mkdir");
        std::fs::write(old.join("ExampleMapPins.toc"), "## Version: 0.9\n").expect("write");
        let kept = Kept {
            release: KeptRelease {
                source: Source::Wowinterface,
                project_id: item().mapping.project_id,
                release_id: "r-0.9".to_owned(),
                version: "0.9".to_owned(),
            },
            folders: vec!["ExampleMapPins".to_owned()],
        };
        std::fs::write(
            kept_dir.join("kept.json"),
            serde_json::to_vec(&kept).expect("json"),
        )
        .expect("write");
        let current = KeptRelease {
            source: Source::Wowinterface,
            project_id: item().mapping.project_id,
            release_id: "r-1.0".to_owned(),
            version: "1.0".to_owned(),
        };
        let mut rolling = item();
        rolling.keep = Some(current.clone());
        rolling.remove_dropped = true;
        let downloader = Downloader::for_local_tests().expect("downloader");
        let done = roll_back(
            &clients,
            &downloader,
            dir.path(),
            ClientFamily::Retail,
            (
                &rolling,
                &Previous {
                    release_id: "r-0.9".to_owned(),
                    version: "0.9".to_owned(),
                },
            ),
            &|_| {},
        )
        .await
        .expect("rolled back");
        assert_eq!(done.version, "0.9");
        assert_eq!(done.release_id, "r-0.9");
        assert_eq!(done.installed.toc_version.as_deref(), Some("0.9"));
        assert_eq!(
            done.installed.kept_dropped,
            vec!["ExampleMapPins_Old".to_owned()]
        );
        let now_kept = addonium_install::keep::kept(dir.path(), "ExampleMapPins").expect("kept");
        assert_eq!(now_kept.release, current);
        // The rollback's receipt waits for the caller to record it.
        let pending = addonium_install::receipt::pending(dir.path());
        assert_eq!(pending.len(), 1);
        assert_eq!(Some(&pending[0].0), done.installed.receipt.as_ref());
        assert!(pending[0].1.rolled_back);
        assert_eq!(pending[0].1.release_id, "r-0.9");
    }

    #[tokio::test]
    async fn a_source_without_a_client_updates_nothing() {
        let clients = Clients {
            curseforge: None,
            wago: None,
            wowinterface: None,
            github: None,
            tukui: None,
            gitlab: None,
        };
        let dir = addons_dir();
        let downloader = Downloader::for_local_tests().expect("downloader");
        let results = update_addons(
            &clients,
            &downloader,
            dir.path(),
            ClientFamily::Retail,
            &[item()],
            &|_| {},
            &|_| panic!("nothing was updated"),
        )
        .await;
        let failed = results
            .into_iter()
            .next()
            .expect("one result")
            .expect_err("not updated");
        assert!(
            failed.message.contains("WoWInterface"),
            "{}",
            failed.message
        );
        assert_eq!(
            std::fs::read_to_string(dir.path().join("ExampleMapPins/ExampleMapPins.toc"))
                .expect("old"),
            "## Version: 1.0\n"
        );
    }

    // ---- Rollback (#23) ----

    /// A zip of `ExampleBossTimers` at `version`.
    fn timers_zip(version: &str) -> Vec<u8> {
        let mut out = std::io::Cursor::new(Vec::new());
        {
            let mut zip = zip::ZipWriter::new(&mut out);
            let options = zip::write::SimpleFileOptions::default();
            for (name, data) in [
                (
                    "ExampleBossTimers/ExampleBossTimers.toc",
                    format!("## Version: {version}\n"),
                ),
                ("ExampleBossTimers/core.lua", format!("print('{version}')")),
            ] {
                zip.start_file(name, options).expect("file");
                zip.write_all(data.as_bytes()).expect("data");
            }
            zip.finish().expect("finish");
        }
        out.into_inner()
    }

    /// A synthetic CurseForge project listing two releases, 1.0.0 (file 700001) and 2.0.0
    /// (file 700002), downloadable from the mock server.
    async fn curseforge_server() -> MockServer {
        let server = MockServer::start().await;
        let file = |id: u32, version: &str, date: &str| {
            serde_json::json!({
                "id": id,
                "gameId": 1,
                "modId": 900_101,
                "isAvailable": true,
                "displayName": version,
                "fileName": format!("ExampleBossTimers-{version}.zip"),
                "releaseType": 1,
                "fileDate": date,
                "downloadUrl": format!("{}/dl/{version}.zip", server.uri()),
                "gameVersions": ["12.1.7"],
                "modules": [{ "name": "ExampleBossTimers", "fingerprint": 111 }],
            })
        };
        let files = serde_json::json!({ "data": [
            file(700_002, "2.0.0", "2026-12-01T00:00:00Z"),
            file(700_001, "1.0.0", "2026-11-01T00:00:00Z"),
        ]});
        Mock::given(path("/v1/mods/900101/files"))
            .respond_with(ResponseTemplate::new(200).set_body_json(files))
            .mount(&server)
            .await;
        for version in ["1.0.0", "2.0.0"] {
            Mock::given(path(format!("/dl/{version}.zip")))
                .respond_with(ResponseTemplate::new(200).set_body_bytes(timers_zip(version)))
                .mount(&server)
                .await;
        }
        server
    }

    fn curseforge_clients(server: &MockServer) -> Clients {
        use addonium_sources::Secret;
        use addonium_sources::curseforge::Curseforge;
        Clients {
            curseforge: Some(
                Curseforge::with_base_url(&server.uri(), Secret::new("k".to_owned())).expect("cf"),
            ),
            wago: None,
            wowinterface: None,
            github: None,
            tukui: None,
            gitlab: None,
        }
    }

    fn timers_item() -> UpdateItem {
        UpdateItem {
            addon: "ExampleBossTimers".into(),
            folders: vec!["ExampleBossTimers".into()],
            remove_dropped: true,
            keep: None,
            mapping: Mapping {
                game_folder: "_retail_".into(),
                addon: "ExampleBossTimers".into(),
                source: Source::Curseforge,
                project_id: "900101".into(),
                channel: Channel::Stable,
                matched_by: MatchedBy::Fingerprint,
                confirmed: true,
            },
        }
    }

    fn record(done: &Updated) -> addonium_core::InstalledRelease {
        addonium_core::InstalledRelease {
            game_folder: "_retail_".into(),
            addon: done.installed.main.clone(),
            source: done.source,
            project_id: done.project_id.clone(),
            release_id: done.release_id.clone(),
            version: done.version.clone(),
            folders: done.installed.folders.clone(),
            toc_version: done.installed.toc_version.clone(),
            installed_ms: 0.0,
            previous_release_id: None,
            previous_version: None,
        }
    }

    /// An `AddOns` folder with 2.0.0 installed by Addonium, which had installed 1.0.0 before,
    /// and the state database that says so.
    fn timers_at_2() -> (tempfile::TempDir, addonium_core::Store) {
        let dir = tempfile::tempdir().expect("tempdir");
        let main = dir.path().join("ExampleBossTimers");
        std::fs::create_dir_all(&main).expect("mkdir");
        std::fs::write(main.join("ExampleBossTimers.toc"), "## Version: 2.0.0\n").expect("toc");
        std::fs::write(main.join("core.lua"), "print('2.0.0')").expect("lua");
        let store = addonium_core::Store::open_in_memory().expect("store");
        for (release_id, version) in [("700001", "1.0.0"), ("700002", "2.0.0")] {
            store
                .record_install(
                    &addonium_core::InstalledRelease {
                        game_folder: "_retail_".into(),
                        addon: "ExampleBossTimers".into(),
                        source: Source::Curseforge,
                        project_id: "900101".into(),
                        release_id: release_id.into(),
                        version: version.into(),
                        folders: vec!["ExampleBossTimers".into()],
                        toc_version: Some(version.into()),
                        installed_ms: 0.0,
                        previous_release_id: None,
                        previous_version: None,
                    },
                    None,
                )
                .expect("record");
        }
        (dir, store)
    }

    /// Rolls back to the stored record's previous release and records the result, as the app
    /// does.
    async fn roll_back_recorded(
        clients: &Clients,
        dir: &Path,
        store: &addonium_core::Store,
    ) -> Result<addonium_core::InstalledRelease, NotUpdated> {
        let current = store.installed("_retail_").expect("read").remove(0);
        let previous = Previous {
            release_id: current.previous_release_id.expect("a previous release"),
            version: current.previous_version.expect("a previous version"),
        };
        let downloader = Downloader::for_local_tests().expect("downloader");
        let done = roll_back(
            clients,
            &downloader,
            dir,
            ClientFamily::Retail,
            (&timers_item(), &previous),
            &|_| {},
        )
        .await?;
        Ok(store.record_install(&record(&done), None).expect("record"))
    }

    fn installed_code(dir: &Path) -> String {
        std::fs::read_to_string(dir.join("ExampleBossTimers/core.lua")).expect("lua")
    }

    #[tokio::test]
    async fn rolling_back_installs_the_previous_release_and_swaps_the_record() {
        let server = curseforge_server().await;
        let clients = curseforge_clients(&server);
        let (dir, store) = timers_at_2();

        let rolled = roll_back_recorded(&clients, dir.path(), &store)
            .await
            .expect("rolled back");
        assert_eq!(installed_code(dir.path()), "print('1.0.0')");
        assert_eq!(
            (rolled.release_id.as_str(), rolled.version.as_str()),
            ("700001", "1.0.0")
        );
        assert_eq!(rolled.toc_version.as_deref(), Some("1.0.0"));
        assert_eq!(
            (rolled.previous_release_id, rolled.previous_version),
            (Some("700002".into()), Some("2.0.0".into())),
            "the release rolled back from becomes the previous one"
        );
    }

    #[tokio::test]
    async fn rolling_back_twice_returns_to_the_newer_release() {
        let server = curseforge_server().await;
        let clients = curseforge_clients(&server);
        let (dir, store) = timers_at_2();

        roll_back_recorded(&clients, dir.path(), &store)
            .await
            .expect("rolled back");
        let again = roll_back_recorded(&clients, dir.path(), &store)
            .await
            .expect("rolled forward");
        assert_eq!(installed_code(dir.path()), "print('2.0.0')");
        assert_eq!(
            (again.release_id.as_str(), again.version.as_str()),
            ("700002", "2.0.0")
        );
        assert_eq!(
            (again.previous_release_id, again.previous_version),
            (Some("700001".into()), Some("1.0.0".into()))
        );
    }

    #[tokio::test]
    async fn a_release_the_source_no_longer_lists_changes_nothing() {
        let server = curseforge_server().await;
        let clients = curseforge_clients(&server);
        let (dir, store) = timers_at_2();
        let before = store.installed("_retail_").expect("read");
        let downloader = Downloader::for_local_tests().expect("downloader");
        let seen = std::sync::Mutex::new(Vec::new());

        let refused = roll_back(
            &clients,
            &downloader,
            dir.path(),
            ClientFamily::Retail,
            (
                &timers_item(),
                &Previous {
                    release_id: "699999".into(),
                    version: "0.9.0".into(),
                },
            ),
            &|p| seen.lock().expect("lock").push(p),
        )
        .await
        .expect_err("refused");
        assert_eq!(
            refused.message,
            "CurseForge no longer offers 0.9.0; nothing was changed"
        );
        assert!(refused.would_remove.is_empty());
        assert_eq!(installed_code(dir.path()), "print('2.0.0')");
        assert_eq!(store.installed("_retail_").expect("read"), before);
        let downloads = server
            .received_requests()
            .await
            .expect("recorded")
            .into_iter()
            .filter(|r| r.url.path().starts_with("/dl/"))
            .count();
        assert_eq!(downloads, 0, "nothing was downloaded");
        assert!(matches!(
            seen.into_inner().expect("lock").last(),
            Some(UpdateProgress::Failed { .. })
        ));
    }
}
