//! Tauri command layer for Addonium.
//!
//! Commands stay thin: validate input, call a crate, map errors. All logic lives in the
//! `crates/*` workspace members, where it is unit-tested.

use addonium_core::AppInfo;

/// Returns the application name and version.
#[tauri::command]
fn app_info() -> AppInfo {
    addonium_core::app_info()
}

/// Builds and runs the Tauri application.
///
/// # Panics
///
/// Panics if the Tauri runtime fails to start; there is nothing useful to recover to.
pub fn run() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![app_info])
        .run(tauri::generate_context!())
        .expect("failed to start the Addonium application");
}
