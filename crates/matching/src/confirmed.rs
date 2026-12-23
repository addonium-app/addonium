//! Confirmed addons skip matching (#166).
//!
//! The user already said where a confirmed addon comes from, so a check fetches that project's
//! releases (and, for display, the project) directly instead of asking every source to match it
//! again. What's installed still has to be known for the update status. [`settle`] knows it
//! without matching when:
//!
//! - Addonium installed the addon and nothing changed since ([`crate::CheckAddon`]): the
//!   installed record names the release;
//! - the source is CurseForge, whose releases list each folder's fingerprint: the main folder's
//!   fingerprint names the release, as a fingerprint match would.
//!
//! Any other confirmed addon is matched as before, so its local state (a release from any
//! source, or modified locally) comes out the same as it always did.

use std::collections::{HashMap, HashSet};

use addonium_core::{Confidence, InstalledRelease, Mapping, Source};
use addonium_sources::{Distribution, Project, Release, SourceClient, SourceError};
use addonium_toc::ClientFamily;

use crate::pipeline::{module_matches, release_confidence};
use crate::{AddonMatch, Candidate, CheckAddon, Clients, LocalState};

/// Requests in flight at once; each source's own rate limit still applies.
const CONCURRENCY: usize = 8;

/// A source project, keyed as mappings name it.
type Key = (Source, String);

/// Hears about a project's releases, with the project when it's known.
pub(crate) type OnFound<'a> = dyn FnMut(Source, &str, &[Release], Option<&Project>) + 'a;

/// A project (when the same request gives it) and its releases.
type Lookup = Result<(Option<Project>, Vec<Release>), SourceError>;

/// What [`fetch`] found for the confirmed mappings.
#[derive(Debug, Default)]
pub(crate) struct Fetched {
    pub releases: HashMap<Key, Vec<Release>>,
    /// Every project asked for releases, found or not: they aren't asked again.
    pub attempted: HashSet<Key>,
    pub failures: Vec<(Source, SourceError)>,
}

fn note_failure(failures: &mut Vec<(Source, SourceError)>, source: Source, error: SourceError) {
    if !failures.iter().any(|(s, _)| *s == source) {
        failures.push((source, error));
    }
}

/// A GitHub or GitLab project from its path alone: forges aren't asked just for a name.
fn forge_project(source: Source, id: &str) -> Option<Project> {
    let (path, host) = match source {
        Source::Github => (addonium_sources::github::repo_path(id)?, "github.com"),
        Source::Gitlab => (addonium_sources::gitlab::project_path(id)?, "gitlab.com"),
        _ => return None,
    };
    let url = format!("https://{host}/{path}");
    Some(Project {
        source,
        id: id.to_owned(),
        name: path.rsplit('/').next().unwrap_or(&path).to_owned(),
        summary: String::new(),
        authors: Vec::new(),
        url: Some(url.clone()),
        source_code_url: Some(url),
        distribution: Distribution::Allowed,
        listing: Default::default(),
    })
}

/// The projects behind `keys`, for display: one request per source that can look up many at
/// once (CurseForge, WoWInterface, Tukui). Wago's come with its releases; GitHub's and
/// GitLab's are built from the ID.
async fn projects(
    clients: &Clients,
    keys: &[Key],
    failures: &mut Vec<(Source, SourceError)>,
) -> HashMap<Key, Project> {
    let ids = |source: Source| keys.iter().filter(move |(s, _)| *s == source);
    let cf_ids: Vec<u64> = ids(Source::Curseforge)
        .filter_map(|(_, id)| id.parse().ok())
        .collect();
    let wowi_ids: Vec<u64> = ids(Source::Wowinterface)
        .filter_map(|(_, id)| id.parse().ok())
        .collect();
    let tukui_ids: Vec<i64> = ids(Source::Tukui)
        .filter_map(|(_, id)| id.parse().ok())
        .collect();
    let (cf, wowi, tukui) = futures_util::join!(
        async {
            match &clients.curseforge {
                Some(c) if !cf_ids.is_empty() => Some(c.projects(&cf_ids).await),
                _ => None,
            }
        },
        async {
            match &clients.wowinterface {
                Some(c) if !wowi_ids.is_empty() => Some(c.projects_by_id(&wowi_ids).await),
                _ => None,
            }
        },
        async {
            match &clients.tukui {
                Some(c) if !tukui_ids.is_empty() => Some(c.projects_by_id(&tukui_ids).await),
                _ => None,
            }
        },
    );
    let mut out = HashMap::new();
    for (source, found) in [
        (Source::Curseforge, cf),
        (Source::Wowinterface, wowi),
        (Source::Tukui, tukui),
    ] {
        match found {
            Some(Ok(list)) => {
                for project in list {
                    out.insert((source, project.id.clone()), project);
                }
            }
            Some(Err(e)) => note_failure(failures, source, e),
            None => {}
        }
    }
    for (source, on) in [
        (Source::Github, clients.github.is_some()),
        (Source::Gitlab, clients.gitlab.is_some()),
    ] {
        for (_, id) in ids(source).filter(|_| on) {
            if let Some(project) = forge_project(source, id) {
                out.insert((source, id.clone()), project);
            }
        }
    }
    out
}

/// Fetches the releases of every confirmed mapping whose source has a client, each project
/// once, up to [`CONCURRENCY`] at a time. `on_found` hears about each project's releases as they
/// arrive, with the project when it's known. Sources that failed are reported once each.
pub(crate) async fn fetch(
    clients: &Clients,
    family: ClientFamily,
    mappings: &[Mapping],
    on_found: &mut OnFound<'_>,
) -> Fetched {
    use futures_util::stream::{self, StreamExt};

    let mut keys: Vec<Key> = Vec::new();
    for m in mappings {
        let key = (m.source, m.project_id.clone());
        if crate::updates::can_fetch(clients, m.source) && !keys.contains(&key) {
            keys.push(key);
        }
    }
    let mut fetched = Fetched {
        attempted: keys.iter().cloned().collect(),
        ..Fetched::default()
    };
    if keys.is_empty() {
        return fetched;
    }
    let known = projects(clients, &keys, &mut fetched.failures).await;

    // Owned items: closures over borrowed ones trip rustc's `Send` inference (#102211).
    let mut results = stream::iter(keys)
        .map(|(source, id)| async move {
            let outcome: Option<Lookup> = match source {
                Source::Wago => match &clients.wago {
                    Some(c) => Some(
                        c.project_and_releases(&id, family)
                            .await
                            .map(|(p, r)| (Some(p), r)),
                    ),
                    None => None,
                },
                Source::Curseforge => match &clients.curseforge {
                    Some(c) => Some(c.releases(&id, family).await.map(|r| (None, r))),
                    None => None,
                },
                Source::Wowinterface => match &clients.wowinterface {
                    Some(c) => Some(c.releases(&id, family).await.map(|r| (None, r))),
                    None => None,
                },
                Source::Github => match &clients.github {
                    Some(c) => Some(c.releases(&id, family).await.map(|r| (None, r))),
                    None => None,
                },
                Source::Tukui => match &clients.tukui {
                    Some(c) => Some(c.releases(&id, family).await.map(|r| (None, r))),
                    None => None,
                },
                Source::Gitlab => match &clients.gitlab {
                    Some(c) => Some(c.releases(&id, family).await.map(|r| (None, r))),
                    None => None,
                },
            };
            (source, id, outcome)
        })
        .buffer_unordered(CONCURRENCY);
    while let Some((source, id, outcome)) = results.next().await {
        match outcome {
            Some(Ok((project, releases))) => {
                let key = (source, id);
                on_found(
                    source,
                    &key.1,
                    &releases,
                    project.as_ref().or_else(|| known.get(&key)),
                );
                fetched.releases.insert(key, releases);
            }
            Some(Err(e)) => note_failure(&mut fetched.failures, source, e),
            None => {}
        }
    }
    fetched
}

/// The match for a confirmed addon, when what's installed is known without matching (see the
/// module documentation): its local state, and the confirmed project as its only candidate when
/// the project is known. `None` when matching has to tell, and when the project withholds its
/// downloads: matching then looks for the addon on the other sources its author publishes to,
/// so it can still be updated from one of them (hard rule 6).
pub(crate) fn settle(
    addon: &CheckAddon,
    mapping: &Mapping,
    installed: &[InstalledRelease],
    releases: Option<&[Release]>,
    project: Option<&Project>,
) -> Option<AddonMatch> {
    let record = installed
        .iter()
        .find(|r| r.addon == addon.input.addon)
        .filter(|_| addon.unchanged_since_install);
    if project.is_some_and(|p| p.distribution == Distribution::Withheld) {
        return None;
    }
    let (local, release, confidence) = if let Some(record) = record {
        let exact = record.source == mapping.source && record.project_id == mapping.project_id;
        let local = LocalState::Release {
            source: record.source,
            project_id: record.project_id.clone(),
            release_id: record.release_id.clone(),
            version: record.version.clone(),
        };
        let confidence = if exact {
            Confidence::Certain
        } else {
            Confidence::High
        };
        (local, None, confidence)
    } else if mapping.source == Source::Curseforge {
        let root = addon.input.folders.first()?;
        // The newest release with these main-folder files, as a fingerprint match names it.
        let release = releases?
            .iter()
            .filter(|r| module_matches(r, root))
            .max_by(|a, b| {
                a.released_ms
                    .unwrap_or(f64::MIN)
                    .total_cmp(&b.released_ms.unwrap_or(f64::MIN))
            })?;
        let local = LocalState::Release {
            source: Source::Curseforge,
            project_id: mapping.project_id.clone(),
            release_id: release.id.clone(),
            version: release.version.clone(),
        };
        (
            local,
            Some(release.clone()),
            release_confidence(&addon.input, release),
        )
    } else {
        return None;
    };
    let candidates: Vec<Candidate> = project
        .map(|p| Candidate {
            source: mapping.source,
            project: p.clone(),
            matched_by: mapping.matched_by,
            confidence,
            release,
        })
        .into_iter()
        .collect();
    let source_code_hints = candidates
        .iter()
        .filter(|c| c.withheld())
        .filter_map(|c| c.project.source_code_url.clone())
        .collect();
    Some(AddonMatch {
        addon: addon.input.addon.clone(),
        candidates,
        local,
        source_code_hints,
        contested: vec![],
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{AddonInput, FolderInput};
    use addonium_core::{Channel, MatchedBy, SourceIdList};
    use addonium_sources::Module;

    fn addon(unchanged: bool, root_fp: Option<u32>) -> CheckAddon {
        CheckAddon {
            input: AddonInput {
                addon: "Meters".to_owned(),
                title: "Meters".to_owned(),
                folders: vec![
                    FolderInput {
                        name: "Meters".to_owned(),
                        fingerprint: root_fp,
                        wago_hash: None,
                    },
                    FolderInput {
                        name: "Meters_Options".to_owned(),
                        fingerprint: root_fp.map(|_| 2),
                        wago_hash: None,
                    },
                ],
                ids: SourceIdList::default(),
            },
            toc_version: Some("1.0".to_owned()),
            unchanged_since_install: unchanged,
            matches_installed_record: unchanged,
        }
    }

    fn mapping(source: Source) -> Mapping {
        Mapping {
            game_folder: "_retail_".to_owned(),
            addon: "Meters".to_owned(),
            source,
            project_id: "7".to_owned(),
            channel: Channel::Stable,
            matched_by: MatchedBy::Fingerprint,
            confirmed: true,
        }
    }

    fn release(id: &str, day: f64, modules: &[(&str, u32)]) -> Release {
        Release {
            project_id: "7".to_owned(),
            id: id.to_owned(),
            version: format!("v{id}"),
            file_name: format!("{id}.zip"),
            channel: Channel::Stable,
            released_ms: Some(day),
            download_url: None,
            game_versions: vec![],
            modules: modules
                .iter()
                .map(|(f, fp)| Module {
                    folder: (*f).to_owned(),
                    fingerprint: Some(*fp),
                    wago_hash: None,
                })
                .collect(),
            size: None,
            hash: None,
        }
    }

    fn record(source: Source) -> InstalledRelease {
        InstalledRelease {
            game_folder: "_retail_".to_owned(),
            addon: "Meters".to_owned(),
            source,
            project_id: "7".to_owned(),
            release_id: "r1".to_owned(),
            version: "1.0".to_owned(),
            folders: vec!["Meters".to_owned(), "Meters_Options".to_owned()],
            toc_version: Some("1.0".to_owned()),
            installed_ms: 0.0,
            previous_release_id: None,
            previous_version: None,
        }
    }

    #[test]
    fn an_untouched_install_is_its_recorded_release() {
        let wago = mapping(Source::Wago);
        let found = settle(
            &addon(true, None),
            &wago,
            &[record(Source::Wago)],
            None,
            None,
        )
        .expect("settled");
        assert_eq!(
            found.local,
            LocalState::Release {
                source: Source::Wago,
                project_id: "7".to_owned(),
                release_id: "r1".to_owned(),
                version: "1.0".to_owned(),
            }
        );
        assert!(found.candidates.is_empty(), "no project known");
        // Changed since: the record doesn't count, and Wago releases don't list hashes.
        assert_eq!(
            settle(
                &addon(false, Some(1)),
                &wago,
                &[record(Source::Wago)],
                Some(&[]),
                None
            ),
            None
        );
    }

    #[test]
    fn curseforge_releases_name_the_installed_one_by_fingerprint() {
        let cf = mapping(Source::Curseforge);
        let releases = [
            release("3", 3.0, &[("Meters", 99), ("Meters_Options", 2)]),
            release("2", 2.0, &[("Meters", 1), ("Meters_Options", 2)]),
            release("1", 1.0, &[("Meters", 1), ("Meters_Options", 5)]),
        ];
        let project = Project {
            source: Source::Curseforge,
            id: "7".to_owned(),
            name: "Meters".to_owned(),
            summary: String::new(),
            authors: vec![],
            url: None,
            source_code_url: None,
            distribution: Distribution::Allowed,
            listing: Default::default(),
        };
        let found = settle(
            &addon(false, Some(1)),
            &cf,
            &[],
            Some(&releases),
            Some(&project),
        )
        .expect("settled");
        assert!(
            matches!(&found.local, LocalState::Release { release_id, .. } if release_id == "2"),
            "the newest release with the main folder's files"
        );
        assert_eq!(found.candidates[0].confidence, Confidence::Certain);
        assert_eq!(
            found.candidates[0].release.as_ref().map(|r| r.id.as_str()),
            Some("2"),
            "kept for release groups"
        );

        // A project that withholds its downloads is matched, so other sources are offered.
        let withheld = Project {
            distribution: Distribution::Withheld,
            ..project.clone()
        };
        assert_eq!(
            settle(
                &addon(false, Some(1)),
                &cf,
                &[],
                Some(&releases),
                Some(&withheld)
            ),
            None
        );

        // No recent release has these files: modified, or older than the list. Matching tells.
        assert_eq!(
            settle(&addon(false, Some(42)), &cf, &[], Some(&releases), None),
            None
        );
        assert_eq!(
            settle(&addon(false, None), &cf, &[], Some(&releases), None),
            None
        );
        assert_eq!(settle(&addon(false, Some(1)), &cf, &[], None, None), None);
        // Other sources list no hashes.
        assert_eq!(
            settle(
                &addon(false, Some(1)),
                &mapping(Source::Wowinterface),
                &[],
                Some(&releases),
                None
            ),
            None
        );
    }
}
