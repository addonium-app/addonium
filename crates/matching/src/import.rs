//! Importing other addon managers' records of where each addon came from (#105).
//!
//! Users switching from another manager already have an exact record per addon. Importing it
//! makes adoption exact even for builds that fingerprints can't identify (a Wago build differs
//! from CurseForge's build of the same version). Records become matching **evidence**
//! ([`MatchedBy::Imported`](addonium_core::MatchedBy::Imported)); the user still confirms.
//!
//! Supported: **WowUp** and **WowUp-CF** (macOS data folders). Other managers follow (#106).
//!
//! Rules: everything is read-only, and only the fields needed are read. From WowUp's
//! `preferences.json` that's the `wow_installations` setting alone; other settings (which may
//! hold the user's keys) are never used, and nothing read here is logged or stored.

use std::fs;
use std::path::{Path, PathBuf};

use addonium_core::{Channel, Source};
use serde::Deserialize;
use thiserror::Error;

/// Files larger than this aren't read (real ones are well under 1 MiB).
const MAX_FILE_BYTES: u64 = 32 * 1024 * 1024;

/// An addon manager whose records can be imported.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Manager {
    /// WowUp (Wago, WowUp Hub, …).
    Wowup,
    /// WowUp-CF, the CurseForge edition.
    WowupCf,
}

impl Manager {
    /// Every manager Addonium can import from.
    pub const ALL: [Self; 2] = [Self::Wowup, Self::WowupCf];

    /// Its name as users know it.
    #[must_use]
    pub fn display_name(self) -> &'static str {
        match self {
            Self::Wowup => "WowUp",
            Self::WowupCf => "WowUp-CF",
        }
    }

    /// Its data folder, relative to the home folder. macOS; Windows (`%APPDATA%`) and Linux
    /// (`~/.config`) come with those platforms (#106).
    fn relative_data_dir(self) -> &'static str {
        match self {
            Self::Wowup => "Library/Application Support/WowUp",
            Self::WowupCf => "Library/Application Support/WowUpCf",
        }
    }

    /// Where it keeps its data.
    fn data_dir(self, home: &Path) -> PathBuf {
        home.join(self.relative_data_dir())
    }

    /// Where [`detect`] looks for it, for people to read (`~/…`). Reads nothing from disk, so it
    /// can be shown before the user allows looking (#129).
    #[must_use]
    pub fn location(self) -> String {
        format!("~/{}", self.relative_data_dir())
    }
}

/// A manager found on this machine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundManager {
    pub manager: Manager,
    pub data_dir: PathBuf,
}

/// Managers whose records exist under `home`.
#[must_use]
pub fn detect(home: &Path) -> Vec<FoundManager> {
    Manager::ALL
        .into_iter()
        .map(|manager| FoundManager {
            manager,
            data_dir: manager.data_dir(home),
        })
        .filter(|f| f.data_dir.join("addons.json").is_file())
        .collect()
}

#[derive(Debug, Error)]
pub enum ImportError {
    #[error("couldn't read {file}: {source}")]
    Read {
        file: String,
        #[source]
        source: std::io::Error,
    },
    #[error("{file} is unexpectedly large")]
    TooLarge { file: String },
    #[error("{file} isn't in the expected format: {detail}")]
    Format { file: String, detail: String },
}

/// One addon as another manager recorded it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportedRecord {
    pub manager: Manager,
    /// The game version folder it was installed into (e.g. `…/_retail_`), when known.
    pub game_dir: Option<PathBuf>,
    pub name: String,
    pub folders: Vec<String>,
    pub installed_version: Option<String>,
    /// Source project IDs it recorded, for the sources Addonium supports.
    pub ids: Vec<(Source, String)>,
    /// The project's page on its source, as recorded.
    pub url: Option<String>,
    pub channel: Channel,
}

impl ImportedRecord {
    /// Whether this record covers an addon whose main folder is `root`.
    #[must_use]
    pub fn covers(&self, root: &str) -> bool {
        self.folders.iter().any(|f| f.eq_ignore_ascii_case(root))
    }
}

fn read_capped(path: &Path) -> Result<Vec<u8>, ImportError> {
    let file = path.display().to_string();
    let meta = fs::metadata(path).map_err(|source| ImportError::Read {
        file: file.clone(),
        source,
    })?;
    if meta.len() > MAX_FILE_BYTES {
        return Err(ImportError::TooLarge { file });
    }
    fs::read(path).map_err(|source| ImportError::Read { file, source })
}

// ---- WowUp's formats (only the fields used) ----

/// `preferences.json`: only `wow_installations` is deserialised; serde skips everything else
/// without keeping it.
#[derive(Deserialize)]
struct WowupPreferences {
    #[serde(default)]
    wow_installations: Option<serde_json::Value>,
}

#[derive(Deserialize)]
struct WowupInstallation {
    id: String,
    location: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WowupAddon {
    #[serde(default)]
    name: String,
    #[serde(default)]
    provider_name: String,
    #[serde(default)]
    external_id: Option<String>,
    #[serde(default)]
    external_ids: Option<Vec<WowupExternalId>>,
    #[serde(default)]
    external_url: Option<String>,
    #[serde(default)]
    external_channel: Option<String>,
    #[serde(default)]
    installed_version: Option<String>,
    #[serde(default)]
    installed_folders: Option<String>,
    #[serde(default)]
    installation_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WowupExternalId {
    id: String,
    provider_name: String,
}

/// WowUp's provider names for the sources Addonium supports. Others (`WowUpHub`, `TukUI`,
/// `Unknown`, …) are skipped.
fn wowup_source(provider: &str) -> Option<Source> {
    match provider {
        "Curse" | "CurseForge" => Some(Source::Curseforge),
        "Wago" => Some(Source::Wago),
        "WowInterface" | "WoWInterface" => Some(Source::Wowinterface),
        "GitHub" => Some(Source::Github),
        _ => None,
    }
}

fn wowup_channel(channel: Option<&str>) -> Channel {
    match channel.map(str::to_ascii_lowercase).as_deref() {
        Some("beta") => Channel::Beta,
        Some("alpha") => Channel::Alpha,
        _ => Channel::Stable,
    }
}

/// Installation ID → game version folder (the parent of the recorded app bundle).
fn wowup_installations(data_dir: &Path) -> Result<Vec<(String, PathBuf)>, ImportError> {
    let path = data_dir.join("preferences.json");
    if !path.is_file() {
        return Ok(Vec::new());
    }
    let file = path.display().to_string();
    let prefs: WowupPreferences =
        serde_json::from_slice(&read_capped(&path)?).map_err(|e| ImportError::Format {
            file: file.clone(),
            detail: e.to_string(),
        })?;
    let value = match prefs.wow_installations {
        None => return Ok(Vec::new()),
        // Some versions store the list as a JSON string.
        Some(serde_json::Value::String(text)) => {
            serde_json::from_str(&text).map_err(|e| ImportError::Format {
                file: file.clone(),
                detail: e.to_string(),
            })?
        }
        Some(other) => other,
    };
    let installations: Vec<WowupInstallation> =
        serde_json::from_value(value).map_err(|e| ImportError::Format {
            file,
            detail: e.to_string(),
        })?;
    Ok(installations
        .into_iter()
        .filter_map(|i| Some((i.id, Path::new(&i.location).parent()?.to_path_buf())))
        .collect())
}

/// Reads a WowUp (or WowUp-CF) data folder.
///
/// # Errors
///
/// When `addons.json` can't be read or isn't in WowUp's format.
pub fn read_wowup(found: &FoundManager) -> Result<Vec<ImportedRecord>, ImportError> {
    let installations = wowup_installations(&found.data_dir)?;
    let path = found.data_dir.join("addons.json");
    let file = path.display().to_string();
    // A map from WowUp's own record IDs to records.
    let addons: std::collections::BTreeMap<String, WowupAddon> =
        serde_json::from_slice(&read_capped(&path)?).map_err(|e| ImportError::Format {
            file,
            detail: e.to_string(),
        })?;

    let mut records = Vec::new();
    for addon in addons.into_values() {
        let mut ids: Vec<(Source, String)> = Vec::new();
        let mut push = |provider: &str, id: &str| {
            let Some(source) = wowup_source(provider) else {
                return;
            };
            // GitHub records may hold the repository's URL; Addonium's ID is `owner/repo`.
            let id = match source {
                Source::Github => addonium_sources::github::repo_path(id),
                _ => Some(id.trim().to_owned()).filter(|i| !i.is_empty()),
            };
            if let Some(id) = id
                && !ids.iter().any(|(s, _)| *s == source)
            {
                ids.push((source, id));
            }
        };
        if let Some(id) = addon.external_id.as_deref() {
            push(&addon.provider_name, id);
        }
        for other in addon.external_ids.iter().flatten() {
            push(&other.provider_name, &other.id);
        }
        let folders: Vec<String> = addon
            .installed_folders
            .as_deref()
            .unwrap_or("")
            .split(',')
            .map(str::trim)
            .filter(|f| !f.is_empty())
            .map(str::to_owned)
            .collect();
        // Records WowUp couldn't attribute ("Unknown") carry no usable ID.
        if ids.is_empty() || folders.is_empty() {
            continue;
        }
        let game_dir = addon.installation_id.as_deref().and_then(|id| {
            installations
                .iter()
                .find(|(i, _)| i == id)
                .map(|(_, dir)| dir.clone())
        });
        records.push(ImportedRecord {
            manager: found.manager,
            game_dir,
            name: addon.name,
            folders,
            installed_version: addon.installed_version.filter(|v| !v.trim().is_empty()),
            ids,
            url: addon.external_url.filter(|u| u.starts_with("https://")),
            channel: wowup_channel(addon.external_channel.as_deref()),
        });
    }
    Ok(records)
}

/// The records for one game version folder, from every manager found under `home`, and the
/// managers that couldn't be read (their records are left out).
#[must_use]
pub fn records_for(
    home: &Path,
    game_dir: &Path,
) -> (Vec<ImportedRecord>, Vec<(Manager, ImportError)>) {
    let mut records = Vec::new();
    let mut failures = Vec::new();
    for found in detect(home) {
        match read_wowup(&found) {
            Ok(all) => records.extend(
                all.into_iter()
                    .filter(|r| r.game_dir.as_deref().is_some_and(|d| same_dir(d, game_dir))),
            ),
            Err(e) => failures.push((found.manager, e)),
        }
    }
    (records, failures)
}

fn same_dir(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => a == b,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fake home with the synthetic WowUp fixtures in place, and a fake WoW install whose
    /// paths the fixtures' `{WOW}` placeholder points to.
    fn home() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().expect("tempdir");
        let wow = dir.path().join("World of Warcraft");
        for v in ["_retail_", "_forever_"] {
            fs::create_dir_all(wow.join(v)).expect("game dir");
        }
        let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/importers");
        for (from, to) in [("wowup", "WowUp"), ("wowupcf", "WowUpCf")] {
            let target = dir.path().join("Library/Application Support").join(to);
            fs::create_dir_all(&target).expect("data dir");
            for name in ["addons.json", "preferences.json"] {
                let text = fs::read_to_string(fixtures.join(from).join(name)).expect("fixture");
                let text = text.replace("{WOW}", &wow.display().to_string().replace('\\', "/"));
                fs::write(target.join(name), text).expect("write");
            }
        }
        (dir, wow)
    }

    #[test]
    fn locations_name_the_folders_detect_reads() {
        let home = Path::new("/Users/someone");
        for manager in Manager::ALL {
            let shown = manager.location();
            let rest = shown.strip_prefix("~/").expect("relative to home");
            assert_eq!(home.join(rest), manager.data_dir(home));
        }
        assert_eq!(
            Manager::Wowup.location(),
            "~/Library/Application Support/WowUp"
        );
    }

    #[test]
    fn detects_only_managers_with_records() {
        let (dir, _) = home();
        let found = detect(dir.path());
        assert_eq!(
            found.iter().map(|f| f.manager).collect::<Vec<_>>(),
            vec![Manager::Wowup, Manager::WowupCf]
        );
        let empty = tempfile::tempdir().expect("tempdir");
        assert!(detect(empty.path()).is_empty());
    }

    #[test]
    fn reads_wowup_records() {
        let (dir, wow) = home();
        let found = detect(dir.path());
        let records = read_wowup(&found[0]).expect("records");
        let names: Vec<&str> = records.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(
            names,
            vec![
                "Example Cooldowns",
                "Example Quest Helper",
                "Example Meters"
            ],
            "Unknown and unsupported-only records are skipped"
        );
        assert_eq!(
            records[2].ids,
            vec![(Source::Github, "example/meters".to_owned())],
            "a GitHub record's repository URL becomes owner/repo"
        );
        let cooldowns = &records[0];
        assert_eq!(cooldowns.ids, vec![(Source::Wago, "exAmPl3a".to_owned())]);
        assert_eq!(
            cooldowns.folders,
            vec!["ExampleCooldowns", "ExampleCooldowns_Config"]
        );
        assert_eq!(
            cooldowns.game_dir.as_deref(),
            Some(wow.join("_retail_").as_path())
        );
        assert_eq!(cooldowns.installed_version.as_deref(), Some("11.2.8"));
        assert_eq!(
            cooldowns.url.as_deref(),
            Some("https://addons.wago.io/addons/example-cooldowns")
        );
        assert_eq!(cooldowns.channel, Channel::Beta);
        // Wago from externalIds; the WowUpHub ID isn't a supported source.
        assert_eq!(records[1].ids, vec![(Source::Wago, "exAmPl3b".to_owned())]);
        assert_eq!(
            records[1].game_dir.as_deref(),
            Some(wow.join("_forever_").as_path())
        );
        assert!(
            !format!("{records:?}").contains("DECOY"),
            "other preferences (which may hold keys) are never read into records"
        );
    }

    #[test]
    fn reads_wowup_cf_records_with_installations_stored_as_text() {
        let (dir, wow) = home();
        let found = detect(dir.path());
        let records = read_wowup(&found[1]).expect("records");
        assert_eq!(records.len(), 1);
        assert_eq!(
            records[0].ids,
            vec![(Source::Curseforge, "900101".to_owned())]
        );
        assert_eq!(
            records[0].game_dir.as_deref(),
            Some(wow.join("_forever_").as_path())
        );
        assert!(records[0].covers("examplebosstimers"));
    }

    #[test]
    fn records_for_one_game_version() {
        let (dir, wow) = home();
        let (forever, failures) = records_for(dir.path(), &wow.join("_forever_"));
        assert!(failures.is_empty());
        assert_eq!(
            forever
                .iter()
                .map(|r| (r.manager, r.name.as_str()))
                .collect::<Vec<_>>(),
            vec![
                (Manager::Wowup, "Example Quest Helper"),
                (Manager::WowupCf, "Example Boss Timers")
            ]
        );
    }

    #[test]
    fn a_broken_file_is_reported_not_fatal() {
        let (dir, wow) = home();
        fs::write(
            dir.path()
                .join("Library/Application Support/WowUpCf/addons.json"),
            "{ not json",
        )
        .expect("break");
        let (records, failures) = records_for(dir.path(), &wow.join("_forever_"));
        assert_eq!(records.len(), 1, "WowUp's records still count");
        assert_eq!(failures.len(), 1);
        assert_eq!(failures[0].0, Manager::WowupCf);
    }
}
