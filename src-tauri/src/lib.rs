//! Tauri command layer for Addonium.
//!
//! Commands stay thin: validate input, call a crate, map errors. All logic lives in the
//! `crates/*` workspace members, where it is unit-tested. The updater commands are glue
//! around `tauri-plugin-updater` and live here because they need the Tauri app handle.

use std::sync::{Arc, Mutex};

use addonium_core::{AddonScan, AppInfo, GameVersion, Store, UpdateInfo, WowInstall};
use addonium_toc::ScanCache;
use base64::Engine as _;
use tauri::{AppHandle, Manager};
use tauri_plugin_updater::{Error as UpdaterError, UpdaterExt};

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

/// Settings key for the user's launcher order: a list of game-version folder names.
const LAUNCHER_ORDER: &str = "launcher.order";

fn store(app: &AppHandle) -> SharedStore {
    app.state::<SharedStore>().inner().clone()
}

/// Discovers installs in the default locations (read-only); missing locations are skipped.
fn discover_all() -> Result<Vec<WowInstall>, String> {
    let mut found = Vec::new();
    for root in addonium_launcher::default_locator().candidate_roots() {
        if root.exists() {
            found.push(addonium_launcher::discover(&root).map_err(|e| e.to_string())?);
        }
    }
    Ok(found)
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
    blocking(move || {
        let game = discover_all()?
            .into_iter()
            .flat_map(|i| i.game_versions)
            .find(|g| g.folder == folder)
            .ok_or_else(|| format!("unknown game version: {folder}"))?;
        let Some(addons_dir) = game.addons_dir else {
            return Ok(AddonScan::default());
        };
        cache
            .lock()
            .map_err(|_| "the addon cache is unavailable".to_owned())?
            .scan(std::path::Path::new(&addons_dir), game.version.as_deref())
            .map_err(|e| e.to_string())
    })
    .await
}

/// Opens a source page (Wago, WoWInterface) in the default browser. Only URLs in the exact
/// formats the scan generates are accepted (validated IPC input); a user click triggers it.
#[tauri::command]
fn open_source_link(app: AppHandle, url: String) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    if !addonium_toc::is_source_url(&url) {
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

/// Checks `https://addonium.app/updates/latest.json` (ADR-0008) for a newer version.
///
/// Only ever called because the user asked (hard rule 8). A missing manifest (no release yet,
/// HTTP 404) means "no update", not an error; network failures are reported as errors.
#[tauri::command]
async fn check_for_update(app: AppHandle) -> Result<Option<UpdateInfo>, String> {
    let updater = app.updater().map_err(|e| e.to_string())?;
    match updater.check().await {
        Ok(Some(update)) => Ok(Some(UpdateInfo {
            version: update.version.clone(),
            notes: update.body.clone(),
            date: update.date.map(|d| d.to_string()),
        })),
        Ok(None) | Err(UpdaterError::ReleaseNotFound) => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}

/// Downloads, verifies (against the bundled public key) and installs the update, then restarts.
///
/// Only runs after the user clicks Install (spec §9: installing is never automatic).
#[tauri::command]
async fn install_update(app: AppHandle) -> Result<(), String> {
    let updater = app.updater().map_err(|e| e.to_string())?;
    let update = updater
        .check()
        .await
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "No update is available any more.".to_string())?;
    update
        .download_and_install(|_, _| {}, || {})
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
    tauri::Builder::default()
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            // The state database (ADR-0009), opened once and shared with commands, which use it
            // off the async runtime threads.
            let path = app.path().app_data_dir()?.join("state.db");
            let store = Store::open(&path)?;
            app.manage(Arc::new(Mutex::new(store)));
            app.manage(Arc::new(Mutex::new(ScanCache::default())));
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
            install_update
        ])
        .run(tauri::generate_context!())
        .expect("failed to start the Addonium application");
}
