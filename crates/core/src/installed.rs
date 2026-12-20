//! What Addonium installed (ADR-0013): one record per addon per game version, written when an
//! install or update succeeds. Holds identifiers and versions only, never source API data or
//! download URLs (ADR-0010).

use serde::Serialize;

use crate::Source;

/// The release Addonium last installed for an addon, and the one before it (for rollback,
/// which re-downloads it from the source: spec §6.2).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct InstalledRelease {
    /// The game version's folder, for example `_retail_`.
    pub game_folder: String,
    /// The addon's main folder after the install.
    pub addon: String,
    pub source: Source,
    pub project_id: String,
    /// The source's release ID (a file ID, or the version where a source has none).
    pub release_id: String,
    /// The version as the source shows it.
    pub version: String,
    /// Every folder the release put in `Interface/AddOns`.
    pub folders: Vec<String>,
    /// The main folder's `## Version` right after the install. While the TOC still says this,
    /// the files are taken to be this release.
    pub toc_version: Option<String>,
    /// When it was installed, in milliseconds since the Unix epoch.
    pub installed_ms: f64,
    /// The release installed before this one, if Addonium installed that too.
    pub previous_release_id: Option<String>,
    pub previous_version: Option<String>,
}
