//! Tauri command layer for Addonium.
//!
//! Commands stay thin: validate input, call a crate, map errors. All logic lives in the
//! `crates/*` workspace members, where it is unit-tested. The updater commands are glue
//! around `tauri-plugin-updater` and live here because they need the Tauri app handle.

use std::sync::{Arc, Mutex};

use addonium_core::SourceFailure;
use addonium_core::{
    AddonCheck, AddonReview, AddonScan, AppInfo, GameVersion, OnboardingState, Preferences, Source,
    SourceState, Store, UpdateInfo, WowInstall,
};
use addonium_sources::SecretStore;
use addonium_sources::setup;
use addonium_toc::ScanCache;
use base64::Engine as _;
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager};
use tauri_plugin_updater::{Error as UpdaterError, UpdaterExt};

mod menu;

/// Returns the application name and version.
#[tauri::command]
fn app_info() -> AppInfo {
    addonium_core::app_info()
}

/// Finds World of Warcraft installs in this platform's default locations.
///
/// Read-only (hard rule 2). Locations that don't exist are skipped; one that exists but can't
/// be read or parsed is reported as an error.
#[tauri::command]
async fn discover_installs() -> Result<Vec<WowInstall>, String> {
    blocking(discover_all).await
}

type SharedStore = Arc<Mutex<Store>>;

/// Where source keys live: the macOS Keychain (hard rule 5). Other platforms get their own
/// store later (ADR-0006); until then keys there last only while the app runs.
type SharedSecrets = Arc<dyn SecretStore>;

fn secrets(app: &AppHandle) -> SharedSecrets {
    app.state::<SharedSecrets>().inner().clone()
}

#[cfg(target_os = "macos")]
fn open_secrets() -> Result<SharedSecrets, String> {
    addonium_sources::KeychainStore::new()
        .map(|k| Arc::new(k) as SharedSecrets)
        .map_err(|e| e.to_string())
}

#[cfg(not(target_os = "macos"))]
fn open_secrets() -> Result<SharedSecrets, String> {
    Ok(Arc::new(addonium_sources::MemoryStore::default()))
}

/// Runs `f` with the store locked, off the async runtime threads.
async fn with_store<T: Send + 'static>(
    app: &AppHandle,
    f: impl FnOnce(&Store, &dyn SecretStore) -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    let store = store(app);
    let secrets = secrets(app);
    blocking(move || {
        let store = store
            .lock()
            .map_err(|_| "the state database is unavailable".to_owned())?;
        f(&store, secrets.as_ref())
    })
    .await
}

/// Every source in the user's order: enabled, needs a key, has one. Never the key itself.
#[tauri::command]
async fn source_setup(app: AppHandle) -> Result<Vec<SourceState>, String> {
    with_store(&app, |store, _| {
        setup::states(store).map_err(|e| e.to_string())
    })
    .await
}

/// Verifies a pasted key with its source (one request, because the user clicked Verify), then
/// stores it in the Keychain and enables the source. The key is never returned or logged.
#[tauri::command]
async fn save_source_key(
    app: AppHandle,
    source: Source,
    key: String,
) -> Result<Vec<SourceState>, String> {
    let secret = setup::verify_key(source, &key)
        .await
        .map_err(|e| e.to_string())?;
    drop(key);
    with_store(&app, move |store, secrets| {
        setup::save_key(store, secrets, source, &secret).map_err(|e| e.to_string())?;
        setup::states(store).map_err(|e| e.to_string())
    })
    .await
}

/// Imports the source keys instawow keeps (#152), because the user clicked Import: reads
/// instawow's settings file once, verifies each key with its source (one request each), and
/// stores the ones that work. Sources that already have a key keep it. Keys are never returned.
#[tauri::command]
async fn import_instawow_keys(app: AppHandle) -> Result<addonium_core::KeyImportReport, String> {
    let home = app.path().home_dir().map_err(|e| e.to_string())?;
    let found = blocking(move || {
        addonium_matching::import::instawow_keys(&home).map_err(|e| e.to_string())
    })
    .await?;
    let with_keys = with_store(&app, |store, _| {
        store.sources_with_keys().map_err(|e| e.to_string())
    })
    .await?;
    let (verified, results) =
        setup::check_imported_keys(found, &with_keys, |source, key| async move {
            setup::verify_key(source, key.expose()).await
        })
        .await;
    with_store(&app, move |store, secrets| {
        for (source, key) in &verified {
            setup::save_key(store, secrets, *source, key).map_err(|e| e.to_string())?;
        }
        Ok(addonium_core::KeyImportReport {
            results,
            states: setup::states(store).map_err(|e| e.to_string())?,
        })
    })
    .await
}

/// Removes a source's key from the Keychain (a source that requires one is turned off).
#[tauri::command]
async fn remove_source_key(app: AppHandle, source: Source) -> Result<Vec<SourceState>, String> {
    with_store(&app, move |store, secrets| {
        setup::remove_key(store, secrets, source).map_err(|e| e.to_string())?;
        setup::states(store).map_err(|e| e.to_string())
    })
    .await
}

/// Turns off sources that can't work (a needed key isn't recorded) and returns them, so the UI
/// can say so. Run at launch. Compares settings only; never reads the keychain.
#[tauri::command]
async fn reconcile_sources(app: AppHandle) -> Result<Vec<Source>, String> {
    with_store(&app, |store, _| {
        setup::reconcile(store).map_err(|e| e.to_string())
    })
    .await
}

/// Turns a source on or off (one that requires a key needs it first). No network call.
#[tauri::command]
async fn set_source_enabled(
    app: AppHandle,
    source: Source,
    enabled: bool,
) -> Result<Vec<SourceState>, String> {
    with_store(&app, move |store, _| {
        setup::set_enabled(store, source, enabled).map_err(|e| e.to_string())?;
        setup::states(store).map_err(|e| e.to_string())
    })
    .await
}

/// Every game version's `Interface/AddOns` folder that discovery finds.
fn all_addons_dirs() -> Result<Vec<std::path::PathBuf>, String> {
    Ok(discover_all()?
        .into_iter()
        .flat_map(|install| install.game_versions)
        .filter_map(|g| g.addons_dir.map(std::path::PathBuf::from))
        .collect())
}

/// Every game version folder that discovery finds (`…/World of Warcraft/_retail_`).
fn all_game_dirs() -> Result<Vec<std::path::PathBuf>, String> {
    Ok(discover_all()?
        .into_iter()
        .flat_map(|install| {
            let root = std::path::PathBuf::from(&install.root);
            install
                .game_versions
                .into_iter()
                .map(move |g| root.join(g.folder))
        })
        .collect())
}

/// Turns keeping previous versions for rolling back on or off for a source (#177). Turning it
/// off deletes that source's kept copies in every game version: they're Addonium's own copies,
/// and the installed addons aren't touched.
#[tauri::command]
async fn set_source_keep_previous(
    app: AppHandle,
    source: Source,
    keep: bool,
) -> Result<Vec<SourceState>, String> {
    let states = with_store(&app, move |store, _| {
        setup::set_keep_previous(store, source, keep).map_err(|e| e.to_string())?;
        setup::states(store).map_err(|e| e.to_string())
    })
    .await?;
    if !keep {
        blocking(move || {
            for dir in all_addons_dirs()? {
                addonium_install::keep::forget_source(&dir, source).map_err(|e| e.to_string())?;
            }
            Ok(())
        })
        .await?;
    }
    Ok(states)
}

/// Bytes the kept previous versions of a source's addons use, over every game version (#177).
#[tauri::command]
async fn kept_previous_bytes(source: Source) -> Result<f64, String> {
    blocking(move || {
        #[allow(clippy::cast_precision_loss)] // For display.
        Ok(all_addons_dirs()?
            .iter()
            .map(|d| addonium_install::keep::size_of_source(d, source))
            .sum::<u64>() as f64)
    })
    .await
}

/// Saves the source order (preferred first).
#[tauri::command]
async fn set_source_order(app: AppHandle, order: Vec<Source>) -> Result<Vec<SourceState>, String> {
    with_store(&app, move |store, _| {
        setup::set_order(store, &order).map_err(|e| e.to_string())?;
        setup::states(store).map_err(|e| e.to_string())
    })
    .await
}

/// Onboarding progress: whether it's finished, and the step to resume at.
#[tauri::command]
async fn onboarding_state(app: AppHandle) -> Result<OnboardingState, String> {
    with_store(&app, |store, _| {
        store.onboarding().map_err(|e| e.to_string())
    })
    .await
}

/// Remembers the onboarding step to resume at (a short step ID).
#[tauri::command]
async fn set_onboarding_step(app: AppHandle, step: String) -> Result<(), String> {
    with_store(&app, move |store, _| {
        store.set_onboarding_step(&step).map_err(|e| e.to_string())
    })
    .await
}

/// Marks onboarding finished, or not (to run it again from Settings).
#[tauri::command]
async fn set_onboarding_completed(app: AppHandle, completed: bool) -> Result<(), String> {
    with_store(&app, move |store, _| {
        store
            .set_onboarding_completed(completed)
            .map_err(|e| e.to_string())
    })
    .await
}

/// The user's preferences (defaults until saved).
#[tauri::command]
async fn preferences(app: AppHandle) -> Result<Preferences, String> {
    with_store(&app, |store, _| {
        store.preferences().map_err(|e| e.to_string())
    })
    .await
}

/// Saves the user's preferences after checking them (validated IPC input).
#[tauri::command]
async fn set_preferences(app: AppHandle, preferences: Preferences) -> Result<(), String> {
    preferences.validate()?;
    with_store(&app, move |store, _| {
        store
            .set_preferences(&preferences)
            .map_err(|e| e.to_string())
    })
    .await
}

/// Lets the user pick the sync folder in the system's own folder dialog. The UI gets no file
/// system access: it only receives the chosen path (or `None` if cancelled).
#[tauri::command]
async fn choose_sync_folder(app: AppHandle) -> Result<Option<String>, String> {
    pick_folder(&app, "Choose a sync folder").await
}

/// Lets the user pick where backups go, in the system's own folder dialog.
#[tauri::command]
async fn choose_backup_folder(app: AppHandle) -> Result<Option<String>, String> {
    let picked = pick_folder(&app, "Choose where to keep backups").await?;
    // A backup folder inside a WTF folder would back itself up, and restoring would move it
    // away (the install crate refuses it too).
    if picked.as_deref().is_some_and(|p| {
        std::path::Path::new(p)
            .components()
            .any(|c| c.as_os_str().eq_ignore_ascii_case("WTF"))
    }) {
        return Err(
            "Backups can't go inside a WTF folder, the folder they back up. Choose another folder."
                .to_owned(),
        );
    }
    Ok(picked)
}

/// Addonium's data folder: the state database and default backups. Debug builds use a `dev`
/// folder inside it, so a migration on a branch never touches the installed release's
/// database: migrations only go forward, and an older release refuses a newer database (#189).
fn data_dir<R: tauri::Runtime, M: Manager<R>>(app: &M) -> tauri::Result<std::path::PathBuf> {
    let dir = app.path().app_data_dir()?;
    Ok(if cfg!(debug_assertions) {
        dir.join("dev")
    } else {
        dir
    })
}

/// The default backup folder: `backups` in the app's data folder.
fn default_backup_folder(app: &AppHandle) -> Result<std::path::PathBuf, String> {
    Ok(data_dir(app).map_err(|e| e.to_string())?.join("backups"))
}

/// A debug build's first run starts from a copy of the release's database, so it has the same
/// sources and addons. The release's file isn't changed. Without one, or if the copy fails, it
/// starts fresh.
#[cfg(debug_assertions)]
fn seed_dev_database(app: &tauri::App, dev_db: &std::path::Path) {
    if dev_db.exists() {
        return;
    }
    let Ok(release_db) = app.path().app_data_dir().map(|d| d.join("state.db")) else {
        return;
    };
    if release_db.exists()
        && let Err(e) = Store::copy_database(&release_db, dev_db)
    {
        eprintln!("Starting with an empty dev database: couldn't copy the release's: {e}");
    }
}

/// Opens the state, keychain and recovery that commands need.
fn start(app: &tauri::App) -> Result<(), String> {
    // The state database (ADR-0009), opened once and shared with commands, which use it off the
    // async runtime threads.
    let path = data_dir(app).map_err(|e| e.to_string())?.join("state.db");
    #[cfg(debug_assertions)]
    seed_dev_database(app, &path);
    let store = Store::open(&path).map_err(|e| e.to_string())?;
    // Installs the user added join every discovery.
    if let Ok(mut extras) = EXTRA_ROOTS.lock() {
        *extras = store
            .extra_installs()
            .unwrap_or_default()
            .into_iter()
            .map(std::path::PathBuf::from)
            .collect();
    }
    app.manage(Arc::new(Mutex::new(store)));
    app.manage(Arc::new(Mutex::new(ScanCache::default())));
    app.manage(CheckedReviews::default());
    app.manage(FoundProjects::default());
    app.manage(Logos::default());
    app.manage(open_secrets()?);
    // Undo any install a crash or power loss interrupted, before anything reads the addon
    // folders (ADR-0013). Off the main thread; failures leave the staging for the next start.
    let handle = app.handle().clone();
    std::thread::spawn(move || recover_interrupted_installs(&handle));
    Ok(())
}

/// Says why Addonium can't start, in a native dialog, and quits. A failed setup would otherwise
/// panic with the message on stderr only, so the app just vanished (#189). Runs on the main
/// thread, during setup, before any window is shown.
fn startup_failed(message: &str) -> ! {
    eprintln!("Addonium couldn't start: {message}");
    let _ = rfd::MessageDialog::new()
        .set_level(rfd::MessageLevel::Error)
        .set_title("Addonium couldn't start")
        .set_description(message)
        .set_buttons(rfd::MessageButtons::Ok)
        .show();
    std::process::exit(1)
}

/// Where backups go: the user's chosen folder, or the default.
#[tauri::command]
async fn backup_location(app: AppHandle) -> Result<String, String> {
    let chosen = with_store(&app, |store, _| {
        store
            .preferences()
            .map(|p| p.backup_folder)
            .map_err(|e| e.to_string())
    })
    .await?;
    match chosen {
        Some(folder) => Ok(folder),
        None => Ok(default_backup_folder(&app)?.display().to_string()),
    }
}

/// Opens the backup folder in Finder, creating the default one if it doesn't exist yet.
#[tauri::command]
async fn reveal_backup_folder(app: AppHandle) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    let folder = std::path::PathBuf::from(backup_location(app.clone()).await?);
    if folder == default_backup_folder(&app)? {
        std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    }
    if !folder.is_dir() {
        return Err("The backup folder doesn't exist any more. Choose another one.".to_owned());
    }
    app.opener()
        .open_path(folder.display().to_string(), None::<&str>)
        .map_err(|e| e.to_string())
}

/// Whether this Mac's file exists in the sync folder (false when no folder is chosen). Read-only.
#[tauri::command]
async fn sync_file_exists(app: AppHandle) -> Result<bool, String> {
    with_store(&app, |store, _| {
        let Some(folder) = store.preferences().map_err(|e| e.to_string())?.sync_folder else {
            return Ok(false);
        };
        let id = store.machine_id().map_err(|e| e.to_string())?;
        let path = std::path::Path::new(&folder).join(addonium_core::sync_file_name(&id));
        Ok(std::fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_file()))
    })
    .await
}

/// Removes this Mac's file from the sync folder, after the user confirms in a native dialog.
/// Only that exact file is touched (see `addonium_core::remove_sync_file`). Returns
/// `"removed"`, `"cancelled"` or `"none"` (no file there).
#[tauri::command]
async fn remove_sync_file(app: AppHandle) -> Result<String, String> {
    use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};
    let (folder, id) = with_store(&app, |store, _| {
        let folder = store
            .preferences()
            .map_err(|e| e.to_string())?
            .sync_folder
            .ok_or_else(|| "No sync folder is chosen.".to_owned())?;
        Ok((folder, store.machine_id().map_err(|e| e.to_string())?))
    })
    .await?;
    let path = std::path::Path::new(&folder).join(addonium_core::sync_file_name(&id));
    if std::fs::symlink_metadata(&path).is_err() {
        return Ok("none".to_owned());
    }
    let (tx, rx) = std::sync::mpsc::channel();
    app.dialog()
        .message(
            "Other computers can no longer set themselves up from it. Your setup on this Mac \
             isn't changed.",
        )
        .title("Remove this Mac's sync file?")
        .kind(MessageDialogKind::Warning)
        .buttons(MessageDialogButtons::OkCancelCustom(
            "Remove".to_owned(),
            "Cancel".to_owned(),
        ))
        .show(move |confirmed| {
            let _ = tx.send(confirmed);
        });
    let confirmed = blocking(move || rx.recv().map_err(|e| e.to_string())).await?;
    if !confirmed {
        return Ok("cancelled".to_owned());
    }
    blocking(move || {
        addonium_core::remove_sync_file(std::path::Path::new(&folder), &id)
            .map(|removed| if removed { "removed" } else { "none" }.to_owned())
            .map_err(|e| e.to_string())
    })
    .await
}

/// Shows the system folder picker and returns the chosen folder, if any.
async fn pick_folder(app: &AppHandle, title: &str) -> Result<Option<String>, String> {
    use tauri_plugin_dialog::DialogExt;
    let (tx, rx) = std::sync::mpsc::channel();
    app.dialog()
        .file()
        .set_title(title)
        .pick_folder(move |folder| {
            let _ = tx.send(folder);
        });
    blocking(move || {
        let picked = rx.recv().map_err(|e| e.to_string())?;
        picked
            .map(|f| f.into_path().map(|p| p.display().to_string()))
            .transpose()
            .map_err(|e| e.to_string())
    })
    .await
}

/// Opens a help page in the browser. Only these fixed pages can be opened (validated IPC input).
#[tauri::command]
fn open_help(app: AppHandle, topic: String) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    let url = match topic.as_str() {
        // Where each source's key is created. CurseForge's isn't linked: the app doesn't guide
        // users to its developer console.
        // Wago shows a supporter's API key only here, after signing in with Patreon.
        "wago-patreon" => "https://addons.wago.io/patreon",
        // GitHub's form for a fine-grained token; public read access needs no permissions.
        "github-token" => "https://github.com/settings/personal-access-tokens/new",
        // GitLab's form for a personal access token, with the name and `read_api` filled in.
        "gitlab-token" => {
            "https://gitlab.com/-/user_settings/personal_access_tokens?name=Addonium&scopes=read_api"
        }
        _ => return Err("unknown help page".to_owned()),
    };
    app.opener()
        .open_url(url, None::<&str>)
        .map_err(|e| e.to_string())
}

/// Settings key for the user's launcher order: a list of game-version folder names.
const LAUNCHER_ORDER: &str = "launcher.order";

fn store(app: &AppHandle) -> SharedStore {
    app.state::<SharedStore>().inner().clone()
}

/// Install roots the user added, loaded from the settings at startup and kept in step by
/// `add_install` / `remove_install`, so every discovery includes them.
static EXTRA_ROOTS: Mutex<Vec<std::path::PathBuf>> = Mutex::new(Vec::new());

fn extra_roots() -> Vec<std::path::PathBuf> {
    EXTRA_ROOTS.lock().map(|r| r.clone()).unwrap_or_default()
}

/// Discovers installs in the default locations and the ones the user added (read-only);
/// missing locations are skipped. A game version whose folder an earlier install already has is
/// set aside as ignored, so every folder resolves to one game version (#220).
fn discover_all() -> Result<Vec<WowInstall>, String> {
    let mut roots = addonium_launcher::default_locator().candidate_roots();
    for extra in extra_roots() {
        if !roots.contains(&extra) {
            roots.push(extra);
        }
    }
    let mut found = Vec::new();
    for root in roots {
        if root.exists() {
            found.push(addonium_launcher::discover(&root).map_err(|e| e.to_string())?);
        }
    }
    addonium_core::set_aside_duplicates(&mut found);
    Ok(found)
}

/// Lets the user pick a World of Warcraft folder outside the default location.
#[tauri::command]
async fn choose_install_folder(app: AppHandle) -> Result<Option<String>, String> {
    pick_folder(&app, "Choose your World of Warcraft folder").await
}

/// Install roots the user added (removable; the default location isn't listed).
#[tauri::command]
fn extra_installs() -> Vec<String> {
    extra_roots()
        .into_iter()
        .map(|p| p.display().to_string())
        .collect()
}

/// Adds a World of Warcraft install from a folder the user picked: the install folder, or a
/// game version folder or app inside it. Read-only on the install (hard rule 2).
#[tauri::command]
async fn add_install(app: AppHandle, path: String) -> Result<Vec<WowInstall>, String> {
    let store = store(&app);
    blocking(move || {
        let root =
            addonium_launcher::install_root_for(std::path::Path::new(&path)).ok_or_else(|| {
                "That folder isn't part of a World of Warcraft install. Choose the folder that \
                 holds _retail_, _classic_ and so on."
                    .to_owned()
            })?;
        let install = addonium_launcher::discover(&root).map_err(|e| e.to_string())?;
        if install.game_versions.is_empty() {
            return Err("No game versions were found in that folder.".to_owned());
        }
        let defaults = addonium_launcher::default_locator().candidate_roots();
        let mut extras = extra_roots();
        if !defaults.contains(&root) && !extras.contains(&root) {
            // Game versions are identified by folder alone for now (#224): refuse a second copy.
            addonium_core::check_new_install(&discover_all()?, &install)
                .map_err(|e| e.to_string())?;
            extras.push(root);
            let saved: Vec<String> = extras.iter().map(|p| p.display().to_string()).collect();
            store
                .lock()
                .map_err(|_| "the state database is unavailable".to_owned())?
                .set_extra_installs(&saved)
                .map_err(|e| e.to_string())?;
            *EXTRA_ROOTS
                .lock()
                .map_err(|_| "the install list is unavailable".to_owned())? = extras;
        }
        discover_all()
    })
    .await
}

/// Forgets an install the user added (nothing on disk changes).
#[tauri::command]
async fn remove_install(app: AppHandle, root: String) -> Result<Vec<WowInstall>, String> {
    let store = store(&app);
    blocking(move || {
        let mut extras = extra_roots();
        extras.retain(|p| p.display().to_string() != root);
        let saved: Vec<String> = extras.iter().map(|p| p.display().to_string()).collect();
        store
            .lock()
            .map_err(|_| "the state database is unavailable".to_owned())?
            .set_extra_installs(&saved)
            .map_err(|e| e.to_string())?;
        *EXTRA_ROOTS
            .lock()
            .map_err(|_| "the install list is unavailable".to_owned())? = extras;
        discover_all()
    })
    .await
}

/// The addon managers Addonium can import from and where it would look for each. Reads nothing
/// from disk: setup shows it before the user allows looking (#129).
#[tauri::command]
fn known_managers() -> Vec<addonium_core::KnownManager> {
    addonium_matching::import::Manager::ALL
        .into_iter()
        .map(|m| addonium_core::KnownManager {
            name: m.display_name().to_owned(),
            location: m.location(),
        })
        .collect()
}

/// What other addon managers on this Mac know (read-only; only their addon lists and install
/// locations are read, never their other settings). Looks only because the user allowed it in
/// setup (#129): in the managers' data folders, and in each game version folder for managers
/// that keep their records there (CurseBreaker).
#[tauri::command]
async fn import_summary(app: AppHandle) -> Result<addonium_core::ImportSummary, String> {
    let home = app.path().home_dir().map_err(|e| e.to_string())?;
    blocking(move || {
        let mut out = Vec::new();
        let mut failures = Vec::new();
        let game_dirs = all_game_dirs()?;
        for found in addonium_matching::import::detect(&home, &game_dirs) {
            let records = match addonium_matching::import::read(&found) {
                Ok(records) => records,
                Err(e) => {
                    failures.push(addonium_matching::import::explain(found.manager, &e));
                    continue;
                }
            };
            let count = |s: Source| {
                u32::try_from(
                    records
                        .iter()
                        .filter(|r| {
                            r.ids
                                .iter()
                                .chain(&r.slugs)
                                .next()
                                .is_some_and(|(src, _)| *src == s)
                        })
                        .count(),
                )
                .unwrap_or(u32::MAX)
            };
            let mut versions: Vec<&std::path::PathBuf> =
                records.iter().filter_map(|r| r.game_dir.as_ref()).collect();
            versions.sort();
            versions.dedup();
            if records.is_empty() {
                continue;
            }
            out.push(addonium_core::ManagerSummary {
                name: found.manager.display_name().to_owned(),
                addons: u32::try_from(records.len()).unwrap_or(u32::MAX),
                game_versions: u32::try_from(versions.len()).unwrap_or(u32::MAX),
                curseforge: count(Source::Curseforge),
                wago: count(Source::Wago),
                wowinterface: count(Source::Wowinterface),
            });
        }
        Ok(addonium_core::ImportSummary {
            managers: out,
            failures,
        })
    })
    .await
}

/// Whether matching may use other managers' records (`None` until the user chooses).
#[tauri::command]
async fn use_imports(app: AppHandle) -> Result<Option<bool>, String> {
    with_store(&app, |store, _| {
        store.use_imports().map_err(|e| e.to_string())
    })
    .await
}

/// Records whether matching may use other managers' records.
#[tauri::command]
async fn set_use_imports(app: AppHandle, on: bool) -> Result<(), String> {
    with_store(&app, move |store, _| {
        store.set_use_imports(on).map_err(|e| e.to_string())
    })
    .await
}

/// Runs blocking work (filesystem, SQLite) off the async runtime threads.
async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(|e| e.to_string())?
}

/// The game versions to show in the launcher, in the user's order (leftovers hidden).
#[tauri::command]
async fn launcher_games(app: AppHandle) -> Result<Vec<GameVersion>, String> {
    let store = store(&app);
    blocking(move || {
        let installs = discover_all()?;
        let order: Vec<String> = store
            .lock()
            .map_err(|_| "the state database is unavailable".to_owned())?
            .setting(LAUNCHER_ORDER)
            .map_err(|e| e.to_string())?
            .unwrap_or_default();
        Ok(addonium_core::launcher_games(&installs, &order))
    })
    .await
}

/// Saves the launcher order. Only folder names of game versions discovery currently finds are
/// accepted (validated IPC input); duplicates are dropped.
#[tauri::command]
async fn set_launcher_order(app: AppHandle, order: Vec<String>) -> Result<(), String> {
    let store = store(&app);
    blocking(move || {
        let known: Vec<String> = discover_all()?
            .into_iter()
            .flat_map(|i| i.game_versions)
            .map(|g| g.folder)
            .collect();
        let mut clean: Vec<String> = Vec::new();
        for folder in order {
            if !known.contains(&folder) {
                return Err(format!("unknown game version: {folder}"));
            }
            if !clean.contains(&folder) {
                clean.push(folder);
            }
        }
        store
            .lock()
            .map_err(|_| "the state database is unavailable".to_owned())?
            .set_setting(LAUNCHER_ORDER, &clean)
            .map_err(|e| e.to_string())
    })
    .await
}

/// The addons installed for one game version, grouped into logical addons (read-only).
/// Only accepts a folder name that discovery currently finds (validated IPC input). Results are
/// cached until the game version's addon folders change.
#[tauri::command]
async fn addon_scan(app: AppHandle, folder: String) -> Result<AddonScan, String> {
    let cache = app.state::<Arc<Mutex<ScanCache>>>().inner().clone();
    let store = store(&app);
    blocking(move || {
        let game = discover_all()?
            .into_iter()
            .flat_map(|i| i.game_versions)
            .find(|g| g.folder == folder)
            .ok_or_else(|| format!("unknown game version: {folder}"))?;
        let Some(addons_dir) = game.addons_dir else {
            return Ok(AddonScan::default());
        };
        let store = store
            .lock()
            .map_err(|_| "the state database is unavailable".to_owned())?;
        grouped_scan(
            &cache,
            &store,
            &folder,
            std::path::Path::new(&addons_dir),
            game.version.as_deref(),
        )
    })
    .await
}

/// Records whether Addonium should leave an addon alone (no matching, update checks or
/// updates). Only accepts a game version discovery finds and an addon its scan contains
/// (validated IPC input).
#[tauri::command]
async fn set_addon_ignored(
    app: AppHandle,
    folder: String,
    addon: String,
    ignored: bool,
) -> Result<(), String> {
    let cache = app.state::<Arc<Mutex<ScanCache>>>().inner().clone();
    let store = store(&app);
    blocking(move || {
        let game = discover_all()?
            .into_iter()
            .flat_map(|i| i.game_versions)
            .find(|g| g.folder == folder)
            .ok_or_else(|| format!("unknown game version: {folder}"))?;
        let addons_dir = game
            .addons_dir
            .ok_or_else(|| "this game version has no addons folder".to_owned())?;
        let store = store
            .lock()
            .map_err(|_| "the state database is unavailable".to_owned())?;
        let scan = grouped_scan(
            &cache,
            &store,
            &folder,
            std::path::Path::new(&addons_dir),
            game.version.as_deref(),
        )?;
        if !scan.addons.iter().any(|a| a.id == addon) {
            return Err(format!("unknown addon: {addon}"));
        }
        store
            .set_addon_ignored(&folder, &addon, ignored)
            .map_err(|e| e.to_string())
    })
    .await
}

/// Pins an addon at its installed version, or unpins it (#25). Pinned addons get no updates,
/// Update all included. Only accepts a game version discovery finds and an addon its scan
/// contains (validated IPC input).
#[tauri::command]
async fn set_addon_pinned(
    app: AppHandle,
    folder: String,
    addon: String,
    pinned: bool,
) -> Result<(), String> {
    let cache = app.state::<Arc<Mutex<ScanCache>>>().inner().clone();
    let store = store(&app);
    blocking(move || {
        let (game, _, addons_dir, _) = game_context(&folder)?;
        let store = store
            .lock()
            .map_err(|_| "the state database is unavailable".to_owned())?;
        let scan = grouped_scan(
            &cache,
            &store,
            &folder,
            &addons_dir,
            game.version.as_deref(),
        )?;
        if !scan.addons.iter().any(|a| a.id == addon) {
            return Err(format!("unknown addon: {addon}"));
        }
        store
            .set_addon_pinned(&folder, &addon, pinned)
            .map_err(|e| e.to_string())
    })
    .await
}

/// Sets the release channel a confirmed addon follows (#25). This session's check already
/// prepared each channel's latest release, so the returned reviews show the new channel's
/// update at once (validated IPC input: the addon needs a mapping in this game version).
#[tauri::command]
async fn set_addon_channel(
    app: AppHandle,
    folder: String,
    addon: String,
    channel: addonium_core::Channel,
) -> Result<Vec<AddonReview>, String> {
    let checked = checked_reviews(&app);
    with_store(&app, move |store, _| {
        if !store
            .set_addon_channel(&folder, &addon, channel)
            .map_err(|e| e.to_string())?
        {
            return Err("confirm where it comes from first".to_owned());
        }
        current_reviews_for(store, &checked, &folder)
    })
    .await
}

/// This session's last check per game version folder. Held in memory only: source API data is
/// never persisted (ADR-0010).
type CheckedReviews = Arc<Mutex<std::collections::HashMap<String, Vec<AddonReview>>>>;

/// A project a search found this session (#253), which only Install and its logo use.
#[derive(Debug, Clone)]
struct FoundProject {
    name: String,
    logo_url: Option<String>,
    withheld: bool,
}

/// Projects this session's searches found, per game version folder, by source and project ID.
/// Install accepts only these, and logos are fetched only from their URLs.
type FoundProjects = Arc<
    Mutex<
        std::collections::HashMap<
            String,
            std::collections::HashMap<(Source, String), FoundProject>,
        >,
    >,
>;

/// Logos fetched this session, by URL, as `data:` URLs (`None`: couldn't be shown). Memory
/// only (ADR-0010).
type Logos = Arc<Mutex<std::collections::HashMap<String, Option<String>>>>;

/// The longest search text accepted.
const MAX_SEARCH_CHARS: usize = 100;

fn checked_reviews(app: &AppHandle) -> CheckedReviews {
    app.state::<CheckedReviews>().inner().clone()
}

/// Undoes interrupted installs (ADR-0013) and `WTF` restores (#195) in every known game version,
/// then records finished installs whose database record an interruption prevented (#217).
/// Leftover installs that can't be handled safely are left as they are, and a dialog says where
/// (#216).
fn recover_interrupted_installs(app: &AppHandle) {
    let Ok(installs) = discover_all() else {
        return;
    };
    let mut left_alone = Vec::new();
    for install in installs {
        for game in install.game_versions {
            // A `WTF` restore stopped between its two renames gets the previous `WTF` back (#195).
            let _ = addonium_install::restore::recover(
                &std::path::Path::new(&install.root).join(&game.folder),
            );
            if let Some(addons_dir) = game.addons_dir {
                let addons_dir = std::path::Path::new(&addons_dir);
                match addonium_install::recover(addons_dir) {
                    Ok(recovery) => left_alone.extend(recovery.left_alone),
                    // The staging stays for the next start.
                    Err(e) => eprintln!("Couldn't finish recovering an interrupted install: {e}"),
                }
                // Installs that finished but weren't recorded before the app stopped (#217).
                apply_receipts(app, &game.folder, addons_dir);
            }
        }
    }
    if !left_alone.is_empty() {
        report_left_alone(app, &left_alone);
    }
}

/// Records the install receipts left in `addons_dir` (finished installs the database may not
/// know about) and deletes each once it's recorded. A receipt that can't be recorded stays for
/// the next start.
fn apply_receipts(app: &AppHandle, folder: &str, addons_dir: &std::path::Path) {
    let store = store(app);
    let (_, errors) = addonium_install::receipt::apply_pending(addons_dir, &mut |receipt| {
        let store = store
            .lock()
            .map_err(|_| "the state database is unavailable".to_owned())?;
        // No check has run yet this session, so there are no reviews to update.
        record_update(
            &store,
            &mut std::collections::HashMap::new(),
            folder,
            receipt,
        )
    });
    for e in errors {
        eprintln!("Couldn't record a finished install yet: {e}");
    }
}

/// Tells the user about interrupted installs that recovery left alone, because they may hold the
/// only copy of an addon's previous version.
fn report_left_alone(app: &AppHandle, folders: &[std::path::PathBuf]) {
    use tauri_plugin_dialog::{DialogExt, MessageDialogKind};
    let list: Vec<String> = folders.iter().map(|f| f.display().to_string()).collect();
    eprintln!(
        "Interrupted installs left for checking: {}",
        list.join(", ")
    );
    app.dialog()
        .message(format!(
            "An update was interrupted, and Addonium couldn't tell safely how to finish it, so it \
             changed nothing. These folders may hold an addon's previous version:\n\n{}\n\n\
             Your addons work as they are. If one is missing or broken, you can copy its folder \
             back from there into AddOns. Delete these folders once you no longer need them.",
            list.join("\n")
        ))
        .title("An interrupted update needs checking")
        .kind(MessageDialogKind::Warning)
        .show(|_| {});
}

/// Source clients for the enabled sources, with their keys from the keychain.
fn clients_for(
    store: &Store,
    secrets: &dyn SecretStore,
) -> Result<addonium_matching::Clients, String> {
    let enabled = store.enabled_sources().map_err(|e| e.to_string())?;
    let with_keys = store.sources_with_keys().map_err(|e| e.to_string())?;
    // The keychain is read only for a key that's recorded: GitHub's and GitLab's are optional, and looking
    // for one that isn't there could still show the keychain prompt.
    let key = |source: Source| -> Result<Option<addonium_sources::Secret>, String> {
        if enabled.contains(&source) && with_keys.contains(&source) {
            setup::key_for(store, secrets, source).map_err(|e| e.to_string())
        } else {
            Ok(None)
        }
    };
    addonium_matching::Clients::for_sources(
        &enabled,
        key(Source::Curseforge)?,
        key(Source::Wago)?.as_ref(),
        key(Source::Github)?,
        key(Source::Gitlab)?,
    )
    .map_err(|e| e.to_string())
}

/// A game version's folder, `Interface/AddOns` and client family.
fn game_context(
    folder: &str,
) -> Result<
    (
        GameVersion,
        std::path::PathBuf,
        std::path::PathBuf,
        addonium_toc::ClientFamily,
    ),
    String,
> {
    use addonium_toc::{ClientFamily, interface_from_version};
    let (game, game_dir) = find_game(folder)?;
    let family = game
        .version
        .as_deref()
        .and_then(interface_from_version)
        .and_then(ClientFamily::for_interface)
        .ok_or_else(|| "Addonium doesn't know this game version's version yet".to_owned())?;
    let addons_dir = game
        .addons_dir
        .clone()
        .map(std::path::PathBuf::from)
        .ok_or_else(|| "this game version has no addons folder".to_owned())?;
    Ok((game, game_dir, addons_dir, family))
}

fn now_ms() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64() * 1000.0)
}

/// Updates addons of a game version to the newest release on their channel, from their
/// confirmed source (#25, ADR-0013). Only called because the user asked (hard rule 8).
///
/// - `addons` are main folders. Each needs a confirmed source.
/// - An addon this session's check found modified locally is updated only if it's also in
///   `overwrite_modified`, which the user confirmed (spec §6.2). So is one Addonium installed
///   whose files changed since, though its TOC still shows the recorded version: checked again
///   here, as the files may have changed after the check (#215). The session's review then says
///   modified locally, so the UI asks.
/// - Folders a new release no longer has go to the Trash. If Addonium didn't install them from
///   this source itself (the addon is only matched), the update is refused
///   (`UpdateFailure::would_remove`) unless the addon is in `remove_dropped` (#171).
/// - When backups are on, `WTF` is backed up first; if that fails, nothing is updated.
/// - Each success is recorded (the release, for rollback and exact update checks).
#[tauri::command]
async fn update_addons(
    app: AppHandle,
    folder: String,
    addons: Vec<String>,
    overwrite_modified: Vec<String>,
    remove_dropped: Vec<String>,
    on_progress: Channel<addonium_core::UpdateProgress>,
) -> Result<addonium_core::UpdateBatch, String> {
    use addonium_core::{LocalStatus, UpdateBatch, UpdateFailure};
    use addonium_matching::update::{UpdateItem, update_addons as run_updates};

    if addons.is_empty() || addons.len() > 1000 {
        return Err("choose which addons to update".to_owned());
    }
    let mut addons = addons;
    addons.sort();
    addons.dedup();
    let cache = app.state::<Arc<Mutex<ScanCache>>>().inner().clone();
    let store = store(&app);
    let secrets = secrets(&app);
    let checked = checked_reviews(&app);
    let backup_default = default_backup_folder(&app)?;
    let prep_folder = folder.clone();
    let prep_store = store.clone();
    let prep_checked = checked.clone();
    let (items, mut failed, clients, addons_dir, family, backup) = blocking(move || {
        let (game, game_dir, addons_dir, family) = game_context(&prep_folder)?;
        let store = prep_store
            .lock()
            .map_err(|_| "the state database is unavailable".to_owned())?;
        let scan = grouped_scan(
            &cache,
            &store,
            &prep_folder,
            &addons_dir,
            game.version.as_deref(),
        )?;
        let mappings = store.mappings(&prep_folder).map_err(|e| e.to_string())?;
        let records = store.installed(&prep_folder).map_err(|e| e.to_string())?;
        let keep_sources = store.keep_previous_sources().map_err(|e| e.to_string())?;
        let reviews = prep_checked
            .lock()
            .map_err(|_| "the check results are unavailable".to_owned())?
            .get(&prep_folder)
            .cloned()
            .unwrap_or_default();
        let mut items = Vec::new();
        let mut failed = Vec::new();
        let mut now_modified = Vec::new();
        for addon in &addons {
            let refuse = |message: &str| UpdateFailure {
                addon: addon.clone(),
                message: message.to_owned(),
                would_remove: vec![],
            };
            let Some(installed) = scan.addons.iter().find(|a| &a.id == addon) else {
                failed.push(refuse("it's no longer in the AddOns folder"));
                continue;
            };
            if installed.pinned {
                failed.push(refuse("it's pinned; unpin it to update it"));
                continue;
            }
            let Some(mapping) = mappings.iter().find(|m| &m.addon == addon && m.confirmed) else {
                failed.push(refuse("confirm where it comes from first"));
                continue;
            };
            let modified = reviews
                .iter()
                .any(|r| &r.addon == addon && r.local == LocalStatus::ModifiedLocally);
            // Changed since Addonium installed it, perhaps after the check (#215).
            let changed = !modified
                && records.iter().any(|r| {
                    &r.addon == addon
                        && addonium_matching::changed_since_install(&addons_dir, installed, r)
                });
            if (modified || changed) && !overwrite_modified.contains(addon) {
                failed.push(refuse(
                    "its files were changed locally; confirm that the update may replace them",
                ));
                if changed {
                    now_modified.push(addon.clone());
                }
                continue;
            }
            let folders: Vec<String> = installed.folders.iter().map(|f| f.name.clone()).collect();
            // Folders a release Addonium installed itself, from this source, may be dropped by
            // the next one: that's the author's change. Folders known only from a match need
            // the user's consent first (#171).
            let ours = records.iter().find(|r| {
                &r.addon == addon
                    && r.source == mapping.source
                    && r.project_id == mapping.project_id
                    && folders
                        .iter()
                        .all(|f| r.folders.iter().any(|g| g.eq_ignore_ascii_case(f)))
            });
            // The release the files are exactly, when this session's check proved it (#248).
            let exact = reviews
                .iter()
                .find(|r| &r.addon == addon)
                .and_then(|r| r.exact_release.as_ref())
                .filter(|e| e.source == mapping.source && e.project_id == mapping.project_id);
            // The replaced version is kept for rolling back when the user asked for that, and
            // Addonium knows which release it is: it installed it (#177), or matching proved it.
            let keep = if keep_sources.contains(&mapping.source) {
                ours.map(kept_release).or_else(|| exact.map(exact_kept))
            } else {
                None
            };
            items.push(UpdateItem {
                addon: addon.clone(),
                folders,
                mapping: mapping.clone(),
                remove_dropped: ours.is_some() || remove_dropped.contains(addon),
                keep,
            });
        }
        // Shown as modified locally from now on, and left out of "Update all".
        if !now_modified.is_empty() {
            let mut checked = prep_checked
                .lock()
                .map_err(|_| "the check results are unavailable".to_owned())?;
            for review in checked
                .get_mut(&prep_folder)
                .into_iter()
                .flatten()
                .filter(|r| now_modified.contains(&r.addon))
            {
                review.local = LocalStatus::ModifiedLocally;
            }
        }
        let clients = clients_for(&store, secrets.as_ref())?;
        let prefs = store.preferences().map_err(|e| e.to_string())?;
        drop(store);
        let backup = if items.is_empty() {
            None
        } else {
            back_up_settings(&prefs, backup_default, &game_dir, &prep_folder, "updated")?
        };
        Ok((items, failed, clients, addons_dir, family, backup))
    })
    .await?;

    // Driven from a blocking thread, as in `check_addons` (rust-lang/rust#102211). Each update
    // is recorded as soon as its folders are swapped, while the others continue (#217).
    let (results, record_errors) = blocking(move || {
        let downloader =
            addonium_sources::download::Downloader::new().map_err(|e| e.to_string())?;
        let record_errors = Mutex::new(Vec::new());
        let record = |done: &addonium_matching::update::Updated| {
            let recorded = store
                .lock()
                .map_err(|_| "the state database is unavailable".to_owned())
                .and_then(|store| {
                    let mut checked = checked
                        .lock()
                        .map_err(|_| "the check results are unavailable".to_owned())?;
                    record_and_settle(&store, &mut checked, (&folder, &addons_dir), done, false)
                });
            if let Err(e) = recorded
                && let Ok(mut errors) = record_errors.lock()
            {
                errors.push(e);
            }
        };
        let results = tauri::async_runtime::block_on(run_updates(
            &clients,
            &downloader,
            &addons_dir,
            family,
            &items,
            // The UI may have moved on; a lost progress message only delays a row.
            &|progress| {
                let _ = on_progress.send(progress);
            },
            &record,
        ));
        Ok((
            results,
            record_errors
                .into_inner()
                .unwrap_or_else(|e| e.into_inner()),
        ))
    })
    .await?;
    if let Some(e) = record_errors.into_iter().next() {
        return Err(e);
    }

    {
        let mut updated = Vec::new();
        let mut moved_to_trash = Vec::new();
        let mut kept_with_previous = Vec::new();
        let mut left_in_place = Vec::new();
        for result in results {
            match result {
                Err(e) => failed.push(UpdateFailure {
                    addon: e.addon,
                    message: e.message,
                    would_remove: e.would_remove,
                }),
                Ok(done) => {
                    moved_to_trash.extend(done.installed.dropped.iter().cloned());
                    kept_with_previous.extend(done.installed.kept_dropped.iter().cloned());
                    left_in_place.extend(done.installed.left_in_place.iter().cloned());
                    updated.push(done.addon);
                }
            }
        }
        Ok(UpdateBatch {
            updated,
            failed,
            backup,
            moved_to_trash,
            kept_with_previous,
            left_in_place,
        })
    }
}

/// Which release an installed record is, to label a kept copy (#177).
fn exact_kept(e: &addonium_core::ExactRelease) -> addonium_install::keep::KeptRelease {
    addonium_install::keep::KeptRelease {
        source: e.source,
        project_id: e.project_id.clone(),
        release_id: e.release_id.clone(),
        version: e.version.clone(),
    }
}

fn kept_release(r: &addonium_core::InstalledRelease) -> addonium_install::keep::KeptRelease {
    addonium_install::keep::KeptRelease {
        source: r.source,
        project_id: r.project_id.clone(),
        release_id: r.release_id.clone(),
        version: r.version.clone(),
    }
}

/// The installed records of a game version's addons that can be rolled back (#23): Addonium
/// installed a release before the current one, from the source the addon is still confirmed
/// at, and either the source lists older releases or a copy of that release is kept (#177).
/// Read-only; asks no source.
#[tauri::command]
async fn rollback_targets(
    app: AppHandle,
    folder: String,
) -> Result<Vec<addonium_core::InstalledRelease>, String> {
    let store = store(&app);
    blocking(move || {
        let addons_dir = find_game(&folder)?
            .0
            .addons_dir
            .map(std::path::PathBuf::from);
        let store = store
            .lock()
            .map_err(|_| "the state database is unavailable".to_owned())?;
        let mappings = store.mappings(&folder).map_err(|e| e.to_string())?;
        let reachable = |r: &addonium_core::InstalledRelease| {
            setup::lists_older_releases(r.source)
                || addons_dir.as_deref().is_some_and(|dir| {
                    addonium_install::keep::kept(dir, &r.addon).is_some_and(|k| {
                        k.release.source == r.source
                            && k.release.project_id == r.project_id
                            && Some(&k.release.release_id) == r.previous_release_id.as_ref()
                    })
                })
        };
        Ok(store
            .installed(&folder)
            .map_err(|e| e.to_string())?
            .into_iter()
            .filter(|r| {
                r.previous_release_id.is_some()
                    && mappings.iter().any(|m| {
                        m.addon == r.addon
                            && m.confirmed
                            && m.source == r.source
                            && m.project_id == r.project_id
                    })
                    && reachable(r)
            })
            .collect())
    })
    .await
}

/// Rolls one addon (by main folder) back to the release Addonium installed before the current
/// one, downloading it again from its confirmed source (#23, spec §6.2, ADR-0013). Only called
/// because the user asked and confirmed (hard rule 8).
///
/// - The addon needs an installed record with a previous release, and a confirmed mapping to
///   the record's source and project.
/// - If the source no longer lists that release, or withholds it (hard rule 6), nothing
///   changes.
/// - As with updates: locally modified files are replaced only with `overwrite_modified`;
///   folders the release lacks go to the Trash; `WTF` is backed up first when backups are on.
/// - On success the record's current and previous releases swap, so rolling back again goes
///   forward.
#[tauri::command]
async fn roll_back_addon(
    app: AppHandle,
    folder: String,
    addon: String,
    overwrite_modified: bool,
    remove_dropped: bool,
    on_progress: Channel<addonium_core::UpdateProgress>,
) -> Result<addonium_core::UpdateBatch, String> {
    use addonium_core::{LocalStatus, UpdateBatch, UpdateFailure};
    use addonium_matching::update::{Previous, UpdateItem, roll_back};

    let cache = app.state::<Arc<Mutex<ScanCache>>>().inner().clone();
    let store = store(&app);
    let secrets = secrets(&app);
    let checked = checked_reviews(&app);
    let backup_default = default_backup_folder(&app)?;
    let prep_folder = folder.clone();
    let prep_store = store.clone();
    let prep_checked = checked.clone();
    let prep_addon = addon.clone();
    let (item, previous, clients, addons_dir, family, backup) = blocking(move || {
        let addon = prep_addon;
        let (game, game_dir, addons_dir, family) = game_context(&prep_folder)?;
        let store = prep_store
            .lock()
            .map_err(|_| "the state database is unavailable".to_owned())?;
        let scan = grouped_scan(
            &cache,
            &store,
            &prep_folder,
            &addons_dir,
            game.version.as_deref(),
        )?;
        let installed = scan
            .addons
            .iter()
            .find(|a| a.id == addon)
            .ok_or_else(|| "it's no longer in the AddOns folder".to_owned())?;
        let record = store
            .installed(&prep_folder)
            .map_err(|e| e.to_string())?
            .into_iter()
            .find(|r| r.addon == addon);
        let mapping = store
            .mappings(&prep_folder)
            .map_err(|e| e.to_string())?
            .into_iter()
            .find(|m| m.addon == addon && m.confirmed);
        let (Some(record), Some(mapping)) = (record, mapping) else {
            return Err("Addonium has no earlier release of it to go back to".to_owned());
        };
        let (Some(release_id), Some(version)) = (
            record.previous_release_id.clone(),
            record.previous_version.clone(),
        ) else {
            return Err("Addonium has no earlier release of it to go back to".to_owned());
        };
        if record.source != mapping.source || record.project_id != mapping.project_id {
            return Err(
                "it now comes from a different source than the release Addonium installed"
                    .to_owned(),
            );
        }
        let modified = prep_checked
            .lock()
            .map_err(|_| "the check results are unavailable".to_owned())?
            .get(&prep_folder)
            .is_some_and(|reviews| {
                reviews
                    .iter()
                    .any(|r| r.addon == addon && r.local == LocalStatus::ModifiedLocally)
            });
        if modified && !overwrite_modified {
            return Err(
                "its files were changed locally; confirm that rolling back may replace them"
                    .to_owned(),
            );
        }
        let folders: Vec<String> = installed.folders.iter().map(|f| f.name.clone()).collect();
        // The release was installed by Addonium itself, so as with updates its folders may
        // differ from today's without asking, unless the addon has folders the record lacks.
        let ours = folders
            .iter()
            .all(|f| record.folders.iter().any(|g| g.eq_ignore_ascii_case(f)));
        // Keeping the version rolled back from lets the user go forward again (#177).
        let keep = store
            .keep_previous_sources()
            .map_err(|e| e.to_string())?
            .contains(&mapping.source)
            .then(|| kept_release(&record));
        let item = UpdateItem {
            addon: addon.clone(),
            folders,
            mapping,
            remove_dropped: ours || remove_dropped,
            keep,
        };
        let clients = clients_for(&store, secrets.as_ref())?;
        let prefs = store.preferences().map_err(|e| e.to_string())?;
        drop(store);
        let backup = back_up_settings(&prefs, backup_default, &game_dir, &prep_folder, "changed")?;
        Ok((
            item,
            Previous {
                release_id,
                version,
            },
            clients,
            addons_dir,
            family,
            backup,
        ))
    })
    .await?;

    // Driven from a blocking thread, as in `update_addons`.
    let run_dir = addons_dir.clone();
    let result = blocking(move || {
        let downloader =
            addonium_sources::download::Downloader::new().map_err(|e| e.to_string())?;
        Ok(tauri::async_runtime::block_on(roll_back(
            &clients,
            &downloader,
            &run_dir,
            family,
            (&item, &previous),
            &|progress| {
                let _ = on_progress.send(progress);
            },
        )))
    })
    .await?;

    blocking(move || {
        let store = store
            .lock()
            .map_err(|_| "the state database is unavailable".to_owned())?;
        let mut checked = checked
            .lock()
            .map_err(|_| "the check results are unavailable".to_owned())?;
        let mut batch = UpdateBatch {
            updated: vec![],
            failed: vec![],
            backup,
            moved_to_trash: vec![],
            kept_with_previous: vec![],
            left_in_place: vec![],
        };
        match result {
            Err(e) => batch.failed.push(UpdateFailure {
                addon: e.addon,
                message: e.message,
                would_remove: e.would_remove,
            }),
            Ok(done) => {
                record_and_settle(&store, &mut checked, (&folder, &addons_dir), &done, true)?;
                batch.moved_to_trash = done.installed.dropped.clone();
                batch.kept_with_previous = done.installed.kept_dropped.clone();
                batch.left_in_place = done.installed.left_in_place.clone();
                batch.updated.push(done.addon);
            }
        }
        Ok(batch)
    })
    .await
}

/// The game version's addons, with addons that ship in one download merged into one (#159):
/// groups learned from exact matches, and folders Addonium installed together. The user's
/// ignore choices are applied last.
fn grouped_scan(
    cache: &Mutex<ScanCache>,
    store: &Store,
    folder: &str,
    addons_dir: &std::path::Path,
    version: Option<&str>,
) -> Result<AddonScan, String> {
    let mut scan = cache
        .lock()
        .map_err(|_| "the addon cache is unavailable".to_owned())?
        .scan(addons_dir, version)
        .map_err(|e| e.to_string())?;
    for (member, root) in store.addon_groups(folder).map_err(|e| e.to_string())? {
        scan.merge_into(&member, &root);
    }
    for record in store.installed(folder).map_err(|e| e.to_string())? {
        let together: Vec<String> = scan
            .addons
            .iter()
            .filter(|a| {
                a.id != record.addon
                    && !a.folders.is_empty()
                    && a.folders.iter().all(|f| {
                        record
                            .folders
                            .iter()
                            .any(|r| r.eq_ignore_ascii_case(&f.name))
                    })
            })
            .map(|a| a.id.clone())
            .collect();
        for member in together {
            scan.merge_into(&member, &record.addon);
        }
    }
    scan.apply_ignore_choices(&store.ignore_choices(folder).map_err(|e| e.to_string())?);
    scan.apply_pins(&store.pinned_addons(folder).map_err(|e| e.to_string())?);
    Ok(scan)
}

/// Backs up the game version's `WTF` before addons change, when backups are on. Returns where
/// the backup went. A failure stops the change ("so nothing was {done}").
fn back_up_settings(
    prefs: &addonium_core::Preferences,
    backup_default: std::path::PathBuf,
    game_dir: &std::path::Path,
    folder: &str,
    done: &str,
) -> Result<Option<String>, String> {
    if !prefs.backups {
        return Ok(None);
    }
    let dest = addonium_install::backup::folder_for(&backup_root(prefs, backup_default), folder);
    addonium_install::backup::back_up_wtf(game_dir, &dest, prefs.backups_keep, now_secs())
        .map(|b| b.map(|b| b.path.display().to_string()))
        .map_err(|e| format!("Couldn't back up your addon settings, so nothing was {done}: {e}"))
}

/// Where backups go: the user's chosen folder, or the default.
fn backup_root(
    prefs: &addonium_core::Preferences,
    backup_default: std::path::PathBuf,
) -> std::path::PathBuf {
    prefs
        .backup_folder
        .clone()
        .map_or(backup_default, std::path::PathBuf::from)
}

fn now_secs() -> u64 {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let secs = (now_ms() / 1000.0) as u64;
    secs
}

/// Each game version's `WTF` backups, newest first, for Settings → Backups (#195). Game
/// versions without backups are left out. Read-only.
#[tauri::command]
async fn wtf_backups(app: AppHandle) -> Result<Vec<addonium_core::GameBackups>, String> {
    let backup_default = default_backup_folder(&app)?;
    let prefs = with_store(&app, |store, _| {
        store.preferences().map_err(|e| e.to_string())
    })
    .await?;
    blocking(move || {
        let root = backup_root(&prefs, backup_default);
        let mut out: Vec<addonium_core::GameBackups> = Vec::new();
        for game in discover_all()?.into_iter().flat_map(|i| i.game_versions) {
            if out.iter().any(|g| g.game_folder == game.folder) {
                continue;
            }
            let dest = addonium_install::backup::folder_for(&root, &game.folder);
            #[allow(clippy::cast_precision_loss)]
            let backups: Vec<addonium_core::WtfBackup> = addonium_install::backup::list(&dest)
                .into_iter()
                .filter_map(|b| {
                    Some(addonium_core::WtfBackup {
                        file: b.path.file_name()?.to_str()?.to_owned(),
                        taken_ms: b.taken_secs as f64 * 1000.0,
                        bytes: b.bytes as f64,
                    })
                })
                .collect();
            if !backups.is_empty() {
                out.push(addonium_core::GameBackups {
                    game_folder: game.folder,
                    label: game.label,
                    backups,
                });
            }
        }
        Ok(out)
    })
    .await
}

/// Restores a game version's `WTF` from one of its backups (#195), after the user confirmed and
/// was asked to quit the game. The current `WTF` is backed up first, whether or not backups are
/// on; a failure leaves it as it was. Returns where that backup went.
///
/// `file` must name a backup in the game version's backup folder (as `wtf_backups` lists it);
/// any other name is refused.
#[tauri::command]
async fn restore_wtf_backup(
    app: AppHandle,
    folder: String,
    file: String,
) -> Result<Option<String>, String> {
    let backup_default = default_backup_folder(&app)?;
    let prefs = with_store(&app, |store, _| {
        store.preferences().map_err(|e| e.to_string())
    })
    .await?;
    blocking(move || {
        let (_, game_dir) = find_game(&folder)?;
        let dest =
            addonium_install::backup::folder_for(&backup_root(&prefs, backup_default), &folder);
        let backup = addonium_install::backup::find(&dest, &file)
            .ok_or_else(|| "That backup is no longer there.".to_owned())?;
        addonium_install::restore::restore_wtf(
            &game_dir,
            &backup.path,
            &dest,
            prefs.backups_keep,
            now_secs(),
        )
        .map(|taken| taken.map(|b| b.path.display().to_string()))
        .map_err(|e| match e {
            addonium_install::InstallError::WtfIsLink
            | addonium_install::InstallError::RestoreIncomplete { .. } => {
                format!("Couldn't restore the backup: {e}.")
            }
            _ => format!("Couldn't restore the backup: {e}. Your settings weren't changed."),
        })
    })
    .await
}

/// Removes an addon (by main folder): backs up `WTF` when backups are on, moves its folders to
/// the Trash, and forgets what's stored about it. Returns where the backup went. Only because
/// the user asked and confirmed.
#[tauri::command]
async fn remove_addon(
    app: AppHandle,
    folder: String,
    addon: String,
) -> Result<Option<String>, String> {
    let cache = app.state::<Arc<Mutex<ScanCache>>>().inner().clone();
    let store = store(&app);
    let checked = checked_reviews(&app);
    let backup_default = default_backup_folder(&app)?;
    blocking(move || {
        let (game, game_dir, addons_dir, _) = game_context(&folder)?;
        let store = store
            .lock()
            .map_err(|_| "the state database is unavailable".to_owned())?;
        let scan = grouped_scan(
            &cache,
            &store,
            &folder,
            &addons_dir,
            game.version.as_deref(),
        )?;
        let folders: Vec<String> = scan
            .addons
            .iter()
            .find(|a| a.id == addon)
            .ok_or_else(|| "it's no longer in the AddOns folder".to_owned())?
            .folders
            .iter()
            .map(|f| f.name.clone())
            .collect();
        let prefs = store.preferences().map_err(|e| e.to_string())?;
        let backup = back_up_settings(&prefs, backup_default, &game_dir, &folder, "removed")?;
        addonium_install::remove::remove(
            &addons_dir,
            &folders,
            &addonium_install::remove::to_trash,
        )
        .map_err(|e| e.to_string())?;
        // Its kept previous version (#177) goes with it; the addon is already in the Trash.
        let _ = addonium_install::keep::forget(&addons_dir, &addon);
        store
            .forget_addon(&folder, &addon)
            .map_err(|e| e.to_string())?;
        if let Some(reviews) = checked
            .lock()
            .map_err(|_| "the check results are unavailable".to_owned())?
            .get_mut(&folder)
        {
            reviews.retain(|r| r.addon != addon);
        }
        Ok(backup)
    })
    .await
}

/// Checks and updates every game version that has confirmed addons, one after another (#25).
/// Each game version gets its own check (as if the user clicked its check button) and then its
/// own batch through [`update_addons`], so each takes its own `WTF` backup first. Addons left out:
/// ignored, pinned, modified locally (they need the user's go-ahead one by one), and withheld.
/// Only runs because the user asked (hard rule 8).
#[tauri::command]
async fn update_all_game_versions(
    app: AppHandle,
    on_progress: Channel<addonium_core::AllVersionsProgress>,
) -> Result<Vec<addonium_core::GameVersionUpdates>, String> {
    use addonium_core::{AllVersionsProgress, GameVersionUpdates};

    let store_handle = store(&app);
    let versions: Vec<(String, String)> = blocking(move || {
        let store = store_handle
            .lock()
            .map_err(|_| "the state database is unavailable".to_owned())?;
        let mut out: Vec<(String, String)> = Vec::new();
        for game in discover_all()?.into_iter().flat_map(|i| i.game_versions) {
            if game.addons_dir.is_none() || out.iter().any(|(f, _)| *f == game.folder) {
                continue;
            }
            let mappings = store.mappings(&game.folder).map_err(|e| e.to_string())?;
            if mappings.iter().any(|m| m.confirmed) {
                out.push((game.folder, game.label));
            }
        }
        Ok(out)
    })
    .await?;

    let mut results = Vec::new();
    for (folder, label) in versions {
        let mut result = GameVersionUpdates {
            folder: folder.clone(),
            label,
            updated: vec![],
            failed: vec![],
            unreachable: vec![],
            error: None,
        };
        // The UI may have moved on; a lost progress message only delays the text.
        let _ = on_progress.send(AllVersionsProgress::Checking {
            folder: folder.clone(),
        });
        match check_addons(app.clone(), folder.clone(), Channel::new(|_| Ok(()))).await {
            Ok(check) => {
                result.unreachable = check.failures.iter().map(|f| f.source).collect();
            }
            Err(e) => {
                result.error = Some(e);
                results.push(result);
                continue;
            }
        }
        let cache = app.state::<Arc<Mutex<ScanCache>>>().inner().clone();
        let checked = checked_reviews(&app);
        let pick_folder = folder.clone();
        let picked = with_store(&app, move |store, _| {
            let (game, _, addons_dir, _) = game_context(&pick_folder)?;
            let scan = grouped_scan(
                &cache,
                store,
                &pick_folder,
                &addons_dir,
                game.version.as_deref(),
            )?;
            let reviews = current_reviews_for(store, &checked, &pick_folder)?;
            Ok(scan
                .addons
                .iter()
                .filter(|a| !a.ignored && !a.pinned)
                .filter(|a| {
                    reviews
                        .iter()
                        .any(|r| r.addon == a.id && r.updatable_in_bulk())
                })
                .map(|a| a.id.clone())
                .collect::<Vec<_>>())
        })
        .await;
        let picked = match picked {
            Ok(picked) if picked.is_empty() => {
                results.push(result);
                continue;
            }
            Ok(picked) => picked,
            Err(e) => {
                result.error = Some(e);
                results.push(result);
                continue;
            }
        };
        let _ = on_progress.send(AllVersionsProgress::Updating {
            folder: folder.clone(),
            count: u32::try_from(picked.len()).unwrap_or(u32::MAX),
        });
        let quiet = Channel::new(|_| Ok(()));
        match update_addons(app.clone(), folder, picked, vec![], vec![], quiet).await {
            Ok(batch) => {
                result.updated = batch.updated;
                result.failed = batch.failed;
            }
            Err(e) => result.error = Some(e),
        }
        results.push(result);
    }
    Ok(results)
}

/// Records a finished update or rollback with [`record_update`], then deletes its install
/// receipt (#217). If recording fails, the receipt stays and the next start records it.
fn record_and_settle(
    store: &Store,
    checked: &mut std::collections::HashMap<String, Vec<AddonReview>>,
    (folder, addons_dir): (&str, &std::path::Path),
    done: &addonium_matching::update::Updated,
    rolled_back: bool,
) -> Result<(), String> {
    record_update(store, checked, folder, &done.record(rolled_back)).map_err(|e| {
        format!(
            "{} was installed, but recording it failed ({e}); Addonium records it at the next start",
            done.addon
        )
    })?;
    if let Some(id) = &done.installed.receipt {
        // A receipt that stays is recorded again at the next start, which changes nothing.
        let _ = addonium_install::receipt::remove(addons_dir, id);
    }
    Ok(())
}

/// Records a finished update or rollback: the installed release, the mapping under a renamed
/// main folder, and this session's review (up to date after an update; compared with the latest
/// release after a rollback).
fn record_update(
    store: &Store,
    checked: &mut std::collections::HashMap<String, Vec<AddonReview>>,
    folder: &str,
    done: &addonium_install::receipt::Receipt,
) -> Result<(), String> {
    let main = &done.main;
    let renamed = *main != done.addon;
    // A new addon from a search (#253): the user chose its source by installing it.
    if done.new {
        store
            .confirm_mapping(
                folder,
                main,
                done.source,
                &done.project_id,
                addonium_core::MatchedBy::User,
            )
            .map_err(|e| e.to_string())?;
    }
    // The replaced files were exactly a release of this project, as this session's check proved:
    // the first update can be rolled back to it (#248). Ignored when Addonium has its own record.
    let previous = checked
        .get(folder)
        .and_then(|reviews| reviews.iter().find(|r| r.addon == done.addon))
        .and_then(|r| r.exact_release.as_ref())
        .filter(|e| {
            !done.rolled_back
                && e.source == done.source
                && e.project_id == done.project_id
                && e.release_id != done.release_id
        });
    let channel = store
        .mappings(folder)
        .map_err(|e| e.to_string())?
        .into_iter()
        .find(|m| m.addon == done.addon && m.confirmed)
        .map_or(addonium_core::Channel::Stable, |m| m.channel);
    store
        .record_install(
            &addonium_core::InstalledRelease {
                game_folder: folder.to_owned(),
                addon: main.clone(),
                source: done.source,
                project_id: done.project_id.clone(),
                release_id: done.release_id.clone(),
                version: done.version.clone(),
                folders: done.folders.clone(),
                toc_version: done.toc_version.clone(),
                installed_ms: done.installed_ms,
                previous_release_id: previous.map(|e| e.release_id.clone()),
                previous_version: previous.map(|e| e.version.clone()),
            },
            renamed.then_some(done.addon.as_str()),
        )
        .map_err(|e| e.to_string())?;
    // Group members the new release doesn't ship aren't part of the addon any more (#171).
    store
        .keep_group_members(folder, main, &done.folders)
        .map_err(|e| e.to_string())?;
    if renamed
        && let Some(old) = store
            .mappings(folder)
            .map_err(|e| e.to_string())?
            .into_iter()
            .find(|m| m.addon == done.addon && m.confirmed)
    {
        store
            .confirm_mapping(folder, main, old.source, &old.project_id, old.matched_by)
            .map_err(|e| e.to_string())?;
        // The new main folder has no mapping of its own yet: keep the channel and pin.
        store
            .set_addon_channel(folder, main, old.channel)
            .map_err(|e| e.to_string())?;
        if store
            .pinned_addons(folder)
            .map_err(|e| e.to_string())?
            .contains(&done.addon)
        {
            store
                .set_addon_pinned(folder, main, true)
                .map_err(|e| e.to_string())?;
        }
        store
            .forget_mappings(folder, &done.addon)
            .map_err(|e| e.to_string())?;
    }
    if let Some(review) = checked
        .get_mut(folder)
        .and_then(|reviews| reviews.iter_mut().find(|r| r.addon == done.addon))
    {
        if done.rolled_back {
            review.mark_rolled_back(done.source, &done.project_id, &done.version, main);
        } else {
            review.mark_updated(
                (done.source, &done.project_id),
                channel,
                &done.version,
                main,
            );
        }
    }
    Ok(())
}

fn find_game(folder: &str) -> Result<(GameVersion, std::path::PathBuf), String> {
    discover_all()?
        .into_iter()
        .find_map(|install| {
            install
                .game_versions
                .into_iter()
                .find(|g| g.folder == folder)
                .map(|g| {
                    let dir = std::path::Path::new(&install.root).join(&g.folder);
                    (g, dir)
                })
        })
        .ok_or_else(|| format!("unknown game version: {folder}"))
}

/// Checks a game version's addons, skipping ignored ones, and records when it ran: matches them
/// to source projects (spec §5.6) and, for confirmed ones, compares the latest release on their
/// channel with what's installed. Only called because the user asked (hard rule 8). Each enabled source
/// is asked directly with the user's own key (hard rule 4); one failing doesn't stop the others.
#[tauri::command]
async fn check_addons(
    app: AppHandle,
    folder: String,
    on_progress: tauri::ipc::Channel<addonium_core::CheckProgress>,
) -> Result<AddonCheck, String> {
    use addonium_matching::{AddonInput, HashCache};
    use addonium_toc::{ClientFamily, interface_from_version};

    let cache = app.state::<Arc<Mutex<ScanCache>>>().inner().clone();
    let store = store(&app);
    let secrets = secrets(&app);
    let home = app.path().home_dir().map_err(|e| e.to_string())?;
    let prep_folder = folder.clone();
    let prep_store = store.clone();
    let prepared = blocking(move || {
        let (game, game_dir) = find_game(&prep_folder)?;
        let family = game
            .version
            .as_deref()
            .and_then(interface_from_version)
            .and_then(ClientFamily::for_interface)
            .ok_or_else(|| "Addonium doesn't know this game version's version yet".to_owned())?;
        let addons_dir = std::path::PathBuf::from(
            game.addons_dir
                .ok_or_else(|| "this game version has no addons folder".to_owned())?,
        );
        let (scan, order, clients, use_imports, mappings, kept) = {
            let store = prep_store
                .lock()
                .map_err(|_| "the state database is unavailable".to_owned())?;
            let scan = grouped_scan(
                &cache,
                &store,
                &prep_folder,
                &addons_dir,
                game.version.as_deref(),
            )?;
            let clients = clients_for(&store, secrets.as_ref())?;
            (
                scan,
                store.source_order().map_err(|e| e.to_string())?,
                clients,
                store.use_imports().map_err(|e| e.to_string())? == Some(true),
                (
                    store.mappings(&prep_folder).map_err(|e| e.to_string())?,
                    store.installed(&prep_folder).map_err(|e| e.to_string())?,
                ),
                // Unreadable kept hashes only cost hashing again.
                store.folder_hashes(&prep_folder).unwrap_or_default(),
            )
        };
        // Every folder still there keeps its hashes, ignored addons' too.
        let present: Vec<String> = scan
            .addons
            .iter()
            .flat_map(|a| a.folders.iter().map(|f| f.name.clone()))
            .collect();
        let wanted: Vec<_> = scan.addons.into_iter().filter(|a| !a.ignored).collect();
        let (imported, import_failures) = if use_imports {
            let (records, failures) = addonium_matching::import::records_for(&home, &game_dir);
            let failures: Vec<_> = failures
                .iter()
                .map(|(manager, e)| addonium_matching::import::explain(*manager, e))
                .collect();
            (records, failures)
        } else {
            (Vec::new(), Vec::new())
        };
        let hashes = HashCache::new(kept);
        let addons = addonium_matching::prepare_check(
            &addons_dir,
            &wanted,
            &mappings.0,
            &mappings.1,
            &hashes,
            &addonium_matching::folder_hashes,
        );
        Ok((
            addons,
            family,
            order,
            clients,
            imported,
            import_failures,
            mappings,
            hashes,
            addons_dir,
            wanted,
            present,
        ))
    })
    .await?;
    let (
        addons,
        family,
        order,
        clients,
        imported,
        import_failures,
        mappings,
        hashes,
        addons_dir,
        wanted,
        present,
    ) = prepared;

    // Driven from a blocking thread: the pipeline's future isn't `Send` as far as rustc can
    // prove (closures over borrowed IDs in `buffer_unordered`, rust-lang/rust#102211), so it
    // can't be awaited inside a Tauri command directly.
    let check_folder = folder.clone();
    let run = blocking(move || {
        let hash_addon = |addon: &str| {
            wanted.iter().find(|a| a.id == addon).map(|a| {
                AddonInput::with_cache(&addons_dir, a, &hashes, &addonium_matching::folder_hashes)
            })
        };
        let run = tauri::async_runtime::block_on(addonium_matching::check(
            &clients,
            addonium_matching::CheckScope {
                game_folder: &check_folder,
                family,
                addons: &addons,
                imported: &imported,
                order: &order,
                mappings: &mappings.0,
                installed: &mappings.1,
                hash_addon: &hash_addon,
            },
            // The UI may have moved on; a lost progress message only delays a row.
            &|progress| {
                let _ = on_progress.send(progress);
            },
        ));
        Ok((run, hashes.fresh()))
    })
    .await?;
    let (run, fresh_hashes) = run;

    let checked = checked_reviews(&app);
    blocking(move || {
        let store = store
            .lock()
            .map_err(|_| "the state database is unavailable".to_owned())?;
        // A failure here only costs hashing again next time.
        let _ = store.save_folder_hashes(&folder, &fresh_hashes, &present);
        let mut reviews = run.reviews;
        // Addons found to ship in one download merge from now on (#159).
        for group in &run.groups {
            store
                .remember_group(&folder, &group.root, &group.members)
                .map_err(|e| e.to_string())?;
            reviews.retain(|r| !group.members.contains(&r.addon));
        }
        let checked_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0.0, |d| d.as_secs_f64() * 1000.0);
        store
            .set_addons_last_checked(&folder, checked_ms)
            .map_err(|e| e.to_string())?;
        checked
            .lock()
            .map_err(|_| "the check results are unavailable".to_owned())?
            .insert(folder, reviews.clone());
        Ok(AddonCheck {
            reviews,
            failures: run
                .failures
                .into_iter()
                .map(|(source, e)| SourceFailure {
                    source,
                    message: e.to_string(),
                })
                .collect(),
            import_failures,
            checked_ms,
            regrouped: !run.groups.is_empty(),
        })
    })
    .await
}

/// The reviews to show for a game version: this session's last check, if any, and every
/// confirmed mapping. Reads the state database only; never calls a source.
#[tauri::command]
async fn addon_reviews(app: AppHandle, folder: String) -> Result<Vec<AddonReview>, String> {
    let checked = checked_reviews(&app);
    with_store(&app, move |store, _| {
        current_reviews_for(store, &checked, &folder)
    })
    .await
}

fn current_reviews_for(
    store: &Store,
    checked: &CheckedReviews,
    folder: &str,
) -> Result<Vec<AddonReview>, String> {
    let mappings = store.mappings(folder).map_err(|e| e.to_string())?;
    // The source settings now: a source turned off since the check is no longer preselected
    // (#219). Read from the settings only, never the Keychain.
    let order = store.source_order().map_err(|e| e.to_string())?;
    let usable = setup::usable_sources(store).map_err(|e| e.to_string())?;
    let checked = checked
        .lock()
        .map_err(|_| "the check results are unavailable".to_owned())?;
    Ok(addonium_matching::current_reviews(
        checked.get(folder).map(Vec::as_slice),
        &mappings,
        addonium_matching::SourceChoice {
            order: &order,
            usable: &usable,
        },
    ))
}

/// Confirms where an addon comes from: one of the projects this session's check proposed for it
/// (validated IPC input). Returns the game version's updated reviews.
#[tauri::command]
async fn confirm_addon_source(
    app: AppHandle,
    folder: String,
    addon: String,
    source: Source,
    project_id: String,
) -> Result<Vec<AddonReview>, String> {
    let checked = checked_reviews(&app);
    with_store(&app, move |store, _| {
        let matched_by = checked
            .lock()
            .map_err(|_| "the check results are unavailable".to_owned())?
            .get(&folder)
            .and_then(|reviews| reviews.iter().find(|r| r.addon == addon))
            .and_then(|r| r.proposal(source, &project_id))
            .map(|p| p.matched_by)
            .ok_or_else(|| "check this game version's addons again first".to_owned())?;
        store
            .confirm_mapping(&folder, &addon, source, &project_id, matched_by)
            .map_err(|e| e.to_string())?;
        current_reviews_for(store, &checked, &folder)
    })
    .await
}

/// Searches the enabled sources that can search for addons to install in a game version (#253),
/// merging results that name the same addon. Results Addonium knows are installed say which
/// addon they are. Only the user's enabled sources are asked, with their own keys (hard rules 4
/// and 8); what they return is kept for this session only (ADR-0010).
#[tauri::command]
async fn search_addons(
    app: AppHandle,
    folder: String,
    text: String,
) -> Result<addonium_core::SearchResults, String> {
    let text = text.trim().to_owned();
    if text.is_empty() {
        return Err("type the name of an addon to search for".to_owned());
    }
    if text.chars().count() > MAX_SEARCH_CHARS {
        return Err(format!("search for at most {MAX_SEARCH_CHARS} characters"));
    }
    let finder = Finder::new(&app);
    blocking(move || {
        let (_, _, _, family) = game_context(&folder)?;
        let (clients, order, mappings) = finder.sources(&folder)?;
        let (lists, failures) = tauri::async_runtime::block_on(addonium_matching::find::search(
            &clients, &text, family,
        ));
        finder.remember(&folder, &lists)?;
        let found = addonium_matching::find::merge(lists, &order);
        finder.results(&folder, found, failures, &mappings)
    })
    .await
}

/// The addon a pasted project page link names (#208), as a search result Install accepts. Only
/// https links to the sources' own hosts are read, and only the link's source is asked, if it's
/// turned on. When CurseForge withholds it (hard rule 6), the other sources are searched for it
/// by name.
#[tauri::command]
async fn find_link(
    app: AppHandle,
    folder: String,
    link: String,
) -> Result<addonium_core::SearchResults, String> {
    use addonium_matching::find::LinkLookupError;

    let parsed = addonium_sources::link::parse(&link).map_err(|e| e.to_string())?;
    let finder = Finder::new(&app);
    blocking(move || {
        let (_, _, _, family) = game_context(&folder)?;
        let (clients, order, mappings) = finder.sources(&folder)?;
        let name = addonium_sources::setup::display_name(parsed.source);
        let (lists, failures) = tauri::async_runtime::block_on(
            addonium_matching::find::from_link(&clients, &parsed, family),
        )
        .map_err(|e| match e {
            LinkLookupError::SourceOff(_) => {
                format!("{name} is turned off. Turn it on in Settings → Sources to install from its links")
            }
            LinkLookupError::Source(addonium_sources::SourceError::NotFound) => {
                format!("{name} has no addon at that link")
            }
            LinkLookupError::Source(e) => format!("couldn't reach {name}: {e}"),
        })?;
        let linked_id = lists
            .first()
            .and_then(|(_, l)| l.first())
            .map(|p| p.id.clone())
            .ok_or_else(|| format!("{name} has no addon at that link"))?;
        finder.remember(&folder, &lists)?;
        let found = addonium_matching::find::linked(lists, &order, parsed.source, &linked_id);
        finder.results(&folder, found.into_iter().collect(), failures, &mappings)
    })
    .await
}

/// What searching and pasted links share: the user's sources, and this session's record of the
/// projects they returned.
#[derive(Clone)]
struct Finder {
    store: SharedStore,
    secrets: SharedSecrets,
    checked: CheckedReviews,
    found: FoundProjects,
}

impl Finder {
    fn new(app: &AppHandle) -> Self {
        Self {
            store: store(app),
            secrets: secrets(app),
            checked: checked_reviews(app),
            found: app.state::<FoundProjects>().inner().clone(),
        }
    }

    /// The enabled sources' clients, the user's source order, and the game version's mappings.
    fn sources(
        &self,
        folder: &str,
    ) -> Result<
        (
            addonium_matching::Clients,
            Vec<Source>,
            Vec<addonium_core::Mapping>,
        ),
        String,
    > {
        let store = self
            .store
            .lock()
            .map_err(|_| "the state database is unavailable".to_owned())?;
        Ok((
            clients_for(&store, self.secrets.as_ref())?,
            store.source_order().map_err(|e| e.to_string())?,
            store.mappings(folder).map_err(|e| e.to_string())?,
        ))
    }

    /// Records the projects found, so Install and logos accept them this session.
    fn remember(
        &self,
        folder: &str,
        lists: &[(Source, Vec<addonium_sources::Project>)],
    ) -> Result<(), String> {
        let mut found = self
            .found
            .lock()
            .map_err(|_| "the search results are unavailable".to_owned())?;
        let known = found.entry(folder.to_owned()).or_default();
        for project in lists.iter().flat_map(|(_, l)| l) {
            known.insert(
                (project.source, project.id.clone()),
                FoundProject {
                    name: project.name.clone(),
                    logo_url: project.listing.logo_url.clone(),
                    withheld: project.distribution == addonium_sources::Distribution::Withheld,
                },
            );
        }
        Ok(())
    }

    /// The results, each marked with the installed addon it is when a mapping or this session's
    /// check names one of its projects.
    fn results(
        &self,
        folder: &str,
        mut found: Vec<addonium_core::FoundAddon>,
        failures: Vec<(Source, addonium_sources::SourceError)>,
        mappings: &[addonium_core::Mapping],
    ) -> Result<addonium_core::SearchResults, String> {
        let reviews = self
            .checked
            .lock()
            .map_err(|_| "the check results are unavailable".to_owned())?
            .get(folder)
            .cloned()
            .unwrap_or_default();
        for addon in &mut found {
            addon.installed = addon.offers.iter().find_map(|o| {
                mappings
                    .iter()
                    .find(|m| m.source == o.source && m.project_id == o.project_id)
                    .map(|m| m.addon.clone())
                    .or_else(|| {
                        reviews
                            .iter()
                            .find(|r| r.proposal(o.source, &o.project_id).is_some())
                            .map(|r| r.addon.clone())
                    })
            });
        }
        Ok(addonium_core::SearchResults {
            found,
            failures: failures
                .into_iter()
                .map(|(source, e)| addonium_core::SearchFailure {
                    source,
                    message: e.to_string(),
                })
                .collect(),
        })
    }
}

/// A found project's logo as a `data:` URL, if its source has one that can be shown: only for
/// projects this session's searches found, fetched once per session (#253).
#[tauri::command]
async fn addon_logo(
    app: AppHandle,
    folder: String,
    source: Source,
    project_id: String,
) -> Result<Option<String>, String> {
    let found_projects = app.state::<FoundProjects>().inner().clone();
    let logos = app.state::<Logos>().inner().clone();
    blocking(move || {
        let url = found_projects
            .lock()
            .map_err(|_| "the search results are unavailable".to_owned())?
            .get(&folder)
            .and_then(|known| known.get(&(source, project_id)))
            .and_then(|p| p.logo_url.clone());
        let Some(url) = url else {
            return Ok(None);
        };
        if let Some(cached) = logos
            .lock()
            .map_err(|_| "the logos are unavailable".to_owned())?
            .get(&url)
        {
            return Ok(cached.clone());
        }
        let downloader =
            addonium_sources::download::Downloader::new().map_err(|e| e.to_string())?;
        // A logo that can't be shown is no error: the result shows without it.
        let logo =
            tauri::async_runtime::block_on(addonium_sources::logo::fetch(&downloader, &url)).ok();
        logos
            .lock()
            .map_err(|_| "the logos are unavailable".to_owned())?
            .insert(url, logo.clone());
        Ok(logo)
    })
    .await
}

/// Installs an addon a search found (#253): the project's newest stable release, downloaded,
/// verified and installed into empty folders like an update (ADR-0013). It's recorded with its
/// source confirmed. Only projects this session's searches found are accepted. A withheld
/// release is never worked around (hard rule 6), and folders already in `AddOns` stop it.
#[tauri::command]
async fn install_addon(
    app: AppHandle,
    folder: String,
    source: Source,
    project_id: String,
    on_progress: Channel<addonium_core::UpdateProgress>,
) -> Result<addonium_core::InstalledNew, String> {
    let found_projects = app.state::<FoundProjects>().inner().clone();
    let cache = app.state::<Arc<Mutex<ScanCache>>>().inner().clone();
    let store = store(&app);
    let secrets = secrets(&app);
    let checked = checked_reviews(&app);
    blocking(move || {
        let project = found_projects
            .lock()
            .map_err(|_| "the search results are unavailable".to_owned())?
            .get(&folder)
            .and_then(|known| known.get(&(source, project_id.clone())))
            .cloned()
            .ok_or_else(|| "search for it again first".to_owned())?;
        if project.withheld {
            return Err(format!(
                "its author doesn't allow other apps to download it from {}",
                addonium_sources::setup::display_name(source)
            ));
        }
        let (game, _, addons_dir, family) = game_context(&folder)?;
        let clients = {
            let store = store
                .lock()
                .map_err(|_| "the state database is unavailable".to_owned())?;
            clients_for(&store, secrets.as_ref())?
        };
        let mapping = addonium_core::Mapping {
            game_folder: folder.clone(),
            addon: project.name.clone(),
            source,
            project_id,
            channel: addonium_core::Channel::Stable,
            matched_by: addonium_core::MatchedBy::User,
            confirmed: true,
        };
        let downloader =
            addonium_sources::download::Downloader::new().map_err(|e| e.to_string())?;
        let done = tauri::async_runtime::block_on(addonium_matching::update::install_new(
            &clients,
            &downloader,
            &addons_dir,
            family,
            &mapping,
            // The UI may have moved on; a lost progress message only delays the result's state.
            &|progress| {
                let _ = on_progress.send(progress);
            },
        ))
        .map_err(|failed| failed.message)?;
        let store = store
            .lock()
            .map_err(|_| "the state database is unavailable".to_owned())?;
        {
            let mut checked = checked
                .lock()
                .map_err(|_| "the check results are unavailable".to_owned())?;
            record_and_settle(&store, &mut checked, (&folder, &addons_dir), &done, false)?;
        }
        let scan = grouped_scan(
            &cache,
            &store,
            &folder,
            &addons_dir,
            game.version.as_deref(),
        )?;
        let missing_dependencies = scan
            .addons
            .iter()
            .find(|a| a.id == done.installed.main)
            .map(|a| a.missing_dependencies.clone())
            .unwrap_or_default();
        Ok(addonium_core::InstalledNew {
            addon: done.installed.main.clone(),
            version: done.version,
            missing_dependencies,
        })
    })
    .await
}

/// Confirms the preselected source of every addon matched at High or Certain and not yet
/// confirmed. Medium matches and contested addons (#218) are left for the user to look at one by
/// one; only usable sources are ever preselected (#219).
#[tauri::command]
async fn confirm_all_addon_sources(
    app: AppHandle,
    folder: String,
) -> Result<Vec<AddonReview>, String> {
    let checked = checked_reviews(&app);
    with_store(&app, move |store, _| {
        let picks: Vec<(String, addonium_core::Proposal)> =
            current_reviews_for(store, &checked, &folder)?
                .into_iter()
                .filter(AddonReview::confirmable_in_bulk)
                .filter_map(|r| r.preselected_proposal().cloned().map(|p| (r.addon, p)))
                .collect();
        for (addon, p) in picks {
            store
                .confirm_mapping(&folder, &addon, p.source, &p.project_id, p.matched_by)
                .map_err(|e| e.to_string())?;
        }
        current_reviews_for(store, &checked, &folder)
    })
    .await
}

/// Forgets where an addon comes from: its mappings are removed, and it's no longer managed.
#[tauri::command]
async fn forget_addon_source(
    app: AppHandle,
    folder: String,
    addon: String,
) -> Result<Vec<AddonReview>, String> {
    let checked = checked_reviews(&app);
    with_store(&app, move |store, _| {
        store
            .forget_mappings(&folder, &addon)
            .map_err(|e| e.to_string())?;
        current_reviews_for(store, &checked, &folder)
    })
    .await
}

/// Opens a source page in the default browser; a user click triggers it. Only two kinds of URL
/// are accepted (validated IPC input): the exact formats the scan generates from TOC IDs (Wago,
/// WoWInterface), and an `https` project page exactly as a source returned it in this session's
/// check (CurseForge, whose page addresses aren't derivable from an ID).
#[tauri::command]
fn open_source_link(app: AppHandle, url: String) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    let from_check = || {
        url.starts_with("https://")
            && checked_reviews(&app).lock().is_ok_and(|checked| {
                checked
                    .values()
                    .flatten()
                    .flat_map(|r| &r.proposals)
                    .any(|p| p.url.as_deref() == Some(url.as_str()))
            })
    };
    if !addonium_toc::is_source_url(&url) && !from_check() {
        return Err("not a source page link".to_owned());
    }
    app.opener()
        .open_url(url, None::<&str>)
        .map_err(|e| e.to_string())
}

/// The game's icon from its installed app bundle, as a `data:` URL (allowed by the CSP), or
/// `None`. Only accepts a folder name that discovery currently finds (validated IPC input).
#[tauri::command]
async fn game_icon(folder: String) -> Result<Option<String>, String> {
    blocking(move || {
        let app_bundle = discover_all()?
            .into_iter()
            .flat_map(|i| i.game_versions)
            .find(|g| g.folder == folder)
            .ok_or_else(|| format!("unknown game version: {folder}"))?
            .app_bundle;
        Ok(app_bundle
            .and_then(|path| addonium_launcher::app_icon_png(std::path::Path::new(&path), 256))
            .map(|png| {
                format!(
                    "data:image/png;base64,{}",
                    base64::engine::general_purpose::STANDARD.encode(png)
                )
            }))
    })
    .await
}

/// Checks `https://addonium.app/updates/latest.json` (ADR-0008) for a newer version, and records
/// when a check succeeded.
///
/// Only called because the user asked, or because they switched automatic checks on (hard
/// rule 8, spec §9). A missing manifest (no release yet, HTTP 404) means "no update", not an
/// error; network failures are reported as errors.
#[tauri::command]
async fn check_for_update(app: AppHandle) -> Result<Option<UpdateInfo>, String> {
    let updater = app.updater().map_err(|e| e.to_string())?;
    let found = match updater.check().await {
        Ok(Some(update)) => Some(UpdateInfo {
            version: update.version.clone(),
            notes: update.body.clone(),
            date: update.date.map(|d| d.to_string()),
        }),
        Ok(None) | Err(UpdaterError::ReleaseNotFound) => None,
        Err(e) => return Err(e.to_string()),
    };
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64() * 1000.0);
    with_store(&app, move |store, _| {
        store
            .set_last_update_check(now_ms)
            .map_err(|e| e.to_string())
    })
    .await?;
    Ok(found)
}

/// When a game version's addons were last checked for updates (ms since the epoch), if ever.
#[tauri::command]
async fn addons_last_checked(app: AppHandle, folder: String) -> Result<Option<f64>, String> {
    with_store(&app, move |store, _| {
        store
            .addons_last_checked(&folder)
            .map_err(|e| e.to_string())
    })
    .await
}

/// When the last successful app update check happened (milliseconds since the epoch), if ever.
#[tauri::command]
async fn last_update_check(app: AppHandle) -> Result<Option<f64>, String> {
    with_store(&app, |store, _| {
        store.last_update_check().map_err(|e| e.to_string())
    })
    .await
}

/// Downloads, verifies (against the bundled public key) and installs the update, then restarts.
/// Download progress is reported as a percentage on `progress`, so the UI can show it without
/// blocking anything.
///
/// Only runs after the user clicks Install (spec §9: installing is never automatic).
#[tauri::command]
async fn install_update(app: AppHandle, progress: Channel<u8>) -> Result<(), String> {
    let updater = app.updater().map_err(|e| e.to_string())?;
    let update = updater
        .check()
        .await
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "No update is available any more.".to_string())?;
    let finished = progress.clone();
    let mut downloaded: u64 = 0;
    let mut last_sent: Option<u8> = None;
    update
        .download_and_install(
            move |chunk, total| {
                downloaded = downloaded.saturating_add(chunk as u64);
                if let Some(total) = total.filter(|t| *t > 0) {
                    let percent = u8::try_from((downloaded.saturating_mul(100) / total).min(100))
                        .unwrap_or(100);
                    // Only send when the whole percentage changes.
                    if last_sent != Some(percent) {
                        last_sent = Some(percent);
                        let _ = progress.send(percent);
                    }
                }
            },
            move || {
                let _ = finished.send(100);
            },
        )
        .await
        .map_err(|e| e.to_string())?;
    app.restart()
}

/// Builds and runs the Tauri application.
///
/// # Panics
///
/// Panics if the Tauri runtime fails to start; there is nothing useful to recover to.
pub fn run() {
    let builder = tauri::Builder::default();
    // Addonium's own menu bar replaces Tauri's default on macOS; other platforms have none yet.
    #[cfg(target_os = "macos")]
    let builder = builder.menu(menu::build);
    builder
        .on_menu_event(|app, event| menu::on_event(app, &event))
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_opener::init())
        // Only the backend opens dialogs (the sync folder picker); the UI has no dialog permission.
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            if let Err(message) = start(app) {
                startup_failed(&message);
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            app_info,
            discover_installs,
            launcher_games,
            set_launcher_order,
            game_icon,
            addon_scan,
            open_source_link,
            check_for_update,
            last_update_check,
            addons_last_checked,
            set_addon_ignored,
            set_addon_pinned,
            set_addon_channel,
            update_all_game_versions,
            check_addons,
            update_addons,
            rollback_targets,
            roll_back_addon,
            remove_addon,
            addon_reviews,
            confirm_addon_source,
            search_addons,
            find_link,
            addon_logo,
            install_addon,
            confirm_all_addon_sources,
            forget_addon_source,
            install_update,
            source_setup,
            reconcile_sources,
            choose_install_folder,
            extra_installs,
            add_install,
            remove_install,
            known_managers,
            import_summary,
            import_instawow_keys,
            use_imports,
            set_use_imports,
            save_source_key,
            remove_source_key,
            set_source_enabled,
            set_source_order,
            set_source_keep_previous,
            kept_previous_bytes,
            onboarding_state,
            set_onboarding_step,
            set_onboarding_completed,
            preferences,
            set_preferences,
            choose_sync_folder,
            choose_backup_folder,
            backup_location,
            reveal_backup_folder,
            wtf_backups,
            restore_wtf_backup,
            remove_sync_file,
            sync_file_exists,
            open_help
        ])
        .run(tauri::generate_context!())
        .expect("failed to start the Addonium application");
}
