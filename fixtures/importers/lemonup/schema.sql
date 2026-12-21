-- LemonUp's state database at schema version 6 (lemonup-core, storage/sqlite.rs), and the
-- metadata table it adds without a version bump.
CREATE TABLE addons (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL,
    folder TEXT NOT NULL UNIQUE,
    owned_folders TEXT NOT NULL,
    ownership_source TEXT NOT NULL,
    kind TEXT NOT NULL,
    kind_override INTEGER NOT NULL,
    flavor TEXT NOT NULL,
    version TEXT,
    git_commit TEXT,
    author TEXT,
    interface TEXT,
    source TEXT NOT NULL,
    source_url TEXT,
    required_deps TEXT NOT NULL,
    optional_deps TEXT NOT NULL,
    embedded_libs TEXT NOT NULL,
    installed_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    last_checked_at INTEGER,
    remote_version TEXT,
    toc_overrides TEXT,
    source_name TEXT,
    release_tag TEXT,
    installed_for TEXT
);
CREATE TABLE lemonup_meta (
    key TEXT PRIMARY KEY NOT NULL,
    value TEXT NOT NULL
);
PRAGMA user_version = 6;
