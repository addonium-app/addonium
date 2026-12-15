//! Tauri command layer for Addonium.
//!
//! Commands stay thin: validate input, call a crate, map errors. All logic lives in the
//! `crates/*` workspace members, where it is unit-tested. The updater commands are glue
//! around `tauri-plugin-updater` and live here because they need the Tauri app handle.

use std::sync::{Arc, Mutex};

use addonium_core::{AppInfo, Store, UpdateInfo, WowInstall};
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
    tauri::async_runtime::spawn_blocking(|| {
        let mut found = Vec::new();
        for root in addonium_launcher::default_locator().candidate_roots() {
            if root.exists() {
                found.push(addonium_launcher::discover(&root).map_err(|e| e.to_string())?);
            }
        }
        Ok(found)
    })
    .await
    .map_err(|e| e.to_string())?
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
        .setup(|app| {
            // The state database (ADR-0009), opened once and shared with commands, which use it
            // off the async runtime threads.
            let path = app.path().app_data_dir()?.join("state.db");
            let store = Store::open(&path)?;
            app.manage(Arc::new(Mutex::new(store)));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            app_info,
            discover_installs,
            check_for_update,
            install_update
        ])
        .run(tauri::generate_context!())
        .expect("failed to start the Addonium application");
}
