//! What source clients return, in source-independent terms. These values live in memory only:
//! source API data is never persisted (ADR-0010).

use serde::Serialize;

use crate::{Channel, Source};

/// Whether the author lets third-party clients download the addon from this source.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Distribution {
    Allowed,
    /// The author withholds downloads from third-party clients on this source (for CurseForge:
    /// `allowModDistribution: false`). Never worked around on this source (hard rule 6).
    Withheld,
}

/// An addon project on a source.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Project {
    pub source: Source,
    /// The source's ID for the project (numeric IDs are written in decimal).
    pub id: String,
    pub name: String,
    pub summary: String,
    pub authors: Vec<String>,
    /// The project's page on the source, if the source gives one.
    pub url: Option<String>,
    /// The author's source repository, if they list one (often a way to the same addon on
    /// GitHub when a source withholds it).
    pub source_code_url: Option<String>,
    pub distribution: Distribution,
}

/// An addon folder inside a release, with CurseForge's fingerprint when known.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Module {
    pub folder: String,
    /// CurseForge fingerprint of the folder in this release.
    pub fingerprint: Option<u32>,
    /// Wago hash of the folder in this release (`addonium_matching::wago_hash`).
    pub wago_hash: Option<String>,
}

/// A hash algorithm a source uses for its files.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum HashAlgorithm {
    Sha1,
    Sha256,
}

/// A file's hash as the source publishes it, in lowercase hex.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileHash {
    pub algorithm: HashAlgorithm,
    pub hex: String,
}

impl FileHash {
    /// A hash from the source's text, if it's hex of the algorithm's length.
    #[must_use]
    pub fn new(algorithm: HashAlgorithm, hex: &str) -> Option<Self> {
        let hex = hex.trim().to_ascii_lowercase();
        let len = match algorithm {
            HashAlgorithm::Sha1 => 40,
            HashAlgorithm::Sha256 => 64,
        };
        (hex.len() == len && hex.bytes().all(|b| b.is_ascii_hexdigit()))
            .then_some(Self { algorithm, hex })
    }
}

/// One downloadable release (a "file" on CurseForge).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Release {
    pub project_id: String,
    pub id: String,
    /// The version as the source shows it (CurseForge's display name).
    pub version: String,
    pub file_name: String,
    pub channel: Channel,
    /// When it was released, in milliseconds since the Unix epoch.
    pub released_ms: Option<f64>,
    /// Where to download it. `None` when the author withholds it from third-party clients.
    pub download_url: Option<String>,
    /// Game versions the source lists for it, as the source writes them.
    pub game_versions: Vec<String>,
    pub modules: Vec<Module>,
    /// The download's size in bytes, when the source lists it.
    pub size: Option<u64>,
    /// The download's hash, when the source lists one.
    pub hash: Option<FileHash>,
}

impl Release {
    /// Whether this release can't be downloaded from this source by Addonium.
    #[must_use]
    pub fn withheld(&self) -> bool {
        self.download_url.is_none()
    }
}
