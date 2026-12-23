//! The local state database (spec §8, ADR-0009): one SQLite file in the app data directory.
//!
//! Synchronous by design: callers in the Tauri layer run it off the async runtime threads.
//! Schema changes go through [`MIGRATIONS`]; `PRAGMA user_version` counts how many have run.

use std::path::Path;

use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::Serialize;
use serde::de::DeserializeOwned;
use thiserror::Error;

use crate::mapping::StoredName;
use crate::{
    CachedHashes, DEFAULT_SOURCE_ORDER, FolderSignature, InstalledRelease, Mapping, Source,
};

/// Ordered schema migrations. Append only: never edit or reorder a step that has shipped.
const MIGRATIONS: &[&str] = &[
    // 1: key/value settings with JSON values.
    "CREATE TABLE setting (
        key   TEXT PRIMARY KEY NOT NULL,
        value TEXT NOT NULL
    ) STRICT;",
    // 2: which source project each installed addon maps to (ADR-0010: mappings only, never
    // source API data). One row per game version, addon and source.
    "CREATE TABLE mapping (
        game_folder TEXT NOT NULL,
        addon       TEXT NOT NULL,
        source      TEXT NOT NULL
                    CHECK (source IN ('curseforge', 'wago', 'wowinterface', 'github')),
        project_id  TEXT NOT NULL CHECK (length(project_id) > 0),
        channel     TEXT NOT NULL DEFAULT 'stable'
                    CHECK (channel IN ('stable', 'beta', 'alpha')),
        matched_by  TEXT NOT NULL
                    CHECK (matched_by IN ('tocId', 'fingerprint', 'name', 'user')),
        confirmed   INTEGER NOT NULL DEFAULT 0 CHECK (confirmed IN (0, 1)),
        PRIMARY KEY (game_folder, addon, source)
    ) STRICT;",
    // 3: `matched_by` gains 'folders' (WoWInterface folder-set matches). SQLite can't alter a
    // CHECK constraint, so the table is rebuilt with its rows.
    "CREATE TABLE mapping_new (
        game_folder TEXT NOT NULL,
        addon       TEXT NOT NULL,
        source      TEXT NOT NULL
                    CHECK (source IN ('curseforge', 'wago', 'wowinterface', 'github')),
        project_id  TEXT NOT NULL CHECK (length(project_id) > 0),
        channel     TEXT NOT NULL DEFAULT 'stable'
                    CHECK (channel IN ('stable', 'beta', 'alpha')),
        matched_by  TEXT NOT NULL
                    CHECK (matched_by IN ('tocId', 'fingerprint', 'folders', 'name', 'user')),
        confirmed   INTEGER NOT NULL DEFAULT 0 CHECK (confirmed IN (0, 1)),
        PRIMARY KEY (game_folder, addon, source)
    ) STRICT;
    INSERT INTO mapping_new SELECT * FROM mapping;
    DROP TABLE mapping;
    ALTER TABLE mapping_new RENAME TO mapping;",
    // 4: `matched_by` gains 'imported' (records from other addon managers). Rebuilt as in 3.
    "CREATE TABLE mapping_new (
        game_folder TEXT NOT NULL,
        addon       TEXT NOT NULL,
        source      TEXT NOT NULL
                    CHECK (source IN ('curseforge', 'wago', 'wowinterface', 'github')),
        project_id  TEXT NOT NULL CHECK (length(project_id) > 0),
        channel     TEXT NOT NULL DEFAULT 'stable'
                    CHECK (channel IN ('stable', 'beta', 'alpha')),
        matched_by  TEXT NOT NULL CHECK (matched_by IN
                    ('tocId', 'fingerprint', 'folders', 'imported', 'name', 'user')),
        confirmed   INTEGER NOT NULL DEFAULT 0 CHECK (confirmed IN (0, 1)),
        PRIMARY KEY (game_folder, addon, source)
    ) STRICT;
    INSERT INTO mapping_new SELECT * FROM mapping;
    DROP TABLE mapping;
    ALTER TABLE mapping_new RENAME TO mapping;",
    // 5: per-addon choices per game version. `ignored` NULL means "the default" (ignored when
    // the addon isn't for this game version).
    "CREATE TABLE addon_setting (
        game_folder TEXT NOT NULL,
        addon       TEXT NOT NULL,
        ignored     INTEGER CHECK (ignored IN (0, 1)),
        PRIMARY KEY (game_folder, addon)
    ) STRICT;",
    // 6: `source` gains 'tukui' (ADR-0012), and 'gitlab' ahead of its client so it needs no
    // rebuild of its own. Rebuilt as in 3.
    "CREATE TABLE mapping_new (
        game_folder TEXT NOT NULL,
        addon       TEXT NOT NULL,
        source      TEXT NOT NULL CHECK (source IN
                    ('curseforge', 'wago', 'wowinterface', 'github', 'gitlab', 'tukui')),
        project_id  TEXT NOT NULL CHECK (length(project_id) > 0),
        channel     TEXT NOT NULL DEFAULT 'stable'
                    CHECK (channel IN ('stable', 'beta', 'alpha')),
        matched_by  TEXT NOT NULL CHECK (matched_by IN
                    ('tocId', 'fingerprint', 'folders', 'imported', 'name', 'user')),
        confirmed   INTEGER NOT NULL DEFAULT 0 CHECK (confirmed IN (0, 1)),
        PRIMARY KEY (game_folder, addon, source)
    ) STRICT;
    INSERT INTO mapping_new SELECT * FROM mapping;
    DROP TABLE mapping;
    ALTER TABLE mapping_new RENAME TO mapping;",
    // 7: what Addonium installed per addon (ADR-0013): identifiers and versions only, never
    // source API data or URLs (ADR-0010). `folders` is a JSON list.
    "CREATE TABLE installed (
        game_folder         TEXT NOT NULL,
        addon               TEXT NOT NULL,
        source              TEXT NOT NULL CHECK (source IN
                            ('curseforge', 'wago', 'wowinterface', 'github', 'gitlab', 'tukui')),
        project_id          TEXT NOT NULL CHECK (length(project_id) > 0),
        release_id          TEXT NOT NULL CHECK (length(release_id) > 0),
        version             TEXT NOT NULL,
        folders             TEXT NOT NULL,
        toc_version         TEXT,
        installed_ms        REAL NOT NULL,
        previous_release_id TEXT,
        previous_version    TEXT,
        PRIMARY KEY (game_folder, addon)
    ) STRICT;",
    // 8: addons that ship in one download with another (#159): `member` (a main folder the scan
    // finds on its own) belongs under `root`. Learned from exact release matches.
    "CREATE TABLE addon_group (
        game_folder TEXT NOT NULL,
        member      TEXT NOT NULL,
        root        TEXT NOT NULL CHECK (root <> member),
        PRIMARY KEY (game_folder, member)
    ) STRICT;",
    // 9: each addon folder's hashes and the `stat` signature they were computed for (#166), so
    // a check hashes a folder again only when it changed. Hashes of local files only, never
    // source API data (ADR-0010). `inode` holds the unsigned inode's bits.
    "CREATE TABLE folder_hash (
        game_folder     TEXT NOT NULL,
        folder          TEXT NOT NULL,
        file_count      INTEGER NOT NULL CHECK (file_count >= 0),
        total_size      INTEGER NOT NULL CHECK (total_size >= 0),
        newest_mtime_ns INTEGER NOT NULL,
        newest_ctime_ns INTEGER,
        inode           INTEGER NOT NULL,
        algorithm       INTEGER NOT NULL,
        fingerprint     INTEGER CHECK (fingerprint BETWEEN 0 AND 4294967295),
        wago_hash       TEXT,
        PRIMARY KEY (game_folder, folder)
    ) STRICT;",
    // 10: pinned addons (#25): Addonium keeps the installed version and offers no updates.
    "ALTER TABLE addon_setting ADD COLUMN pinned INTEGER NOT NULL DEFAULT 0
        CHECK (pinned IN (0, 1));",
];

/// Setting key: the user's source order (a JSON list of sources).
pub const SOURCE_ORDER: &str = "sources.order";

/// Setting key: the sources the user enabled (a JSON list of sources).
pub const SOURCES_ENABLED: &str = "sources.enabled";

/// Setting key: the sources whose addons keep their previous version for rolling back (a JSON
/// list; #177).
pub const SOURCES_KEEP_PREVIOUS: &str = "sources.keepPrevious";

/// Setting key: the sources that have a key in the system keychain (a JSON list). Only the
/// fact is recorded, never the key, so listing sources needn't read the keychain.
pub const SOURCES_WITH_KEYS: &str = "sources.keysStored";

/// Setting key: whether onboarding was finished.
const ONBOARDING_COMPLETED: &str = "onboarding.completed";

/// Setting key: the onboarding step to resume at.
const ONBOARDING_STEP: &str = "onboarding.step";

/// Setting key: when Addonium last checked successfully for an app update (milliseconds since
/// the Unix epoch).
const LAST_UPDATE_CHECK: &str = "updates.lastCheckedMs";

/// Setting key: when addons were last checked for updates, per game version folder (a JSON map
/// to milliseconds since the Unix epoch). Written by the addon update check (#20).
const ADDON_CHECKS: &str = "addons.lastChecked";

/// Setting key: this machine's random ID (spec §10), created on first use.
const MACHINE_ID: &str = "machine.id";

/// Setting key: World of Warcraft installs the user added (absolute paths of install roots).
const EXTRA_INSTALLS: &str = "installs.extra";

/// Setting key: whether to use other addon managers' records when matching (#105).
const USE_IMPORTS: &str = "import.useRecords";

/// Setting key: the user's preferences (see [`crate::Preferences`]).
const PREFERENCES: &str = "preferences";

/// Longest onboarding step ID accepted (they're short identifiers chosen by the UI).
const MAX_STEP_LEN: usize = 64;

#[derive(Debug, Error)]
pub enum StoreError {
    #[error("couldn't create the data directory {path}: {source}")]
    CreateDir {
        path: String,
        #[source]
        source: std::io::Error,
    },
    #[error("couldn't write {path}: {source}")]
    Write {
        path: String,
        #[source]
        source: std::io::Error,
    },
    #[error(
        "the state database was written by a newer version of Addonium (schema {found}, this version understands {supported}). Install the latest Addonium from addonium.app"
    )]
    SchemaTooNew { found: i64, supported: i64 },
    #[error("database error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("couldn't encode or decode a setting: {0}")]
    Json(#[from] serde_json::Error),
    #[error("unexpected value {value:?} in column {column}")]
    BadValue { column: &'static str, value: String },
}

fn stored<T: StoredName>(
    row: &Row<'_>,
    index: usize,
    column: &'static str,
) -> Result<T, StoreError> {
    let value: String = row.get(index)?;
    T::from_stored(&value).ok_or(StoreError::BadValue { column, value })
}

fn mapping_from_row(row: &Row<'_>) -> Result<Mapping, StoreError> {
    Ok(Mapping {
        game_folder: row.get(0)?,
        addon: row.get(1)?,
        source: stored(row, 2, "source")?,
        project_id: row.get(3)?,
        channel: stored(row, 4, "channel")?,
        matched_by: stored(row, 5, "matched_by")?,
        confirmed: row.get(6)?,
    })
}

fn installed_from_row(row: &Row<'_>) -> Result<InstalledRelease, StoreError> {
    let folders: String = row.get(6)?;
    Ok(InstalledRelease {
        game_folder: row.get(0)?,
        addon: row.get(1)?,
        source: stored(row, 2, "source")?,
        project_id: row.get(3)?,
        release_id: row.get(4)?,
        version: row.get(5)?,
        folders: serde_json::from_str(&folders).map_err(|_| StoreError::BadValue {
            column: "folders",
            value: folders.clone(),
        })?,
        toc_version: row.get(7)?,
        installed_ms: row.get(8)?,
        previous_release_id: row.get(9)?,
        previous_version: row.get(10)?,
    })
}

fn hashes_from_row(row: &Row<'_>) -> Result<CachedHashes, StoreError> {
    let count = |index: usize, column: &'static str| -> Result<u64, StoreError> {
        let value: i64 = row.get(index)?;
        u64::try_from(value).map_err(|_| StoreError::BadValue {
            column,
            value: value.to_string(),
        })
    };
    let inode: i64 = row.get(5)?;
    let algorithm: i64 = row.get(6)?;
    let fingerprint: Option<i64> = row.get(7)?;
    Ok(CachedHashes {
        folder: row.get(0)?,
        signature: FolderSignature {
            file_count: count(1, "file_count")?,
            total_size: count(2, "total_size")?,
            newest_mtime_ns: row.get(3)?,
            newest_ctime_ns: row.get(4)?,
            inode: u64::from_ne_bytes(inode.to_ne_bytes()),
        },
        algorithm: u32::try_from(algorithm).map_err(|_| StoreError::BadValue {
            column: "algorithm",
            value: algorithm.to_string(),
        })?,
        fingerprint: fingerprint
            .map(|f| {
                u32::try_from(f).map_err(|_| StoreError::BadValue {
                    column: "fingerprint",
                    value: f.to_string(),
                })
            })
            .transpose()?,
        wago_hash: row.get(8)?,
    })
}

/// Number of schema steps this build knows.
#[cfg(test)]
fn latest_version() -> i64 {
    i64::try_from(MIGRATIONS.len()).unwrap_or(i64::MAX)
}

/// The open state database.
#[derive(Debug)]
pub struct Store {
    conn: Connection,
}

impl Store {
    /// Opens (creating if needed) the database at `path` and brings its schema up to date.
    ///
    /// # Errors
    ///
    /// Fails if the directory can't be created, SQLite can't open the file, a migration fails,
    /// or the database comes from a newer Addonium ([`StoreError::SchemaTooNew`]).
    pub fn open(path: &Path) -> Result<Self, StoreError> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|source| StoreError::CreateDir {
                path: dir.display().to_string(),
                source,
            })?;
        }
        let conn = Connection::open(path)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        Self::init(conn)
    }

    /// An in-memory database, for tests.
    ///
    /// # Errors
    ///
    /// Fails only if SQLite or a migration fails.
    /// Copies the database at `from` to `to` without changing `from`: SQLite's online backup,
    /// so the copy is consistent even while another process has `from` open. Written to a
    /// temporary file first, then renamed into place. The copy keeps `from`'s schema version;
    /// opening it migrates the copy only.
    ///
    /// # Errors
    ///
    /// When `from` can't be read or `to` can't be written. `to` is then left as it was.
    pub fn copy_database(from: &Path, to: &Path) -> Result<(), StoreError> {
        if let Some(dir) = to.parent() {
            std::fs::create_dir_all(dir).map_err(|source| StoreError::CreateDir {
                path: dir.display().to_string(),
                source,
            })?;
        }
        let source = Connection::open_with_flags(from, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        let tmp = to.with_extension("db.tmp");
        let _ = std::fs::remove_file(&tmp);
        let copied = source
            .backup(
                rusqlite::MAIN_DB,
                &tmp,
                None::<fn(rusqlite::backup::Progress)>,
            )
            .map_err(StoreError::from)
            .and_then(|()| {
                std::fs::rename(&tmp, to).map_err(|source| StoreError::Write {
                    path: to.display().to_string(),
                    source,
                })
            });
        if copied.is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
        copied
    }

    pub fn open_in_memory() -> Result<Self, StoreError> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(mut conn: Connection) -> Result<Self, StoreError> {
        conn.pragma_update(None, "foreign_keys", "ON")?;
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        migrate(&mut conn, MIGRATIONS)?;
        Ok(Self { conn })
    }

    /// Current schema version (number of applied migrations).
    ///
    /// # Errors
    ///
    /// Fails only on a database error.
    pub fn schema_version(&self) -> Result<i64, StoreError> {
        Ok(self
            .conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))?)
    }

    /// Reads a setting, or `None` if it was never set.
    ///
    /// # Errors
    ///
    /// Fails on a database error or if the stored JSON doesn't match `T`.
    pub fn setting<T: DeserializeOwned>(&self, key: &str) -> Result<Option<T>, StoreError> {
        let raw: Option<String> = self
            .conn
            .query_row(
                "SELECT value FROM setting WHERE key = ?1",
                params![key],
                |r| r.get(0),
            )
            .optional()?;
        Ok(raw.map(|v| serde_json::from_str(&v)).transpose()?)
    }

    /// Writes a setting, replacing any previous value.
    ///
    /// # Errors
    ///
    /// Fails on a database error or if `value` can't be encoded.
    pub fn set_setting<T: Serialize + ?Sized>(
        &self,
        key: &str,
        value: &T,
    ) -> Result<(), StoreError> {
        let json = serde_json::to_string(value)?;
        self.conn.execute(
            "INSERT INTO setting (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, json],
        )?;
        Ok(())
    }

    /// The user's source order. Defaults to [`DEFAULT_SOURCE_ORDER`]; sources missing from a
    /// stored order (added by a later version) are appended in default order.
    ///
    /// # Errors
    ///
    /// Fails on a database error or unreadable setting.
    pub fn source_order(&self) -> Result<Vec<Source>, StoreError> {
        let mut order: Vec<Source> = self.setting(SOURCE_ORDER)?.unwrap_or_default();
        let mut seen = std::collections::HashSet::new();
        order.retain(|s| seen.insert(*s));
        for source in DEFAULT_SOURCE_ORDER {
            if !order.contains(&source) {
                order.push(source);
            }
        }
        Ok(order)
    }

    /// Stores the user's source order.
    ///
    /// # Errors
    ///
    /// Fails on a database error.
    pub fn set_source_order(&self, order: &[Source]) -> Result<(), StoreError> {
        self.set_setting(SOURCE_ORDER, order)
    }

    /// The sources the user enabled. **None until the user chooses** in onboarding, so nothing
    /// is contacted before they agree (hard rule 8).
    ///
    /// # Errors
    ///
    /// Fails on a database error or unreadable setting.
    pub fn enabled_sources(&self) -> Result<Vec<Source>, StoreError> {
        Ok(self.setting(SOURCES_ENABLED)?.unwrap_or_default())
    }

    /// Stores the enabled sources.
    ///
    /// # Errors
    ///
    /// Fails on a database error.
    pub fn set_enabled_sources(&self, sources: &[Source]) -> Result<(), StoreError> {
        self.set_setting(SOURCES_ENABLED, sources)
    }

    /// The sources whose addons keep their previous version for rolling back (#177). None by
    /// default.
    ///
    /// # Errors
    ///
    /// Fails on a database error or unreadable setting.
    pub fn keep_previous_sources(&self) -> Result<Vec<Source>, StoreError> {
        Ok(self.setting(SOURCES_KEEP_PREVIOUS)?.unwrap_or_default())
    }

    /// Stores the sources that keep previous versions.
    ///
    /// # Errors
    ///
    /// Fails on a database error.
    pub fn set_keep_previous_sources(&self, sources: &[Source]) -> Result<(), StoreError> {
        self.set_setting(SOURCES_KEEP_PREVIOUS, sources)
    }

    /// The sources recorded as having a key in the system keychain. Reading this never touches
    /// the keychain.
    ///
    /// # Errors
    ///
    /// Fails on a database error or unreadable setting.
    pub fn sources_with_keys(&self) -> Result<Vec<Source>, StoreError> {
        Ok(self.setting(SOURCES_WITH_KEYS)?.unwrap_or_default())
    }

    /// Records whether a source has a key in the keychain.
    ///
    /// # Errors
    ///
    /// Fails on a database error.
    pub fn set_source_has_key(&self, source: Source, has_key: bool) -> Result<(), StoreError> {
        let mut sources = self.sources_with_keys()?;
        sources.retain(|s| *s != source);
        if has_key {
            sources.push(source);
        }
        self.set_setting(SOURCES_WITH_KEYS, &sources)
    }

    /// Onboarding progress: not completed and no step on a fresh install.
    ///
    /// # Errors
    ///
    /// Fails on a database error or unreadable setting.
    pub fn onboarding(&self) -> Result<crate::OnboardingState, StoreError> {
        Ok(crate::OnboardingState {
            completed: self.setting(ONBOARDING_COMPLETED)?.unwrap_or(false),
            step: self.setting(ONBOARDING_STEP)?,
        })
    }

    /// Remembers the step to resume at. Step IDs are short identifiers; anything else is
    /// rejected.
    ///
    /// # Errors
    ///
    /// Fails on a database error or an invalid step ID.
    pub fn set_onboarding_step(&self, step: &str) -> Result<(), StoreError> {
        if step.is_empty()
            || step.len() > MAX_STEP_LEN
            || !step.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        {
            return Err(StoreError::BadValue {
                column: "onboarding.step",
                value: step.chars().take(MAX_STEP_LEN).collect(),
            });
        }
        self.set_setting(ONBOARDING_STEP, step)
    }

    /// Marks onboarding as finished (or not, to run it again from Settings).
    ///
    /// # Errors
    ///
    /// Fails on a database error.
    pub fn set_onboarding_completed(&self, completed: bool) -> Result<(), StoreError> {
        self.set_setting(ONBOARDING_COMPLETED, &completed)
    }

    /// When Addonium last checked for an app update successfully, in milliseconds since the Unix
    /// epoch; `None` if never.
    ///
    /// # Errors
    ///
    /// Fails on a database error or unreadable setting.
    pub fn last_update_check(&self) -> Result<Option<f64>, StoreError> {
        self.setting(LAST_UPDATE_CHECK)
    }

    /// Records a successful app update check.
    ///
    /// # Errors
    ///
    /// Fails on a database error.
    pub fn set_last_update_check(&self, at_ms: f64) -> Result<(), StoreError> {
        self.set_setting(LAST_UPDATE_CHECK, &at_ms)
    }

    /// When a game version's addons were last checked for updates (ms since the epoch).
    ///
    /// # Errors
    ///
    /// Fails on a database error or unreadable setting.
    pub fn addons_last_checked(&self, game_folder: &str) -> Result<Option<f64>, StoreError> {
        let checks: std::collections::BTreeMap<String, f64> =
            self.setting(ADDON_CHECKS)?.unwrap_or_default();
        Ok(checks.get(game_folder).copied())
    }

    /// Records that a game version's addons were checked for updates.
    ///
    /// # Errors
    ///
    /// Fails on a database error or unreadable setting.
    pub fn set_addons_last_checked(&self, game_folder: &str, at_ms: f64) -> Result<(), StoreError> {
        let mut checks: std::collections::BTreeMap<String, f64> =
            self.setting(ADDON_CHECKS)?.unwrap_or_default();
        checks.insert(game_folder.to_owned(), at_ms);
        self.set_setting(ADDON_CHECKS, &checks)
    }

    /// The user's explicit ignore choices for a game version's addons, by main folder.
    ///
    /// # Errors
    ///
    /// Fails on a database error.
    pub fn ignore_choices(
        &self,
        game_folder: &str,
    ) -> Result<std::collections::HashMap<String, bool>, StoreError> {
        let mut statement = self.conn.prepare(
            "SELECT addon, ignored FROM addon_setting
             WHERE game_folder = ?1 AND ignored IS NOT NULL",
        )?;
        let rows = statement.query_map(params![game_folder], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, bool>(1)?))
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// A game version's pinned addons, by main folder (#25).
    ///
    /// # Errors
    ///
    /// Fails on a database error.
    pub fn pinned_addons(
        &self,
        game_folder: &str,
    ) -> Result<std::collections::HashSet<String>, StoreError> {
        let mut statement = self
            .conn
            .prepare("SELECT addon FROM addon_setting WHERE game_folder = ?1 AND pinned = 1")?;
        let rows = statement.query_map(params![game_folder], |r| r.get::<_, String>(0))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Pins an addon at its installed version, or unpins it.
    ///
    /// # Errors
    ///
    /// Fails on a database error.
    pub fn set_addon_pinned(
        &self,
        game_folder: &str,
        addon: &str,
        pinned: bool,
    ) -> Result<(), StoreError> {
        self.conn.execute(
            "INSERT INTO addon_setting (game_folder, addon, pinned) VALUES (?1, ?2, ?3)
             ON CONFLICT (game_folder, addon) DO UPDATE SET pinned = excluded.pinned",
            params![game_folder, addon, pinned],
        )?;
        Ok(())
    }

    /// Sets the release channel an addon follows, on every source it's mapped to. Returns whether
    /// it had a mapping to change.
    ///
    /// # Errors
    ///
    /// Fails on a database error.
    pub fn set_addon_channel(
        &self,
        game_folder: &str,
        addon: &str,
        channel: crate::Channel,
    ) -> Result<bool, StoreError> {
        let changed = self.conn.execute(
            "UPDATE mapping SET channel = ?3 WHERE game_folder = ?1 AND addon = ?2",
            params![game_folder, addon, channel.stored()],
        )?;
        Ok(changed > 0)
    }

    /// Records the user's choice to ignore an addon, or not.
    ///
    /// # Errors
    ///
    /// Fails on a database error.
    pub fn set_addon_ignored(
        &self,
        game_folder: &str,
        addon: &str,
        ignored: bool,
    ) -> Result<(), StoreError> {
        self.conn.execute(
            "INSERT INTO addon_setting (game_folder, addon, ignored) VALUES (?1, ?2, ?3)
             ON CONFLICT (game_folder, addon) DO UPDATE SET ignored = excluded.ignored",
            params![game_folder, addon, ignored],
        )?;
        Ok(())
    }

    /// This machine's ID for the sync folder: a random UUID, created the first time it's needed
    /// and kept from then on. It identifies nothing about the machine or the user.
    ///
    /// # Errors
    ///
    /// Fails on a database error.
    pub fn machine_id(&self) -> Result<String, StoreError> {
        if let Some(id) = self.setting::<String>(MACHINE_ID)? {
            return Ok(id);
        }
        let id = uuid::Uuid::new_v4().to_string();
        self.set_setting(MACHINE_ID, &id)?;
        Ok(id)
    }

    /// Install roots the user added (besides the platform's default location).
    ///
    /// # Errors
    ///
    /// Fails on a database error or unreadable setting.
    pub fn extra_installs(&self) -> Result<Vec<String>, StoreError> {
        Ok(self.setting(EXTRA_INSTALLS)?.unwrap_or_default())
    }

    /// Saves the install roots the user added.
    ///
    /// # Errors
    ///
    /// Fails on a database error.
    pub fn set_extra_installs(&self, roots: &[String]) -> Result<(), StoreError> {
        self.set_setting(EXTRA_INSTALLS, roots)
    }

    /// Whether matching may use other managers' records (`None` until the user chooses).
    ///
    /// # Errors
    ///
    /// Fails on a database error or unreadable setting.
    pub fn use_imports(&self) -> Result<Option<bool>, StoreError> {
        self.setting(USE_IMPORTS)
    }

    /// Records whether matching may use other managers' records.
    ///
    /// # Errors
    ///
    /// Fails on a database error.
    pub fn set_use_imports(&self, on: bool) -> Result<(), StoreError> {
        self.set_setting(USE_IMPORTS, &on)
    }

    /// The user's preferences; the defaults setup proposes until they're saved.
    ///
    /// # Errors
    ///
    /// Fails on a database error or unreadable setting.
    pub fn preferences(&self) -> Result<crate::Preferences, StoreError> {
        Ok(self.setting(PREFERENCES)?.unwrap_or_default())
    }

    /// Saves the user's preferences (validate them first).
    ///
    /// # Errors
    ///
    /// Fails on a database error.
    pub fn set_preferences(&self, preferences: &crate::Preferences) -> Result<(), StoreError> {
        self.set_setting(PREFERENCES, preferences)
    }

    /// Every mapping for a game version, ordered by addon and source.
    ///
    /// # Errors
    ///
    /// Fails on a database error or an unexpected stored value.
    pub fn mappings(&self, game_folder: &str) -> Result<Vec<Mapping>, StoreError> {
        let mut statement = self.conn.prepare(
            "SELECT game_folder, addon, source, project_id, channel, matched_by, confirmed
             FROM mapping WHERE game_folder = ?1 ORDER BY addon, source",
        )?;
        let mut rows = statement.query(params![game_folder])?;
        let mut out = Vec::new();
        while let Some(row) = rows.next()? {
            out.push(mapping_from_row(row)?);
        }
        Ok(out)
    }

    /// Creates or replaces the mapping for its game version, addon and source.
    ///
    /// # Errors
    ///
    /// Fails on a database error (including an empty project ID).
    pub fn put_mapping(&self, mapping: &Mapping) -> Result<(), StoreError> {
        self.conn.execute(
            "INSERT INTO mapping
                (game_folder, addon, source, project_id, channel, matched_by, confirmed)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT (game_folder, addon, source) DO UPDATE SET
                project_id = excluded.project_id,
                channel    = excluded.channel,
                matched_by = excluded.matched_by,
                confirmed  = excluded.confirmed",
            params![
                mapping.game_folder,
                mapping.addon,
                mapping.source.stored(),
                mapping.project_id,
                mapping.channel.stored(),
                mapping.matched_by.stored(),
                mapping.confirmed,
            ],
        )?;
        Ok(())
    }

    /// Confirms which source project an addon comes from: the mapping becomes the addon's only
    /// one, so the user's pick wins over the source order. The addon's channel is kept when it
    /// already had a mapping; otherwise it's stable. Returns the stored mapping.
    ///
    /// # Errors
    ///
    /// Fails on a database error (including an empty project ID); nothing changes then.
    pub fn confirm_mapping(
        &self,
        game_folder: &str,
        addon: &str,
        source: Source,
        project_id: &str,
        matched_by: crate::MatchedBy,
    ) -> Result<Mapping, StoreError> {
        let channel = self
            .mappings(game_folder)?
            .into_iter()
            .find(|m| m.addon == addon)
            .map_or(crate::Channel::Stable, |m| m.channel);
        let mapping = Mapping {
            game_folder: game_folder.to_owned(),
            addon: addon.to_owned(),
            source,
            project_id: project_id.to_owned(),
            channel,
            matched_by,
            confirmed: true,
        };
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "DELETE FROM mapping WHERE game_folder = ?1 AND addon = ?2 AND source <> ?3",
            params![game_folder, addon, source.stored()],
        )?;
        self.put_mapping(&mapping)?;
        tx.commit()?;
        Ok(mapping)
    }

    /// Removes every mapping of an addon: Addonium no longer knows where it comes from.
    ///
    /// # Errors
    ///
    /// Fails on a database error.
    pub fn forget_mappings(&self, game_folder: &str, addon: &str) -> Result<(), StoreError> {
        self.conn.execute(
            "DELETE FROM mapping WHERE game_folder = ?1 AND addon = ?2",
            params![game_folder, addon],
        )?;
        Ok(())
    }

    /// What Addonium installed for each addon of a game version, ordered by addon.
    ///
    /// # Errors
    ///
    /// Fails on a database error or an unexpected stored value.
    pub fn installed(&self, game_folder: &str) -> Result<Vec<InstalledRelease>, StoreError> {
        let mut statement = self.conn.prepare(
            "SELECT game_folder, addon, source, project_id, release_id, version, folders,
                    toc_version, installed_ms, previous_release_id, previous_version
             FROM installed WHERE game_folder = ?1 ORDER BY addon",
        )?;
        let mut rows = statement.query(params![game_folder])?;
        let mut out = Vec::new();
        while let Some(row) = rows.next()? {
            out.push(installed_from_row(row)?);
        }
        Ok(out)
    }

    /// Records a finished install and returns the stored record. `previous_*` are filled in
    /// here, from the record it replaces: a different release becomes the previous one, and
    /// reinstalling the same release keeps the previous one it had. Without such a record, the
    /// given `previous_*` are kept: the caller knows the replaced release from matching (#248). `replaces` names that record
    /// when the addon's main folder changed with the update (`None`: the same addon). If there's
    /// no record under that name but one under the new name, that one is replaced: the same
    /// install recorded twice (an install receipt applied again, #217) changes nothing.
    ///
    /// # Errors
    ///
    /// Fails on a database error (including an empty project or release ID); nothing changes
    /// then.
    pub fn record_install(
        &self,
        install: &InstalledRelease,
        replaces: Option<&str>,
    ) -> Result<InstalledRelease, StoreError> {
        let old_addon = replaces.unwrap_or(&install.addon);
        let records = self.installed(&install.game_folder)?;
        let before = records
            .iter()
            .find(|r| r.addon == old_addon)
            .or_else(|| records.iter().find(|r| r.addon == install.addon))
            .cloned();
        let (previous_release_id, previous_version) = match before {
            Some(b) if b.source == install.source && b.project_id == install.project_id => {
                if b.release_id == install.release_id {
                    (b.previous_release_id, b.previous_version)
                } else {
                    (Some(b.release_id), Some(b.version))
                }
            }
            // A different project (the user changed source): nothing to roll back to.
            Some(_) => (None, None),
            // Addonium didn't install the replaced files, but the caller may know exactly which
            // release they were, from matching (#248).
            None => (
                install.previous_release_id.clone(),
                install.previous_version.clone(),
            ),
        };
        let record = InstalledRelease {
            previous_release_id,
            previous_version,
            ..install.clone()
        };
        let folders = serde_json::to_string(&record.folders)?;
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "DELETE FROM installed WHERE game_folder = ?1 AND addon IN (?2, ?3)",
            params![record.game_folder, old_addon, record.addon],
        )?;
        tx.execute(
            "INSERT INTO installed
                (game_folder, addon, source, project_id, release_id, version, folders,
                 toc_version, installed_ms, previous_release_id, previous_version)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            params![
                record.game_folder,
                record.addon,
                record.source.stored(),
                record.project_id,
                record.release_id,
                record.version,
                folders,
                record.toc_version,
                record.installed_ms,
                record.previous_release_id,
                record.previous_version,
            ],
        )?;
        tx.commit()?;
        Ok(record)
    }

    /// The folder hashes kept for a game version (#166), ordered by folder.
    ///
    /// # Errors
    ///
    /// Fails on a database error or an unexpected stored value.
    pub fn folder_hashes(&self, game_folder: &str) -> Result<Vec<CachedHashes>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT folder, file_count, total_size, newest_mtime_ns, newest_ctime_ns, inode,
                    algorithm, fingerprint, wago_hash
             FROM folder_hash WHERE game_folder = ?1 ORDER BY folder",
        )?;
        let mut rows = stmt.query(params![game_folder])?;
        let mut out = Vec::new();
        while let Some(row) = rows.next()? {
            out.push(hashes_from_row(row)?);
        }
        Ok(out)
    }

    /// Keeps `fresh` folder hashes for a game version, replacing older ones of the same folders,
    /// and forgets those of folders not in `present` (gone from `Interface/AddOns`).
    ///
    /// # Errors
    ///
    /// Fails on a database error; nothing changes then.
    pub fn save_folder_hashes(
        &self,
        game_folder: &str,
        fresh: &[CachedHashes],
        present: &[String],
    ) -> Result<(), StoreError> {
        let tx = self.conn.unchecked_transaction()?;
        for h in fresh {
            let s = &h.signature;
            let as_i64 = |n: u64| i64::try_from(n).unwrap_or(i64::MAX);
            tx.execute(
                "INSERT INTO folder_hash
                    (game_folder, folder, file_count, total_size, newest_mtime_ns,
                     newest_ctime_ns, inode, algorithm, fingerprint, wago_hash)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
                 ON CONFLICT (game_folder, folder) DO UPDATE SET
                    file_count = excluded.file_count, total_size = excluded.total_size,
                    newest_mtime_ns = excluded.newest_mtime_ns,
                    newest_ctime_ns = excluded.newest_ctime_ns, inode = excluded.inode,
                    algorithm = excluded.algorithm, fingerprint = excluded.fingerprint,
                    wago_hash = excluded.wago_hash",
                params![
                    game_folder,
                    h.folder,
                    as_i64(s.file_count),
                    as_i64(s.total_size),
                    s.newest_mtime_ns,
                    s.newest_ctime_ns,
                    i64::from_ne_bytes(s.inode.to_ne_bytes()),
                    i64::from(h.algorithm),
                    h.fingerprint.map(i64::from),
                    h.wago_hash,
                ],
            )?;
        }
        let kept: Vec<String> = {
            let mut stmt = tx.prepare("SELECT folder FROM folder_hash WHERE game_folder = ?1")?;
            let rows = stmt.query_map(params![game_folder], |r| r.get(0))?;
            rows.collect::<Result<_, _>>()?
        };
        for folder in kept.iter().filter(|f| !present.contains(f)) {
            tx.execute(
                "DELETE FROM folder_hash WHERE game_folder = ?1 AND folder = ?2",
                params![game_folder, folder],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Which addons belong under another (`member` → `root`, by main folder), as learned from
    /// exact release matches.
    ///
    /// # Errors
    ///
    /// Fails on a database error.
    pub fn addon_groups(&self, game_folder: &str) -> Result<Vec<(String, String)>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT member, root FROM addon_group WHERE game_folder = ?1 ORDER BY member",
        )?;
        let rows = stmt.query_map(params![game_folder], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Records that `members` ship in one download with `root`, and forgets what was stored for
    /// the members on their own: mappings (the root's source is the addon's source), installed
    /// records and ignore choices.
    ///
    /// # Errors
    ///
    /// Fails on a database error.
    pub fn remember_group(
        &self,
        game_folder: &str,
        root: &str,
        members: &[String],
    ) -> Result<(), StoreError> {
        let tx = self.conn.unchecked_transaction()?;
        // A root that is itself a member hands its members to its own root.
        let root: String = tx
            .query_row(
                "SELECT root FROM addon_group WHERE game_folder = ?1 AND member = ?2",
                params![game_folder, root],
                |r| r.get(0),
            )
            .optional()?
            .unwrap_or_else(|| root.to_owned());
        let root = root.as_str();
        for member in members.iter().filter(|m| m.as_str() != root) {
            tx.execute(
                "INSERT INTO addon_group (game_folder, member, root) VALUES (?1, ?2, ?3)
                 ON CONFLICT (game_folder, member) DO UPDATE SET root = excluded.root",
                params![game_folder, member, root],
            )?;
            // Members that had members of their own hand them on.
            tx.execute(
                "UPDATE addon_group SET root = ?3 WHERE game_folder = ?1 AND root = ?2",
                params![game_folder, member, root],
            )?;
            for table in ["mapping", "installed", "addon_setting"] {
                tx.execute(
                    &format!("DELETE FROM {table} WHERE game_folder = ?1 AND addon = ?2"),
                    params![game_folder, member],
                )?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// Forgets the group members of `root` that aren't among `keep` (the folders its newly
    /// installed release ships).
    ///
    /// # Errors
    ///
    /// Fails on a database error.
    pub fn keep_group_members(
        &self,
        game_folder: &str,
        root: &str,
        keep: &[String],
    ) -> Result<(), StoreError> {
        for (member, _) in self
            .addon_groups(game_folder)?
            .into_iter()
            .filter(|(m, r)| r == root && !keep.iter().any(|k| k.eq_ignore_ascii_case(m)))
        {
            self.conn.execute(
                "DELETE FROM addon_group WHERE game_folder = ?1 AND member = ?2",
                params![game_folder, member],
            )?;
        }
        Ok(())
    }

    /// Forgets everything stored about an addon that was removed: its mappings, installed
    /// record, ignore choice and grouping.
    ///
    /// # Errors
    ///
    /// Fails on a database error.
    pub fn forget_addon(&self, game_folder: &str, addon: &str) -> Result<(), StoreError> {
        let tx = self.conn.unchecked_transaction()?;
        for table in ["mapping", "installed", "addon_setting"] {
            tx.execute(
                &format!("DELETE FROM {table} WHERE game_folder = ?1 AND addon = ?2"),
                params![game_folder, addon],
            )?;
        }
        tx.execute(
            "DELETE FROM addon_group WHERE game_folder = ?1 AND (member = ?2 OR root = ?2)",
            params![game_folder, addon],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Forgets the installed record of one addon.
    ///
    /// # Errors
    ///
    /// Fails on a database error.
    pub fn forget_install(&self, game_folder: &str, addon: &str) -> Result<(), StoreError> {
        self.conn.execute(
            "DELETE FROM installed WHERE game_folder = ?1 AND addon = ?2",
            params![game_folder, addon],
        )?;
        Ok(())
    }

    /// Removes one mapping. Removing one that doesn't exist is fine.
    ///
    /// # Errors
    ///
    /// Fails on a database error.
    pub fn delete_mapping(
        &self,
        game_folder: &str,
        addon: &str,
        source: Source,
    ) -> Result<(), StoreError> {
        self.conn.execute(
            "DELETE FROM mapping WHERE game_folder = ?1 AND addon = ?2 AND source = ?3",
            params![game_folder, addon, source.stored()],
        )?;
        Ok(())
    }
}

/// Applies the steps not yet recorded in `PRAGMA user_version`, each in its own transaction.
fn migrate(conn: &mut Connection, steps: &[&str]) -> Result<(), StoreError> {
    let current: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    let supported = i64::try_from(steps.len()).unwrap_or(i64::MAX);
    if current > supported {
        return Err(StoreError::SchemaTooNew {
            found: current,
            supported,
        });
    }
    for (version, sql) in (1_i64..)
        .zip(steps)
        .skip(usize::try_from(current).unwrap_or(0))
    {
        let tx = conn.transaction()?;
        tx.execute_batch(sql)?;
        tx.pragma_update(None, "user_version", version)?;
        tx.commit()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Channel, MatchedBy};

    #[test]
    fn fresh_database_is_fully_migrated() {
        let store = Store::open_in_memory().expect("opens");
        assert_eq!(store.schema_version().expect("version"), latest_version());
    }

    #[test]
    fn reopening_keeps_data_and_is_idempotent() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("nested").join("state.db");
        {
            let store = Store::open(&path).expect("creates");
            store
                .set_setting("launcher.order", &["_forever_", "_classic_era_"])
                .expect("set");
        }
        let store = Store::open(&path).expect("reopens");
        assert_eq!(store.schema_version().expect("version"), latest_version());
        let order: Option<Vec<String>> = store.setting("launcher.order").expect("get");
        assert_eq!(
            order,
            Some(vec!["_forever_".to_owned(), "_classic_era_".to_owned()])
        );
    }

    #[test]
    fn settings_round_trip_and_overwrite() {
        let store = Store::open_in_memory().expect("opens");
        assert_eq!(store.setting::<bool>("updates.auto").expect("get"), None);
        store.set_setting("updates.auto", &true).expect("set");
        store
            .set_setting("updates.auto", &false)
            .expect("overwrite");
        assert_eq!(
            store.setting::<bool>("updates.auto").expect("get"),
            Some(false)
        );
    }

    #[test]
    fn mismatched_setting_type_is_an_error_not_a_panic() {
        let store = Store::open_in_memory().expect("opens");
        store.set_setting("x", &"text").expect("set");
        assert!(matches!(
            store.setting::<u32>("x"),
            Err(StoreError::Json(_))
        ));
    }

    #[test]
    fn refuses_a_database_from_a_newer_app() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("state.db");
        Store::open(&path).expect("creates");
        {
            let conn = Connection::open(&path).expect("raw open");
            conn.pragma_update(None, "user_version", latest_version() + 1)
                .expect("bump");
        }
        assert!(matches!(
            Store::open(&path),
            Err(StoreError::SchemaTooNew { found, supported }) if found == latest_version() + 1 && supported == latest_version()
        ));
    }

    fn mapping(addon: &str, source: Source, project: &str) -> Mapping {
        Mapping {
            game_folder: "_forever_".to_owned(),
            addon: addon.to_owned(),
            source,
            project_id: project.to_owned(),
            channel: Channel::Stable,
            matched_by: MatchedBy::Fingerprint,
            confirmed: false,
        }
    }

    #[test]
    fn mappings_round_trip_replace_and_delete() {
        let store = Store::open_in_memory().expect("opens");
        let dbm_cf = mapping("DBM-Core", Source::Curseforge, "3358");
        let dbm_wowi = Mapping {
            matched_by: MatchedBy::TocId,
            ..mapping("DBM-Core", Source::Wowinterface, "8814")
        };
        store.put_mapping(&dbm_cf).expect("put");
        store.put_mapping(&dbm_wowi).expect("put second source");
        let other_game = Mapping {
            game_folder: "_classic_era_".to_owned(),
            ..mapping("Questie", Source::Curseforge, "334372")
        };
        store.put_mapping(&other_game).expect("put other game");
        assert_eq!(
            store.mappings("_forever_").expect("list"),
            vec![dbm_cf.clone(), dbm_wowi.clone()]
        );

        let confirmed = Mapping {
            confirmed: true,
            channel: Channel::Beta,
            matched_by: MatchedBy::User,
            ..dbm_cf.clone()
        };
        store.put_mapping(&confirmed).expect("replace");
        assert_eq!(
            store.mappings("_forever_").expect("list"),
            vec![confirmed, dbm_wowi]
        );

        store
            .delete_mapping("_forever_", "DBM-Core", Source::Wowinterface)
            .expect("delete");
        store
            .delete_mapping("_forever_", "DBM-Core", Source::Wowinterface)
            .expect("again");
        assert_eq!(store.mappings("_forever_").expect("list").len(), 1);
        assert_eq!(
            store.mappings("_classic_era_").expect("list"),
            vec![other_game]
        );
    }

    #[test]
    fn mapping_constraints_reject_bad_rows() {
        let store = Store::open_in_memory().expect("opens");
        assert!(
            store
                .put_mapping(&mapping("X", Source::Curseforge, ""))
                .is_err(),
            "empty project id"
        );
        let bad = store.conn.execute(
            "INSERT INTO mapping (game_folder, addon, source, project_id, matched_by)
             VALUES ('_retail_', 'X', 'nowhere', '1', 'tocId')",
            [],
        );
        assert!(bad.is_err(), "unknown source");
        // A value written by something else is reported, not trusted.
        store
            .conn
            .execute_batch(
                "PRAGMA ignore_check_constraints = ON;
                INSERT INTO mapping (game_folder, addon, source, project_id, channel, matched_by)
                VALUES ('_retail_', 'X', 'curseforge', '1', 'nightly', 'tocId');
                PRAGMA ignore_check_constraints = OFF;",
            )
            .expect("forced insert");
        assert!(matches!(
            store.mappings("_retail_"),
            Err(StoreError::BadValue {
                column: "channel",
                ..
            })
        ));
    }

    #[test]
    fn source_order_and_enabled_sources() {
        let store = Store::open_in_memory().expect("opens");
        assert_eq!(
            store.source_order().expect("order"),
            DEFAULT_SOURCE_ORDER.to_vec()
        );
        assert!(
            store.enabled_sources().expect("enabled").is_empty(),
            "nothing enabled by default"
        );

        store
            .set_source_order(&[
                Source::Wowinterface,
                Source::Curseforge,
                Source::Wowinterface,
            ])
            .expect("set");
        assert_eq!(
            store.source_order().expect("order"),
            vec![
                Source::Wowinterface,
                Source::Curseforge,
                Source::Tukui,
                Source::Wago,
                Source::Github,
                Source::Gitlab
            ],
            "duplicates dropped, missing sources appended"
        );
        assert!(store.keep_previous_sources().expect("keep").is_empty());
        store
            .set_keep_previous_sources(&[Source::Wago])
            .expect("keep");
        assert_eq!(
            store.keep_previous_sources().expect("keep"),
            vec![Source::Wago]
        );
        store
            .set_enabled_sources(&[Source::Curseforge, Source::Wowinterface])
            .expect("set");
        assert_eq!(
            store.enabled_sources().expect("enabled"),
            vec![Source::Curseforge, Source::Wowinterface]
        );
        let raw: String = store
            .conn
            .query_row(
                "SELECT value FROM setting WHERE key = ?1",
                params![SOURCE_ORDER],
                |r| r.get(0),
            )
            .expect("raw");
        assert_eq!(raw, r#"["wowinterface","curseforge","wowinterface"]"#);
    }

    #[test]
    fn an_order_saved_before_tukui_keeps_its_sequence() {
        let store = Store::open_in_memory().expect("opens");
        let before_tukui = [
            Source::Github,
            Source::Wago,
            Source::Curseforge,
            Source::Wowinterface,
        ];
        store.set_source_order(&before_tukui).expect("set");
        let mut expected = before_tukui.to_vec();
        expected.extend([Source::Tukui, Source::Gitlab]);
        assert_eq!(
            store.source_order().expect("order"),
            expected,
            "new sources go last, so nobody's order changes (ADR-0012)"
        );
    }

    #[test]
    fn every_source_can_be_mapped_and_recorded() {
        let store = Store::open_in_memory().expect("opens");
        for (i, source) in Source::ALL.iter().enumerate() {
            let addon = format!("Addon{i}");
            store
                .confirm_mapping("_retail_", &addon, *source, "1", crate::MatchedBy::User)
                .unwrap_or_else(|e| panic!("{source:?} mapping: {e}"));
            store
                .record_install(&install(&addon, *source, "1", "r1", "1.0"), None)
                .unwrap_or_else(|e| panic!("{source:?} install: {e}"));
        }
        assert_eq!(
            store.mappings("_retail_").expect("mappings").len(),
            Source::ALL.len()
        );
        assert_eq!(
            store.installed("_retail_").expect("installed").len(),
            Source::ALL.len()
        );
    }

    fn install(
        addon: &str,
        source: Source,
        project: &str,
        release: &str,
        version: &str,
    ) -> InstalledRelease {
        InstalledRelease {
            game_folder: "_retail_".to_owned(),
            addon: addon.to_owned(),
            source,
            project_id: project.to_owned(),
            release_id: release.to_owned(),
            version: version.to_owned(),
            folders: vec![addon.to_owned(), format!("{addon}_Options")],
            toc_version: Some(version.to_owned()),
            installed_ms: 1_000.0,
            previous_release_id: None,
            previous_version: None,
        }
    }

    #[test]
    fn a_removed_addon_is_forgotten_entirely() {
        let store = Store::open_in_memory().expect("opens");
        for addon in ["Meters", "Other"] {
            store
                .confirm_mapping(
                    "_retail_",
                    addon,
                    Source::Curseforge,
                    "9",
                    crate::MatchedBy::User,
                )
                .expect("mapping");
            store
                .record_install(&install(addon, Source::Curseforge, "9", "101", "1.0"), None)
                .expect("install");
            store
                .set_addon_ignored("_retail_", addon, true)
                .expect("ignored");
        }
        store.forget_addon("_retail_", "Meters").expect("forgets");
        let left = |list: Vec<String>| list == vec!["Other".to_owned()];
        assert!(left(
            store
                .mappings("_retail_")
                .expect("m")
                .into_iter()
                .map(|m| m.addon)
                .collect()
        ));
        assert!(left(
            store
                .installed("_retail_")
                .expect("i")
                .into_iter()
                .map(|r| r.addon)
                .collect()
        ));
        assert!(left(
            store
                .ignore_choices("_retail_")
                .expect("s")
                .into_keys()
                .collect()
        ));
    }

    #[test]
    fn installs_remember_the_release_before() {
        let store = Store::open_in_memory().expect("opens");
        let previous =
            |r: &InstalledRelease| (r.previous_release_id.clone(), r.previous_version.clone());
        let first = store
            .record_install(
                &install("Meters", Source::Curseforge, "9", "101", "1.0"),
                None,
            )
            .expect("first");
        assert_eq!(previous(&first), (None, None), "nothing before the first");
        let ignored = InstalledRelease {
            previous_release_id: Some("100".into()),
            previous_version: Some("0.9".into()),
            ..install("Meters", Source::Curseforge, "9", "102", "1.1")
        };
        let second = store.record_install(&ignored, None).expect("second");
        assert_eq!(
            previous(&second),
            (Some("101".into()), Some("1.0".into())),
            "Addonium's own record wins over the caller's"
        );
        store.forget_install("_retail_", "Meters").expect("forget");
        store
            .record_install(
                &install("Meters", Source::Curseforge, "9", "101", "1.0"),
                None,
            )
            .expect("first again");
        let second = store
            .record_install(
                &install("Meters", Source::Curseforge, "9", "102", "1.1"),
                None,
            )
            .expect("second");
        assert_eq!(previous(&second), (Some("101".into()), Some("1.0".into())));
        let again = store
            .record_install(
                &install("Meters", Source::Curseforge, "9", "102", "1.1"),
                None,
            )
            .expect("reinstall");
        assert_eq!(
            previous(&again),
            (Some("101".into()), Some("1.0".into())),
            "reinstalling keeps the previous release"
        );
        assert_eq!(store.installed("_retail_").expect("read"), vec![again]);

        let moved = store
            .record_install(
                &install("MetersNew", Source::Curseforge, "9", "103", "2.0"),
                Some("Meters"),
            )
            .expect("renamed main folder");
        assert_eq!(previous(&moved), (Some("102".into()), Some("1.1".into())));
        assert_eq!(
            store.installed("_retail_").expect("read"),
            vec![moved.clone()],
            "the old record is replaced"
        );
        let moved_again = store
            .record_install(
                &install("MetersNew", Source::Curseforge, "9", "103", "2.0"),
                Some("Meters"),
            )
            .expect("recorded twice");
        assert_eq!(moved_again, moved, "recording it again changes nothing");

        let switched = store
            .record_install(
                &install("MetersNew", Source::Wago, "abc", "r5", "2.0"),
                None,
            )
            .expect("other source");
        assert_eq!(
            previous(&switched),
            (None, None),
            "no rollback across projects"
        );

        store
            .forget_install("_retail_", "MetersNew")
            .expect("forget");
        store
            .forget_install("_retail_", "MetersNew")
            .expect("twice");
        assert!(store.installed("_retail_").expect("read").is_empty());
        assert!(
            store
                .record_install(&install("X", Source::Wago, "abc", "", "1"), None)
                .is_err(),
            "an empty release ID is refused"
        );
    }

    #[test]
    fn a_first_install_keeps_the_release_matching_proved() {
        let store = Store::open_in_memory().expect("opens");
        let proved = InstalledRelease {
            previous_release_id: Some("100".into()),
            previous_version: Some("0.9".into()),
            ..install("Meters", Source::Curseforge, "9", "101", "1.0")
        };
        let first = store.record_install(&proved, None).expect("first");
        assert_eq!(
            (first.previous_release_id, first.previous_version),
            (Some("100".into()), Some("0.9".into()))
        );
    }

    #[test]
    fn copy_database_copies_without_touching_the_original() {
        let dir = tempfile::tempdir().expect("tempdir");
        let from = dir.path().join("state.db");
        let to = dir.path().join("dev").join("state.db");
        let original = Store::open(&from).expect("open");
        original
            .set_extra_installs(&["/Games/World of Warcraft".to_owned()])
            .expect("write");
        // The original stays open, as a running release would keep it.
        Store::copy_database(&from, &to).expect("copy");
        let copy = Store::open(&to).expect("open copy");
        assert_eq!(
            copy.extra_installs().expect("read"),
            ["/Games/World of Warcraft"]
        );
        copy.set_extra_installs(&[]).expect("write copy");
        assert_eq!(original.extra_installs().expect("read").len(), 1);
        assert!(!to.with_extension("db.tmp").exists());

        let missing = dir.path().join("missing.db");
        let other = dir.path().join("other.db");
        assert!(Store::copy_database(&missing, &other).is_err());
        assert!(!other.exists());
    }

    #[test]
    fn upgrades_from_every_previous_version() {
        for version in 0..MIGRATIONS.len() {
            let dir = tempfile::tempdir().expect("tempdir");
            let path = dir.path().join("state.db");
            {
                let mut conn = Connection::open(&path).expect("raw open");
                migrate(&mut conn, &MIGRATIONS[..version]).expect("old schema");
                if version >= 1 {
                    conn.execute(
                        "INSERT INTO setting (key, value) VALUES ('launcher.order', '[]')",
                        [],
                    )
                    .expect("setting");
                }
                if version >= 2 {
                    conn.execute(
                        "INSERT INTO mapping (game_folder, addon, source, project_id, channel, matched_by, confirmed)
                         VALUES ('_retail_', 'DBM-Core', 'curseforge', '3358', 'beta', 'tocId', 1)",
                        [],
                    )
                    .expect("mapping");
                }
            }
            let store = Store::open(&path)
                .unwrap_or_else(|e| panic!("upgrading from version {version}: {e}"));
            assert_eq!(store.schema_version().expect("version"), latest_version());
            let mappings = store.mappings("_retail_").expect("mappings");
            assert_eq!(mappings.len(), usize::from(version >= 2), "from {version}");
            if version >= 1 {
                assert_eq!(
                    store
                        .setting::<Vec<String>>("launcher.order")
                        .expect("kept"),
                    Some(vec![])
                );
            }
            assert!(store.installed("_retail_").expect("table").is_empty());
            assert!(store.addon_groups("_retail_").expect("table").is_empty());
            assert!(store.folder_hashes("_retail_").expect("table").is_empty());
        }
    }

    #[test]
    fn pins_and_channels_are_kept_per_game_version() {
        let store = Store::open_in_memory().expect("opens");
        assert!(store.pinned_addons("_retail_").expect("read").is_empty());
        store
            .set_addon_ignored("_retail_", "DBM-Core", true)
            .expect("ignore");
        store
            .set_addon_pinned("_retail_", "DBM-Core", true)
            .expect("pin");
        store
            .set_addon_pinned("_classic_", "Details", true)
            .expect("pin");
        let pinned = store.pinned_addons("_retail_").expect("read");
        assert_eq!(pinned.into_iter().collect::<Vec<_>>(), vec!["DBM-Core"]);
        // Pinning keeps the ignore choice, and unpinning keeps the row's other choices.
        assert_eq!(
            store
                .ignore_choices("_retail_")
                .expect("read")
                .get("DBM-Core"),
            Some(&true)
        );
        store
            .set_addon_pinned("_retail_", "DBM-Core", false)
            .expect("unpin");
        assert!(store.pinned_addons("_retail_").expect("read").is_empty());
        assert_eq!(store.pinned_addons("_classic_").expect("read").len(), 1);
        // Removing the addon forgets its pin.
        store.forget_addon("_classic_", "Details").expect("forget");
        assert!(store.pinned_addons("_classic_").expect("read").is_empty());

        assert!(
            !store
                .set_addon_channel("_retail_", "DBM-Core", crate::Channel::Beta)
                .expect("no mapping")
        );
        let mapping = |source| Mapping {
            game_folder: "_retail_".to_owned(),
            addon: "DBM-Core".to_owned(),
            source,
            project_id: "3358".to_owned(),
            channel: crate::Channel::Stable,
            matched_by: crate::MatchedBy::TocId,
            confirmed: false,
        };
        store
            .put_mapping(&mapping(Source::Curseforge))
            .expect("put");
        store.put_mapping(&mapping(Source::Wago)).expect("put");
        assert!(
            store
                .set_addon_channel("_retail_", "DBM-Core", crate::Channel::Alpha)
                .expect("set")
        );
        assert!(
            store
                .mappings("_retail_")
                .expect("read")
                .iter()
                .all(|m| m.channel == crate::Channel::Alpha)
        );
    }

    fn hashes(folder: &str, size: u64, fingerprint: Option<u32>) -> CachedHashes {
        CachedHashes {
            folder: folder.to_owned(),
            signature: FolderSignature {
                file_count: 3,
                total_size: size,
                newest_mtime_ns: 1_700_000_000_000_000_000,
                newest_ctime_ns: Some(1_700_000_000_500_000_000),
                // Above i64::MAX: stored by its bits.
                inode: u64::MAX - 7,
            },
            algorithm: 1,
            fingerprint,
            wago_hash: fingerprint.map(|_| "0123456789abcdef0123456789abcdef".to_owned()),
        }
    }

    #[test]
    fn folder_hashes_round_trip_replace_and_forget_gone_folders() {
        let store = Store::open_in_memory().expect("opens");
        let present = |names: &[&str]| names.iter().map(|n| (*n).to_owned()).collect::<Vec<_>>();
        store
            .save_folder_hashes(
                "_retail_",
                &[
                    hashes("DBM-Core", 10, Some(u32::MAX)),
                    hashes("Empty", 0, None),
                ],
                &present(&["DBM-Core", "Empty"]),
            )
            .expect("save");
        let mut none_ctime = hashes("Other", 1, Some(1));
        none_ctime.signature.newest_ctime_ns = None;
        store
            .save_folder_hashes("_classic_era_", &[none_ctime.clone()], &present(&["Other"]))
            .expect("other game version");
        assert_eq!(
            store.folder_hashes("_retail_").expect("read"),
            vec![
                hashes("DBM-Core", 10, Some(u32::MAX)),
                hashes("Empty", 0, None)
            ]
        );
        assert_eq!(
            store.folder_hashes("_classic_era_").expect("read"),
            vec![none_ctime]
        );

        // A changed folder replaces its entry; a folder no longer installed is forgotten.
        store
            .save_folder_hashes(
                "_retail_",
                &[hashes("DBM-Core", 11, Some(5))],
                &present(&["DBM-Core"]),
            )
            .expect("save again");
        assert_eq!(
            store.folder_hashes("_retail_").expect("read"),
            vec![hashes("DBM-Core", 11, Some(5))]
        );
        assert_eq!(
            store.folder_hashes("_classic_era_").expect("read").len(),
            1,
            "other game versions are untouched"
        );
    }

    #[test]
    fn groups_take_over_their_members() {
        let store = Store::open_in_memory().expect("opens");
        for (addon, source) in [
            ("Questie", Source::Curseforge),
            ("QuestieDB", Source::Wago),
            ("QuestieTrace", Source::Curseforge),
        ] {
            store
                .confirm_mapping(
                    "_classic_era_",
                    addon,
                    source,
                    "1",
                    crate::MatchedBy::Fingerprint,
                )
                .expect("mapping");
        }
        store
            .remember_group("_classic_era_", "QuestieDB", &["QuestieTrace".to_owned()])
            .expect("first");
        store
            .remember_group("_classic_era_", "Questie", &["QuestieDB".to_owned()])
            .expect("second");
        assert_eq!(
            store.addon_groups("_classic_era_").expect("groups"),
            vec![
                ("QuestieDB".to_owned(), "Questie".to_owned()),
                ("QuestieTrace".to_owned(), "Questie".to_owned()),
            ],
            "a member's members move to the new root"
        );
        let mapped: Vec<_> = store
            .mappings("_classic_era_")
            .expect("mappings")
            .into_iter()
            .map(|m| (m.addon, m.source))
            .collect();
        assert_eq!(mapped, vec![("Questie".to_owned(), Source::Curseforge)]);
        store
            .keep_group_members(
                "_classic_era_",
                "Questie",
                &["Questie".to_owned(), "QuestieTrace".to_owned()],
            )
            .expect("kept");
        assert_eq!(
            store.addon_groups("_classic_era_").expect("groups"),
            vec![("QuestieTrace".to_owned(), "Questie".to_owned())],
            "a member the new release doesn't ship is forgotten"
        );
        store
            .forget_addon("_classic_era_", "Questie")
            .expect("removed");
        assert!(
            store
                .addon_groups("_classic_era_")
                .expect("groups")
                .is_empty()
        );
    }

    #[test]
    fn upgrades_a_version_1_database() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("state.db");
        {
            let mut conn = Connection::open(&path).expect("raw open");
            migrate(&mut conn, &MIGRATIONS[..1]).expect("v1");
            conn.execute(
                "INSERT INTO setting (key, value) VALUES ('launcher.order', '[]')",
                [],
            )
            .expect("v1 data");
        }
        let store = Store::open(&path).expect("upgrades");
        assert_eq!(store.schema_version().expect("version"), latest_version());
        assert_eq!(
            store
                .setting::<Vec<String>>("launcher.order")
                .expect("kept"),
            Some(vec![])
        );
        assert!(store.mappings("_retail_").expect("table exists").is_empty());
    }

    #[test]
    fn version_2_mappings_survive_the_rebuild_and_accept_folders() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("state.db");
        {
            let mut conn = Connection::open(&path).expect("raw open");
            migrate(&mut conn, &MIGRATIONS[..2]).expect("v2");
            conn.execute(
                "INSERT INTO mapping (game_folder, addon, source, project_id, channel, matched_by, confirmed)
                 VALUES ('_forever_', 'DBM-Core', 'curseforge', '3358', 'beta', 'fingerprint', 1)",
                [],
            )
            .expect("v2 row");
        }
        let store = Store::open(&path).expect("upgrades");
        assert_eq!(
            store.mappings("_forever_").expect("kept"),
            vec![Mapping {
                channel: Channel::Beta,
                confirmed: true,
                ..mapping("DBM-Core", Source::Curseforge, "3358")
            }]
        );
        store
            .put_mapping(&Mapping {
                matched_by: MatchedBy::Folders,
                ..mapping("DBM-Core", Source::Wowinterface, "8814")
            })
            .expect("folders accepted");
    }

    #[test]
    fn every_matched_by_value_can_be_stored() {
        let store = Store::open_in_memory().expect("opens");
        for (i, matched_by) in MatchedBy::ALL.iter().copied().enumerate() {
            store
                .put_mapping(&Mapping {
                    matched_by,
                    ..mapping(&format!("Addon{i}"), Source::Wago, "abc")
                })
                .unwrap_or_else(|e| panic!("{matched_by:?}: {e}"));
        }
        assert_eq!(
            store.mappings("_forever_").expect("list").len(),
            MatchedBy::ALL.len()
        );
    }

    #[test]
    fn onboarding_progress_round_trips_and_rejects_odd_steps() {
        let store = Store::open_in_memory().expect("opens");
        assert_eq!(
            store.onboarding().expect("read"),
            crate::OnboardingState::default()
        );
        store.set_onboarding_step("sources").expect("step");
        store.set_onboarding_completed(true).expect("done");
        assert_eq!(
            store.onboarding().expect("read"),
            crate::OnboardingState {
                completed: true,
                step: Some("sources".to_owned())
            }
        );
        for bad in ["", "two words", "../x", &"x".repeat(65)] {
            assert!(store.set_onboarding_step(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn preferences_default_until_saved() {
        let store = Store::open_in_memory().expect("opens");
        assert_eq!(
            store.preferences().expect("read"),
            crate::Preferences::default()
        );
        let chosen = crate::Preferences {
            check_app_updates: false,
            backups_keep: 10,
            ..crate::Preferences::default()
        };
        store.set_preferences(&chosen).expect("save");
        assert_eq!(store.preferences().expect("read"), chosen);
    }

    #[test]
    fn last_update_check_round_trips() {
        let store = Store::open_in_memory().expect("opens");
        assert_eq!(store.last_update_check().expect("read"), None);
        store
            .set_last_update_check(1_797_099_663_000.0)
            .expect("save");
        assert_eq!(
            store.last_update_check().expect("read"),
            Some(1_797_099_663_000.0)
        );
    }

    #[test]
    fn addon_checks_are_per_game_version() {
        let store = Store::open_in_memory().expect("opens");
        assert_eq!(store.addons_last_checked("_retail_").expect("read"), None);
        store
            .set_addons_last_checked("_retail_", 1.0)
            .expect("save");
        store
            .set_addons_last_checked("_forever_", 2.0)
            .expect("save");
        assert_eq!(
            store.addons_last_checked("_retail_").expect("read"),
            Some(1.0)
        );
        assert_eq!(
            store.addons_last_checked("_forever_").expect("read"),
            Some(2.0)
        );
    }

    #[test]
    fn ignore_choices_are_per_game_version_and_replaceable() {
        let store = Store::open_in_memory().expect("opens");
        assert!(store.ignore_choices("_forever_").expect("read").is_empty());
        store
            .set_addon_ignored("_forever_", "DBM-Challenges", false)
            .expect("save");
        store
            .set_addon_ignored("_forever_", "Questie", true)
            .expect("save");
        store
            .set_addon_ignored("_retail_", "Questie", false)
            .expect("save");
        store
            .set_addon_ignored("_forever_", "Questie", false)
            .expect("replace");
        let forever = store.ignore_choices("_forever_").expect("read");
        assert_eq!(forever.get("DBM-Challenges"), Some(&false));
        assert_eq!(forever.get("Questie"), Some(&false));
        assert_eq!(store.ignore_choices("_retail_").expect("read").len(), 1);
    }

    #[test]
    fn confirming_replaces_other_sources_and_keeps_the_channel() {
        let store = Store::open_in_memory().expect("opens");
        let mut beta = mapping("DBM-Core", Source::Curseforge, "3358");
        beta.channel = Channel::Beta;
        store.put_mapping(&beta).expect("put");
        store
            .put_mapping(&mapping("DBM-Core", Source::Wowinterface, "8814"))
            .expect("put");
        store
            .put_mapping(&mapping("Questie", Source::Curseforge, "334372"))
            .expect("put");

        let confirmed = store
            .confirm_mapping(
                "_forever_",
                "DBM-Core",
                Source::Wago,
                "qv63LLKb",
                MatchedBy::TocId,
            )
            .expect("confirm");
        assert_eq!(confirmed.channel, Channel::Beta);
        assert!(confirmed.confirmed);
        let rows = store.mappings("_forever_").expect("read");
        assert_eq!(rows.len(), 2);
        assert!(rows.contains(&confirmed));
        assert!(rows.iter().any(|m| m.addon == "Questie"));

        // A first mapping is stable.
        let fresh = store
            .confirm_mapping(
                "_retail_",
                "Details",
                Source::Curseforge,
                "61284",
                MatchedBy::Name,
            )
            .expect("confirm");
        assert_eq!(fresh.channel, Channel::Stable);

        // A rejected row leaves the earlier mappings alone.
        assert!(
            store
                .confirm_mapping(
                    "_forever_",
                    "DBM-Core",
                    Source::Curseforge,
                    "",
                    MatchedBy::User
                )
                .is_err()
        );
        assert_eq!(
            store.mappings("_forever_").expect("read"),
            rows,
            "rolled back"
        );

        store
            .forget_mappings("_forever_", "DBM-Core")
            .expect("forget");
        let rest = store.mappings("_forever_").expect("read");
        assert_eq!(rest.len(), 1);
        assert_eq!(rest[0].addon, "Questie");
    }

    #[test]
    fn machine_id_is_created_once() {
        let store = Store::open_in_memory().expect("opens");
        let first = store.machine_id().expect("id");
        assert_eq!(store.machine_id().expect("id"), first);
        assert!(uuid::Uuid::parse_str(&first).is_ok());
    }

    #[test]
    fn failed_migration_rolls_back_its_step() {
        let mut conn = Connection::open_in_memory().expect("opens");
        let steps = [
            "CREATE TABLE a (x INTEGER);",
            "CREATE TABLE b (y INTEGER); THIS IS NOT SQL;",
        ];
        assert!(migrate(&mut conn, &steps).is_err());
        let version: i64 = conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .expect("v");
        assert_eq!(version, 1, "step 1 committed, step 2 rolled back");
        let b_exists: bool = conn
            .query_row(
                "SELECT count(*) > 0 FROM sqlite_master WHERE name = 'b'",
                [],
                |r| r.get(0),
            )
            .expect("query");
        assert!(!b_exists);
    }
}
