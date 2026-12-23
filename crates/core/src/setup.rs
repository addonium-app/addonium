//! What onboarding and Settings show about sources, and onboarding progress. Keys themselves
//! never appear here: only whether one is stored (hard rule 5).

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::Source;

/// Whether a source needs an API key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub enum KeyRequirement {
    /// Can't be used without the user's key (CurseForge, Wago).
    Required,
    /// Works without one; a key raises limits (GitHub, GitLab).
    Optional,
    /// No key exists (WoWInterface).
    None,
}

impl Source {
    /// Whether this source needs a key.
    #[must_use]
    pub fn key_requirement(self) -> KeyRequirement {
        match self {
            Self::Curseforge | Self::Wago => KeyRequirement::Required,
            Self::Github | Self::Gitlab => KeyRequirement::Optional,
            Self::Wowinterface | Self::Tukui => KeyRequirement::None,
        }
    }

    /// Whether this version of Addonium can use the source yet.
    #[must_use]
    pub fn available(self) -> bool {
        // A source whose client isn't written yet would be `false` here: the sources step shows
        // it as coming soon and it can't be turned on.
        match self {
            // Tukui staff allowed us to use their API, asking for a proper User-Agent (#143).
            Self::Curseforge
            | Self::Wago
            | Self::Wowinterface
            | Self::Github
            | Self::Tukui
            | Self::Gitlab => true,
        }
    }
}

/// One source as the sources step shows it, in the user's order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct SourceState {
    pub source: Source,
    pub enabled: bool,
    pub key: KeyRequirement,
    /// Whether a key is stored in the Keychain. The key itself never leaves the backend.
    pub has_key: bool,
    pub available: bool,
    /// Whether addons from it keep their previous version for rolling back (#177). `None` when
    /// the source lists older releases, so rolling back downloads them and there's nothing to
    /// choose.
    pub keep_previous: Option<bool>,
}

/// What happened to one key brought over from another addon manager (#152). Never the key.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub enum KeyImportOutcome {
    /// Verified with the source and stored in the Keychain.
    Imported,
    /// Addonium already had a key for this source, so it was kept.
    Kept,
    /// The source didn't accept it, or it couldn't be checked; the message says which.
    Rejected { message: String },
    /// The other manager has no key for this source.
    Missing,
}

/// One source's result from importing keys.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct KeyImport {
    pub source: Source,
    pub outcome: KeyImportOutcome,
}

/// The results of importing keys, and the sources' states afterwards.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct KeyImportReport {
    pub results: Vec<KeyImport>,
    pub states: Vec<SourceState>,
}

/// How far the user got in onboarding, so quitting mid-way resumes.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct OnboardingState {
    pub completed: bool,
    /// The step to resume at (a step ID chosen by the UI).
    pub step: Option<String>,
}

/// What another addon manager knows, for the import step of setup (#105).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct ManagerSummary {
    /// The manager's name, for example "WowUp".
    pub name: String,
    /// Addons with a source Addonium supports.
    pub addons: u32,
    /// Game versions those addons are installed in (that Addonium can place).
    pub game_versions: u32,
    pub curseforge: u32,
    pub wago: u32,
    pub wowinterface: u32,
}

/// Another addon manager that was found but whose records couldn't be read (#221). Written for
/// players: no file paths, no raw error text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct ImportFailure {
    /// The manager's name, for example "instawow".
    pub manager: String,
    /// What went wrong, in plain words.
    pub reason: String,
    /// What the player can do about it.
    pub advice: String,
}

/// What setup's import step found (#105, #221).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct ImportSummary {
    /// Managers with records Addonium can use.
    pub managers: Vec<ManagerSummary>,
    /// Managers that were found but couldn't be read.
    pub failures: Vec<ImportFailure>,
}

/// An addon manager whose records Addonium can import, and where it would look for them. Shown
/// before the user allows looking (#129); building it reads nothing from disk.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct KnownManager {
    /// The manager's name, for example "WowUp".
    pub name: String,
    /// Where its data lives, for people to read (for example
    /// `~/Library/Application Support/WowUp`).
    pub location: String,
}

/// How many game versions the startup check may list.
pub const MAX_STARTUP_CHECK_GAME_VERSIONS: usize = 32;

/// Whether `name` looks like a game version folder (`_retail_`, `_classic_era_`): underscores
/// around lowercase letters, digits and underscores. Only shape is checked; a folder that no
/// longer exists is skipped when the check runs.
fn is_game_folder_name(name: &str) -> bool {
    (3..=64).contains(&name.len())
        && name.starts_with('_')
        && name.ends_with('_')
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

/// How many backups may be kept.
pub const BACKUPS_KEEP: std::ops::RangeInclusive<u8> = 1..=20;

/// The user's choices from the preferences step of setup (and Settings). Features that make
/// network calls on their own (update checks) only run when switched on here (hard rule 8).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct Preferences {
    /// Check `addonium.app` for a new Addonium version, at most once a day (spec §9).
    pub check_app_updates: bool,
    /// Ask the enabled sources for addon updates when Addonium starts.
    pub check_addons_on_start: bool,
    /// The game versions (folder names, such as `_retail_`) the startup check covers (#254).
    /// Empty means the game version shown first, which is what the check did before.
    pub startup_check_game_versions: Vec<String>,
    /// Back up addon settings (the game's `WTF` folder) before changing addons.
    pub backups: bool,
    /// How many backups to keep per game version.
    pub backups_keep: u8,
    /// Where backups go; `None` means the default (in the app's data folder).
    pub backup_folder: Option<String>,
    /// Where to keep a syncable export of the setup (spec §10), if anywhere.
    pub sync_folder: Option<String>,
    /// Show folder-level detail in the Addons pane (folder counts and how folders were grouped).
    pub show_advanced_addon_info: bool,
    /// Check a game version's addons for updates when launching it (opt-in, spec §6.1).
    pub check_addons_before_launch: bool,
}

impl Default for Preferences {
    /// What setup proposes: every automatic check is opt-in (off until the user ticks it),
    /// backups on, no sync folder.
    fn default() -> Self {
        Self {
            check_app_updates: false,
            check_addons_on_start: false,
            startup_check_game_versions: vec![],
            backups: true,
            backups_keep: 5,
            backup_folder: None,
            sync_folder: None,
            show_advanced_addon_info: false,
            check_addons_before_launch: false,
        }
    }
}

impl Preferences {
    /// Checks values that came from the UI.
    ///
    /// # Errors
    ///
    /// A message for the user when a value isn't acceptable.
    pub fn validate(&self) -> Result<(), String> {
        if !BACKUPS_KEEP.contains(&self.backups_keep) {
            return Err(format!(
                "Keep between {} and {} backups.",
                BACKUPS_KEEP.start(),
                BACKUPS_KEEP.end()
            ));
        }
        let list = &self.startup_check_game_versions;
        if list.len() > MAX_STARTUP_CHECK_GAME_VERSIONS
            || !list.iter().all(|f| is_game_folder_name(f))
            || list.iter().enumerate().any(|(i, f)| list[..i].contains(f))
        {
            return Err("Choose the game versions to check again.".to_owned());
        }
        for (folder, what) in [
            (&self.sync_folder, "sync folder"),
            (&self.backup_folder, "backup folder"),
        ] {
            if let Some(folder) = folder {
                let path = Path::new(folder);
                if !path.is_absolute() || !path.is_dir() {
                    return Err(format!(
                        "The {what} doesn't exist any more. Choose another one."
                    ));
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preferences_saved_before_a_field_existed_still_load() {
        let older = r#"{"checkAppUpdates":true,"checkAddonsOnStart":false,"backups":true,"backupsKeep":5,"syncFolder":null}"#;
        let loaded: Preferences = serde_json::from_str(older).expect("loads");
        assert!(loaded.check_app_updates);
        assert!(
            !loaded.show_advanced_addon_info,
            "new field takes its default"
        );
    }

    #[test]
    fn validates_the_startup_check_game_versions() {
        let with = |list: &[&str]| Preferences {
            startup_check_game_versions: list.iter().map(|s| (*s).to_owned()).collect(),
            ..Preferences::default()
        };
        assert!(with(&["_retail_", "_classic_era_"]).validate().is_ok());
        for bad in [
            &["retail"][..],
            &["_Retail_"],
            &["_retail_/../x_"],
            &["_retail_", "_retail_"],
            &["__"],
        ] {
            assert!(with(bad).validate().is_err(), "{bad:?}");
        }
        let many: Vec<String> = (0..=MAX_STARTUP_CHECK_GAME_VERSIONS)
            .map(|i| format!("_v{i}_"))
            .collect();
        let too_many = Preferences {
            startup_check_game_versions: many,
            ..Preferences::default()
        };
        assert!(too_many.validate().is_err());
    }

    #[test]
    fn validates_preferences() {
        assert!(Preferences::default().validate().is_ok());
        let none_kept = Preferences {
            backups_keep: 0,
            ..Preferences::default()
        };
        assert!(none_kept.validate().is_err());
        let dir = tempfile::tempdir().expect("tempdir");
        let real = Preferences {
            sync_folder: Some(dir.path().display().to_string()),
            ..Preferences::default()
        };
        assert!(real.validate().is_ok());
        for bad in ["relative/folder", "/definitely/not/here/addonium"] {
            let p = Preferences {
                sync_folder: Some(bad.to_owned()),
                ..Preferences::default()
            };
            assert!(p.validate().is_err(), "{bad}");
            let b = Preferences {
                backup_folder: Some(bad.to_owned()),
                ..Preferences::default()
            };
            assert_eq!(
                b.validate(),
                Err("The backup folder doesn't exist any more. Choose another one.".to_owned())
            );
        }
    }
}
