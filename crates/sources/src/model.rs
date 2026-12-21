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
    /// How the source lists it: for showing it in search results.
    pub listing: Listing,
}

/// What a source tells about a project beyond what it is, for listing it in search results.
/// Each field is what this source says, when it says it.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Listing {
    /// Downloads as this source counts them; not comparable between sources.
    pub downloads: Option<u64>,
    /// When the project last changed on this source (ms since the Unix epoch).
    pub updated_ms: Option<f64>,
    /// The project's logo on this source: an https URL, fetched only through `logo::fetch`.
    pub logo_url: Option<String>,
}

/// An https URL, else nothing: logos and pages are only fetched or opened over https.
pub(crate) fn https_url(url: Option<&str>) -> Option<String> {
    url.map(str::trim)
        .filter(|u| {
            u.len() > "https://".len()
                && u.get(..8)
                    .is_some_and(|p| p.eq_ignore_ascii_case("https://"))
        })
        .map(str::to_owned)
}

/// A download count a source sends as a number of any shape (CurseForge sends floats).
pub(crate) fn count(value: Option<f64>) -> Option<u64> {
    value
        .filter(|v| v.is_finite() && *v >= 0.0)
        // Saturating: an absurd count is still "a lot".
        .map(|v| v.min(u64::MAX as f64) as u64)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_https_urls_are_kept() {
        assert_eq!(
            https_url(Some(" https://example.invalid/a.png ")).as_deref(),
            Some("https://example.invalid/a.png")
        );
        assert_eq!(
            https_url(Some("HTTPS://example.invalid/a.png")).as_deref(),
            Some("HTTPS://example.invalid/a.png")
        );
        for bad in [
            "http://example.invalid/a.png",
            "https://",
            "",
            "javascript:alert(1)",
            "//example.invalid/a.png",
        ] {
            assert_eq!(https_url(Some(bad)), None, "{bad}");
        }
        assert_eq!(https_url(None), None);
    }

    #[test]
    fn counts_any_number() {
        assert_eq!(count(Some(1234.0)), Some(1234));
        assert_eq!(count(Some(12.7)), Some(12));
        assert_eq!(count(Some(-1.0)), None);
        assert_eq!(count(Some(f64::NAN)), None);
        assert_eq!(count(Some(1e30)), Some(u64::MAX));
        assert_eq!(count(None), None);
    }
}
