//! The local state database (spec §8, ADR-0009): one SQLite file in the app data directory.
//!
//! Synchronous by design: callers in the Tauri layer run it off the async runtime threads.
//! Schema changes go through [`MIGRATIONS`]; `PRAGMA user_version` counts how many have run.

use std::path::Path;

use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;
use serde::de::DeserializeOwned;
use thiserror::Error;

/// Ordered schema migrations. Append only: never edit or reorder a step that has shipped.
const MIGRATIONS: &[&str] = &[
    // 1: key/value settings with JSON values.
    "CREATE TABLE setting (
        key   TEXT PRIMARY KEY NOT NULL,
        value TEXT NOT NULL
    ) STRICT;",
];

#[derive(Debug, Error)]
pub enum StoreError {
    #[error("couldn't create the data directory {path}: {source}")]
    CreateDir {
        path: String,
        #[source]
        source: std::io::Error,
    },
    #[error(
        "the state database was written by a newer version of Addonium (schema {found}, this version understands {supported}); please update Addonium"
    )]
    SchemaTooNew { found: i64, supported: i64 },
    #[error("database error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("couldn't encode or decode a setting: {0}")]
    Json(#[from] serde_json::Error),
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
