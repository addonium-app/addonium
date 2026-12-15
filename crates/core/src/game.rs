//! World of Warcraft installs and the game versions inside them.

use serde::Serialize;

/// How a game-version folder relates to what Battle.net currently has installed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub enum InstallState {
    /// Listed as active in `.build.info` and the game app is present.
    Installed,
    /// The game app or `.flavor.info` is present, but Battle.net doesn't list it as active.
    Inactive,
    /// Only leftovers (for example `Interface/AddOns`) remain; the game itself is gone.
    Leftover,
}

/// One game version (retail, classic era, a PTR, …) inside a WoW install folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct GameVersion {
    /// Folder name inside the install, for example `_classic_era_`.
    pub folder: String,
    /// Blizzard product code, for example `wow_classic_era`.
    pub product: Option<String>,
    /// True when `product` was inferred from the folder name because `.flavor.info` was missing.
    pub product_inferred: bool,
    /// Human-readable name, for example "Classic Era".
    pub label: String,
    /// Full game version from `.build.info` (for example `1.15.9.71313`), when Battle.net lists it.
    pub version: Option<String>,
    pub state: InstallState,
    /// Absolute path of `Interface/AddOns`, when it exists.
    pub addons_dir: Option<String>,
    /// Number of addon folders in `Interface/AddOns`.
    pub addon_folders: u32,
}

/// A World of Warcraft install folder and the game versions found in it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct WowInstall {
    /// Absolute path of the install, for example `/Applications/World of Warcraft`.
    pub root: String,
    pub game_versions: Vec<GameVersion>,
}
