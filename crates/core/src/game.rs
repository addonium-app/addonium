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
    /// Game versions set aside because another install already has the same folder (#220).
    /// Addonium can't yet tell two installs' `_retail_` apart (#224), so these are listed only to
    /// explain why they're missing; no action targets them.
    pub ignored_versions: Vec<IgnoredGameVersion>,
}

/// A game version Addonium ignores because another install has a version with the same folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct IgnoredGameVersion {
    /// Folder name inside the install, for example `_retail_`.
    pub folder: String,
    /// Human-readable name, for example "Retail".
    pub label: String,
    /// Root of the install whose copy of this game version Addonium manages.
    pub managed_in: String,
}

/// Sets aside game versions whose folder another install already has (#220).
///
/// Commands, the database and backups identify a game version by its folder alone (#224), so only
/// one copy of each folder can be managed. The copy kept is the first one in discovery order
/// (default locations first, then added installs in the order they were added) that isn't a
/// leftover, or the first one when every copy is a leftover. The others move from
/// `game_versions` to their install's `ignored_versions`.
pub fn set_aside_duplicates(installs: &mut [WowInstall]) {
    let mut keep: Vec<(String, usize)> = Vec::new();
    for (i, install) in installs.iter().enumerate() {
        for g in &install.game_versions {
            match keep.iter_mut().find(|(folder, _)| *folder == g.folder) {
                None => keep.push((g.folder.clone(), i)),
                Some((_, kept)) => {
                    let kept_is_leftover = installs[*kept]
                        .game_versions
                        .iter()
                        .any(|k| k.folder == g.folder && k.state == InstallState::Leftover);
                    if kept_is_leftover && g.state != InstallState::Leftover {
                        *kept = i;
                    }
                }
            }
        }
    }
    let roots: Vec<String> = installs.iter().map(|i| i.root.clone()).collect();
    for (i, install) in installs.iter_mut().enumerate() {
        let (kept, ignored): (Vec<_>, Vec<_>) = std::mem::take(&mut install.game_versions)
            .into_iter()
            .partition(|g| {
                keep.iter()
                    .any(|(folder, owner)| *folder == g.folder && *owner == i)
            });
        install.game_versions = kept;
        install
            .ignored_versions
            .extend(ignored.into_iter().map(|g| {
                IgnoredGameVersion {
                    managed_in: keep
                        .iter()
                        .find(|(folder, _)| *folder == g.folder)
                        .map(|(_, owner)| roots[*owner].clone())
                        .unwrap_or_default(),
                    folder: g.folder,
                    label: g.label,
                }
            }));
    }
}

/// Why an install can't be added: game versions it has are already managed from another install.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DuplicateGameVersions {
    /// `(label, root of the install that already has it)`, in the new install's order.
    pub conflicts: Vec<(String, String)>,
}

impl std::fmt::Display for DuplicateGameVersions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let parts: Vec<String> = self
            .conflicts
            .iter()
            .map(|(label, root)| format!("{label} from \u{201c}{root}\u{201d}"))
            .collect();
        let listed = match parts.as_slice() {
            [] => String::new(),
            [one] => one.clone(),
            [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
        };
        write!(
            f,
            "This install wasn\u{2019}t added. Addonium already manages {listed}, and it can\u{2019}t \
             yet manage two installs with the same game version. Remove the other install first \
             if you want to use this one."
        )
    }
}

impl std::error::Error for DuplicateGameVersions {}

/// Checks whether `candidate` can join `existing` installs (#220).
///
/// A game version of `candidate` that isn't a leftover conflicts with a non-leftover version of
/// the same folder in another install. Leftovers never conflict: [`set_aside_duplicates`] lets
/// them give way, so a game moved to another drive can still be added. An install already in
/// `existing` (same root) is compared with the others only.
///
/// # Errors
///
/// [`DuplicateGameVersions`] listing each conflicting version and where it's already managed.
pub fn check_new_install(
    existing: &[WowInstall],
    candidate: &WowInstall,
) -> Result<(), DuplicateGameVersions> {
    let conflicts: Vec<(String, String)> = candidate
        .game_versions
        .iter()
        .filter(|g| g.state != InstallState::Leftover)
        .filter_map(|g| {
            existing
                .iter()
                .filter(|i| i.root != candidate.root)
                .find(|i| {
                    i.game_versions
                        .iter()
                        .any(|e| e.folder == g.folder && e.state != InstallState::Leftover)
                })
                .map(|i| (g.label.clone(), i.root.clone()))
        })
        .collect();
    if conflicts.is_empty() {
        Ok(())
    } else {
        Err(DuplicateGameVersions { conflicts })
    }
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
            ignored_versions: Vec::new(),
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

    fn at(root: &str, versions: &[(&str, InstallState)]) -> WowInstall {
        WowInstall {
            root: root.to_owned(),
            game_versions: versions.iter().map(|(f, s)| game(f, *s)).collect(),
            ignored_versions: Vec::new(),
        }
    }

    fn ignored(install: &WowInstall) -> Vec<(&str, &str)> {
        install
            .ignored_versions
            .iter()
            .map(|g| (g.folder.as_str(), g.managed_in.as_str()))
            .collect()
    }

    #[test]
    fn sets_aside_later_duplicates() {
        let mut installs = vec![
            at(
                "/Applications/World of Warcraft",
                &[
                    ("_retail_", InstallState::Installed),
                    ("_classic_era_", InstallState::Installed),
                ],
            ),
            at(
                "/Volumes/Games/World of Warcraft",
                &[
                    ("_retail_", InstallState::Installed),
                    ("_ptr_", InstallState::Inactive),
                ],
            ),
        ];
        set_aside_duplicates(&mut installs);
        assert_eq!(
            folders(&installs[0].game_versions),
            ["_retail_", "_classic_era_"]
        );
        assert!(installs[0].ignored_versions.is_empty());
        assert_eq!(folders(&installs[1].game_versions), ["_ptr_"]);
        assert_eq!(
            ignored(&installs[1]),
            [("_retail_", "/Applications/World of Warcraft")]
        );
        // Actions resolve a folder to a single game version.
        let retail: Vec<_> = installs
            .iter()
            .flat_map(|i| &i.game_versions)
            .filter(|g| g.folder == "_retail_")
            .collect();
        assert_eq!(retail.len(), 1);
    }

    #[test]
    fn leftovers_give_way_to_a_real_game() {
        let mut installs = vec![
            at("/old", &[("_retail_", InstallState::Leftover)]),
            at("/new", &[("_retail_", InstallState::Installed)]),
            at("/stale", &[("_retail_", InstallState::Leftover)]),
        ];
        set_aside_duplicates(&mut installs);
        assert!(installs[0].game_versions.is_empty());
        assert_eq!(ignored(&installs[0]), [("_retail_", "/new")]);
        assert_eq!(folders(&installs[1].game_versions), ["_retail_"]);
        assert_eq!(ignored(&installs[2]), [("_retail_", "/new")]);
    }

    #[test]
    fn keeps_the_first_when_every_copy_is_a_leftover() {
        let mut installs = vec![
            at("/a", &[("_retail_", InstallState::Leftover)]),
            at("/b", &[("_retail_", InstallState::Leftover)]),
        ];
        set_aside_duplicates(&mut installs);
        assert_eq!(folders(&installs[0].game_versions), ["_retail_"]);
        assert_eq!(ignored(&installs[1]), [("_retail_", "/a")]);
    }

    #[test]
    fn leaves_distinct_installs_alone() {
        let mut installs = vec![
            at("/a", &[("_retail_", InstallState::Installed)]),
            at("/b", &[("_classic_era_", InstallState::Installed)]),
        ];
        let before = installs.clone();
        set_aside_duplicates(&mut installs);
        assert_eq!(installs, before);
    }

    #[test]
    fn refuses_an_install_with_a_version_already_managed() {
        let existing = vec![at(
            "/Applications/World of Warcraft",
            &[
                ("_retail_", InstallState::Installed),
                ("_classic_era_", InstallState::Inactive),
            ],
        )];
        let candidate = at(
            "/Volumes/Games/World of Warcraft",
            &[
                ("_retail_", InstallState::Installed),
                ("_classic_era_", InstallState::Installed),
                ("_ptr_", InstallState::Installed),
            ],
        );
        let err = check_new_install(&existing, &candidate).expect_err("refused");
        assert_eq!(
            err.conflicts,
            [
                (
                    "_retail_".to_owned(),
                    "/Applications/World of Warcraft".to_owned()
                ),
                (
                    "_classic_era_".to_owned(),
                    "/Applications/World of Warcraft".to_owned()
                ),
            ]
        );
        assert_eq!(
            err.to_string(),
            "This install wasn\u{2019}t added. Addonium already manages _retail_ from \
             \u{201c}/Applications/World of Warcraft\u{201d} and _classic_era_ from \
             \u{201c}/Applications/World of Warcraft\u{201d}, and it can\u{2019}t yet manage two \
             installs with the same game version. Remove the other install first if you want to \
             use this one."
        );
    }

    #[test]
    fn accepts_new_versions_leftovers_and_the_same_install_again() {
        let existing = vec![at(
            "/a",
            &[
                ("_retail_", InstallState::Installed),
                ("_classic_", InstallState::Leftover),
            ],
        )];
        // Only new game versions.
        assert!(
            check_new_install(&existing, &at("/b", &[("_ptr_", InstallState::Installed)])).is_ok()
        );
        // A leftover on either side doesn't conflict.
        assert!(
            check_new_install(
                &existing,
                &at(
                    "/b",
                    &[
                        ("_retail_", InstallState::Leftover),
                        ("_classic_", InstallState::Installed),
                    ],
                ),
            )
            .is_ok()
        );
        // Re-adding an install already known.
        assert!(check_new_install(&existing, &existing[0]).is_ok());
    }
}
