//! What matching found for each installed addon, as the UI shows it for confirmation (spec
//! §5.6–5.9, #20). Built from a matching run and the stored mappings; held in memory only, never
//! persisted (ADR-0010).

use serde::Serialize;

use crate::{Channel, Confidence, MatchedBy, Source};

/// A source project matching proposes for an addon: the best candidate on one source, or one of
/// several equally strong ones (see [`AddonReview::contested`]).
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
    /// Its source is turned on and ready to use (it has a key where it needs one). Proposals
    /// from other sources are listed but never preselected (#219).
    pub source_usable: bool,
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
    /// The release channel the addon follows (#25).
    pub channel: Channel,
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
    /// The channel the check follows. A check prepares one per channel, so changing an addon's
    /// channel shows its update at once (#25).
    pub channel: Channel,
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
    /// One per source, in the user's source order, except on a contested source. Empty when
    /// nothing matched, or when the addon wasn't checked this session (then only `confirmed` is
    /// known).
    pub proposals: Vec<Proposal>,
    /// The source to preselect: availability first, then the user's order (spec §4). Never a
    /// contested source, or one that isn't usable.
    pub preselected: Option<Source>,
    /// Sources ordered above the preselected one that withhold the addon, so the UI can say why
    /// they weren't chosen.
    pub withheld_above: Vec<Source>,
    /// Sources on which equally strong evidence names different projects, such as two other
    /// addon managers' records (#218). All of them are proposed, and the user picks one.
    pub contested: Vec<Source>,
    /// Sources whose proposed project has no release on the stable channel for this game
    /// version, as this session's check found (#229). Never preselected: confirming them
    /// couldn't update the addon. The UI says why.
    pub no_release: Vec<Source>,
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
    /// The release the installed files are exactly, when this session's check proved it (a
    /// fingerprint or hash match). An addon's first update records it as the previous release,
    /// so it can be rolled back (#248). Kept in the backend only.
    #[serde(skip)]
    #[cfg_attr(test, ts(skip))]
    pub exact_release: Option<ExactRelease>,
}

/// A release that matching proved the installed files are, file for file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExactRelease {
    pub source: Source,
    pub project_id: String,
    pub release_id: String,
    pub version: String,
}

impl AddonReview {
    /// Records that the addon was just updated to `version`, the latest release on `channel` at
    /// `source`'s `project_id`, so this session's results show it up to date. `main` is its main
    /// folder now (a release may rename it). Changes the prepared checks too: the shown update is
    /// rebuilt from them. Checks for other channels compare their latest release with this one by
    /// version and release date.
    pub fn mark_updated(
        &mut self,
        (source, project_id): (Source, &str),
        channel: Channel,
        version: &str,
        main: &str,
    ) {
        main.clone_into(&mut self.addon);
        self.local = LocalStatus::Release {
            source,
            version: version.to_owned(),
        };
        // The files are now the installed record's release.
        self.exact_release = None;
        let same = |c: &UpdateCheck| c.source == source && c.project_id == project_id;
        // When the installed release is known, from the followed channel's check.
        let installed_ms = self
            .prepared_updates
            .iter()
            .chain(self.update.as_ref())
            .filter(|c| same(c) && c.channel == channel)
            .find_map(|c| c.latest.as_ref().filter(|l| l.version == version))
            .and_then(|l| l.released_ms);
        for check in self
            .prepared_updates
            .iter_mut()
            .chain(self.update.as_mut())
            .filter(|c| same(c))
        {
            check.status = if check.channel == channel {
                UpdateStatus::UpToDate
            } else {
                match (&check.latest, installed_ms) {
                    (Some(latest), _) if latest.version == version => UpdateStatus::UpToDate,
                    (
                        Some(LatestRelease {
                            released_ms: Some(latest_ms),
                            ..
                        }),
                        Some(ms),
                    ) => {
                        if *latest_ms > ms {
                            UpdateStatus::UpdateAvailable
                        } else {
                            UpdateStatus::UpToDate
                        }
                    }
                    _ => UpdateStatus::Unknown,
                }
            };
        }
    }

    /// Records that the addon was just rolled back to `version`, an earlier release from
    /// `source`'s `project_id` (#23). Like [`Self::mark_updated`], except the checks compare it
    /// with the latest release: a newer one shows as an update again.
    pub fn mark_rolled_back(
        &mut self,
        source: Source,
        project_id: &str,
        version: &str,
        main: &str,
    ) {
        main.clone_into(&mut self.addon);
        self.local = LocalStatus::Release {
            source,
            version: version.to_owned(),
        };
        self.exact_release = None;
        for check in self
            .prepared_updates
            .iter_mut()
            .chain(self.update.as_mut())
            .filter(|c| c.source == source && c.project_id == project_id)
        {
            check.status = match &check.latest {
                Some(latest) if latest.version == version => UpdateStatus::UpToDate,
                Some(_) => UpdateStatus::UpdateAvailable,
                None => UpdateStatus::Unknown,
            };
        }
    }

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

    /// Whether "Confirm all" may confirm it: not confirmed yet, nothing contested, and its
    /// preselected match is at least [`Confidence::High`]. Medium matches and contested addons
    /// need the user to look at them one by one.
    #[must_use]
    pub fn confirmable_in_bulk(&self) -> bool {
        self.confirmed.is_none()
            && self.contested.is_empty()
            && self
                .preselected_proposal()
                .is_some_and(|p| p.confidence >= Confidence::High)
    }

    /// Whether "Update all" updates it: confirmed, with a newer release on its channel that its
    /// source lets Addonium download, and files that weren't changed locally (those need the
    /// user's go-ahead one by one). Ignored and pinned addons are left out by the caller, from
    /// the scan.
    #[must_use]
    pub fn updatable_in_bulk(&self) -> bool {
        self.confirmed.is_some()
            && self.local != LocalStatus::ModifiedLocally
            && self.update.as_ref().is_some_and(|u| {
                u.status == UpdateStatus::UpdateAvailable
                    && u.latest.as_ref().is_some_and(|l| !l.withheld)
            })
    }
}

/// How "Update all game versions" is going (#25).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub enum AllVersionsProgress {
    /// Checking a game version's addons for updates.
    Checking { folder: String },
    /// Updating `count` of its addons.
    Updating { folder: String, count: u32 },
}

/// What "Update all game versions" did in one game version.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct GameVersionUpdates {
    pub folder: String,
    /// The game version's name, for example "Classic Era".
    pub label: String,
    /// Addons updated, by their main folder before the update.
    pub updated: Vec<String>,
    pub failed: Vec<UpdateFailure>,
    /// Sources that couldn't be reached during the check.
    pub unreachable: Vec<Source>,
    /// Why nothing was checked or updated here (for example the backup failed).
    pub error: Option<String>,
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
    /// Other addon managers whose records couldn't be read, so they didn't help matching (#221).
    pub import_failures: Vec<crate::setup::ImportFailure>,
    /// When the check finished, in milliseconds since the Unix epoch.
    pub checked_ms: f64,
    /// Whether the check found addons that ship in one download and merged them (#159): the
    /// list must be read again.
    pub regrouped: bool,
}

/// How one addon's update is going, sent while a batch of updates runs.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub enum UpdateProgress {
    /// Bytes received so far, and the download's size when the source lists it.
    #[serde(rename_all = "camelCase")]
    Downloading {
        addon: String,
        received: f64,
        total: Option<f64>,
    },
    /// Downloaded; being checked and swapped in.
    Installing { addon: String },
    /// Finished: `addon` (the main folder before the update) now has `version`.
    Updated { addon: String, version: String },
    /// Not updated; the previous version is still in place. Already redacted.
    Failed { addon: String, message: String },
}

/// One addon that couldn't be updated.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct UpdateFailure {
    pub addon: String,
    /// Already redacted (hard rule 5).
    pub message: String,
    /// Folders the new release no longer has, when that's why it was refused: the user may
    /// allow moving them to the Trash (#171). Empty otherwise.
    pub would_remove: Vec<String>,
}

/// The outcome of a batch of updates in one game version.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct UpdateBatch {
    /// The addons that were updated, by their main folder before the update.
    pub updated: Vec<String>,
    pub failed: Vec<UpdateFailure>,
    /// Where the `WTF` backup taken first was saved, if one was taken.
    pub backup: Option<String>,
    /// Folders moved to the Trash because their addon's new release no longer has them.
    pub moved_to_trash: Vec<String>,
    /// Such folders kept with the previous version instead, for rolling back (#177).
    pub kept_with_previous: Vec<String>,
    /// Such folders that couldn't be moved to the Trash, still in `AddOns`.
    pub left_in_place: Vec<String>,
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
            source_usable: true,
        }
    }

    fn review(preselected: Option<Source>, proposals: Vec<Proposal>) -> AddonReview {
        AddonReview {
            addon: "Addon".to_owned(),
            proposals,
            preselected,
            withheld_above: vec![],
            contested: vec![],
            no_release: vec![],
            local: LocalStatus::Unknown,
            confirmed: None,
            update: None,
            prepared_updates: vec![],
            source_code_hints: vec![],
            exact_release: None,
        }
    }

    #[test]
    fn rolling_back_shows_the_newer_release_as_an_update() {
        let check = |version: &str| UpdateCheck {
            source: Source::Curseforge,
            project_id: "1".to_owned(),
            channel: Channel::Stable,
            latest: Some(LatestRelease {
                version: version.to_owned(),
                released_ms: None,
                channel: Channel::Stable,
                withheld: false,
            }),
            status: UpdateStatus::UpToDate,
        };
        let mut r = review(None, vec![]);
        r.update = Some(check("2.0"));
        r.mark_rolled_back(Source::Curseforge, "1", "1.0", "Addon");
        assert_eq!(
            r.update.as_ref().map(|u| u.status),
            Some(UpdateStatus::UpdateAvailable)
        );
        assert_eq!(
            r.local,
            LocalStatus::Release {
                source: Source::Curseforge,
                version: "1.0".to_owned()
            }
        );
        // Rolling back again, to the latest release: up to date.
        r.mark_rolled_back(Source::Curseforge, "1", "2.0", "Addon");
        assert_eq!(
            r.update.as_ref().map(|u| u.status),
            Some(UpdateStatus::UpToDate)
        );
    }

    #[test]
    fn updating_on_one_channel_compares_the_other_channels_by_date() {
        let check = |channel, version: &str, ms: f64| UpdateCheck {
            source: Source::Curseforge,
            project_id: "1".to_owned(),
            channel,
            latest: Some(LatestRelease {
                version: version.to_owned(),
                released_ms: Some(ms),
                channel,
                withheld: false,
            }),
            status: UpdateStatus::UpdateAvailable,
        };
        let mut r = review(None, vec![]);
        r.prepared_updates = vec![
            check(Channel::Stable, "2.0", 2.0),
            check(Channel::Beta, "2.1-beta", 3.0),
            check(Channel::Alpha, "2.1-beta", 3.0),
        ];
        r.update = Some(r.prepared_updates[1].clone());
        r.mark_updated(
            (Source::Curseforge, "1"),
            Channel::Beta,
            "2.1-beta",
            "Addon",
        );
        let statuses: Vec<_> = r.prepared_updates.iter().map(|c| c.status).collect();
        // The beta is newer than the stable release, and the alpha channel's latest.
        assert_eq!(statuses, vec![UpdateStatus::UpToDate; 3]);
        assert_eq!(r.update.map(|u| u.status), Some(UpdateStatus::UpToDate));

        let mut r = review(None, vec![]);
        r.prepared_updates = vec![
            check(Channel::Stable, "2.0", 2.0),
            check(Channel::Beta, "2.1-beta", 3.0),
        ];
        r.mark_updated((Source::Curseforge, "1"), Channel::Stable, "2.0", "Addon");
        let statuses: Vec<_> = r.prepared_updates.iter().map(|c| c.status).collect();
        assert_eq!(
            statuses,
            vec![UpdateStatus::UpToDate, UpdateStatus::UpdateAvailable]
        );
    }

    #[test]
    fn update_all_takes_confirmed_downloadable_unmodified_updates() {
        let check = |status, withheld| UpdateCheck {
            source: Source::Curseforge,
            project_id: "1".to_owned(),
            channel: Channel::Stable,
            latest: Some(LatestRelease {
                version: "2.0".to_owned(),
                released_ms: None,
                channel: Channel::Stable,
                withheld,
            }),
            status,
        };
        let mut r = review(None, vec![]);
        r.update = Some(check(UpdateStatus::UpdateAvailable, false));
        assert!(!r.updatable_in_bulk(), "not confirmed");
        r.confirmed = Some(ConfirmedSource {
            source: Source::Curseforge,
            project_id: "1".to_owned(),
            channel: Channel::Stable,
        });
        assert!(r.updatable_in_bulk());
        r.local = LocalStatus::ModifiedLocally;
        assert!(!r.updatable_in_bulk(), "modified locally");
        r.local = LocalStatus::Unknown;
        r.update = Some(check(UpdateStatus::UpdateAvailable, true));
        assert!(!r.updatable_in_bulk(), "withheld");
        r.update = Some(check(UpdateStatus::UpToDate, false));
        assert!(!r.updatable_in_bulk(), "up to date");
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

        let mut contested = high.clone();
        contested.contested = vec![Source::Github];
        assert!(
            !contested.confirmable_in_bulk(),
            "managers disagree about the project on GitHub"
        );

        let mut done = high.clone();
        done.confirmed = Some(ConfirmedSource {
            source: Source::Curseforge,
            project_id: "1".to_owned(),
            channel: Channel::Stable,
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
