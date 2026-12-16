//! What matching found for each installed addon, as the UI shows it for confirmation (spec
//! §5.6–5.9, #20). Built from a matching run and the stored mappings; held in memory only, never
//! persisted (ADR-0010).

use serde::Serialize;

use crate::{Channel, Confidence, MatchedBy, Source};

/// A source project matching proposes for an addon: the best candidate on one source.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct Proposal {
    pub source: Source,
    pub project_id: String,
    /// The project's name on the source (for example "DBM - Deadly Boss Mods").
    pub name: String,
    /// The project's page on the source, when the source gives one.
    pub url: Option<String>,
    pub confidence: Confidence,
    pub matched_by: MatchedBy,
    /// The author withholds downloads from third-party clients on this source (hard rule 6).
    pub withheld: bool,
}

/// What the installed files are, as far as fingerprints and hashes tell.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub enum LocalStatus {
    /// No fingerprint or hash evidence either way.
    Unknown,
    /// The files are exactly this release.
    Release { source: Source, version: String },
    /// The project is known, but no release on any enabled source has these files: never
    /// overwritten without asking (spec §5.9).
    ModifiedLocally,
}

/// The mapping the user confirmed for an addon.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct ConfirmedSource {
    pub source: Source,
    pub project_id: String,
}

/// The newest release on the addon's channel at its confirmed source.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct LatestRelease {
    pub version: String,
    /// When it was released, in milliseconds since the Unix epoch.
    pub released_ms: Option<f64>,
    pub channel: Channel,
    /// The author withholds it from third-party downloads on this source (hard rule 6): it can
    /// be reported, not installed from there.
    pub withheld: bool,
}

/// Whether the installed addon is the latest release on its channel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub enum UpdateStatus {
    UpToDate,
    UpdateAvailable,
    /// The installed files can't be compared: modified locally, no version to go by, or no
    /// release on the channel.
    Unknown,
}

/// An update check for one confirmed addon, against the source and project it was checked at.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct UpdateCheck {
    pub source: Source,
    pub project_id: String,
    pub latest: Option<LatestRelease>,
    pub status: UpdateStatus,
}

/// One installed addon's matching outcome and confirmation state.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct AddonReview {
    /// The addon's main folder: its ID within the game version.
    pub addon: String,
    /// At most one per source, in the user's source order. Empty when nothing matched, or when
    /// the addon wasn't checked this session (then only `confirmed` is known).
    pub proposals: Vec<Proposal>,
    /// The source to preselect: availability first, then the user's order (spec §4).
    pub preselected: Option<Source>,
    /// Sources ordered above the preselected one that withhold the addon, so the UI can say why
    /// they weren't chosen.
    pub withheld_above: Vec<Source>,
    pub local: LocalStatus,
    pub confirmed: Option<ConfirmedSource>,
    /// The update check for the confirmed source, from this session's last check.
    pub update: Option<UpdateCheck>,
    /// Update checks this session's last check prepared: for the confirmed source and for the
    /// preselected one, so confirming the preselected source shows its update at once. Kept
    /// in the backend only.
    #[serde(skip)]
    #[cfg_attr(test, ts(skip))]
    pub prepared_updates: Vec<UpdateCheck>,
    /// Source repositories listed by projects that withhold the addon: where the same addon may
    /// be available elsewhere (GitHub, #92).
    pub source_code_hints: Vec<String>,
}

impl AddonReview {
    /// The proposal for `source` and `project_id`, if matching made it.
    #[must_use]
    pub fn proposal(&self, source: Source, project_id: &str) -> Option<&Proposal> {
        self.proposals
            .iter()
            .find(|p| p.source == source && p.project_id == project_id)
    }

    /// The preselected proposal.
    #[must_use]
    pub fn preselected_proposal(&self) -> Option<&Proposal> {
        let source = self.preselected?;
        self.proposals.iter().find(|p| p.source == source)
    }

    /// Whether "Confirm all" may confirm it: not confirmed yet, and its preselected match is at
    /// least [`Confidence::High`]. Medium matches need the user to look at them one by one.
    #[must_use]
    pub fn confirmable_in_bulk(&self) -> bool {
        self.confirmed.is_none()
            && self
                .preselected_proposal()
                .is_some_and(|p| p.confidence >= Confidence::High)
    }
}

/// A source that failed during a check; the others' results still count.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct SourceFailure {
    pub source: Source,
    /// Already redacted (hard rule 5).
    pub message: String,
}

/// One addon's review, sent while a check runs as soon as it's known, so the list fills in row
/// by row. The check's final [`AddonCheck`] is authoritative.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct CheckProgress {
    pub review: AddonReview,
    /// Its latest release is still being looked up; another message follows when it's found.
    pub pending: bool,
}

/// The outcome of checking one game version's addons.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct AddonCheck {
    /// One per addon that was checked (ignored addons are skipped), by main folder.
    pub reviews: Vec<AddonReview>,
    pub failures: Vec<SourceFailure>,
    /// When the check finished, in milliseconds since the Unix epoch.
    pub checked_ms: f64,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn proposal(source: Source, confidence: Confidence) -> Proposal {
        Proposal {
            source,
            project_id: "1".to_owned(),
            name: "Addon".to_owned(),
            url: None,
            confidence,
            matched_by: MatchedBy::Fingerprint,
            withheld: false,
        }
    }

    fn review(preselected: Option<Source>, proposals: Vec<Proposal>) -> AddonReview {
        AddonReview {
            addon: "Addon".to_owned(),
            proposals,
            preselected,
            withheld_above: vec![],
            local: LocalStatus::Unknown,
            confirmed: None,
            update: None,
            prepared_updates: vec![],
            source_code_hints: vec![],
        }
    }

    #[test]
    fn bulk_confirmation_needs_a_high_preselection_and_no_confirmation() {
        let high = review(
            Some(Source::Curseforge),
            vec![proposal(Source::Curseforge, Confidence::High)],
        );
        assert!(high.confirmable_in_bulk());

        let medium = review(
            Some(Source::Wago),
            vec![proposal(Source::Wago, Confidence::Medium)],
        );
        assert!(!medium.confirmable_in_bulk());

        assert!(!review(None, vec![]).confirmable_in_bulk());

        let mut done = high.clone();
        done.confirmed = Some(ConfirmedSource {
            source: Source::Curseforge,
            project_id: "1".to_owned(),
        });
        assert!(!done.confirmable_in_bulk());
    }

    #[test]
    fn finds_proposals_by_source_and_project() {
        let r = review(
            Some(Source::Curseforge),
            vec![proposal(Source::Curseforge, Confidence::Certain)],
        );
        assert!(r.proposal(Source::Curseforge, "1").is_some());
        assert!(r.proposal(Source::Curseforge, "2").is_none());
        assert!(r.proposal(Source::Wago, "1").is_none());
    }
}
