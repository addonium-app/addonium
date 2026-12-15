# ADR-0009: SQLite through rusqlite, with our own migration runner

- **Status:** Accepted
- **Date:** 2026-12-15

## Context
The local state database (spec §8) is a single SQLite file in the app data directory. It holds
installs, addons, mappings, pins and caches. Several hard requirements shape the library choice:

- **Atomic snapshots** (hard rule 7): DB backups must be written to a temp file, verified and
  renamed, while the app keeps running.
- **One SQLite everywhere:** macOS ships its own SQLite, Windows doesn't, and Linux distributions
  vary. We want the same engine version, and so the same behaviour and bugs, on every platform
  (ADR-0006).
- **Small, testable core:** logic lives in `addonium-core` with unit tests in temporary directories
  (`CLAUDE.md`, Testing).
- **Low traffic:** one user, one file, a handful of writes per action. Throughput doesn't matter.
  Correctness and simplicity do.

The candidates were **sqlx** (async, compile-time checked queries, built-in migrations) and
**rusqlite** (synchronous, a thin wrapper over the SQLite C API).

## Decision
- Use **rusqlite** with the **`bundled`** feature (SQLite compiled in; 3.55.0 at the time of
  writing) and the **`backup`** feature (SQLite's online backup API).
- Write our own **minimal migration runner** in `addonium-core`. Migrations are an ordered list of
  embedded SQL steps; `PRAGMA user_version` records how many have run, and each step runs in its own
  transaction. It's about 30 lines and fully unit-tested.
- Run the database in **WAL mode**. All access goes through `addonium-core`, on a dedicated
  database thread or `spawn_blocking`, never directly on Tauri's async runtime threads.
- Write snapshots with the backup API to a temp file, verify them, then rename (hard rule 7).

A throwaway prototype confirmed every point: bundled build, migrations applied twice without
error, WAL, a backup-based snapshot renamed into place and read back, 18 crates in the
dependency tree.

## Consequences
- The same SQLite version ships on every platform and only changes when we bump rusqlite.
- Snapshots use SQLite's own online backup, which is consistent even while the app is writing.
- Queries are plain SQL strings, checked by tests rather than at compile time. Every query gets a
  test against a migrated temp database.
- Synchronous calls must stay off the async runtime threads (see Decision), and code review has to
  enforce that.
- We own about 30 lines of migration code instead of a dependency. The obvious crate,
  `rusqlite_migration` 2.9, requires `rusqlite ^0.43` while rusqlite is at 0.44, and SQLite bindings
  can't be duplicated in one build. It would hold every rusqlite upgrade back.
- Downgrading the app across a schema change isn't supported. A newer `user_version` than the app
  knows makes it refuse to open the database and explain why, rather than guess.

## Alternatives considered
- **sqlx:** its async API adds nothing for a single local file. Its SQLite driver runs a background
  worker thread per connection anyway. The compile-time checked `query!` macros need a live
  database (`DATABASE_URL`) or committed offline query data kept current in CI. It doesn't expose
  SQLite's online backup API, so snapshots would rely on `VACUUM INTO` alone, and its dependency
  tree is much larger.
- **rusqlite with `rusqlite_migration` or `refinery`:** viable, but both migration crates track
  rusqlite versions with a lag, and the lockstep isn't worth it for 30 lines.
- **System SQLite (no `bundled`):** different engine versions per OS and per Linux distribution;
  rejected for consistency.
