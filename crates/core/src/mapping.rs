//! Which source project an installed addon comes from: the only source-related data Addonium
//! stores (ADR-0010). Release information is fetched when the user checks and never stored.

use serde::{Deserialize, Serialize};

use crate::Source;

/// A release channel, from most to least stable.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub enum Channel {
    Stable,
    Beta,
    Alpha,
}

/// How sure matching is about a candidate, from least to most.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub enum Confidence {
    /// A name search result: the user has to pick.
    Low,
    /// Likely, but other projects fit too (or only the name matches exactly).
    Medium,
    /// One clear project (a TOC project ID, a unique folder or fingerprint match).
    High,
    /// The installed files are exactly a known release (CurseForge fingerprints).
    Certain,
}

/// How a mapping was found.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub enum MatchedBy {
    /// A project ID in the addon's TOC (`X-Curse-Project-ID`, `X-Wago-ID`, `X-WoWI-ID`).
    TocId,
    /// A CurseForge folder fingerprint.
    Fingerprint,
    /// The source lists a release with the same folder names (WoWInterface).
    Folders,
    /// A record imported from another addon manager (WowUp).
    Imported,
    /// A name search the user confirmed.
    Name,
    /// The user picked the project themselves.
    User,
}

/// An installed addon in one game version, mapped to a project on one source. An addon can be
/// mapped to several sources; the user's source order decides which one is used.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct Mapping {
    /// The game version's folder, for example `_retail_`.
    pub game_folder: String,
    /// The addon's root folder (its group's main folder), for example `DBM-Core`.
    pub addon: String,
    pub source: Source,
    /// The source's project ID.
    pub project_id: String,
    pub channel: Channel,
    pub matched_by: MatchedBy,
    /// Whether the user confirmed it. Only confirmed mappings are used for updates.
    pub confirmed: bool,
}

/// Stable names for storage, so renaming a Rust variant never changes stored data.
pub(crate) trait StoredName: Sized + Copy + 'static {
    const ALL: &'static [Self];
    fn stored(self) -> &'static str;
    fn from_stored(text: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|v| v.stored() == text)
    }
}

impl StoredName for Source {
    const ALL: &'static [Self] = &[
        Self::Curseforge,
        Self::Wago,
        Self::Wowinterface,
        Self::Github,
        Self::Tukui,
        Self::Gitlab,
    ];
    fn stored(self) -> &'static str {
        match self {
            Self::Curseforge => "curseforge",
            Self::Wago => "wago",
            Self::Wowinterface => "wowinterface",
            Self::Github => "github",
            Self::Tukui => "tukui",
            Self::Gitlab => "gitlab",
        }
    }
}

impl StoredName for Channel {
    const ALL: &'static [Self] = &[Self::Stable, Self::Beta, Self::Alpha];
    fn stored(self) -> &'static str {
        match self {
            Self::Stable => "stable",
            Self::Beta => "beta",
            Self::Alpha => "alpha",
        }
    }
}

impl StoredName for MatchedBy {
    const ALL: &'static [Self] = &[
        Self::TocId,
        Self::Fingerprint,
        Self::Folders,
        Self::Imported,
        Self::Name,
        Self::User,
    ];
    fn stored(self) -> &'static str {
        match self {
            Self::TocId => "tocId",
            Self::Fingerprint => "fingerprint",
            Self::Folders => "folders",
            Self::Imported => "imported",
            Self::Name => "name",
            Self::User => "user",
        }
    }
}

/// The default source order: what onboarding proposes (ADR-0012). Tukui's catalogue is only
/// ElvUI and Tukui, so putting it first changes nothing for other addons. A stored order keeps
/// its sequence; sources it doesn't list are added at the end.
pub const DEFAULT_SOURCE_ORDER: [Source; 6] = [
    Source::Tukui,
    Source::Curseforge,
    Source::Wago,
    Source::Wowinterface,
    Source::Github,
    Source::Gitlab,
];

#[cfg(test)]
mod tests {
    use super::*;

    fn round_trips<T: StoredName + PartialEq + std::fmt::Debug>() {
        for v in T::ALL {
            assert_eq!(T::from_stored(v.stored()), Some(*v));
        }
        assert_eq!(T::from_stored("nope"), None);
    }

    #[test]
    fn stored_names_round_trip() {
        round_trips::<Source>();
        round_trips::<Channel>();
        round_trips::<MatchedBy>();
    }

    #[test]
    fn stored_names_match_serde() {
        for v in Source::ALL {
            assert_eq!(serde_json::to_value(v).expect("json"), v.stored());
        }
        for v in Channel::ALL {
            assert_eq!(serde_json::to_value(v).expect("json"), v.stored());
        }
        for v in MatchedBy::ALL {
            assert_eq!(serde_json::to_value(v).expect("json"), v.stored());
        }
    }
}
