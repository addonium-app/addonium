//! What onboarding and Settings show about sources, and onboarding progress. Keys themselves
//! never appear here: only whether one is stored (hard rule 5).

use serde::Serialize;

use crate::Source;

/// Whether a source needs an API key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub enum KeyRequirement {
    /// Can't be used without the user's key (CurseForge, Wago).
    Required,
    /// Works without one; a key raises limits (GitHub).
    Optional,
    /// No key exists (WoWInterface).
    None,
}

impl Source {
    /// Whether this source needs a key.
    #[must_use]
    pub fn key_requirement(self) -> KeyRequirement {
        match self {
            Self::Curseforge | Self::Wago => KeyRequirement::Required,
            Self::Github => KeyRequirement::Optional,
            Self::Wowinterface => KeyRequirement::None,
        }
    }

    /// Whether this version of Addonium can use the source yet.
    #[must_use]
    pub fn available(self) -> bool {
        // GitHub Releases arrive with #92.
        !matches!(self, Self::Github)
    }
}

/// One source as the sources step shows it, in the user's order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct SourceState {
    pub source: Source,
    pub enabled: bool,
    pub key: KeyRequirement,
    /// Whether a key is stored in the Keychain. The key itself never leaves the backend.
    pub has_key: bool,
    pub available: bool,
}

/// How far the user got in onboarding, so quitting mid-way resumes.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct OnboardingState {
    pub completed: bool,
    /// The step to resume at (a step ID chosen by the UI).
    pub step: Option<String>,
}
