//! Domain types, the local state database and sync snapshots.
//!
//! Part of [Addonium](https://github.com/addonium-app/addonium).
//!
//! Rules that apply here:
//! - Atomic writes everywhere: write to a temp file, verify, rename (hard rule 7).
//! - API keys never appear in domain types that are persisted or exported (hard rule 5).
//!
//! Types that cross into the UI derive `ts_rs::TS` under `cfg(test)`: `cargo test` writes
//! their TypeScript definitions to `ui/src/lib/bindings/`, and CI fails if those are stale.

use serde::Serialize;

mod addon;
mod backups;
mod find;
mod game;
mod hash_cache;
mod installed;
mod mapping;
mod review;
mod setup;
mod store;
mod sync;

pub use addon::{
    AddonFolder, AddonScan, AddonStatus, GroupReason, InstalledAddon, InterfaceStatus, Source,
    SourceIdList, SourceLink,
};
pub use backups::{GameBackups, WtfBackup};
pub use find::{FoundAddon, FoundOffer, InstalledNew, SearchFailure, SearchResults};
pub use game::{
    DuplicateGameVersions, GameVersion, IgnoredGameVersion, InstallState, WowInstall,
    check_new_install, launcher_games, set_aside_duplicates,
};
pub use hash_cache::{CachedHashes, FolderSignature};
pub use installed::InstalledRelease;
pub use mapping::{Channel, Confidence, DEFAULT_SOURCE_ORDER, Mapping, MatchedBy};
pub use review::{
    AddonCheck, AddonReview, AllVersionsProgress, CheckProgress, ConfirmedSource, ExactRelease,
    GameVersionUpdates, LatestRelease, LocalStatus, Proposal, SourceFailure, UpdateBatch,
    UpdateCheck, UpdateFailure, UpdateProgress, UpdateStatus,
};
pub use setup::{
    BACKUPS_KEEP, ImportFailure, ImportSummary, KeyImport, KeyImportOutcome, KeyImportReport,
    KeyRequirement, KnownManager, ManagerSummary, OnboardingState, Preferences, SourceState,
};
pub use store::{SOURCE_ORDER, SOURCES_ENABLED, Store, StoreError};
pub use sync::{remove_sync_file, sync_file_name};

/// Basic facts about the running application, shown in the UI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct AppInfo {
    pub name: String,
    pub version: String,
}

/// Returns the application name and version.
#[must_use]
pub fn app_info() -> AppInfo {
    AppInfo {
        name: "Addonium".to_owned(),
        version: env!("CARGO_PKG_VERSION").to_owned(),
    }
}

/// An available app update, shown to the user before they choose to install it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct UpdateInfo {
    pub version: String,
    pub notes: Option<String>,
    pub date: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_info_reports_name_and_workspace_version() {
        let info = app_info();
        assert_eq!(info.name, "Addonium");
        assert!(!info.version.is_empty());
    }
}
