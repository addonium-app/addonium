//! Addons found by a search, to install (#253). Built from source responses for the session
//! only, never stored (ADR-0010).

use serde::Serialize;

use crate::Source;

/// One source offering a found addon.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct FoundOffer {
    pub source: Source,
    pub project_id: String,
    /// The project's page on the source, if it gives one.
    pub url: Option<String>,
    /// Downloads as this source counts them; not comparable between sources.
    pub downloads: Option<f64>,
    /// When the project last changed on this source (ms since the Unix epoch).
    pub updated_ms: Option<f64>,
    /// Whether the source has a logo for it (`addon_logo` fetches it).
    pub has_logo: bool,
    /// The author withholds downloads from other apps on this source (hard rule 6).
    pub withheld: bool,
    /// Whether the source is turned on and has the key it needs.
    pub source_usable: bool,
}

/// An addon a search found: one or more sources' projects with the same name and author.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct FoundAddon {
    pub name: String,
    pub summary: String,
    pub authors: Vec<String>,
    /// The sources offering it, in the user's source order.
    pub offers: Vec<FoundOffer>,
    /// The source Install uses: the first in the user's order that can deliver it, if any.
    pub preselected: Option<Source>,
    /// The installed addon (its main folder) that is this addon, when Addonium knows.
    pub installed: Option<String>,
}

impl FoundAddon {
    /// The offer Install uses.
    #[must_use]
    pub fn preselected_offer(&self) -> Option<&FoundOffer> {
        self.offers
            .iter()
            .find(|o| Some(o.source) == self.preselected)
    }
}

/// A source a search couldn't reach.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct SearchFailure {
    pub source: Source,
    pub message: String,
}

/// What a search found.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct SearchResults {
    pub found: Vec<FoundAddon>,
    pub failures: Vec<SearchFailure>,
}

/// A newly installed addon.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct InstalledNew {
    /// Its main folder.
    pub addon: String,
    pub version: String,
    /// Required folders it lists that aren't installed.
    pub missing_dependencies: Vec<String>,
}
