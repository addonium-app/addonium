//! The `WTF` backups shown in Settings, to restore one (#195). The backups themselves are made,
//! listed and restored by `addonium-install`.

use serde::Serialize;

/// One game version's backups, newest first.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct GameBackups {
    /// The game version's folder, for example `_retail_`.
    pub game_folder: String,
    /// Its name, for example "Retail".
    pub label: String,
    pub backups: Vec<WtfBackup>,
}

/// One backup of a game version's `WTF` folder.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct WtfBackup {
    /// The file's name, for example `WTF-2026-12-20T15-58-44Z.zip`: what restoring it asks for.
    pub file: String,
    /// When it was taken, in milliseconds since the Unix epoch.
    pub taken_ms: f64,
    /// Its size in bytes.
    pub bytes: f64,
}
