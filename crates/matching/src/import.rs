//! Importing other addon managers' records of where each addon came from (#105).
//!
//! Users switching from another manager already have an exact record per addon. Importing it
//! makes adoption exact even for builds that fingerprints can't identify (a Wago build differs
//! from CurseForge's build of the same version). Records become matching **evidence**
//! ([`MatchedBy::Imported`](addonium_core::MatchedBy::Imported)); the user still confirms.
//!
//! Supported: **WowUp**, **WowUp-CF**, **instawow**, the **Wago App**, the **CurseForge app** and
//! **LemonUp** (macOS data folders), and **CurseBreaker** (a file in each game version folder).
//! Others follow (#145).
//!
//! Rules: everything is read-only, and only the fields needed are read. From WowUp's
//! `preferences.json` that's the `wow_installations` setting alone. From instawow, each profile's
//! `config.json` and package database; its top-level `config.json`, which holds access tokens,
//! is opened only by [`instawow_keys`], when the user asks to import those keys (#152). From
//! CurseBreaker's file, only its `Addons` list: the keys beside it are skipped while parsing. From
//! LemonUp, each profile's database; its `config.toml` and `shared.toml`, which hold keys, are
//! never opened.
//! Other settings (which may hold the user's keys) are never used, and nothing read here is
//! logged or stored.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use addonium_core::{Channel, ImportFailure, Source};
use serde::Deserialize;
use thiserror::Error;

/// instawow's data folder, relative to the home folder.
const INSTAWOW_DATA_DIR: &str = "Library/Application Support/instawow";

/// Files larger than this aren't read (real ones are well under 1 MiB).
const MAX_FILE_BYTES: u64 = 32 * 1024 * 1024;

/// An addon manager whose records can be imported.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Manager {
    /// WowUp (Wago, WowUp Hub, …).
    Wowup,
    /// WowUp-CF, the CurseForge edition.
    WowupCf,
    /// instawow (command line and GUI; one profile per game version).
    Instawow,
    /// The Wago App: a `.wago` file in each addon folder it installed (#147).
    WagoApp,
    /// The CurseForge app (Overwolf's standalone build): `AddonGameInstance.json` (#146).
    CurseforgeApp,
    /// CurseBreaker: `WTF/CurseBreaker.json` in each game version folder (#201).
    Cursebreaker,
    /// LemonUp: a `state.sqlite` database per profile (#238).
    Lemonup,
}

impl Manager {
    /// Every manager Addonium can import from.
    pub const ALL: [Self; 7] = [
        Self::Wowup,
        Self::WowupCf,
        Self::Instawow,
        Self::WagoApp,
        Self::CurseforgeApp,
        Self::Cursebreaker,
        Self::Lemonup,
    ];

    /// Its name as users know it.
    #[must_use]
    pub fn display_name(self) -> &'static str {
        match self {
            Self::Wowup => "WowUp",
            Self::WowupCf => "WowUp-CF",
            Self::Instawow => "instawow",
            Self::WagoApp => "Wago App",
            Self::CurseforgeApp => "CurseForge app",
            Self::Cursebreaker => "CurseBreaker",
            Self::Lemonup => "LemonUp",
        }
    }

    /// Its data folder, relative to the home folder. macOS; Windows (`%APPDATA%`) and Linux
    /// (`~/.config`) come with those platforms (#106). `None` for CurseBreaker, whose records are
    /// in the game version folders.
    fn relative_data_dir(self) -> Option<&'static str> {
        match self {
            Self::Wowup => Some("Library/Application Support/WowUp"),
            Self::WowupCf => Some("Library/Application Support/WowUpCf"),
            Self::Instawow => Some(INSTAWOW_DATA_DIR),
            Self::WagoApp => Some("Library/Application Support/wago-app"),
            Self::CurseforgeApp => Some("Library/Application Support/CurseForge"),
            Self::Cursebreaker => None,
            Self::Lemonup => Some("Library/Application Support/org.archcorsair.lemonup"),
        }
    }

    /// Whether `data_dir` holds records of this manager's.
    fn has_records(self, data_dir: &Path) -> bool {
        match self {
            Self::Wowup | Self::WowupCf => data_dir.join("addons.json").is_file(),
            Self::Instawow => !instawow_profiles(data_dir).is_empty(),
            Self::WagoApp => data_dir.join("config.json").is_file(),
            Self::CurseforgeApp => data_dir.join(CURSEFORGE_INSTANCES).is_file(),
            Self::Cursebreaker => cursebreaker_file(data_dir).is_some(),
            Self::Lemonup => !lemonup_databases(data_dir).is_empty(),
        }
    }

    /// Where it keeps its data, for managers with a data folder.
    fn data_dir(self, home: &Path) -> Option<PathBuf> {
        self.relative_data_dir().map(|d| home.join(d))
    }

    /// Where [`detect`] looks for it, for people to read (`~/…`). Reads nothing from disk, so it
    /// can be shown before the user allows looking (#129).
    #[must_use]
    pub fn location(self) -> String {
        let dir = self.relative_data_dir().unwrap_or_default();
        match self {
            // Its records are in the game folder; its settings only say where that is.
            Self::WagoApp => format!(
                "~/{dir}/config.json (the game folder) and the .wago files in your AddOns folders"
            ),
            Self::CurseforgeApp => format!("~/{dir}/{CURSEFORGE_INSTANCES}"),
            Self::Lemonup => format!(
                "~/{dir}/state.sqlite and profiles/<name>/state.sqlite (its addon lists only)"
            ),
            Self::Cursebreaker => {
                "WTF/CurseBreaker.json in each game version folder (such as _retail_) of your \
                 WoW installs"
                    .to_owned()
            }
            _ => format!("~/{dir}"),
        }
    }
}

/// A manager found on this machine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundManager {
    pub manager: Manager,
    /// Its data folder. For CurseBreaker, the first of [`Self::game_dirs`].
    pub data_dir: PathBuf,
    /// The game version folders holding its records, for a manager that keeps them there
    /// (CurseBreaker). Empty for the others.
    pub game_dirs: Vec<PathBuf>,
}

/// Managers whose records exist under `home` or, for managers that keep them in the game, in one
/// of `game_dirs` (game version folders, such as `…/World of Warcraft/_retail_`).
#[must_use]
pub fn detect(home: &Path, game_dirs: &[PathBuf]) -> Vec<FoundManager> {
    Manager::ALL
        .into_iter()
        .filter_map(|manager| match manager.data_dir(home) {
            Some(data_dir) => manager.has_records(&data_dir).then_some(FoundManager {
                manager,
                data_dir,
                game_dirs: Vec::new(),
            }),
            None => {
                let mut found: Vec<PathBuf> = Vec::new();
                for dir in game_dirs {
                    if manager.has_records(dir) && !found.iter().any(|f| same_dir(f, dir)) {
                        found.push(dir.clone());
                    }
                }
                Some(FoundManager {
                    manager,
                    data_dir: found.first()?.clone(),
                    game_dirs: found,
                })
            }
        })
        .collect()
}

/// Reads a found manager's records.
///
/// # Errors
///
/// When its records can't be read or aren't in the expected format.
pub fn read(found: &FoundManager) -> Result<Vec<ImportedRecord>, ImportError> {
    match found.manager {
        Manager::Wowup | Manager::WowupCf => read_wowup(found),
        Manager::Instawow => read_instawow(found),
        Manager::WagoApp => read_wago_app(found),
        Manager::CurseforgeApp => read_curseforge_app(found),
        Manager::Cursebreaker => read_cursebreaker(found),
        Manager::Lemonup => read_lemonup(found),
    }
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
    #[error(
        "{file} is database version {found}; this version of Addonium reads version {supported}"
    )]
    UnsupportedVersion {
        file: String,
        found: i64,
        supported: i64,
    },
}

/// Explains why a manager's records couldn't be read, for players (#221). Leaves out file paths
/// and raw error text; the [`ImportError`] itself keeps them for logs and tests.
#[must_use]
pub fn explain(manager: Manager, error: &ImportError) -> ImportFailure {
    let name = manager.display_name();
    let by_hand = "confirm where each addon comes from yourself in the Addons pane";
    let (reason, advice) = match error {
        ImportError::Read { source, .. }
            if source.kind() == std::io::ErrorKind::PermissionDenied =>
        {
            (
                format!("Addonium isn\u{2019}t allowed to open {name}\u{2019}s files."),
                format!(
                    "Check that your user account can open {name}\u{2019}s folder and try again, or \
                 {by_hand}."
                ),
            )
        }
        ImportError::Read { .. } => (
            format!("Addonium couldn\u{2019}t open {name}\u{2019}s files."),
            format!("Quit {name} and try again, or {by_hand}."),
        ),
        ImportError::TooLarge { .. } => (
            format!(
                "{name}\u{2019}s files are much larger than expected, so Addonium didn\u{2019}t read them."
            ),
            format!("You can still {by_hand}."),
        ),
        ImportError::Format { .. } => (
            format!(
                "{name}\u{2019}s files aren\u{2019}t in a form Addonium understands. {name} may \
                 have changed how it stores them, or they may be damaged."
            ),
            format!("Update Addonium, or {by_hand}."),
        ),
        ImportError::UnsupportedVersion {
            found, supported, ..
        } if found > supported => (
            format!("{name}\u{2019}s database is a newer version than Addonium understands."),
            format!("Update Addonium, or {by_hand}."),
        ),
        ImportError::UnsupportedVersion { .. } => (
            format!("{name}\u{2019}s database is an older version than Addonium understands."),
            format!("Update {name} and open it once, or {by_hand}."),
        ),
    };
    ImportFailure {
        manager: name.to_owned(),
        reason,
        advice,
    }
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
    /// Projects it recorded by slug rather than ID (Wago, Tukui): matching resolves them through
    /// the source, and drops any it can't (#201).
    pub slugs: Vec<(Source, String)>,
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
    read_capped_to(path, MAX_FILE_BYTES)
}

fn read_capped_to(path: &Path, cap: u64) -> Result<Vec<u8>, ImportError> {
    let file = path.display().to_string();
    let meta = fs::metadata(path).map_err(|source| ImportError::Read {
        file: file.clone(),
        source,
    })?;
    if meta.len() > cap {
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

/// WowUp's provider names for the sources Addonium supports. Others (`WowUpHub`, `Unknown`, …)
/// are skipped.
fn wowup_source(provider: &str) -> Option<Source> {
    match provider {
        "Curse" | "CurseForge" => Some(Source::Curseforge),
        "Wago" => Some(Source::Wago),
        "WowInterface" | "WoWInterface" => Some(Source::Wowinterface),
        "GitHub" => Some(Source::Github),
        "TukUI" => Some(Source::Tukui),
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
    let addons: BTreeMap<String, WowupAddon> = serde_json::from_slice(&read_capped(&path)?)
        .map_err(|e| ImportError::Format {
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
            slugs: Vec::new(),
            url: addon.external_url.filter(|u| u.starts_with("https://")),
            channel: wowup_channel(addon.external_channel.as_deref()),
        });
    }
    Ok(records)
}

// ---- instawow (only the fields used) ----

/// The package database version this reader knows (`PRAGMA user_version`).
const INSTAWOW_DB_VERSION: i64 = 1;

/// A profile's `config.json`.
#[derive(Deserialize)]
struct InstawowProfile {
    addon_dir: String,
}

/// Profile folders that have a package database, by name.
fn instawow_profiles(data_dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(data_dir.join("profiles")) else {
        return Vec::new();
    };
    let mut found: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.join("db.sqlite").is_file() && p.join("config.json").is_file())
        .collect();
    found.sort();
    found
}

/// The game version folder for an AddOns folder: `…/_retail_/Interface/AddOns` → `…/_retail_`.
fn game_dir_of_addons(addon_dir: &Path) -> Option<PathBuf> {
    let mut parts = addon_dir.components().rev();
    let addons = parts.next()?.as_os_str().to_str()?;
    let interface = parts.next()?.as_os_str().to_str()?;
    (addons.eq_ignore_ascii_case("AddOns") && interface.eq_ignore_ascii_case("Interface"))
        .then(|| addon_dir.parent()?.parent().map(Path::to_path_buf))
        .flatten()
}

/// The Addonium source and project ID for an instawow package. GitHub packages keep the
/// repository's numeric ID in `id` and `owner/repo` (lowercased) in `slug`.
fn instawow_id(source: &str, id: &str, slug: &str) -> Option<(Source, String)> {
    let id = id.trim();
    match source {
        "curse" => Some((Source::Curseforge, id.to_owned())),
        "wowi" => Some((Source::Wowinterface, id.to_owned())),
        "wago" => Some((Source::Wago, id.to_owned())),
        "github" => addonium_sources::github::repo_path(slug).map(|r| (Source::Github, r)),
        "tukui" => Some((Source::Tukui, id.to_owned())),
        // `instawow` is its own WeakAuras companion.
        _ => None,
    }
    .filter(|(_, id)| !id.is_empty())
}

/// The version as players know it. instawow writes CurseForge versions as
/// `<display name>_<file ID>`.
fn instawow_version(source: &str, version: &str) -> Option<String> {
    let version = match (source, version.rsplit_once('_')) {
        ("curse", Some((name, file)))
            if !file.is_empty() && file.bytes().all(|b| b.is_ascii_digit()) =>
        {
            name
        }
        _ => version,
    };
    Some(version.trim().to_owned()).filter(|v| !v.is_empty())
}

/// Reads instawow's profiles: each profile is one game version, with its own package database.
///
/// # Errors
///
/// When a profile's files can't be read or aren't in instawow's format.
pub fn read_instawow(found: &FoundManager) -> Result<Vec<ImportedRecord>, ImportError> {
    let mut records = Vec::new();
    for profile in instawow_profiles(&found.data_dir) {
        let config = profile.join("config.json");
        let parsed: InstawowProfile =
            serde_json::from_slice(&read_capped(&config)?).map_err(|e| ImportError::Format {
                file: config.display().to_string(),
                detail: e.to_string(),
            })?;
        let game_dir = game_dir_of_addons(Path::new(&parsed.addon_dir));
        records.extend(read_instawow_db(
            &profile.join("db.sqlite"),
            game_dir.as_deref(),
        )?);
    }
    Ok(records)
}

/// Opens a private copy of another manager's SQLite database, made with its write-ahead log in
/// a temporary folder: the manager may be running, so the live files are never opened. Refuses a
/// database whose `PRAGMA user_version` isn't `supported`. The copy lasts as long as the folder
/// returned with it.
fn open_copy(
    db: &Path,
    supported: i64,
) -> Result<(tempfile::TempDir, rusqlite::Connection), ImportError> {
    let file = db.display().to_string();
    let format = |detail: String| ImportError::Format {
        file: file.clone(),
        detail,
    };
    let read_err = |source: std::io::Error| ImportError::Read {
        file: file.clone(),
        source,
    };
    let copy = tempfile::tempdir().map_err(read_err)?;
    for suffix in ["", "-wal"] {
        let from = PathBuf::from(format!("{}{suffix}", db.display()));
        if !from.is_file() {
            continue;
        }
        if fs::metadata(&from).map_err(read_err)?.len() > MAX_FILE_BYTES {
            return Err(ImportError::TooLarge { file: file.clone() });
        }
        fs::copy(&from, copy.path().join(format!("db.sqlite{suffix}"))).map_err(read_err)?;
    }
    let conn = rusqlite::Connection::open(copy.path().join("db.sqlite"))
        .map_err(|e| format(e.to_string()))?;
    let version: i64 = conn
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .map_err(|e| format(e.to_string()))?;
    if version != supported {
        return Err(ImportError::UnsupportedVersion {
            file,
            found: version,
            supported,
        });
    }
    Ok((copy, conn))
}

/// Reads one profile's database from a private copy: instawow may be running, and its database
/// uses a write-ahead log, so the live files are never opened.
fn read_instawow_db(
    db: &Path,
    game_dir: Option<&Path>,
) -> Result<Vec<ImportedRecord>, ImportError> {
    let file = db.display().to_string();
    let format = |detail: String| ImportError::Format {
        file: file.clone(),
        detail,
    };
    let (_copy, conn) = open_copy(db, INSTAWOW_DB_VERSION)?;
    let mut packages = conn
        .prepare(
            "SELECT p.source, p.id, p.slug, p.name, p.url, p.version,
                    COALESCE(o.any_release_type, 0)
             FROM pkg p
             LEFT JOIN pkg_options o ON o.pkg_source = p.source AND o.pkg_id = p.id
             ORDER BY p.source, p.id",
        )
        .map_err(|e| format(e.to_string()))?;
    let mut folders = conn
        .prepare("SELECT name FROM pkg_folder WHERE pkg_source = ?1 AND pkg_id = ?2 ORDER BY name")
        .map_err(|e| format(e.to_string()))?;
    let rows = packages
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, bool>(6)?,
            ))
        })
        .map_err(|e| format(e.to_string()))?;
    let mut records = Vec::new();
    for row in rows {
        let (source, id, slug, name, url, version, any_release_type) =
            row.map_err(|e| format(e.to_string()))?;
        let Some(ids) = instawow_id(&source, &id, &slug) else {
            continue;
        };
        let names: Vec<String> = folders
            .query_map([&source, &id], |r| r.get::<_, String>(0))
            .map_err(|e| format(e.to_string()))?
            .collect::<Result<_, _>>()
            .map_err(|e| format(e.to_string()))?;
        if names.is_empty() {
            continue;
        }
        records.push(ImportedRecord {
            manager: Manager::Instawow,
            game_dir: game_dir.map(Path::to_path_buf),
            name,
            folders: names,
            installed_version: instawow_version(&source, &version),
            ids: vec![ids],
            slugs: Vec::new(),
            url: Some(url).filter(|u| u.starts_with("https://")),
            // "Any release type" lets instawow install prereleases.
            channel: if any_release_type {
                Channel::Beta
            } else {
                Channel::Stable
            },
        });
    }
    Ok(records)
}

/// instawow's settings file: only the access tokens are deserialised.
#[derive(Deserialize)]
struct InstawowSettings {
    #[serde(default)]
    access_tokens: Option<InstawowTokens>,
}

#[derive(Deserialize)]
struct InstawowTokens {
    #[serde(default)]
    cfcore: Option<String>,
    #[serde(default)]
    wago_addons: Option<String>,
    #[serde(default)]
    github: Option<String>,
}

/// The source keys instawow keeps, as [`Secret`](addonium_sources::Secret)s, for the user's
/// explicit **Import keys from instawow** (#152). Reads instawow's settings file under `home` and
/// nothing else. Empty values are left out. Nothing is validated or stored here.
///
/// # Errors
///
/// When the file can't be read or isn't JSON of the expected shape. The error never quotes the
/// file: serde's messages can contain values, and here the values are keys.
pub fn instawow_keys(home: &Path) -> Result<Vec<(Source, addonium_sources::Secret)>, ImportError> {
    let path = home.join(INSTAWOW_DATA_DIR).join("config.json");
    let file = path.display().to_string();
    let settings: InstawowSettings =
        serde_json::from_slice(&read_capped(&path)?).map_err(|_| ImportError::Format {
            file,
            detail: "its access tokens couldn't be read".to_owned(),
        })?;
    let Some(tokens) = settings.access_tokens else {
        return Ok(Vec::new());
    };
    Ok([
        (Source::Curseforge, tokens.cfcore),
        (Source::Wago, tokens.wago_addons),
        (Source::Github, tokens.github),
    ]
    .into_iter()
    .filter_map(|(source, value)| {
        let value = value?.trim().to_owned();
        (!value.is_empty()).then(|| (source, addonium_sources::Secret::new(value)))
    })
    .collect())
}

/// The Wago App's settings: only where the game is (`state.gameInstallation`). Other settings
/// aren't kept.
#[derive(Deserialize)]
struct WagoAppConfig {
    #[serde(rename = "app-preferences-storage")]
    storage: WagoAppStorage,
}

#[derive(Deserialize)]
struct WagoAppStorage {
    state: WagoAppState,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WagoAppState {
    game_installation: WagoAppInstallation,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WagoAppInstallation {
    wow_path: Option<String>,
    /// Folders chosen for single game versions. Not seen filled in yet: string values are taken
    /// as game version folders, anything else is ignored.
    #[serde(default)]
    game_version_paths: serde_json::Map<String, serde_json::Value>,
}

/// The `.wago` file the Wago App writes into each addon folder it installs.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WagoMarker {
    addon_id: String,
    version: Option<String>,
}

/// `.wago` files are a few dozen bytes; anything larger isn't one.
const MAX_MARKER_BYTES: u64 = 4096;

/// Game version folders under the Wago App's WoW folder (`_retail_`, `_classic_era_`, …) and
/// any it was given one by one.
fn wago_game_dirs(installation: &WagoAppInstallation) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Some(wow) = installation.wow_path.as_deref().filter(|p| !p.is_empty())
        && let Ok(entries) = fs::read_dir(wow)
    {
        dirs.extend(
            entries
                .filter_map(Result::ok)
                .filter(|e| {
                    e.file_name()
                        .to_str()
                        .is_some_and(|n| n.len() > 2 && n.starts_with('_') && n.ends_with('_'))
                })
                .map(|e| e.path()),
        );
    }
    dirs.extend(
        installation
            .game_version_paths
            .values()
            .filter_map(serde_json::Value::as_str)
            .map(PathBuf::from),
    );
    dirs.retain(|d| d.join("Interface/AddOns").is_dir());
    dirs.sort();
    dirs.dedup_by(|a, b| same_dir(a, b));
    dirs
}

/// A Wago project ID: short and alphanumeric (`xZKxjQNk`).
fn wago_id(id: &str) -> Option<String> {
    let id = id.trim();
    (!id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_alphanumeric()))
        .then(|| id.to_owned())
}

/// Reads the Wago App's records: the WoW folder from its settings, then the `.wago` file in each
/// addon folder of every game version there. Folders with the same Wago ID are one addon. A
/// `.wago` file that isn't in the expected format is skipped: it says nothing about the others.
///
/// # Errors
///
/// When its settings can't be read or aren't in the expected format.
pub fn read_wago_app(found: &FoundManager) -> Result<Vec<ImportedRecord>, ImportError> {
    let config = found.data_dir.join("config.json");
    let parsed: WagoAppConfig =
        serde_json::from_slice(&read_capped(&config)?).map_err(|e| ImportError::Format {
            file: config.display().to_string(),
            detail: e.to_string(),
        })?;
    let mut records = Vec::new();
    for game_dir in wago_game_dirs(&parsed.storage.state.game_installation) {
        let Ok(entries) = fs::read_dir(game_dir.join("Interface/AddOns")) else {
            continue;
        };
        // Wago ID → (folders, version).
        let mut addons: BTreeMap<String, (Vec<String>, Option<String>)> = BTreeMap::new();
        for entry in entries.filter_map(Result::ok) {
            // Dot folders are staging (`.addonium`), not addons.
            let Some(folder) = entry
                .file_name()
                .to_str()
                .filter(|n| !n.starts_with('.'))
                .map(str::to_owned)
            else {
                continue;
            };
            let marker = entry.path().join(".wago");
            let Ok(meta) = fs::metadata(&marker) else {
                continue;
            };
            if !meta.is_file() || meta.len() > MAX_MARKER_BYTES {
                continue;
            }
            let Some(parsed) = fs::read(&marker)
                .ok()
                .and_then(|b| serde_json::from_slice::<WagoMarker>(&b).ok())
            else {
                continue;
            };
            let Some(id) = wago_id(&parsed.addon_id) else {
                continue;
            };
            let version = parsed
                .version
                .map(|v| v.trim().to_owned())
                .filter(|v| !v.is_empty());
            let addon = addons.entry(id).or_default();
            addon.0.push(folder);
            if addon.1.is_none() {
                addon.1 = version;
            }
        }
        for (id, (mut folders, installed_version)) in addons {
            // The main folder is the shortest name (`Questie` before `QuestieDB`).
            folders.sort_by(|a, b| a.len().cmp(&b.len()).then_with(|| a.cmp(b)));
            records.push(ImportedRecord {
                manager: Manager::WagoApp,
                game_dir: Some(game_dir.clone()),
                name: folders[0].clone(),
                folders,
                installed_version,
                ids: vec![(Source::Wago, id)],
                slugs: Vec::new(),
                url: None,
                channel: Channel::Stable,
            });
        }
    }
    Ok(records)
}

/// The CurseForge app's record of game installs and their addons, under its data folder. Its
/// other files (cookies, `storage.json`, …) are never opened.
const CURSEFORGE_INSTANCES: &str = "agent/GameInstances/AddonGameInstance.json";

/// It lists every file of every addon, so it's large: about 4.6 MB for 24 addons.
const MAX_CURSEFORGE_BYTES: u64 = 512 * 1024 * 1024;

/// One game install in `AddonGameInstance.json` (only the fields used).
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CurseforgeInstance {
    /// 1 is World of Warcraft.
    #[serde(rename = "gameTypeID")]
    game_type_id: Option<u64>,
    /// The game version folder, for example `/Applications/World of Warcraft/_retail_/`.
    install_path: Option<String>,
    /// 1 release, 2 beta, 3 alpha.
    preference_release_type: Option<u8>,
    #[serde(default)]
    installed_addons: Vec<CurseforgeAddon>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CurseforgeAddon {
    #[serde(rename = "addonID")]
    addon_id: Option<u64>,
    name: Option<String>,
    /// The app guessed: not exact enough to establish identity.
    #[serde(default)]
    is_fuzzy_match: bool,
    #[serde(rename = "webSiteURL")]
    web_site_url: Option<String>,
    preference_release_type: Option<u8>,
    installed_file: Option<CurseforgeFile>,
}

#[derive(Deserialize)]
struct CurseforgeFile {
    #[serde(default)]
    modules: Vec<CurseforgeModule>,
    #[serde(rename = "displayName")]
    display_name: Option<String>,
}

#[derive(Deserialize)]
struct CurseforgeModule {
    foldername: String,
}

fn curseforge_channel(release_type: Option<u8>) -> Channel {
    match release_type {
        Some(2) => Channel::Beta,
        Some(3) => Channel::Alpha,
        _ => Channel::Stable,
    }
}

/// Reads the CurseForge app's `AddonGameInstance.json`: its WoW installs and, for each, the
/// addons it installed or recognised, with project ID and folders. Records the app only guessed
/// (`isFuzzyMatch`) are left out. Download URLs and other API data in the file are skipped
/// without being kept.
///
/// # Errors
///
/// When the file can't be read or isn't in the expected format.
pub fn read_curseforge_app(found: &FoundManager) -> Result<Vec<ImportedRecord>, ImportError> {
    let path = found.data_dir.join(CURSEFORGE_INSTANCES);
    let instances: Vec<CurseforgeInstance> =
        serde_json::from_slice(&read_capped_to(&path, MAX_CURSEFORGE_BYTES)?).map_err(|e| {
            ImportError::Format {
                file: path.display().to_string(),
                detail: e.to_string(),
            }
        })?;
    let mut records = Vec::new();
    for instance in instances {
        if instance.game_type_id != Some(1) {
            continue;
        }
        let game_dir = instance
            .install_path
            .as_deref()
            .map(|p| p.trim_end_matches(['/', '\\']))
            .filter(|p| !p.is_empty())
            .map(PathBuf::from);
        for addon in instance.installed_addons {
            let (Some(id), Some(file)) = (addon.addon_id, addon.installed_file) else {
                continue;
            };
            if addon.is_fuzzy_match || id == 0 {
                continue;
            }
            let folders: Vec<String> = file
                .modules
                .into_iter()
                .map(|m| m.foldername.trim().to_owned())
                .filter(|f| !f.is_empty() && !f.contains(['/', '\\']))
                .collect();
            if folders.is_empty() {
                continue;
            }
            records.push(ImportedRecord {
                manager: Manager::CurseforgeApp,
                game_dir: game_dir.clone(),
                name: addon
                    .name
                    .map(|n| n.trim().to_owned())
                    .filter(|n| !n.is_empty())
                    .unwrap_or_else(|| folders[0].clone()),
                installed_version: file
                    .display_name
                    .map(|v| v.trim().to_owned())
                    .filter(|v| !v.is_empty()),
                folders,
                ids: vec![(Source::Curseforge, id.to_string())],
                slugs: Vec::new(),
                url: addon.web_site_url,
                channel: curseforge_channel(
                    addon
                        .preference_release_type
                        .or(instance.preference_release_type),
                ),
            });
        }
    }
    Ok(records)
}

// ---- CurseBreaker (only the fields used) ----

/// Where CurseBreaker keeps its records in a game version folder: `WTF/CurseBreaker.json`, or,
/// from builds before it moved the file, the game version folder itself.
fn cursebreaker_file(game_dir: &Path) -> Option<PathBuf> {
    ["WTF/CurseBreaker.json", "CurseBreaker.json"]
        .into_iter()
        .map(|f| game_dir.join(f))
        .find(|p| p.is_file())
}

/// CurseBreaker's file: only `Addons` is deserialised. The file also holds the user's Wago,
/// WeakAuras and GitHub keys and account names; serde skips them while parsing (as
/// `IgnoredAny`), so they're never kept, and can't appear in an error.
#[derive(Deserialize)]
struct CursebreakerFile {
    #[serde(rename = "Addons")]
    addons: Vec<serde_json::Value>,
}

/// One entry of `Addons` (its checksums aren't used).
#[derive(Deserialize)]
struct CursebreakerAddon {
    #[serde(rename = "Name", default)]
    name: Option<String>,
    #[serde(rename = "URL")]
    url: String,
    /// A string; very old files may hold a number or null.
    #[serde(rename = "Version", default)]
    version: Option<serde_json::Value>,
    #[serde(rename = "Directories", default)]
    directories: Vec<String>,
    /// Wago's release channel: 1 beta, 2 alpha; `true` in old files.
    #[serde(rename = "Development", default)]
    development: Option<serde_json::Value>,
}

/// A project as CurseBreaker records it.
#[derive(Debug, PartialEq, Eq)]
enum RecordedProject {
    Id(Source, String),
    Slug(Source, String),
}

/// A slug as Wago and Tukui spell them: letters, digits, `-` and `_`.
fn slug(text: &str) -> Option<String> {
    let text = text.trim();
    (!text.is_empty()
        && text.len() <= 64
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        && text.bytes().any(|b| b.is_ascii_alphanumeric()))
    .then(|| text.to_owned())
}

/// A WoWInterface project ID from a project page's URL (`…/downloads/info12345-Name.html`,
/// `…/downloads/fileinfo.php?id=12345`): the first run of digits after `/downloads/`.
pub(crate) fn wowinterface_id(url: &str) -> Option<String> {
    let url = url.trim();
    let rest = [
        "https://www.wowinterface.com/downloads/",
        "https://wowinterface.com/downloads/",
    ]
    .into_iter()
    .find_map(|prefix| {
        url.get(..prefix.len())
            .filter(|p| p.eq_ignore_ascii_case(prefix))
            .map(|_| &url[prefix.len()..])
    })?;
    let start = rest.find(|c: char| c.is_ascii_digit())?;
    let digits: String = rest[start..]
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    digits
        .parse::<u64>()
        .ok()
        .filter(|id| *id > 0)
        .map(|id| id.to_string())
}

/// The project a CurseBreaker `URL` names. Projects it resolves through its own online
/// configuration (`<name>:dev`) and sources it no longer supports (CurseForge, the old
/// tukui.org pages, Townlong Yak) give `None`.
fn cursebreaker_project(url: &str) -> Option<RecordedProject> {
    let url = url.trim().trim_end_matches('/');
    if let Some(rest) = url.strip_prefix("https://addons.wago.io/addons/") {
        let first = rest.split(['/', '?', '#']).next()?;
        return slug(first).map(|s| RecordedProject::Slug(Source::Wago, s));
    }
    if url.starts_with("https://github.com/") {
        return addonium_sources::github::repo_path(url)
            .map(|r| RecordedProject::Id(Source::Github, r));
    }
    if let Some(id) = wowinterface_id(url) {
        return Some(RecordedProject::Id(Source::Wowinterface, id));
    }
    match url.to_ascii_lowercase().as_str() {
        name @ ("elvui" | "tukui") => Some(RecordedProject::Slug(Source::Tukui, name.to_owned())),
        _ => None,
    }
}

/// Whether a folder name another manager recorded is a plain addon folder name: what the install
/// crate accepts (one path component, not hidden, so not `.` or `..`) and no control characters.
fn recorded_folder_name(name: &str) -> bool {
    addonium_install::is_folder_name(name) && !name.chars().any(char::is_control)
}

fn cursebreaker_channel(development: Option<&serde_json::Value>) -> Channel {
    match development {
        Some(serde_json::Value::Bool(true)) => Channel::Beta,
        Some(v) => match v.as_u64() {
            Some(1) => Channel::Beta,
            Some(2) => Channel::Alpha,
            _ => Channel::Stable,
        },
        None => Channel::Stable,
    }
}

/// Reads CurseBreaker's file in each game version folder it was found in. An entry that isn't
/// in the expected shape, names a project Addonium can't use, or lists no folders is skipped.
///
/// # Errors
///
/// When a file can't be read or isn't CurseBreaker's format. The error gives the line and
/// column only, never a value: the file holds keys.
pub fn read_cursebreaker(found: &FoundManager) -> Result<Vec<ImportedRecord>, ImportError> {
    let mut records = Vec::new();
    for game_dir in &found.game_dirs {
        let Some(path) = cursebreaker_file(game_dir) else {
            continue;
        };
        let parsed: CursebreakerFile = {
            let bytes = read_capped(&path)?;
            serde_json::from_slice(&bytes).map_err(|e| ImportError::Format {
                file: path.display().to_string(),
                detail: format!(
                    "not CurseBreaker's addon list (line {}, column {})",
                    e.line(),
                    e.column()
                ),
            })?
        };
        for entry in parsed.addons {
            let Ok(addon) = serde_json::from_value::<CursebreakerAddon>(entry) else {
                continue;
            };
            let Some(project) = cursebreaker_project(&addon.url) else {
                continue;
            };
            let mut folders: Vec<String> = Vec::new();
            for folder in addon.directories {
                let folder = folder.trim();
                if recorded_folder_name(folder)
                    && !folders.iter().any(|f| f.eq_ignore_ascii_case(folder))
                {
                    folders.push(folder.to_owned());
                }
            }
            if folders.is_empty() {
                continue;
            }
            let (ids, slugs) = match project {
                RecordedProject::Id(source, id) => (vec![(source, id)], Vec::new()),
                RecordedProject::Slug(source, slug) => (Vec::new(), vec![(source, slug)]),
            };
            let installed_version = match addon.version {
                Some(serde_json::Value::String(v)) => Some(v.trim().to_owned()),
                Some(serde_json::Value::Number(n)) => Some(n.to_string()),
                _ => None,
            }
            .filter(|v| !v.is_empty());
            records.push(ImportedRecord {
                manager: Manager::Cursebreaker,
                game_dir: Some(game_dir.clone()),
                name: addon
                    .name
                    .map(|n| n.trim().to_owned())
                    .filter(|n| !n.is_empty())
                    .unwrap_or_else(|| folders[0].clone()),
                folders,
                installed_version,
                ids,
                slugs,
                url: Some(addon.url.trim().to_owned()).filter(|u| u.starts_with("https://")),
                channel: cursebreaker_channel(addon.development.as_ref()),
            });
        }
    }
    Ok(records)
}

// ---- LemonUp (only the fields used) ----

/// The database version this reader knows (`PRAGMA user_version`).
const LEMONUP_DB_VERSION: i64 = 6;

/// Each profile's database: the default profile's in the data folder itself, then the others'
/// in `profiles/<name>/`, by name.
fn lemonup_databases(data_dir: &Path) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = Vec::new();
    let default = data_dir.join("state.sqlite");
    if default.is_file() {
        found.push(default);
    }
    if let Ok(entries) = fs::read_dir(data_dir.join("profiles")) {
        let mut others: Vec<PathBuf> = entries
            .filter_map(Result::ok)
            .map(|e| e.path().join("state.sqlite"))
            .filter(|p| p.is_file())
            .collect();
        others.sort();
        found.extend(others);
    }
    found
}

/// One entry of `owned_folders`.
#[derive(Deserialize)]
struct LemonupOwnedFolder {
    name: String,
}

/// The project a LemonUp row names, from its `source` and `source_url`. Wago and Tukui pages
/// name the project by slug (Wago's may give the ID, which resolves the same way). Manual
/// installs and sources this version doesn't know give `None`.
fn lemonup_project(source: &str, url: &str) -> Option<RecordedProject> {
    let url = url.trim().trim_end_matches('/');
    let first_segment = |prefixes: &[&str]| {
        prefixes.iter().find_map(|prefix| {
            url.get(..prefix.len())
                .filter(|p| p.eq_ignore_ascii_case(prefix))
                .and_then(|_| url[prefix.len()..].split(['/', '?', '#']).next())
                .and_then(slug)
        })
    };
    match source {
        "github" => {
            addonium_sources::github::repo_path(url).map(|r| RecordedProject::Id(Source::Github, r))
        }
        "wowinterface" => {
            wowinterface_id(url).map(|id| RecordedProject::Id(Source::Wowinterface, id))
        }
        "wago" => first_segment(&["https://addons.wago.io/addons/"])
            .map(|s| RecordedProject::Slug(Source::Wago, s)),
        "tukui" => first_segment(&["https://tukui.org/", "https://www.tukui.org/"])
            .map(|s| RecordedProject::Slug(Source::Tukui, s.to_ascii_lowercase())),
        _ => None,
    }
}

/// Reads LemonUp's profiles: each manages one AddOns folder, with its own database.
///
/// # Errors
///
/// When a profile's database can't be read, isn't LemonUp's, or is another version.
pub fn read_lemonup(found: &FoundManager) -> Result<Vec<ImportedRecord>, ImportError> {
    let mut records = Vec::new();
    for db in lemonup_databases(&found.data_dir) {
        records.extend(read_lemonup_db(&db)?);
    }
    Ok(records)
}

/// Reads one profile's database from a private copy. The AddOns folder is the one LemonUp bound
/// the database to (`lemonup_meta.bound_addon_dir`); a profile without one is skipped, since its
/// folder is only in the profile's `config.toml`, which also holds keys and is never opened. A
/// row that isn't in the expected shape is skipped.
fn read_lemonup_db(db: &Path) -> Result<Vec<ImportedRecord>, ImportError> {
    let file = db.display().to_string();
    let format = |detail: String| ImportError::Format {
        file: file.clone(),
        detail,
    };
    let (_copy, conn) = open_copy(db, LEMONUP_DB_VERSION)?;
    let has_meta: bool = conn
        .query_row(
            "SELECT COUNT(*) > 0 FROM sqlite_master WHERE type = 'table' AND name = 'lemonup_meta'",
            [],
            |r| r.get(0),
        )
        .map_err(|e| format(e.to_string()))?;
    let bound: Option<String> = if has_meta {
        conn.query_row(
            "SELECT value FROM lemonup_meta WHERE key = 'bound_addon_dir'",
            [],
            |r| r.get::<_, Option<String>>(0),
        )
        .or_else(|e| match e {
            rusqlite::Error::QueryReturnedNoRows => Ok(None),
            other => Err(other),
        })
        .map_err(|e| format(e.to_string()))?
    } else {
        None
    };
    let Some(game_dir) = bound.and_then(|b| game_dir_of_addons(Path::new(b.trim()))) else {
        return Ok(Vec::new());
    };
    let mut rows = conn
        .prepare(
            "SELECT name, folder, owned_folders, source, source_url, source_name, version,
                    git_commit, release_tag
             FROM addons WHERE source <> 'manual' ORDER BY folder",
        )
        .map_err(|e| format(e.to_string()))?;
    // Every column as optional text: a value of another type counts as missing.
    let text = |r: &rusqlite::Row<'_>, i: usize| {
        r.get::<_, Option<String>>(i)
            .ok()
            .flatten()
            .map(|v| v.trim().to_owned())
            .filter(|v| !v.is_empty())
    };
    let all: Vec<[Option<String>; 9]> = rows
        .query_map([], |r| Ok(std::array::from_fn(|i| text(r, i))))
        .map_err(|e| format(e.to_string()))?
        .filter_map(Result::ok)
        .collect();
    let mut records = Vec::new();
    for [
        name,
        folder,
        owned,
        source,
        url,
        source_name,
        version,
        git_commit,
        release_tag,
    ] in all
    {
        let (Some(folder), Some(source), Some(url)) = (folder, source, url) else {
            continue;
        };
        let Some(project) = lemonup_project(&source, &url) else {
            continue;
        };
        if !recorded_folder_name(&folder) {
            continue;
        }
        let mut folders = vec![folder];
        let owned: Vec<LemonupOwnedFolder> = owned
            .and_then(|o| serde_json::from_str(&o).ok())
            .unwrap_or_default();
        for owned in owned {
            let name = owned.name.trim();
            if recorded_folder_name(name) && !folders.iter().any(|f| f.eq_ignore_ascii_case(name)) {
                folders.push(name.to_owned());
            }
        }
        let (ids, slugs) = match project {
            RecordedProject::Id(source, id) => (vec![(source, id)], Vec::new()),
            RecordedProject::Slug(source, slug) => (Vec::new(), vec![(source, slug)]),
        };
        // A GitHub release install keeps its tag; one from the source code keeps a commit, and
        // its version is the TOC's.
        let installed_version = match (source.as_str(), &git_commit, release_tag) {
            ("github", None, Some(tag)) => Some(tag),
            _ => version,
        };
        records.push(ImportedRecord {
            manager: Manager::Lemonup,
            game_dir: Some(game_dir.clone()),
            name: source_name.or(name).unwrap_or_else(|| folders[0].clone()),
            folders,
            installed_version,
            ids,
            slugs,
            url: Some(url).filter(|u| u.starts_with("https://")),
            // LemonUp keeps no channel per addon.
            channel: Channel::Stable,
        });
    }
    Ok(records)
}

/// The records for one game version folder, from every manager found under `home` or in that
/// folder, and the managers that couldn't be read (their records are left out).
#[must_use]
pub fn records_for(
    home: &Path,
    game_dir: &Path,
) -> (Vec<ImportedRecord>, Vec<(Manager, ImportError)>) {
    let mut records = Vec::new();
    let mut failures = Vec::new();
    for found in detect(home, &[game_dir.to_path_buf()]) {
        match read(&found) {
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

    fn copy_tree(from: &Path, to: &Path) {
        for entry in fs::read_dir(from).expect("read fixture dir") {
            let entry = entry.expect("entry");
            let target = to.join(entry.file_name());
            if entry.file_type().expect("type").is_dir() {
                fs::create_dir_all(&target).expect("mkdir");
                copy_tree(&entry.path(), &target);
            } else {
                fs::copy(entry.path(), &target).expect("copy");
            }
        }
    }

    #[test]
    fn reads_the_wago_apps_wago_files() {
        let (dir, wow) = home();
        let found = detect(dir.path(), &game_dirs(&wow));
        let wago = found
            .iter()
            .find(|f| f.manager == Manager::WagoApp)
            .expect("found");
        let records = read(wago).expect("read");
        let retail = wow.join("_retail_");
        type Summary = (
            String,
            Vec<String>,
            Option<String>,
            Vec<(Source, String)>,
            bool,
        );
        let summary: Vec<Summary> = records
            .iter()
            .map(|r| {
                (
                    r.name.clone(),
                    r.folders.clone(),
                    r.installed_version.clone(),
                    r.ids.clone(),
                    r.game_dir.as_deref() == Some(retail.as_path()),
                )
            })
            .collect();
        assert_eq!(
            summary,
            vec![
                (
                    "ExampleBags".to_owned(),
                    vec!["ExampleBags".to_owned()],
                    Some("2.3.9-Release".to_owned()),
                    vec![(Source::Wago, "exBags02".to_owned())],
                    false
                ),
                (
                    "ExampleBags".to_owned(),
                    vec!["ExampleBags".to_owned()],
                    Some("2.4.0-Release".to_owned()),
                    vec![(Source::Wago, "exBags02".to_owned())],
                    true
                ),
                (
                    "ExampleQuest".to_owned(),
                    vec!["ExampleQuest".to_owned(), "ExampleQuestDB".to_owned()],
                    Some("v3.1.0".to_owned()),
                    vec![(Source::Wago, "exQuest01".to_owned())],
                    true
                ),
            ],
            "malformed files and IDs are skipped, and folders sharing an ID are one addon"
        );
        assert!(records.iter().all(|r| r.manager == Manager::WagoApp));
        let (for_retail, failures) = records_for(dir.path(), &retail);
        assert!(failures.is_empty(), "{failures:?}");
        assert_eq!(
            for_retail
                .iter()
                .filter(|r| r.manager == Manager::WagoApp)
                .count(),
            2
        );
    }

    #[test]
    fn reads_the_curseforge_apps_installs() {
        let (dir, wow) = home();
        let found = detect(dir.path(), &game_dirs(&wow));
        let cf = found
            .iter()
            .find(|f| f.manager == Manager::CurseforgeApp)
            .expect("found");
        let records = read(cf).expect("read");
        let forever = wow.join("_forever_");
        assert_eq!(
            records
                .iter()
                .map(|r| (
                    r.name.as_str(),
                    r.folders.clone(),
                    r.installed_version.as_deref(),
                    r.ids.clone(),
                    r.channel,
                    r.url.as_deref(),
                    r.game_dir.as_deref() == Some(forever.as_path()),
                ))
                .collect::<Vec<_>>(),
            vec![
                (
                    "Example Raid Timers",
                    vec![
                        "ExampleRaidTimers".to_owned(),
                        "ExampleRaidTimers-Options".to_owned()
                    ],
                    None,
                    vec![(Source::Curseforge, "900001".to_owned())],
                    Channel::Stable,
                    Some("https://www.curseforge.com/wow/addons/example-raid-timers"),
                    true
                ),
                (
                    "Example Map Notes",
                    vec!["ExampleMapNotes".to_owned()],
                    Some("2.0.0-beta1"),
                    vec![(Source::Curseforge, "900002".to_owned())],
                    Channel::Beta,
                    Some("https://www.curseforge.com/wow/addons/example-map-notes"),
                    true
                ),
            ],
            "fuzzy matches, records without a file, bad folders and other games are skipped"
        );
        assert!(
            Manager::CurseforgeApp
                .location()
                .ends_with("CurseForge/agent/GameInstances/AddonGameInstance.json")
        );
    }

    #[test]
    fn the_wago_apps_location_names_the_wago_files() {
        assert!(Manager::WagoApp.location().contains(".wago files"));
    }

    /// The fake WoW install's game version folders.
    fn game_dirs(wow: &Path) -> Vec<PathBuf> {
        vec![wow.join("_retail_"), wow.join("_forever_")]
    }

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
        // The Wago App: its settings, and `.wago` files in the WoW install's addon folders.
        let wago = dir.path().join("Library/Application Support/wago-app");
        fs::create_dir_all(&wago).expect("data dir");
        let config = fs::read_to_string(fixtures.join("wagoapp/config.json"))
            .expect("config")
            .replace("{WOW}", &wow.display().to_string().replace('\\', "/"));
        fs::write(wago.join("config.json"), config).expect("write");
        copy_tree(&fixtures.join("wagoapp/game"), &wow);
        // The CurseForge app: its game installs file only.
        let cf = dir
            .path()
            .join("Library/Application Support/CurseForge/agent/GameInstances");
        fs::create_dir_all(&cf).expect("data dir");
        let instances = fs::read_to_string(fixtures.join("curseforgeapp/AddonGameInstance.json"))
            .expect("instances")
            .replace("{WOW}", &wow.display().to_string().replace('\\', "/"));
        fs::write(cf.join("AddonGameInstance.json"), instances).expect("write");
        // CurseBreaker: its file in each game version folder (`_forever_` in the old place).
        copy_tree(&fixtures.join("cursebreaker"), &wow);
        // LemonUp: decoy settings files, and each profile's database built from SQL.
        let lemon = dir
            .path()
            .join("Library/Application Support/org.archcorsair.lemonup");
        let from = fixtures.join("lemonup");
        let schema = fs::read_to_string(from.join("schema.sql")).expect("schema");
        for (profile, files) in [
            ("", &["config.toml", "shared.toml"][..]),
            ("profiles/forever", &["config.toml"][..]),
            ("profiles/unbound", &[][..]),
        ] {
            let target = lemon.join(profile);
            fs::create_dir_all(&target).expect("profile");
            for name in files {
                fs::copy(from.join(profile).join(name), target.join(name)).expect("settings");
            }
            let rows = fs::read_to_string(from.join(profile).join("db.sql"))
                .expect("rows")
                .replace("{WOW}", &wow.display().to_string().replace('\\', "/"));
            let db = rusqlite::Connection::open(target.join("state.sqlite")).expect("db");
            db.execute_batch(&schema).expect("schema");
            db.execute_batch(&rows).expect("rows");
        }
        // instawow: profile configs, and each profile's database built from SQL.
        let insta = dir.path().join("Library/Application Support/instawow");
        let from = fixtures.join("instawow");
        fs::create_dir_all(&insta).expect("data dir");
        fs::copy(from.join("config.json"), insta.join("config.json")).expect("config");
        let schema = fs::read_to_string(from.join("schema.sql")).expect("schema");
        for profile in ["Retail", "Forever"] {
            let target = insta.join("profiles").join(profile);
            fs::create_dir_all(&target).expect("profile");
            let config =
                fs::read_to_string(from.join("profiles").join(profile).join("config.json"))
                    .expect("profile config")
                    .replace("{WOW}", &wow.display().to_string().replace('\\', "/"));
            fs::write(target.join("config.json"), config).expect("write");
            let rows = fs::read_to_string(from.join("profiles").join(profile).join("db.sql"))
                .expect("rows");
            let db = rusqlite::Connection::open(target.join("db.sqlite")).expect("db");
            db.execute_batch(&schema).expect("schema");
            db.execute_batch(&rows).expect("rows");
        }
        (dir, wow)
    }

    #[test]
    fn locations_name_the_folders_detect_reads() {
        let home = Path::new("/Users/someone");
        for manager in Manager::ALL {
            let shown = manager.location();
            let Some(dir) = manager.relative_data_dir() else {
                // Its records are in the game version folders.
                assert_eq!(manager, Manager::Cursebreaker);
                assert!(shown.starts_with("WTF/CurseBreaker.json in each game version folder"));
                assert_eq!(manager.data_dir(home), None);
                continue;
            };
            let rest = shown.strip_prefix("~/").expect("relative to home");
            assert!(rest.starts_with(dir), "{shown}");
            assert_eq!(Some(home.join(dir)), manager.data_dir(home));
        }
        assert_eq!(
            Manager::Wowup.location(),
            "~/Library/Application Support/WowUp"
        );
    }

    #[test]
    fn detects_only_managers_with_records() {
        let (dir, wow) = home();
        let found = detect(dir.path(), &game_dirs(&wow));
        assert_eq!(
            found.iter().map(|f| f.manager).collect::<Vec<_>>(),
            vec![
                Manager::Wowup,
                Manager::WowupCf,
                Manager::Instawow,
                Manager::WagoApp,
                Manager::CurseforgeApp,
                Manager::Cursebreaker,
                Manager::Lemonup
            ]
        );
        let cb = found
            .iter()
            .find(|f| f.manager == Manager::Cursebreaker)
            .expect("CurseBreaker");
        assert_eq!(cb.game_dirs, game_dirs(&wow), "both file locations");
        assert_eq!(cb.data_dir, wow.join("_retail_"));
        // Without game version folders, there's nowhere to find CurseBreaker.
        assert!(
            !detect(dir.path(), &[])
                .iter()
                .any(|f| f.manager == Manager::Cursebreaker)
        );
        // The same folder twice is one.
        let twice = [wow.join("_retail_"), wow.join("_retail_/../_retail_")];
        let found = detect(dir.path(), &twice);
        let cb = found
            .iter()
            .find(|f| f.manager == Manager::Cursebreaker)
            .expect("found");
        assert_eq!(cb.game_dirs.len(), 1);
        let empty = tempfile::tempdir().expect("tempdir");
        assert!(detect(empty.path(), &[]).is_empty());
        assert!(detect(empty.path(), &[empty.path().to_path_buf()]).is_empty());
    }

    #[test]
    fn reads_instawow_profiles() {
        let (dir, wow) = home();
        let found = detect(dir.path(), &game_dirs(&wow));
        let insta = found
            .iter()
            .find(|f| f.manager == Manager::Instawow)
            .expect("found");
        let records = read(insta).expect("records");
        assert!(records.iter().all(|r| r.ids.len() == 1));
        let summary = records
            .iter()
            .map(|r| {
                (
                    r.name.as_str(),
                    r.ids[0].0,
                    r.ids[0].1.as_str(),
                    r.installed_version.as_deref(),
                )
            })
            .collect::<Vec<_>>();
        assert_eq!(
            summary,
            vec![
                (
                    "Example Map Pins",
                    Source::Wowinterface,
                    "90001",
                    Some("2.4.0")
                ),
                (
                    "Example Meters",
                    Source::Curseforge,
                    "900101",
                    Some("v3.0.0")
                ),
                (
                    "meters-gh",
                    Source::Github,
                    "example/meters-gh",
                    Some("v1.4.0")
                ),
                ("ElvUI", Source::Tukui, "-2", Some("16.04")),
                ("Example Wago Thing", Source::Wago, "exAmPl3c", Some("r12")),
            ],
            "packages without folders are skipped"
        );
        let pins = &records[0];
        assert_eq!(pins.folders, vec!["ExampleMapPins", "ExampleMapPins_Data"]);
        assert_eq!(
            pins.game_dir.as_deref(),
            Some(wow.join("_forever_").as_path())
        );
        assert_eq!(
            pins.url.as_deref(),
            Some("https://www.wowinterface.com/downloads/info90001")
        );
        let meters = &records[1];
        assert_eq!(
            meters.game_dir.as_deref(),
            Some(wow.join("_retail_").as_path())
        );
        assert_eq!(
            meters.channel,
            Channel::Beta,
            "any release type allows prereleases"
        );
        assert_eq!(records[2].channel, Channel::Stable);
        assert_eq!(records[4].channel, Channel::Stable, "no options row");
        assert!(
            !format!("{records:?}").contains("DECOY"),
            "instawow's access tokens are never read"
        );
        // Read from a copy: nothing is created next to the live database.
        let profile = dir
            .path()
            .join("Library/Application Support/instawow/profiles/Retail");
        let mut left: Vec<String> = fs::read_dir(&profile)
            .expect("profile")
            .map(|e| e.expect("entry").file_name().to_string_lossy().into_owned())
            .collect();
        left.sort();
        assert_eq!(left, vec!["config.json", "db.sqlite"]);
        // Records for one game version only.
        let (retail, failures) = records_for(dir.path(), &wow.join("_retail_"));
        assert!(failures.is_empty(), "{failures:?}");
        assert!(
            retail
                .iter()
                .any(|r| r.manager == Manager::Instawow && r.name == "Example Meters")
        );
        assert!(!retail.iter().any(|r| r.name == "Example Map Pins"));
    }

    #[test]
    fn instawow_keys_are_read_only_on_request_and_never_quoted() {
        let (dir, _) = home();
        let keys = instawow_keys(dir.path()).expect("keys");
        assert_eq!(
            keys.iter()
                .map(|(s, k)| (*s, k.expose()))
                .collect::<Vec<_>>(),
            vec![
                (Source::Curseforge, "DECOY-cfcore-token"),
                (Source::Wago, "DECOY-wago-token"),
                (Source::Github, "DECOY-github-token"),
            ]
        );
        assert!(
            !format!("{keys:?}").contains("DECOY"),
            "keys debug-print redacted"
        );
        let config = dir
            .path()
            .join("Library/Application Support/instawow/config.json");
        // A value of the wrong type: serde would quote it, the error mustn't.
        fs::write(
            &config,
            r#"{"access_tokens": {"cfcore": ["DECOY-in-a-list"]}}"#,
        )
        .expect("write");
        let err = instawow_keys(dir.path()).expect_err("refused");
        assert!(!err.to_string().contains("DECOY"), "{err}");
        fs::write(
            &config,
            r#"{"auto_update_check": true, "access_tokens": {"github": " "}}"#,
        )
        .expect("write");
        assert!(instawow_keys(dir.path()).expect("ok").is_empty());
        fs::remove_file(&config).expect("remove");
        assert!(matches!(
            instawow_keys(dir.path()),
            Err(ImportError::Read { .. })
        ));
    }

    #[test]
    fn an_unknown_instawow_database_version_is_refused() {
        let (dir, _) = home();
        let db = dir
            .path()
            .join("Library/Application Support/instawow/profiles/Forever/db.sqlite");
        rusqlite::Connection::open(&db)
            .expect("db")
            .execute_batch("PRAGMA user_version = 2;")
            .expect("bump");
        let found = FoundManager {
            manager: Manager::Instawow,
            data_dir: dir.path().join("Library/Application Support/instawow"),
            game_dirs: Vec::new(),
        };
        let err = read(&found).expect_err("refused");
        assert!(err.to_string().contains("database version 2"), "{err}");
        let failure = explain(Manager::Instawow, &err);
        assert_eq!(failure.manager, "instawow");
        assert_eq!(
            failure.reason,
            "instawow\u{2019}s database is a newer version than Addonium understands."
        );
        assert!(
            failure.advice.starts_with("Update Addonium, or "),
            "{failure:?}"
        );
    }

    #[test]
    fn explains_import_errors_without_paths_or_raw_errors() {
        let file = "/Users/someone/Library/Application Support/WowUp/addons.json".to_owned();
        let io = |kind| ImportError::Read {
            file: file.clone(),
            source: std::io::Error::new(kind, "raw os error text"),
        };
        let cases = [
            (
                io(std::io::ErrorKind::PermissionDenied),
                "Addonium isn\u{2019}t allowed to open WowUp\u{2019}s files.",
                "Check that your user account can open WowUp\u{2019}s folder",
            ),
            (
                io(std::io::ErrorKind::NotFound),
                "Addonium couldn\u{2019}t open WowUp\u{2019}s files.",
                "Quit WowUp and try again, or ",
            ),
            (
                ImportError::TooLarge { file: file.clone() },
                "WowUp\u{2019}s files are much larger than expected, so Addonium didn\u{2019}t read them.",
                "You can still confirm where each addon comes from",
            ),
            (
                ImportError::Format {
                    file: file.clone(),
                    detail: "expected value at line 1 column 1".to_owned(),
                },
                "WowUp\u{2019}s files aren\u{2019}t in a form Addonium understands. WowUp may \
                 have changed how it stores them, or they may be damaged.",
                "Update Addonium, or ",
            ),
            (
                ImportError::UnsupportedVersion {
                    file: file.clone(),
                    found: 0,
                    supported: 1,
                },
                "WowUp\u{2019}s database is an older version than Addonium understands.",
                "Update WowUp and open it once, or ",
            ),
        ];
        for (error, reason, advice) in cases {
            let failure = explain(Manager::Wowup, &error);
            assert_eq!(failure.manager, "WowUp");
            assert_eq!(failure.reason, reason);
            assert!(failure.advice.starts_with(advice), "{failure:?}");
            assert!(
                failure.advice.ends_with("yourself in the Addons pane."),
                "{failure:?}"
            );
            for text in [&failure.reason, &failure.advice] {
                assert!(!text.contains("/Users"), "{text}");
                assert!(!text.contains("raw os error"), "{text}");
                assert!(!text.contains("line 1"), "{text}");
            }
        }
    }

    #[test]
    fn instawow_paths_and_versions() {
        assert_eq!(
            game_dir_of_addons(Path::new("/W/_classic_era_/Interface/AddOns")).as_deref(),
            Some(Path::new("/W/_classic_era_"))
        );
        assert_eq!(game_dir_of_addons(Path::new("/W/_retail_/AddOns")), None);
        assert_eq!(
            instawow_version("curse", "Details 2.1_5550001").as_deref(),
            Some("Details 2.1")
        );
        assert_eq!(
            instawow_version("curse", "v1_beta").as_deref(),
            Some("v1_beta")
        );
        assert_eq!(instawow_version("wowi", "1.0_2").as_deref(), Some("1.0_2"));
        assert_eq!(instawow_version("wowi", " ").as_deref(), None);
        assert_eq!(instawow_id("github", "123", "not a repo"), None);
        assert_eq!(instawow_id("instawow", "0", "weakauras-companion"), None);
    }

    #[test]
    fn reads_wowup_records() {
        let (dir, wow) = home();
        let found = detect(dir.path(), &game_dirs(&wow));
        let records = read_wowup(&found[0]).expect("records");
        let names: Vec<&str> = records.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(
            names,
            vec![
                "Example Cooldowns",
                "Example Quest Helper",
                "Example UI",
                "Example Meters"
            ],
            "Unknown and unsupported-only records are skipped"
        );
        assert_eq!(records[2].ids, vec![(Source::Tukui, "-2".to_owned())]);
        assert_eq!(
            records[3].ids,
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
        let found = detect(dir.path(), &game_dirs(&wow));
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
                (Manager::WowupCf, "Example Boss Timers"),
                (Manager::Instawow, "Example Map Pins"),
                (Manager::WagoApp, "ExampleBags"),
                (Manager::CurseforgeApp, "Example Raid Timers"),
                (Manager::CurseforgeApp, "Example Map Notes"),
                (Manager::Cursebreaker, "Example Raid Frames"),
                (Manager::Lemonup, "Example Raid Frames")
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
        assert_eq!(records.len(), 7, "the other managers' records still count");
        assert_eq!(failures.len(), 1);
        assert_eq!(failures[0].0, Manager::WowupCf);
    }

    #[test]
    fn reads_cursebreaker_files() {
        let (dir, wow) = home();
        let found = detect(dir.path(), &game_dirs(&wow));
        let cb = found
            .iter()
            .find(|f| f.manager == Manager::Cursebreaker)
            .expect("found");
        let records = read(cb).expect("read");
        type Summary<'a> = (
            &'a str,
            Vec<String>,
            Option<&'a str>,
            Vec<(Source, String)>,
            Vec<(Source, String)>,
            Channel,
            Option<&'a str>,
        );
        let folder = |r: &ImportedRecord| {
            r.game_dir
                .as_deref()
                .and_then(Path::file_name)
                .and_then(|n| n.to_str())
                .map(str::to_owned)
        };
        let folders: Vec<Option<String>> = records.iter().map(folder).collect();
        let summary: Vec<Summary> = records
            .iter()
            .map(|r| {
                (
                    r.name.as_str(),
                    r.folders.clone(),
                    r.installed_version.as_deref(),
                    r.ids.clone(),
                    r.slugs.clone(),
                    r.channel,
                    r.url.as_deref(),
                )
            })
            .collect();
        let s = |v: &str| v.to_owned();
        assert_eq!(
            summary,
            vec![
                (
                    "Example Raid Frames",
                    vec![s("ExampleRaidFrames"), s("ExampleRaidFrames_Options")],
                    Some("3.2.1"),
                    vec![],
                    vec![(Source::Wago, s("example-raid-frames"))],
                    Channel::Beta,
                    Some("https://addons.wago.io/addons/example-raid-frames"),
                ),
                (
                    "Example Pins",
                    vec![s("ExamplePins")],
                    Some("1.4"),
                    vec![(Source::Wowinterface, s("90002"))],
                    vec![],
                    Channel::Stable,
                    Some("https://www.wowinterface.com/downloads/info90002-ExamplePins.html"),
                ),
                (
                    "Example-Bars",
                    vec![s("ExampleBars")],
                    Some("v2.0.0"),
                    vec![(Source::Github, s("example/example-bars"))],
                    vec![],
                    Channel::Stable,
                    Some("https://github.com/Example/Example-Bars"),
                ),
                (
                    "ElvUI",
                    vec![s("ElvUI"), s("ElvUI_Options"), s("ElvUI_Libraries")],
                    Some("13.80"),
                    vec![],
                    vec![(Source::Tukui, s("elvui"))],
                    Channel::Alpha,
                    None,
                ),
                (
                    "Example Raid Frames",
                    vec![s("ExampleRaidFrames")],
                    Some("3"),
                    vec![],
                    vec![(Source::Wago, s("example-raid-frames"))],
                    Channel::Beta,
                    Some("https://addons.wago.io/addons/example-raid-frames/"),
                ),
            ],
            ":dev, CurseForge, folderless, malformed, hostile, escaping and dot-folder records are \
             skipped"
        );
        assert_eq!(
            folders,
            vec![
                Some(s("_retail_")),
                Some(s("_retail_")),
                Some(s("_retail_")),
                Some(s("_retail_")),
                Some(s("_forever_"))
            ],
            "WTF/CurseBreaker.json, then the old location"
        );
        assert!(
            !format!("{records:?}").contains("DECOY"),
            "CurseBreaker's keys and account names are never read into records"
        );
        // Records for one game version only; nothing is written next to CurseBreaker's file.
        let (retail, failures) = records_for(dir.path(), &wow.join("_retail_"));
        assert!(failures.is_empty(), "{failures:?}");
        assert_eq!(
            retail
                .iter()
                .filter(|r| r.manager == Manager::Cursebreaker)
                .count(),
            4
        );
        let mut left: Vec<String> = fs::read_dir(wow.join("_retail_/WTF"))
            .expect("WTF")
            .map(|e| e.expect("entry").file_name().to_string_lossy().into_owned())
            .collect();
        left.sort();
        assert_eq!(left, vec!["CurseBreaker.json"]);
    }

    #[test]
    fn a_broken_cursebreaker_file_never_quotes_its_keys() {
        let (dir, wow) = home();
        let file = wow.join("_retail_/WTF/CurseBreaker.json");
        let found = FoundManager {
            manager: Manager::Cursebreaker,
            data_dir: wow.join("_retail_"),
            game_dirs: vec![wow.join("_retail_")],
        };
        for broken in [
            // Not a list: serde would quote the value.
            r#"{"GHAPIKey": "DECOY-1", "Addons": "DECOY-not-a-list"}"#,
            // Cut off inside a key.
            r#"{"Addons": [], "WAAAPIKey": "DECOY-cut"#,
            r#"["DECOY-not-an-object"]"#,
            "",
            "\u{0}\u{ff}",
        ] {
            fs::write(&file, broken).expect("write");
            let err = read(&found).expect_err("refused");
            assert!(matches!(err, ImportError::Format { .. }), "{err:?}");
            assert!(!format!("{err} {err:?}").contains("DECOY"), "{err:?}");
            let failure = explain(Manager::Cursebreaker, &err);
            assert_eq!(failure.manager, "CurseBreaker");
        }
        // Keys of any type are skipped without a second look.
        fs::write(
            &file,
            r#"{"GHAPIKey": ["DECOY-in-a-list"], "WAAPIKey": {"x": 1}, "Addons": []}"#,
        )
        .expect("write");
        assert!(read(&found).expect("read").is_empty());
        // A broken file is reported, and the other managers still count.
        fs::write(&file, "{ not json").expect("write");
        let (records, failures) = records_for(dir.path(), &wow.join("_retail_"));
        assert_eq!(failures.len(), 1);
        assert_eq!(failures[0].0, Manager::Cursebreaker);
        assert!(!records.is_empty());
    }

    #[test]
    fn cursebreaker_urls() {
        let id = |s: Source, v: &str| Some(RecordedProject::Id(s, v.to_owned()));
        let slug = |s: Source, v: &str| Some(RecordedProject::Slug(s, v.to_owned()));
        for (url, expected) in [
            (
                "https://addons.wago.io/addons/deadly-boss_mods",
                slug(Source::Wago, "deadly-boss_mods"),
            ),
            (
                " https://addons.wago.io/addons/xZKxjQNk/ ",
                slug(Source::Wago, "xZKxjQNk"),
            ),
            (
                "https://addons.wago.io/addons/example?tab=versions",
                slug(Source::Wago, "example"),
            ),
            (
                "https://www.wowinterface.com/downloads/info4802-Pawn.html",
                id(Source::Wowinterface, "4802"),
            ),
            (
                "https://www.wowinterface.com/downloads/fileinfo.php?id=12345",
                id(Source::Wowinterface, "12345"),
            ),
            (
                "https://github.com/Owner/Repo",
                id(Source::Github, "owner/repo"),
            ),
            ("tukui", slug(Source::Tukui, "tukui")),
            ("ElvUI", slug(Source::Tukui, "elvui")),
            ("elvui:dev", None),
            ("https://www.curseforge.com/wow/addons/details", None),
            ("https://www.tukui.org/classic-wotlk-addons.php?id=1", None),
            ("https://www.townlong-yak.com/addons/example", None),
            ("https://addons.wago.io/addons/", None),
            ("https://addons.wago.io/addons/..", None),
            ("https://addons.wago.io/addons/a%2Fb", None),
            ("https://addons.wago.io/addons/caf\u{e9}", None),
            (
                "https://www.wowinterface.com/downloads/info0-Zero.html",
                None,
            ),
            ("https://www.wowinterface.com/downloads/", None),
            (
                "https://wowinterface.com.example/downloads/info1.html",
                None,
            ),
            ("https://github.com/only-owner", None),
            ("", None),
        ] {
            assert_eq!(cursebreaker_project(url), expected, "{url:?}");
        }
        for name in ["ElvUI", "ElvUI_Options", "Example Bars", "Δοκιμή"] {
            assert!(recorded_folder_name(name), "{name:?}");
        }
        for name in [
            "",
            ".",
            "..",
            ".hidden",
            "../Escape",
            "a/b",
            "a\\b",
            "nul\0",
            "bell\u{7}",
            "line\nbreak",
            "tab\there",
            "del\u{7f}",
        ] {
            assert!(!recorded_folder_name(name), "{name:?}");
        }
        assert_eq!(cursebreaker_channel(None), Channel::Stable);
        assert_eq!(
            cursebreaker_channel(Some(&serde_json::json!(0))),
            Channel::Stable
        );
        assert_eq!(
            cursebreaker_channel(Some(&serde_json::json!("2"))),
            Channel::Stable
        );
        assert_eq!(
            cursebreaker_channel(Some(&serde_json::json!(false))),
            Channel::Stable
        );
    }

    fn lemonup_dir(dir: &tempfile::TempDir) -> PathBuf {
        dir.path()
            .join("Library/Application Support/org.archcorsair.lemonup")
    }

    #[test]
    fn reads_lemonup_profiles() {
        let (dir, wow) = home();
        // Its settings files hold keys: make sure nothing opens them.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            for f in ["config.toml", "shared.toml", "profiles/forever/config.toml"] {
                fs::set_permissions(lemonup_dir(&dir).join(f), fs::Permissions::from_mode(0o000))
                    .expect("chmod");
            }
        }
        let found = detect(dir.path(), &[]);
        let lemon = found
            .iter()
            .find(|f| f.manager == Manager::Lemonup)
            .expect("found");
        let records = read(lemon).expect("read");
        let s = |v: &str| v.to_owned();
        type Summary<'a> = (
            &'a str,
            Vec<String>,
            Option<&'a str>,
            Vec<(Source, String)>,
            Vec<(Source, String)>,
            Option<&'a str>,
        );
        let summary: Vec<Summary> = records
            .iter()
            .map(|r| {
                (
                    r.name.as_str(),
                    r.folders.clone(),
                    r.installed_version.as_deref(),
                    r.ids.clone(),
                    r.slugs.clone(),
                    r.game_dir
                        .as_deref()
                        .and_then(Path::file_name)
                        .and_then(|n| n.to_str()),
                )
            })
            .collect();
        assert_eq!(
            summary,
            vec![
                (
                    "ElvUI",
                    vec![s("ElvUI"), s("ElvUI_Options"), s("ElvUI_Libraries")],
                    Some("13.80"),
                    vec![],
                    vec![(Source::Tukui, s("elvui"))],
                    Some("_retail_"),
                ),
                (
                    "Example Bad Owned",
                    vec![s("ExampleBadOwned")],
                    Some("1.0"),
                    vec![],
                    vec![(Source::Wago, s("example-bad-owned"))],
                    Some("_retail_"),
                ),
                (
                    "Example Bars",
                    vec![s("ExampleBars")],
                    Some("v2.0.0"),
                    vec![(Source::Github, s("example/example-bars"))],
                    vec![],
                    Some("_retail_"),
                ),
                (
                    "Example Git",
                    vec![s("ExampleGit")],
                    Some("1.1"),
                    vec![(Source::Github, s("example/example-git"))],
                    vec![],
                    Some("_retail_"),
                ),
                (
                    "Example Owned",
                    vec![s("ExampleOwned"), s("ExampleOwned_Data")],
                    Some("5.0"),
                    vec![(Source::Wowinterface, s("90003"))],
                    vec![],
                    Some("_retail_"),
                ),
                (
                    "Example Pins",
                    vec![s("ExamplePins")],
                    Some("1.4"),
                    vec![(Source::Wowinterface, s("90002"))],
                    vec![],
                    Some("_retail_"),
                ),
                (
                    "Example Raid Frames",
                    vec![s("ExampleRaidFrames"), s("ExampleRaidFrames_Options")],
                    Some("3.2.1"),
                    vec![],
                    vec![(Source::Wago, s("example-raid-frames"))],
                    Some("_retail_"),
                ),
                (
                    "Example Raid Frames",
                    vec![s("ExampleRaidFrames")],
                    Some("3.1.0"),
                    vec![],
                    vec![(Source::Wago, s("exRaid01"))],
                    Some("_forever_"),
                ),
            ],
            "manual, unknown, hostile and malformed rows and the unbound profile are skipped"
        );
        assert!(records.iter().all(|r| r.channel == Channel::Stable));
        assert_eq!(
            records[6].url.as_deref(),
            Some("https://addons.wago.io/addons/example-raid-frames")
        );
        assert!(!format!("{records:?}").contains("DECOY"));
        // Read from copies: nothing is created next to the live databases.
        let mut left: Vec<String> = fs::read_dir(lemonup_dir(&dir))
            .expect("data dir")
            .map(|e| e.expect("entry").file_name().to_string_lossy().into_owned())
            .collect();
        left.sort();
        assert_eq!(
            left,
            vec!["config.toml", "profiles", "shared.toml", "state.sqlite"]
        );
        // Records for one game version only.
        let (forever, failures) = records_for(dir.path(), &wow.join("_forever_"));
        assert!(failures.is_empty(), "{failures:?}");
        assert_eq!(
            forever
                .iter()
                .filter(|r| r.manager == Manager::Lemonup)
                .count(),
            1
        );
    }

    #[test]
    fn other_lemonup_database_versions_are_refused() {
        let (dir, _) = home();
        let found = FoundManager {
            manager: Manager::Lemonup,
            data_dir: lemonup_dir(&dir),
            game_dirs: Vec::new(),
        };
        let db = lemonup_dir(&dir).join("state.sqlite");
        for (version, reason) in [
            (
                7,
                "LemonUp\u{2019}s database is a newer version than Addonium understands.",
            ),
            (
                5,
                "LemonUp\u{2019}s database is an older version than Addonium understands.",
            ),
        ] {
            rusqlite::Connection::open(&db)
                .expect("db")
                .execute_batch(&format!("PRAGMA user_version = {version};"))
                .expect("set");
            let err = read(&found).expect_err("refused");
            assert!(
                err.to_string()
                    .contains(&format!("database version {version}")),
                "{err}"
            );
            assert_eq!(explain(Manager::Lemonup, &err).reason, reason);
        }
    }

    #[test]
    fn a_broken_lemonup_database_is_reported_not_fatal() {
        let (dir, wow) = home();
        let found = FoundManager {
            manager: Manager::Lemonup,
            data_dir: lemonup_dir(&dir),
            game_dirs: Vec::new(),
        };
        let db = lemonup_dir(&dir).join("state.sqlite");
        // Version 6 without the addons table.
        fs::remove_file(&db).expect("remove");
        rusqlite::Connection::open(&db)
            .expect("db")
            .execute_batch(
                "CREATE TABLE lemonup_meta (key TEXT, value TEXT);
                 INSERT INTO lemonup_meta VALUES ('bound_addon_dir', '/W/_retail_/Interface/AddOns');
                 PRAGMA user_version = 6;",
            )
            .expect("db");
        assert!(matches!(read(&found), Err(ImportError::Format { .. })));
        // Version 6 without the metadata table: no bound folder, so nothing from it.
        fs::remove_file(&db).expect("remove");
        rusqlite::Connection::open(&db)
            .expect("db")
            .execute_batch("CREATE TABLE addons (folder TEXT); PRAGMA user_version = 6;")
            .expect("db");
        let records = read(&found).expect("read");
        assert_eq!(
            records
                .iter()
                .map(|r| r.game_dir.as_deref().and_then(Path::file_name))
                .collect::<Vec<_>>(),
            vec![Some(std::ffi::OsStr::new("_forever_"))],
            "only the forever profile's record"
        );
        // Not a database at all.
        fs::write(&db, "not a database, just text").expect("write");
        assert!(matches!(read(&found), Err(ImportError::Format { .. })));
        let (records, failures) = records_for(dir.path(), &wow.join("_forever_"));
        assert_eq!(failures.len(), 1);
        assert_eq!(failures[0].0, Manager::Lemonup);
        assert!(
            !records.is_empty(),
            "the other managers' records still count"
        );
    }

    #[test]
    fn lemonup_sources() {
        let id = |s: Source, v: &str| Some(RecordedProject::Id(s, v.to_owned()));
        let slug = |s: Source, v: &str| Some(RecordedProject::Slug(s, v.to_owned()));
        for (source, url, expected) in [
            (
                "github",
                "https://github.com/AdiAddons/AdiBags/",
                id(Source::Github, "adiaddons/adibags"),
            ),
            (
                "wowinterface",
                "https://www.wowinterface.com/downloads/info25687.html",
                id(Source::Wowinterface, "25687"),
            ),
            (
                "wago",
                "https://addons.wago.io/addons/details",
                slug(Source::Wago, "details"),
            ),
            (
                "wago",
                "https://addons.wago.io/addons/VBNBxKx5",
                slug(Source::Wago, "VBNBxKx5"),
            ),
            (
                "tukui",
                "https://tukui.org/ElvUI",
                slug(Source::Tukui, "elvui"),
            ),
            (
                "tukui",
                "https://www.tukui.org/tukui",
                slug(Source::Tukui, "tukui"),
            ),
            ("wago", "https://example.com/addons/details", None),
            ("wago", "https://addons.wago.io/addons/../x", None),
            ("tukui", "https://nottukui.org/elvui", None),
            ("tukui", "https://tukui.org/", None),
            ("github", "https://github.com/owner", None),
            ("wowinterface", "https://www.wowinterface.com/forums/", None),
            ("manual", "https://github.com/owner/repo", None),
            (
                "curseforge",
                "https://www.curseforge.com/wow/addons/x",
                None,
            ),
        ] {
            assert_eq!(lemonup_project(source, url), expected, "{source} {url}");
        }
    }
}
