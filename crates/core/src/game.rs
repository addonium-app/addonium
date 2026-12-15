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
    /// Game version: from `.build.info` with the build number (for example `1.15.9.71313`) when
    /// Battle.net lists it, else the app bundle's short version (for example `1.60.1`).
    pub version: Option<String>,
    pub state: InstallState,
    /// Absolute path of `Interface/AddOns`, when it exists.
    pub addons_dir: Option<String>,
    /// Number of addon folders in `Interface/AddOns`.
    pub addon_folders: u32,
    /// Absolute path of the game's `.app` bundle, when present.
    pub app_bundle: Option<String>,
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

/// The game versions to show in the launcher, in the user's order.
///
/// Leftover versions (no game installed) are left out. Versions named in `order` (by folder) come
/// first, in that order; the rest follow in discovery order, so new game versions still appear.
#[must_use]
pub fn launcher_games(installs: &[WowInstall], order: &[String]) -> Vec<GameVersion> {
    let mut games: Vec<(usize, GameVersion)> = installs
        .iter()
        .flat_map(|i| i.game_versions.iter())
        .filter(|g| g.state != InstallState::Leftover)
        .cloned()
        .enumerate()
        .collect();
    games.sort_by_key(|(discovered, g)| {
        order
            .iter()
            .position(|f| *f == g.folder)
            .map_or((1, *discovered), |pos| (0, pos))
    });
    games.into_iter().map(|(_, g)| g).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game(folder: &str, state: InstallState) -> GameVersion {
        GameVersion {
            folder: folder.to_owned(),
            product: None,
            product_inferred: false,
            label: folder.to_owned(),
            version: None,
            state,
            addons_dir: None,
            addon_folders: 0,
            app_bundle: None,
        }
    }

    fn install() -> Vec<WowInstall> {
        vec![WowInstall {
            root: "/wow".to_owned(),
            game_versions: vec![
                game("_classic_era_", InstallState::Installed),
                game("_forever_", InstallState::Installed),
                game("_classic_beta_", InstallState::Inactive),
                game("_retail_", InstallState::Leftover),
            ],
        }]
    }

    fn folders(games: &[GameVersion]) -> Vec<&str> {
        games.iter().map(|g| g.folder.as_str()).collect()
    }

    #[test]
    fn hides_leftovers_and_keeps_discovery_order_by_default() {
        assert_eq!(
            folders(&launcher_games(&install(), &[])),
            ["_classic_era_", "_forever_", "_classic_beta_"]
        );
    }

    #[test]
    fn applies_the_saved_order_and_appends_new_versions() {
        let order = [
            "_classic_beta_".to_owned(),
            "_forever_".to_owned(),
            "_gone_".to_owned(),
        ];
        assert_eq!(
            folders(&launcher_games(&install(), &order)),
            ["_classic_beta_", "_forever_", "_classic_era_"]
        );
    }
}
