//! The native menu bar (#56).
//!
//! On macOS Addonium replaces Tauri's default menu with its own, so the app menu can carry
//! **Settings…** (⌘,) right after About, where macOS apps put it. The rest follows Tauri's
//! default macOS menu, so Edit shortcuts (copy, paste, select all) keep working in text fields.
//! It adds Show All, which the default lacks, and drops the default's File menu, whose only item
//! (Close Window, ⌘W) is also in Window.
//!
//! Choosing Settings… sends [`OPEN_SETTINGS_EVENT`] to the main window; the UI listens for it
//! and shows the Settings pane. Emitting from Rust needs no permission; listening needs
//! `core:event:allow-listen` and `core:event:allow-unlisten` (`capabilities/default.json`).
//!
//! Windows and Linux get no menu bar, as before: Tauri installs no default menu there, and a menu
//! bar inside the window would clash with the unified title bar. Settings stays in the sidebar on
//! every platform. The port decides on a menu (and a Ctrl+, shortcut) for those platforms.

use tauri::{AppHandle, Emitter, menu::MenuEvent};

/// Menu item id of Addonium → Settings….
pub const SETTINGS_ID: &str = "settings";

/// Event the main window receives when the user chooses Settings… (no payload).
pub const OPEN_SETTINGS_EVENT: &str = "open-settings";

/// Builds the menu bar: the app menu with Settings…, then Edit, View, Window and Help.
#[cfg(target_os = "macos")]
pub fn build(app: &AppHandle) -> tauri::Result<tauri::menu::Menu<tauri::Wry>> {
    use tauri::menu::{
        AboutMetadata, HELP_SUBMENU_ID, MenuBuilder, MenuItemBuilder, SubmenuBuilder,
        WINDOW_SUBMENU_ID,
    };

    let info = app.package_info();
    let config = app.config();
    let about = AboutMetadata {
        name: Some(info.name.clone()),
        version: Some(info.version.to_string()),
        copyright: config.bundle.copyright.clone(),
        authors: config.bundle.publisher.clone().map(|p| vec![p]),
        ..Default::default()
    };
    let settings = MenuItemBuilder::with_id(SETTINGS_ID, "Settings…")
        .accelerator("CmdOrCtrl+,")
        .build(app)?;

    let app_menu = SubmenuBuilder::new(app, &info.name)
        .about(Some(about))
        .separator()
        .item(&settings)
        .separator()
        .services()
        .separator()
        .hide()
        .hide_others()
        .show_all()
        .separator()
        .quit()
        .build()?;
    let edit = SubmenuBuilder::new(app, "Edit")
        .undo()
        .redo()
        .separator()
        .cut()
        .copy()
        .paste()
        .select_all()
        .build()?;
    let view = SubmenuBuilder::new(app, "View").fullscreen().build()?;
    // The well-known ids let macOS list open windows in Window and add the search field to Help.
    let window = SubmenuBuilder::with_id(app, WINDOW_SUBMENU_ID, "Window")
        .minimize()
        .maximize()
        .separator()
        .close_window()
        .build()?;
    let help = SubmenuBuilder::with_id(app, HELP_SUBMENU_ID, "Help").build()?;

    MenuBuilder::new(app)
        .items(&[&app_menu, &edit, &view, &window, &help])
        .build()
}

/// Handles a click on one of Addonium's own menu items. The predefined ones (Copy, Quit, …) are
/// handled by the system and never get here.
pub fn on_event(app: &AppHandle, event: &MenuEvent) {
    if event.id() == SETTINGS_ID {
        // Only the main window has a Settings pane. If it is gone there is nothing to open.
        let _ = app.emit_to("main", OPEN_SETTINGS_EVENT, ());
    }
}

#[cfg(test)]
mod tests {
    use super::OPEN_SETTINGS_EVENT;

    /// The UI must listen for the event name the menu emits, with the permission to do so.
    #[test]
    fn ui_listens_for_the_menu_event() {
        let api = include_str!("../../ui/src/lib/api.ts");
        assert!(api.contains(&format!("listen('{OPEN_SETTINGS_EVENT}'")));
        let capabilities = include_str!("../capabilities/default.json");
        assert!(capabilities.contains("\"core:event:allow-listen\""));
    }
}
