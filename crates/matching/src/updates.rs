//! Update availability for confirmed addons (#20, slice 2).
//!
//! [`fetch_releases`] asks each confirmed addon's source for its recent releases. [`assess`]
//! picks the newest release on the addon's channel and compares it with what's installed:
//!
//! - **The exact release**, when fingerprints identified the installed files as a release on the
//!   same source: compared by release ID, then by release date.
//! - **The version text** otherwise (a build from another source, or no fingerprint evidence, as
//!   on WoWInterface): the installed version's main version number must appear in the latest
//!   release's version.
//! - Files **modified locally** can't be compared: the status is unknown.
//!
//! Release data is held in memory only (ADR-0010).

use std::collections::HashMap;

use addonium_core::{Channel, LatestRelease, Mapping, Source, UpdateCheck, UpdateStatus};
use addonium_sources::{Release, SourceClient, SourceError};
use addonium_toc::ClientFamily;

use crate::{Clients, LocalState};

/// One source's answer for one project.
type ReleasesResult = Result<Vec<Release>, SourceError>;

/// Requests in flight at once; each source's own rate limit still applies.
const CONCURRENCY: usize = 8;

/// Whether a release on `release` is offered to an addon following `channel`: stable follows
/// stable releases, beta also betas, alpha everything.
fn on_channel(channel: Channel, release: Channel) -> bool {
    release <= channel
}

/// The newest release on the channel (releases without a date count as oldest).
pub(crate) fn latest_on_channel(releases: &[Release], channel: Channel) -> Option<&Release> {
    releases
        .iter()
        .filter(|r| on_channel(channel, r.channel))
        .max_by(|a, b| {
            a.released_ms
                .unwrap_or(f64::MIN)
                .total_cmp(&b.released_ms.unwrap_or(f64::MIN))
        })
}

/// Runs of digits and dots that look like version numbers (`11.2.3`, `275`), longest first.
fn version_numbers(text: &str) -> Vec<String> {
    let mut found: Vec<String> = text
        .split(|c: char| !(c.is_ascii_digit() || c == '.'))
        .map(|part| part.trim_matches('.'))
        .filter(|part| part.chars().any(|c| c.is_ascii_digit()))
        .map(str::to_owned)
        .collect();
    found.sort_by_key(|n| std::cmp::Reverse(n.len()));
    found
}

/// Compares version texts from different places (a TOC's `## Version`, a source's release name):
/// the installed version's main number must appear as a whole number in the latest one.
fn same_version(installed: &str, latest: &str) -> Option<bool> {
    let installed_main = version_numbers(installed).into_iter().next();
    match installed_main {
        Some(main) => Some(version_numbers(latest).contains(&main)),
        None => {
            let norm = |s: &str| s.trim().trim_start_matches(['v', 'V']).to_ascii_lowercase();
            let (a, b) = (norm(installed), norm(latest));
            (!a.is_empty() && !b.is_empty()).then_some(a == b)
        }
    }
}

/// Whether the installed addon is `latest`, given what matching knows about its files.
fn status(
    mapping: &Mapping,
    installed_version: Option<&str>,
    local: &LocalState,
    releases: &[Release],
    latest: &Release,
) -> UpdateStatus {
    let by_text = |version: &str| match same_version(version, &latest.version) {
        Some(true) => UpdateStatus::UpToDate,
        Some(false) => UpdateStatus::UpdateAvailable,
        None => UpdateStatus::Unknown,
    };
    match local {
        LocalState::Release {
            source, release_id, ..
        } if *source == mapping.source => {
            if *release_id == latest.id {
                return UpdateStatus::UpToDate;
            }
            match releases.iter().find(|r| r.id == *release_id) {
                // Installed is newer than the channel's latest (a beta on the stable channel).
                Some(installed) if installed.released_ms >= latest.released_ms => {
                    UpdateStatus::UpToDate
                }
                Some(_) => UpdateStatus::UpdateAvailable,
                // Not among the source's recent releases: older than all of them.
                None => UpdateStatus::UpdateAvailable,
            }
        }
        LocalState::Release { version, .. } => by_text(version),
        LocalState::ModifiedLocally { .. } => UpdateStatus::Unknown,
        LocalState::Unknown => installed_version.map_or(UpdateStatus::Unknown, by_text),
    }
}

/// The update check for a confirmed addon, from its source's recent releases.
#[must_use]
pub fn assess(
    mapping: &Mapping,
    installed_version: Option<&str>,
    local: &LocalState,
    releases: &[Release],
) -> UpdateCheck {
    let latest = latest_on_channel(releases, mapping.channel);
    UpdateCheck {
        source: mapping.source,
        project_id: mapping.project_id.clone(),
        channel: mapping.channel,
        latest: latest.map(|r| LatestRelease {
            version: r.version.clone(),
            released_ms: r.released_ms,
            channel: r.channel,
            withheld: r.withheld(),
        }),
        status: latest.map_or(UpdateStatus::Unknown, |l| {
            status(mapping, installed_version, local, releases, l)
        }),
    }
}

/// [`assess`] for each channel, the mapping's own first, so changing the addon's channel needs no
/// new request (#25).
#[must_use]
pub fn assess_channels(
    mapping: &Mapping,
    installed_version: Option<&str>,
    local: &LocalState,
    releases: &[Release],
) -> Vec<UpdateCheck> {
    let mut channels = vec![mapping.channel];
    channels.extend(
        [Channel::Stable, Channel::Beta, Channel::Alpha]
            .into_iter()
            .filter(|c| *c != mapping.channel),
    );
    channels
        .into_iter()
        .map(|channel| {
            let on = Mapping {
                channel,
                ..mapping.clone()
            };
            assess(&on, installed_version, local, releases)
        })
        .collect()
}

/// Whether [`fetch_releases`] can ask `source` at all.
#[must_use]
pub fn can_fetch(clients: &Clients, source: Source) -> bool {
    match source {
        Source::Curseforge => clients.curseforge.is_some(),
        Source::Wago => clients.wago.is_some(),
        Source::Wowinterface => clients.wowinterface.is_some(),
        Source::Github => clients.github.is_some(),
        Source::Tukui => clients.tukui.is_some(),
        Source::Gitlab => clients.gitlab.is_some(),
    }
}

/// Recent releases for each mapping whose source has a client, by source and project (each
/// project is asked once). `on_found` hears about each project's releases as they arrive.
/// Sources that failed are reported once each; the others' results still count.
pub async fn fetch_releases(
    clients: &Clients,
    family: ClientFamily,
    mappings: &[Mapping],
    on_found: &mut dyn FnMut(Source, &str, &[Release]),
) -> (
    HashMap<(Source, String), Vec<Release>>,
    Vec<(Source, SourceError)>,
) {
    use futures_util::stream::{self, StreamExt};

    // Owned items: closures over borrowed ones trip rustc's `Send` inference (#102211).
    let mut wanted: Vec<(Source, String)> = Vec::new();
    for m in mappings {
        let key = (m.source, m.project_id.clone());
        if !wanted.contains(&key) {
            wanted.push(key);
        }
    }
    let mut results = stream::iter(wanted)
        .map(|(source, project)| async move {
            let outcome = match source {
                Source::Curseforge => match &clients.curseforge {
                    Some(c) => Some(c.releases(&project, family).await),
                    None => None,
                },
                Source::Wago => match &clients.wago {
                    Some(c) => Some(c.releases(&project, family).await),
                    None => None,
                },
                Source::Wowinterface => match &clients.wowinterface {
                    Some(c) => Some(c.releases(&project, family).await),
                    None => None,
                },
                Source::Github => match &clients.github {
                    Some(c) => Some(c.releases(&project, family).await),
                    None => None,
                },
                Source::Tukui => match &clients.tukui {
                    Some(c) => Some(c.releases(&project, family).await),
                    None => None,
                },
                Source::Gitlab => match &clients.gitlab {
                    Some(c) => Some(c.releases(&project, family).await),
                    None => None,
                },
            };
            (source, project, outcome)
        })
        .buffer_unordered(CONCURRENCY);

    let mut found = HashMap::new();
    let mut failures: Vec<(Source, SourceError)> = Vec::new();
    while let Some((source, project, outcome)) = results.next().await {
        let outcome: Option<ReleasesResult> = outcome;
        match outcome {
            Some(Ok(releases)) => {
                on_found(source, &project, &releases);
                found.insert((source, project), releases);
            }
            Some(Err(e)) if !failures.iter().any(|(s, _)| *s == source) => {
                failures.push((source, e));
            }
            Some(Err(_)) | None => {}
        }
    }
    (found, failures)
}

#[cfg(test)]
mod tests {
    use super::*;
    use addonium_core::MatchedBy;

    fn release(id: &str, version: &str, channel: Channel, day: f64) -> Release {
        Release {
            project_id: "1".to_owned(),
            id: id.to_owned(),
            version: version.to_owned(),
            file_name: format!("{id}.zip"),
            channel,
            released_ms: Some(day * 86_400_000.0),
            download_url: Some("https://example.invalid/f.zip".to_owned()),
            game_versions: vec![],
            modules: vec![],
            size: None,
            hash: None,
        }
    }

    fn mapping(source: Source, channel: Channel) -> Mapping {
        Mapping {
            game_folder: "_retail_".to_owned(),
            addon: "DBM-Core".to_owned(),
            source,
            project_id: "1".to_owned(),
            channel,
            matched_by: MatchedBy::Fingerprint,
            confirmed: true,
        }
    }

    fn installed(source: Source, id: &str) -> LocalState {
        LocalState::Release {
            source,
            project_id: "1".to_owned(),
            release_id: id.to_owned(),
            version: format!("v{id}"),
        }
    }

    fn releases() -> Vec<Release> {
        vec![
            release("30", "DBM-Core-11.2.5-alpha", Channel::Alpha, 30.0),
            release("20", "DBM-Core-11.2.4-beta", Channel::Beta, 20.0),
            release("10", "DBM-Core-11.2.3", Channel::Stable, 10.0),
            release("5", "DBM-Core-11.2.2", Channel::Stable, 5.0),
        ]
    }

    #[test]
    fn the_channel_decides_the_latest_release() {
        let all = releases();
        let latest = |c| {
            assess(
                &mapping(Source::Curseforge, c),
                None,
                &LocalState::Unknown,
                &all,
            )
            .latest
            .map(|l| l.version)
        };
        assert_eq!(latest(Channel::Stable).as_deref(), Some("DBM-Core-11.2.3"));
        assert_eq!(
            latest(Channel::Beta).as_deref(),
            Some("DBM-Core-11.2.4-beta")
        );
        assert_eq!(
            latest(Channel::Alpha).as_deref(),
            Some("DBM-Core-11.2.5-alpha")
        );
    }

    #[test]
    fn the_exact_installed_release_decides_on_the_same_source() {
        let all = releases();
        let stable = mapping(Source::Curseforge, Channel::Stable);
        let check = |local: &LocalState| assess(&stable, None, local, &all).status;
        assert_eq!(
            check(&installed(Source::Curseforge, "10")),
            UpdateStatus::UpToDate
        );
        assert_eq!(
            check(&installed(Source::Curseforge, "5")),
            UpdateStatus::UpdateAvailable
        );
        // A beta installed while following stable is newer than stable's latest.
        assert_eq!(
            check(&installed(Source::Curseforge, "20")),
            UpdateStatus::UpToDate
        );
        // Older than every recent release.
        assert_eq!(
            check(&installed(Source::Curseforge, "1")),
            UpdateStatus::UpdateAvailable
        );
    }

    #[test]
    fn other_sources_and_unknown_files_compare_version_text() {
        let all = releases();
        let stable = mapping(Source::Curseforge, Channel::Stable);
        // A Wago build of the same version.
        let wago = LocalState::Release {
            source: Source::Wago,
            project_id: "w".to_owned(),
            release_id: "abc".to_owned(),
            version: "11.2.3".to_owned(),
        };
        assert_eq!(
            assess(&stable, None, &wago, &all).status,
            UpdateStatus::UpToDate
        );
        // No fingerprint evidence: the TOC version.
        let unknown = &LocalState::Unknown;
        assert_eq!(
            assess(&stable, Some("11.2.3"), unknown, &all).status,
            UpdateStatus::UpToDate
        );
        assert_eq!(
            assess(&stable, Some("11.2.2"), unknown, &all).status,
            UpdateStatus::UpdateAvailable
        );
        assert_eq!(
            assess(&stable, None, unknown, &all).status,
            UpdateStatus::Unknown
        );
    }

    #[test]
    fn modified_files_and_empty_channels_are_unknown() {
        let all = releases();
        let stable = mapping(Source::Curseforge, Channel::Stable);
        let modified = LocalState::ModifiedLocally {
            source: Source::Curseforge,
            project_id: "1".to_owned(),
        };
        let check = assess(&stable, Some("11.2.2"), &modified, &all);
        assert_eq!(check.status, UpdateStatus::Unknown);
        assert!(check.latest.is_some(), "the latest release is still shown");

        let only_alpha = vec![release("30", "1.0-alpha", Channel::Alpha, 30.0)];
        let none = assess(&stable, Some("1.0"), &LocalState::Unknown, &only_alpha);
        assert_eq!(none.latest, None);
        assert_eq!(none.status, UpdateStatus::Unknown);
    }

    #[test]
    fn version_text_matches_whole_numbers_only() {
        assert_eq!(same_version("11.2.3", "DBM-Core-11.2.3"), Some(true));
        assert_eq!(same_version("v1.2", "1.2.3"), Some(false));
        assert_eq!(same_version("r275", "r276"), Some(false));
        assert_eq!(same_version("12.1.30-2-g8d4bd76", "12.1.30"), Some(true));
        assert_eq!(same_version("Classic", "classic"), Some(true));
        assert_eq!(same_version("", "1.0"), None);
    }

    #[test]
    fn withheld_latest_releases_are_reported_as_withheld() {
        let mut all = releases();
        for r in &mut all {
            r.download_url = None;
        }
        let check = assess(
            &mapping(Source::Curseforge, Channel::Stable),
            None,
            &installed(Source::Curseforge, "5"),
            &all,
        );
        assert!(check.latest.is_some_and(|l| l.withheld));
        assert_eq!(check.status, UpdateStatus::UpdateAvailable);
    }
}
