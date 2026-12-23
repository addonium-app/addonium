//! Turning a matching run into what the user confirms (spec §5.6–5.9, #20).
//!
//! [`review`] builds one addon's [`AddonReview`] from its [`AddonMatch`] and its confirmed
//! mapping: proposals in the user's source order, and the source to preselect. **Availability
//! comes before order** (spec §4): a source that withholds the addon, or that is turned off or
//! lacks a key (#219), is never preselected; nor is a source on which equally strong evidence
//! names different projects (#218). The UI says why.

use std::collections::HashMap;

use addonium_core::{
    AddonReview, Channel, CheckProgress, Confidence, ConfirmedSource, ExactRelease,
    InstalledRelease, LocalStatus, Mapping, Proposal, Source,
};
use addonium_sources::Secret;
use addonium_sources::curseforge::Curseforge;
use addonium_sources::github::Github;
use addonium_sources::gitlab::Gitlab;
use addonium_sources::tukui::Tukui;
use addonium_sources::wago::Wago;
use addonium_sources::wowinterface::Wowinterface;
use addonium_sources::{Project, Release, SourceError};
use addonium_toc::ClientFamily;

use crate::import::ImportedRecord;
use crate::{AddonInput, AddonMatch, CheckAddon, Clients, LocalState, MatchReport};

fn rank(order: &[Source], source: Source) -> usize {
    order
        .iter()
        .position(|o| *o == source)
        .unwrap_or(usize::MAX)
}

/// The source to preselect, and the withheld sources ordered above it.
///
/// Among the sources that can deliver the addon (usable, not withheld, not contested), the
/// highest-ordered one with a High or Certain match wins. Only when none is that sure does a
/// Medium match get preselected, again by order (the UI asks the user to look at those one by
/// one).
///
/// `no_release` sources are passed over too: their project has no release on the stable channel
/// for this game version (#229).
fn preselect(
    proposals: &[Proposal],
    contested: &[Source],
    no_release: &[Source],
) -> (Option<Source>, Vec<Source>) {
    let deliverable = |p: &Proposal| {
        !p.withheld
            && p.source_usable
            && !contested.contains(&p.source)
            && !no_release.contains(&p.source)
    };
    let tier = if proposals
        .iter()
        .any(|p| deliverable(p) && p.confidence >= Confidence::High)
    {
        Confidence::High
    } else {
        Confidence::Medium
    };
    let chosen = proposals
        .iter()
        .position(|p| deliverable(p) && p.confidence >= tier);
    let above = &proposals[..chosen.unwrap_or(proposals.len())];
    (
        chosen.map(|i| proposals[i].source),
        above
            .iter()
            .filter(|p| p.withheld)
            .map(|p| p.source)
            .collect(),
    )
}

fn local_status(local: &LocalState) -> LocalStatus {
    match local {
        LocalState::Unknown => LocalStatus::Unknown,
        LocalState::Release {
            source, version, ..
        } => LocalStatus::Release {
            source: *source,
            version: version.clone(),
        },
        LocalState::ModifiedLocally { .. } => LocalStatus::ModifiedLocally,
    }
}

/// The release the files are exactly, kept so a first update can be rolled back (#248).
fn exact_release(local: &LocalState) -> Option<ExactRelease> {
    match local {
        LocalState::Release {
            source,
            project_id,
            release_id,
            version,
        } => Some(ExactRelease {
            source: *source,
            project_id: project_id.clone(),
            release_id: release_id.clone(),
            version: version.clone(),
        }),
        LocalState::Unknown | LocalState::ModifiedLocally { .. } => None,
    }
}

fn confirmed_source(mapping: Option<&Mapping>) -> Option<ConfirmedSource> {
    mapping.filter(|m| m.confirmed).map(|m| ConfirmedSource {
        source: m.source,
        project_id: m.project_id.clone(),
        channel: m.channel,
    })
}

/// The user's source order, and the sources Addonium can use now: turned on, with a client (and
/// so a key where one is needed). See [`usable_sources`].
#[derive(Debug, Clone, Copy)]
pub struct SourceChoice<'a> {
    pub order: &'a [Source],
    pub usable: &'a [Source],
}

/// The sources in `order` that `clients` can reach.
#[must_use]
pub fn usable_sources(clients: &Clients, order: &[Source]) -> Vec<Source> {
    order
        .iter()
        .copied()
        .filter(|s| crate::updates::can_fetch(clients, *s))
        .collect()
}

/// Brings a review's proposals and preselection up to date with `sources`: proposals in the
/// user's order, marked usable or not, and the preselected source chosen again.
fn choose(review: &mut AddonReview, sources: SourceChoice<'_>) {
    for p in &mut review.proposals {
        p.source_usable = sources.usable.contains(&p.source);
    }
    // Stable: contested projects on one source keep their order.
    review
        .proposals
        .sort_by_key(|p| rank(sources.order, p.source));
    let (preselected, withheld_above) =
        preselect(&review.proposals, &review.contested, &review.no_release);
    review.preselected = preselected;
    review.withheld_above = withheld_above;
}

/// One addon's review: its matching outcome and its confirmed mapping, if any.
#[must_use]
pub fn review(
    found: &AddonMatch,
    mapping: Option<&Mapping>,
    sources: SourceChoice<'_>,
) -> AddonReview {
    let proposals: Vec<Proposal> = found
        .proposals()
        .into_iter()
        .map(|c| Proposal {
            source: c.source,
            project_id: c.project.id.clone(),
            name: c.project.name.clone(),
            url: c.project.url.clone(),
            confidence: c.confidence,
            matched_by: c.matched_by,
            withheld: c.withheld(),
            source_usable: false,
        })
        .collect();
    let mut contested: Vec<Source> = Vec::new();
    for (source, _) in &found.contested {
        if !contested.contains(source) {
            contested.push(*source);
        }
    }
    contested.sort_by_key(|s| rank(sources.order, *s));
    let mut review = AddonReview {
        addon: found.addon.clone(),
        proposals,
        preselected: None,
        withheld_above: vec![],
        contested,
        no_release: vec![],
        local: local_status(&found.local),
        confirmed: confirmed_source(mapping),
        update: None,
        prepared_updates: vec![],
        source_code_hints: found.source_code_hints.clone(),
        exact_release: exact_release(&found.local),
    };
    choose(&mut review, sources);
    review
}

/// The preselected source, when its project has no release on the stable channel for this game
/// version: the check found its releases, and none fits (#229). A source whose releases couldn't
/// be fetched isn't ruled out.
fn without_release(review: &AddonReview) -> Option<Source> {
    let p = review.preselected_proposal()?;
    review
        .prepared_updates
        .iter()
        .any(|u| {
            u.source == p.source
                && u.project_id == p.project_id
                && u.channel == Channel::Stable
                && u.latest.is_none()
        })
        .then_some(p.source)
}

/// Reviews for every matched addon, with the game version's stored mappings.
#[must_use]
pub fn reviews(
    matches: &[AddonMatch],
    mappings: &[Mapping],
    sources: SourceChoice<'_>,
) -> Vec<AddonReview> {
    matches
        .iter()
        .map(|m| {
            let mapping = mappings.iter().find(|s| s.addon == m.addon && s.confirmed);
            review(m, mapping, sources)
        })
        .collect()
}

/// What the UI shows for a game version without checking again: the reviews from this session's
/// last check (if any) with their confirmations brought up to date, plus a review for every other
/// confirmed mapping (its source known, its project name not, until the next check).
///
/// `sources` are the source settings now, which may have changed since the check: proposals are
/// marked usable and preselected again from them, so turning a source off (or on) is reflected
/// without checking again. Confirmed mappings are left as they are.
#[must_use]
pub fn current_reviews(
    checked: Option<&[AddonReview]>,
    mappings: &[Mapping],
    sources: SourceChoice<'_>,
) -> Vec<AddonReview> {
    let confirmed_mapping = |addon: &str| mappings.iter().find(|m| m.addon == addon && m.confirmed);
    let confirmed = |addon: &str| confirmed_source(confirmed_mapping(addon));
    let mut out: Vec<AddonReview> = checked
        .unwrap_or_default()
        .iter()
        .map(|r| {
            let confirmed = confirmed(&r.addon);
            // An update check belongs to the source, project and channel it was made for.
            let update = confirmed_mapping(&r.addon).and_then(|m| {
                r.prepared_updates
                    .iter()
                    .find(|u| {
                        m.source == u.source
                            && m.project_id == u.project_id
                            && m.channel == u.channel
                    })
                    .cloned()
            });
            let mut review = AddonReview {
                confirmed,
                update,
                ..r.clone()
            };
            choose(&mut review, sources);
            review
        })
        .collect();
    for mapping in mappings.iter().filter(|m| m.confirmed) {
        if !out.iter().any(|r| r.addon == mapping.addon) {
            out.push(AddonReview {
                addon: mapping.addon.clone(),
                proposals: vec![],
                preselected: None,
                withheld_above: vec![],
                contested: vec![],
                no_release: vec![],
                local: LocalStatus::Unknown,
                confirmed: confirmed_source(Some(mapping)),
                update: None,
                prepared_updates: vec![],
                source_code_hints: vec![],
                exact_release: None,
            });
        }
    }
    out
}

/// The mappings to prepare update checks for: every confirmed one, and for unconfirmed addons
/// the mapping that confirming the preselected source would create (stable channel).
#[must_use]
pub fn prospective_mappings(
    game_folder: &str,
    reviews: &[AddonReview],
    mappings: &[Mapping],
) -> Vec<Mapping> {
    let mut out: Vec<Mapping> = mappings.iter().filter(|m| m.confirmed).cloned().collect();
    for review in reviews.iter().filter(|r| r.confirmed.is_none()) {
        if let Some(p) = review.preselected_proposal() {
            out.push(Mapping {
                game_folder: game_folder.to_owned(),
                addon: review.addon.clone(),
                source: p.source,
                project_id: p.project_id.clone(),
                channel: Channel::Stable,
                matched_by: p.matched_by,
                confirmed: true,
            });
        }
    }
    out
}

/// Prepares an update check for each of `prospective` whose releases were fetched (keyed by
/// source and project), and shows the confirmed source's. `versions` holds each addon's TOC
/// version, by main folder.
pub fn attach_updates(
    reviews: &mut [AddonReview],
    matches: &[AddonMatch],
    prospective: &[Mapping],
    versions: &HashMap<String, Option<String>>,
    releases: &HashMap<(Source, String), Vec<Release>>,
) {
    for review in reviews {
        attach_update(review, matches, prospective, versions, releases);
    }
}

/// [`attach_updates`] for one review.
fn attach_update(
    review: &mut AddonReview,
    matches: &[AddonMatch],
    prospective: &[Mapping],
    versions: &HashMap<String, Option<String>>,
    releases: &HashMap<(Source, String), Vec<Release>>,
) {
    {
        let local = matches
            .iter()
            .find(|m| m.addon == review.addon)
            .map_or(&LocalState::Unknown, |m| &m.local);
        let version = versions.get(&review.addon).and_then(Option::as_deref);
        review.prepared_updates = prospective
            .iter()
            .filter(|m| m.addon == review.addon)
            .filter_map(|m| {
                let found = releases.get(&(m.source, m.project_id.clone()))?;
                Some(crate::updates::assess_channels(m, version, local, found))
            })
            .flatten()
            .collect();
        // Each prospective mapping's own channel comes first among its checks.
        review.update = review.confirmed.as_ref().and_then(|c| {
            review
                .prepared_updates
                .iter()
                .find(|u| u.source == c.source && u.project_id == c.project_id)
                .cloned()
        });
    }
}

/// The outcome of [`check`].
#[derive(Debug)]
pub struct CheckRun {
    pub reviews: Vec<AddonReview>,
    pub failures: Vec<(Source, SourceError)>,
    /// Addons that exact matches show ship in one download (#159), to merge from now on.
    pub groups: Vec<crate::ReleaseGroup>,
}

/// What [`check`] checks.
#[derive(Clone, Copy)]
pub struct CheckScope<'a> {
    /// The game version's folder name, such as `_retail_`.
    pub game_folder: &'a str,
    pub family: ClientFamily,
    /// The addons to check (ignored ones left out), from [`crate::prepare_check`].
    pub addons: &'a [CheckAddon],
    pub imported: &'a [ImportedRecord],
    /// The user's source order.
    pub order: &'a [Source],
    /// The game version's stored mappings.
    pub mappings: &'a [Mapping],
    /// What Addonium installed in this game version (ADR-0013).
    pub installed: &'a [InstalledRelease],
    /// An addon's input with its folders hashed, by main folder: for addons left unhashed
    /// because they're untouched since Addonium installed them, when release groups need their
    /// hashes after all.
    pub hash_addon: &'a (dyn Fn(&str) -> Option<AddonInput> + Sync),
}

impl std::fmt::Debug for CheckScope<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CheckScope")
            .field("game_folder", &self.game_folder)
            .field("family", &self.family)
            .field("addons", &self.addons)
            .field("order", &self.order)
            .field("mappings", &self.mappings)
            .field("installed", &self.installed)
            .finish_non_exhaustive()
    }
}

fn no_match(addon: &str) -> AddonMatch {
    AddonMatch {
        addon: addon.to_owned(),
        candidates: vec![],
        local: LocalState::Unknown,
        source_code_hints: vec![],
        contested: vec![],
    }
}

fn add_failures(into: &mut Vec<(Source, SourceError)>, more: Vec<(Source, SourceError)>) {
    for (source, error) in more {
        if !into.iter().any(|(s, _)| *s == source) {
            into.push((source, error));
        }
    }
}

/// Checks a game version's addons and compares the latest release of their confirmed (or, for
/// unconfirmed ones, preselected) source with what's installed (#20, #166):
///
/// - **Confirmed addons skip matching:** their projects' releases are fetched directly, at the
///   same time as unconfirmed addons are matched. One whose installed release that can't tell
///   (see `confirmed::settle`) is matched afterwards, as before.
/// - **Unconfirmed addons are matched**, then their preselected sources' releases fetched.
///
/// `on_progress` hears about each addon as soon as its review is known, and again when its
/// release lookup returns.
pub async fn check(
    clients: &Clients,
    scope: CheckScope<'_>,
    on_progress: &(dyn Fn(CheckProgress) + Sync),
) -> CheckRun {
    let CheckScope {
        game_folder,
        family,
        addons,
        imported,
        order,
        mappings,
        installed,
        hash_addon,
    } = scope;
    let versions: HashMap<String, Option<String>> = addons
        .iter()
        .map(|a| (a.input.addon.clone(), a.toc_version.clone()))
        .collect();
    let confirmed_mapping = |addon: &str| mappings.iter().find(|m| m.addon == addon && m.confirmed);
    let (confirmed, unconfirmed): (Vec<&CheckAddon>, Vec<&CheckAddon>) = addons
        .iter()
        .partition(|a| confirmed_mapping(&a.input.addon).is_some());
    let confirmed: Vec<(&CheckAddon, Mapping)> = confirmed
        .into_iter()
        .filter_map(|a| Some((a, confirmed_mapping(&a.input.addon)?.clone())))
        .collect();
    let confirmed_mappings: Vec<Mapping> = confirmed.iter().map(|(_, m)| m.clone()).collect();
    // Only sources with a client can deliver the addon (#219).
    let usable = usable_sources(clients, order);
    let sources = SourceChoice {
        order,
        usable: &usable,
    };

    let on_match = |found: &AddonMatch| {
        let mapping = mappings.iter().find(|m| m.addon == found.addon);
        let review = review(found, mapping, sources);
        let pending = prospective_mappings(game_folder, std::slice::from_ref(&review), mappings)
            .iter()
            .any(|m| m.addon == review.addon && crate::updates::can_fetch(clients, m.source));
        on_progress(CheckProgress { review, pending });
    };
    let mut settled: HashMap<String, AddonMatch> = HashMap::new();
    let mut on_confirmed =
        |source: Source, project: &str, found: &[Release], known: Option<&Project>| {
            let releases = HashMap::from([((source, project.to_owned()), found.to_vec())]);
            for (addon, m) in confirmed
                .iter()
                .filter(|(_, m)| m.source == source && m.project_id == project)
            {
                let Some(found) = crate::confirmed::settle(addon, m, installed, Some(found), known)
                else {
                    continue;
                };
                let mut review = review(&found, Some(m), sources);
                attach_update(
                    &mut review,
                    std::slice::from_ref(&found),
                    std::slice::from_ref(m),
                    &versions,
                    &releases,
                );
                on_progress(CheckProgress {
                    review,
                    pending: false,
                });
                settled.insert(found.addon.clone(), found);
            }
        };
    let unconfirmed_inputs: Vec<AddonInput> = unconfirmed.iter().map(|a| a.input.clone()).collect();
    let (fetched, first) = futures_util::join!(
        crate::confirmed::fetch(clients, family, &confirmed_mappings, &mut on_confirmed),
        async {
            if unconfirmed_inputs.is_empty() {
                MatchReport {
                    matches: vec![],
                    failures: vec![],
                }
            } else {
                crate::match_addons_progressively(
                    clients,
                    family,
                    &unconfirmed_inputs,
                    imported,
                    order,
                    &on_match,
                )
                .await
            }
        },
    );
    // Untouched installs whose releases didn't arrive (source off, or failing) are still known.
    for (addon, m) in &confirmed {
        if !settled.contains_key(&addon.input.addon)
            && let Some(found) = crate::confirmed::settle(addon, m, installed, None, None)
        {
            settled.insert(found.addon.clone(), found);
        }
    }
    // Confirmed addons whose installed release only matching can tell.
    let unsettled: Vec<AddonInput> = confirmed
        .iter()
        .filter(|(a, _)| !settled.contains_key(&a.input.addon))
        .map(|(a, _)| a.input.clone())
        .collect();
    let second = if unsettled.is_empty() {
        MatchReport {
            matches: vec![],
            failures: vec![],
        }
    } else {
        crate::match_addons_progressively(clients, family, &unsettled, imported, order, &on_match)
            .await
    };

    let mut matched: HashMap<String, AddonMatch> = first
        .matches
        .into_iter()
        .chain(second.matches)
        .chain(settled.into_values())
        .map(|m| (m.addon.clone(), m))
        .collect();
    let mut matches: Vec<AddonMatch> = addons
        .iter()
        .map(|a| {
            matched
                .remove(&a.input.addon)
                .unwrap_or_else(|| no_match(&a.input.addon))
        })
        .collect();
    for (found, addon) in matches.iter_mut().zip(addons) {
        if found.local == LocalState::Unknown
            && let Some(local) = installed_release(
                installed,
                &found.addon,
                &versions,
                addon.matches_installed_record,
            )
        {
            found.local = local;
        }
    }
    let mut reviews = reviews(&matches, mappings, sources);
    // Only addons that were checked: ignored ones keep no update information.
    let prospective: Vec<Mapping> = prospective_mappings(game_folder, &reviews, mappings)
        .into_iter()
        .filter(|m| versions.contains_key(&m.addon))
        .collect();
    // Confirmed projects were asked already.
    let wanted: Vec<Mapping> = prospective
        .iter()
        .filter(|m| {
            !fetched
                .attempted
                .contains(&(m.source, m.project_id.clone()))
        })
        .cloned()
        .collect();
    let mut arrived: HashMap<(Source, String), Vec<Release>> = HashMap::new();
    let mut on_found = |source: Source, project: &str, found: &[Release]| {
        arrived.insert((source, project.to_owned()), found.to_vec());
        for m in prospective
            .iter()
            .filter(|m| m.source == source && m.project_id == project)
        {
            if let Some(review) = reviews.iter_mut().find(|r| r.addon == m.addon) {
                attach_update(review, &matches, &prospective, &versions, &arrived);
                on_progress(CheckProgress {
                    review: review.clone(),
                    pending: false,
                });
            }
        }
    };
    let (more, mut release_failures) =
        crate::updates::fetch_releases(clients, family, &wanted, &mut on_found).await;
    let mut releases = fetched.releases;
    releases.extend(more);
    attach_updates(&mut reviews, &matches, &prospective, &versions, &releases);
    // A preselected project with no stable release for this game version couldn't update the
    // addon: preselect the next source that can deliver it, and ask that one for releases too
    // (#229). Each round rules out a source per addon, so it ends.
    let mut prospective = prospective;
    for _ in 0..order.len() {
        let mut moved: Vec<String> = Vec::new();
        for review in reviews.iter_mut().filter(|r| r.confirmed.is_none()) {
            if let Some(source) = without_release(review) {
                review.no_release.push(source);
                choose(review, sources);
                moved.push(review.addon.clone());
            }
        }
        if moved.is_empty() {
            break;
        }
        let next: Vec<Mapping> = prospective_mappings(game_folder, &reviews, mappings)
            .into_iter()
            .filter(|m| moved.contains(&m.addon) && !prospective.contains(m))
            .collect();
        let wanted: Vec<Mapping> = next
            .iter()
            .filter(|m| !releases.contains_key(&(m.source, m.project_id.clone())))
            .cloned()
            .collect();
        prospective.extend(next);
        let (more, failed) =
            crate::updates::fetch_releases(clients, family, &wanted, &mut |_, _, _| {}).await;
        releases.extend(more);
        add_failures(&mut release_failures, failed);
        for review in reviews.iter_mut().filter(|r| moved.contains(&r.addon)) {
            attach_update(review, &matches, &prospective, &versions, &releases);
            on_progress(CheckProgress {
                review: review.clone(),
                pending: false,
            });
        }
    }
    // Matched after their releases arrived: announced as pending, so once more.
    for review in reviews
        .iter()
        .filter(|r| unsettled.iter().any(|u| u.addon == r.addon))
    {
        on_progress(CheckProgress {
            review: review.clone(),
            pending: false,
        });
    }
    let mut failures = fetched.failures;
    add_failures(&mut failures, first.failures);
    add_failures(&mut failures, second.failures);
    add_failures(&mut failures, release_failures);

    // Release groups compare files: hash the untouched installs an exact match names.
    let named: std::collections::HashSet<String> = matches
        .iter()
        .flat_map(|m| &m.candidates)
        .filter(|c| c.confidence == Confidence::Certain)
        .filter_map(|c| c.release.as_ref())
        .flat_map(|r| r.modules.iter().map(|m| m.folder.to_lowercase()))
        .collect();
    let inputs: Vec<AddonInput> = addons
        .iter()
        .map(|a| {
            let named_here = a
                .input
                .folders
                .iter()
                .any(|f| named.contains(&f.name.to_lowercase()));
            if a.unchanged_since_install && named_here {
                hash_addon(&a.input.addon).unwrap_or_else(|| a.input.clone())
            } else {
                a.input.clone()
            }
        })
        .collect();
    let groups = crate::release_groups(&matches, &inputs);
    CheckRun {
        reviews,
        failures,
        groups,
    }
}

/// The local state Addonium's installed record for `addon` gives, while its TOC still shows the
/// version recorded right after the install: the installed release if the files are as installed
/// (`as_recorded`, see [`crate::unchanged_since_install`]), else modified locally, since the
/// version alone would hide an edit (#215). Sources without fingerprints (WoWInterface, GitHub,
/// Tukui) get an exact answer this way.
fn installed_release(
    installed: &[InstalledRelease],
    addon: &str,
    versions: &HashMap<String, Option<String>>,
    as_recorded: bool,
) -> Option<LocalState> {
    let record = installed.iter().find(|r| r.addon == addon)?;
    let toc_version = versions.get(addon)?;
    if record.toc_version.is_none() || *toc_version != record.toc_version {
        return None;
    }
    Some(if as_recorded {
        LocalState::Release {
            source: record.source,
            project_id: record.project_id.clone(),
            release_id: record.release_id.clone(),
            version: record.version.clone(),
        }
    } else {
        LocalState::ModifiedLocally {
            source: record.source,
            project_id: record.project_id.clone(),
        }
    })
}

impl Clients {
    /// Clients for the enabled sources. A source that needs a key and has none is left out (the
    /// settings turn such sources off; see `addonium_sources::setup::reconcile`). GitHub's and
    /// GitLab's tokens are optional.
    ///
    /// # Errors
    ///
    /// When a client can't be built (its HTTP stack failed to start).
    pub fn for_sources(
        enabled: &[Source],
        curseforge_key: Option<Secret>,
        wago_key: Option<&Secret>,
        github_token: Option<Secret>,
        gitlab_token: Option<Secret>,
    ) -> Result<Self, addonium_sources::SourceError> {
        let on = |s: Source| enabled.contains(&s);
        Ok(Self {
            curseforge: match curseforge_key {
                Some(key) if on(Source::Curseforge) => Some(Curseforge::new(key)?),
                _ => None,
            },
            wago: match wago_key {
                Some(key) if on(Source::Wago) => Some(Wago::new(key)?),
                _ => None,
            },
            wowinterface: if on(Source::Wowinterface) {
                Some(Wowinterface::new()?)
            } else {
                None
            },
            github: if on(Source::Github) {
                Some(Github::new(github_token)?)
            } else {
                None
            },
            tukui: if on(Source::Tukui) && Source::Tukui.available() {
                Some(Tukui::new()?)
            } else {
                None
            },
            gitlab: if on(Source::Gitlab) {
                Some(Gitlab::new(gitlab_token)?)
            } else {
                None
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Candidate;
    use addonium_core::{Channel, DEFAULT_SOURCE_ORDER, MatchedBy};
    use addonium_sources::{Distribution, Project};

    const ORDER: [Source; 6] = DEFAULT_SOURCE_ORDER;
    /// Every source in the default order, all usable.
    const ALL: SourceChoice<'static> = SourceChoice {
        order: &ORDER,
        usable: &ORDER,
    };

    fn candidate(source: Source, id: &str, confidence: Confidence, withheld: bool) -> Candidate {
        Candidate {
            source,
            project: Project {
                source,
                id: id.to_owned(),
                name: format!("Project {id}"),
                summary: String::new(),
                authors: vec![],
                url: Some(format!("https://example.invalid/{id}")),
                source_code_url: None,
                distribution: if withheld {
                    Distribution::Withheld
                } else {
                    Distribution::Allowed
                },
                listing: Default::default(),
            },
            matched_by: MatchedBy::Fingerprint,
            confidence,
            release: None,
        }
    }

    fn found(candidates: Vec<Candidate>) -> AddonMatch {
        AddonMatch {
            addon: "Addon".to_owned(),
            candidates,
            local: LocalState::Unknown,
            source_code_hints: vec![],
            contested: vec![],
        }
    }

    fn mapping(source: Source, confirmed: bool) -> Mapping {
        Mapping {
            game_folder: "_retail_".to_owned(),
            addon: "Addon".to_owned(),
            source,
            project_id: "9".to_owned(),
            channel: Channel::Stable,
            matched_by: MatchedBy::User,
            confirmed,
        }
    }

    #[test]
    fn a_project_without_a_release_here_is_passed_over() {
        use addonium_core::{UpdateCheck, UpdateStatus};
        let m = found(vec![
            candidate(Source::Curseforge, "c", Confidence::High, false),
            candidate(Source::Wago, "w", Confidence::High, false),
        ]);
        let mut r = review(&m, None, ALL);
        assert_eq!(r.preselected, Some(Source::Curseforge));
        assert_eq!(
            without_release(&r),
            None,
            "no releases fetched yet: not ruled out"
        );

        let check = |source, id: &str, latest: bool| UpdateCheck {
            source,
            project_id: id.to_owned(),
            channel: Channel::Stable,
            latest: latest.then(|| addonium_core::LatestRelease {
                version: "1.0".to_owned(),
                released_ms: None,
                channel: Channel::Stable,
                withheld: false,
            }),
            status: UpdateStatus::Unknown,
        };
        r.prepared_updates = vec![check(Source::Curseforge, "c", false)];
        assert_eq!(without_release(&r), Some(Source::Curseforge));
        r.no_release.push(Source::Curseforge);
        choose(&mut r, ALL);
        assert_eq!(
            r.preselected,
            Some(Source::Wago),
            "the next source with the addon"
        );
        assert!(r.withheld_above.is_empty());

        r.prepared_updates.push(check(Source::Wago, "w", true));
        assert_eq!(without_release(&r), None, "Wago has a release");

        r.no_release.push(Source::Wago);
        choose(&mut r, ALL);
        assert_eq!(
            r.preselected, None,
            "no source can update it: left out of Confirm all"
        );
        assert!(!r.confirmable_in_bulk());

        // Reloading keeps the choice.
        let again = current_reviews(Some(std::slice::from_ref(&r)), &[], ALL);
        assert_eq!(again[0].no_release, vec![Source::Curseforge, Source::Wago]);
        assert_eq!(again[0].preselected, None);
    }

    #[test]
    fn an_exact_match_keeps_its_release_for_rolling_back() {
        let mut m = found(vec![candidate(
            Source::Curseforge,
            "9",
            Confidence::Certain,
            false,
        )]);
        m.local = LocalState::Release {
            source: Source::Curseforge,
            project_id: "9".to_owned(),
            release_id: "101".to_owned(),
            version: "1.0".to_owned(),
        };
        let mut r = review(&m, None, ALL);
        assert_eq!(
            r.exact_release,
            Some(ExactRelease {
                source: Source::Curseforge,
                project_id: "9".to_owned(),
                release_id: "101".to_owned(),
                version: "1.0".to_owned(),
            })
        );
        r.mark_updated((Source::Curseforge, "9"), Channel::Stable, "1.1", "Addon");
        assert_eq!(
            r.exact_release, None,
            "the record takes over after updating"
        );

        m.local = LocalState::ModifiedLocally {
            source: Source::Curseforge,
            project_id: "9".to_owned(),
        };
        assert_eq!(review(&m, None, ALL).exact_release, None);
        m.local = LocalState::Unknown;
        assert_eq!(review(&m, None, ALL).exact_release, None, "a likely match");
    }

    #[test]
    fn preselects_by_order_among_sure_matches() {
        // Wago is sure but ordered below CurseForge, which is also sure: CurseForge wins.
        let r = review(
            &found(vec![
                candidate(Source::Wago, "w", Confidence::Certain, false),
                candidate(Source::Curseforge, "c", Confidence::High, false),
                candidate(Source::Wowinterface, "i", Confidence::Medium, false),
            ]),
            None,
            ALL,
        );
        let sources: Vec<Source> = r.proposals.iter().map(|p| p.source).collect();
        assert_eq!(
            sources,
            vec![Source::Curseforge, Source::Wago, Source::Wowinterface],
            "proposals follow the source order"
        );
        assert_eq!(r.preselected, Some(Source::Curseforge));
        assert!(r.withheld_above.is_empty());
        assert!(r.confirmable_in_bulk());
    }

    #[test]
    fn a_sure_match_beats_a_higher_ordered_medium_one() {
        let r = review(
            &found(vec![
                candidate(Source::Wowinterface, "i", Confidence::High, false),
                candidate(Source::Curseforge, "c", Confidence::Medium, false),
            ]),
            None,
            ALL,
        );
        assert_eq!(r.preselected, Some(Source::Wowinterface));
    }

    #[test]
    fn availability_comes_before_order() {
        let r = review(
            &found(vec![
                candidate(Source::Curseforge, "c", Confidence::Certain, true),
                candidate(Source::Wowinterface, "i", Confidence::High, false),
            ]),
            None,
            ALL,
        );
        assert_eq!(r.preselected, Some(Source::Wowinterface));
        assert_eq!(r.withheld_above, vec![Source::Curseforge]);
        assert!(r.proposals[0].withheld);
    }

    #[test]
    fn nothing_is_preselected_when_every_source_withholds() {
        let r = review(
            &found(vec![candidate(
                Source::Curseforge,
                "c",
                Confidence::Certain,
                true,
            )]),
            None,
            ALL,
        );
        assert_eq!(r.preselected, None);
        assert_eq!(r.withheld_above, vec![Source::Curseforge]);
        assert!(!r.confirmable_in_bulk());
    }

    #[test]
    fn medium_matches_are_preselected_but_not_confirmed_in_bulk() {
        let r = review(
            &found(vec![candidate(
                Source::Wago,
                "w",
                Confidence::Medium,
                false,
            )]),
            None,
            ALL,
        );
        assert_eq!(r.preselected, Some(Source::Wago));
        assert!(!r.confirmable_in_bulk());
    }

    #[test]
    fn low_candidates_are_not_proposed() {
        let r = review(
            &found(vec![candidate(
                Source::Curseforge,
                "c",
                Confidence::Low,
                false,
            )]),
            None,
            ALL,
        );
        assert!(r.proposals.is_empty());
        assert_eq!(r.preselected, None);
    }

    #[test]
    fn only_confirmed_mappings_count() {
        let m = found(vec![candidate(
            Source::Curseforge,
            "c",
            Confidence::High,
            false,
        )]);
        assert_eq!(
            review(&m, Some(&mapping(Source::Wago, false)), ALL).confirmed,
            None
        );
        let done = review(&m, Some(&mapping(Source::Wago, true)), ALL);
        assert_eq!(
            done.confirmed,
            Some(ConfirmedSource {
                source: Source::Wago,
                project_id: "9".to_owned(),
                channel: Channel::Stable,
            })
        );
    }

    #[test]
    fn current_reviews_refresh_confirmations_and_add_stored_ones() {
        let checked = reviews(
            &[found(vec![candidate(
                Source::Curseforge,
                "c",
                Confidence::High,
                false,
            )])],
            &[],
            ALL,
        );
        assert_eq!(checked[0].confirmed, None);

        let mut other = mapping(Source::Wowinterface, true);
        other.addon = "Other".to_owned();
        let stored = vec![mapping(Source::Wago, true), other];
        let now = current_reviews(Some(&checked), &stored, ALL);
        assert_eq!(now.len(), 2);
        assert_eq!(
            now[0].confirmed.as_ref().map(|c| c.source),
            Some(Source::Wago)
        );
        assert_eq!(
            now[0].proposals, checked[0].proposals,
            "kept from the check"
        );
        assert_eq!(now[1].addon, "Other");
        assert!(now[1].proposals.is_empty());

        // Not checked this session: confirmed mappings only.
        let unchecked = current_reviews(None, &stored, ALL);
        assert_eq!(unchecked.len(), 2);
        assert!(unchecked.iter().all(|r| r.confirmed.is_some()));
    }

    /// Two GitHub projects named as strongly by different managers (#218), and a sure
    /// WoWInterface match.
    fn contested_github(wowi: Confidence) -> AddonMatch {
        let mut m = found(vec![
            candidate(Source::Wowinterface, "i", wowi, false),
            candidate(Source::Github, "fork/addon", Confidence::Medium, false),
            candidate(Source::Github, "old/addon", Confidence::Medium, false),
        ]);
        m.contested = vec![
            (Source::Github, "fork/addon".to_owned()),
            (Source::Github, "old/addon".to_owned()),
        ];
        m
    }

    #[test]
    fn contested_projects_are_all_proposed_and_never_picked_for_the_user() {
        let order = [Source::Github, Source::Wowinterface];
        let sources = SourceChoice {
            order: &order,
            usable: &order,
        };
        let r = review(&contested_github(Confidence::Medium), None, sources);
        let proposed: Vec<(Source, &str)> = r
            .proposals
            .iter()
            .map(|p| (p.source, p.project_id.as_str()))
            .collect();
        assert_eq!(
            proposed,
            vec![
                (Source::Github, "fork/addon"),
                (Source::Github, "old/addon"),
                (Source::Wowinterface, "i"),
            ]
        );
        assert_eq!(r.contested, vec![Source::Github]);
        assert_eq!(
            r.preselected,
            Some(Source::Wowinterface),
            "not GitHub, though it's ordered first"
        );
        assert!(!r.confirmable_in_bulk());

        // A sure match elsewhere is preselected, but the addon still waits for the user.
        let r = review(&contested_github(Confidence::High), None, sources);
        assert_eq!(r.preselected, Some(Source::Wowinterface));
        assert!(!r.confirmable_in_bulk(), "the managers disagree");

        // Nothing else: nothing preselected.
        let mut m = contested_github(Confidence::Medium);
        m.candidates.remove(0);
        let r = review(&m, None, sources);
        assert_eq!(r.proposals.len(), 2);
        assert_eq!(r.preselected, None);
        assert_eq!(r.preselected_proposal(), None);
        assert!(!r.confirmable_in_bulk());
        let prospective = prospective_mappings("_retail_", std::slice::from_ref(&r), &[]);
        assert!(prospective.is_empty(), "no update check for a guess");
    }

    #[test]
    fn sources_that_cant_deliver_are_listed_but_not_preselected() {
        // An imported Wago project while Wago is off (#219).
        let m = found(vec![
            candidate(Source::Wago, "w", Confidence::Certain, false),
            candidate(Source::Wowinterface, "i", Confidence::High, false),
        ]);
        let usable = [Source::Curseforge, Source::Wowinterface];
        let r = review(
            &m,
            None,
            SourceChoice {
                order: &ORDER,
                usable: &usable,
            },
        );
        assert_eq!(r.proposals.len(), 2, "Wago's is still listed");
        assert_eq!(r.proposals[0].source, Source::Wago);
        assert!(!r.proposals[0].source_usable);
        assert!(r.proposals[1].source_usable);
        assert_eq!(r.preselected, Some(Source::Wowinterface));
        assert!(r.withheld_above.is_empty(), "Wago doesn't withhold it");
        assert!(r.confirmable_in_bulk());

        // No usable source at all: nothing preselected or confirmed in bulk.
        let r = review(
            &m,
            None,
            SourceChoice {
                order: &ORDER,
                usable: &[],
            },
        );
        assert_eq!(r.preselected, None);
        assert!(!r.confirmable_in_bulk());

        // A usable Medium match doesn't lose to an unusable sure one.
        let m = found(vec![
            candidate(Source::Wago, "w", Confidence::Certain, false),
            candidate(Source::Wowinterface, "i", Confidence::Medium, false),
        ]);
        let r = review(
            &m,
            None,
            SourceChoice {
                order: &ORDER,
                usable: &usable,
            },
        );
        assert_eq!(r.preselected, Some(Source::Wowinterface));
        assert!(!r.confirmable_in_bulk());
    }

    /// Turning a source off or on after a check changes the preselection without checking
    /// again; confirmed mappings stay as they are.
    #[test]
    fn current_reviews_follow_the_source_settings_now() {
        let m = found(vec![
            candidate(Source::Wago, "w", Confidence::Certain, false),
            candidate(Source::Wowinterface, "i", Confidence::High, false),
        ]);
        let checked = reviews(std::slice::from_ref(&m), &[], ALL);
        assert_eq!(checked[0].preselected, Some(Source::Wago));

        let no_wago = [Source::Curseforge, Source::Wowinterface];
        let off = SourceChoice {
            order: &ORDER,
            usable: &no_wago,
        };
        let now = current_reviews(Some(&checked), &[], off);
        assert_eq!(now[0].preselected, Some(Source::Wowinterface));
        assert!(!now[0].proposals[0].source_usable);

        let back = current_reviews(Some(&now), &[], ALL);
        assert_eq!(back[0].preselected, Some(Source::Wago));
        assert!(back[0].proposals.iter().all(|p| p.source_usable));

        let mut wago = mapping(Source::Wago, true);
        wago.project_id = "w".to_owned();
        let confirmed = current_reviews(Some(&checked), &[wago], off);
        assert_eq!(
            confirmed[0].confirmed.as_ref().map(|c| c.source),
            Some(Source::Wago),
            "kept although Wago is off now"
        );
        assert!(!confirmed[0].confirmable_in_bulk());
    }

    #[test]
    fn usable_sources_are_the_ones_with_clients() {
        let clients = Clients::for_sources(
            &[Source::Wago, Source::Wowinterface, Source::Github],
            None,
            None,
            None,
            None,
        )
        .expect("clients");
        assert_eq!(
            usable_sources(&clients, &ORDER),
            vec![Source::Wowinterface, Source::Github],
            "Wago is on but has no key"
        );
    }

    fn release_list(project: &str) -> Vec<Release> {
        vec![Release {
            project_id: project.to_owned(),
            id: "10".to_owned(),
            version: "1.2.3".to_owned(),
            file_name: "a.zip".to_owned(),
            channel: Channel::Stable,
            released_ms: Some(1.0),
            download_url: Some("https://example.invalid/a.zip".to_owned()),
            game_versions: vec![],
            modules: vec![],
            size: None,
            hash: None,
        }]
    }

    fn versions() -> HashMap<String, Option<String>> {
        HashMap::from([("Addon".to_owned(), Some("1.2.2".to_owned()))])
    }

    #[test]
    fn update_checks_follow_the_confirmed_source() {
        use addonium_core::{UpdateCheck, UpdateStatus};
        let m = found(vec![candidate(
            Source::Curseforge,
            "c",
            Confidence::High,
            false,
        )]);
        let mut cf = mapping(Source::Curseforge, true);
        cf.project_id = "c".to_owned();
        let mut checked = reviews(std::slice::from_ref(&m), std::slice::from_ref(&cf), ALL);

        let prospective = prospective_mappings("_retail_", &checked, std::slice::from_ref(&cf));
        let releases = HashMap::from([((Source::Curseforge, "c".to_owned()), release_list("c"))]);
        attach_updates(&mut checked, &[m], &prospective, &versions(), &releases);
        assert_eq!(
            checked[0].update.as_ref().map(|u| u.status),
            Some(UpdateStatus::UpdateAvailable)
        );

        // Still confirmed at the same project: kept.
        let same = current_reviews(Some(&checked), std::slice::from_ref(&cf), ALL);
        assert!(same[0].update.is_some());
        // Another source confirmed since: dropped until the next check.
        let wago = mapping(Source::Wago, true);
        let other = current_reviews(Some(&checked), &[wago], ALL);
        assert_eq!(other[0].update, None::<UpdateCheck>);
    }

    /// Changing the channel shows that channel's latest release at once, without checking again
    /// (#25).
    #[test]
    fn changing_the_channel_shows_its_update_at_once() {
        use addonium_core::UpdateStatus;
        let m = found(vec![candidate(
            Source::Curseforge,
            "c",
            Confidence::High,
            false,
        )]);
        let mut cf = mapping(Source::Curseforge, true);
        cf.project_id = "c".to_owned();
        let mut checked = reviews(std::slice::from_ref(&m), std::slice::from_ref(&cf), ALL);
        let prospective = prospective_mappings("_retail_", &checked, std::slice::from_ref(&cf));
        let mut list = release_list("c");
        list[0].version = "1.2.2".to_owned();
        list.push(Release {
            id: "11".to_owned(),
            version: "1.3.0-beta".to_owned(),
            channel: Channel::Beta,
            released_ms: Some(2.0),
            ..list[0].clone()
        });
        let releases = HashMap::from([((Source::Curseforge, "c".to_owned()), list)]);
        attach_updates(&mut checked, &[m], &prospective, &versions(), &releases);
        let shown = |mapping: &Mapping| {
            current_reviews(Some(&checked), std::slice::from_ref(mapping), ALL)[0]
                .update
                .clone()
                .map(|u| (u.channel, u.status, u.latest.map(|l| l.version)))
        };
        assert_eq!(
            shown(&cf),
            Some((
                Channel::Stable,
                UpdateStatus::UpToDate,
                Some("1.2.2".to_owned())
            ))
        );
        cf.channel = Channel::Beta;
        assert_eq!(
            shown(&cf),
            Some((
                Channel::Beta,
                UpdateStatus::UpdateAvailable,
                Some("1.3.0-beta".to_owned())
            ))
        );
    }

    /// After an update, reloading the reviews (as the pane does) shows it up to date, not the
    /// update from before (#25).
    #[test]
    fn an_update_shows_up_to_date_after_reloading() {
        use addonium_core::UpdateStatus;
        let m = found(vec![candidate(
            Source::Curseforge,
            "c",
            Confidence::High,
            false,
        )]);
        let mut cf = mapping(Source::Curseforge, true);
        cf.project_id = "c".to_owned();
        let mut checked = reviews(std::slice::from_ref(&m), std::slice::from_ref(&cf), ALL);
        let prospective = prospective_mappings("_retail_", &checked, std::slice::from_ref(&cf));
        let releases = HashMap::from([((Source::Curseforge, "c".to_owned()), release_list("c"))]);
        attach_updates(&mut checked, &[m], &prospective, &versions(), &releases);
        let status = |list: &[AddonReview]| list[0].update.as_ref().map(|u| u.status);
        assert_eq!(
            status(&current_reviews(
                Some(&checked),
                std::slice::from_ref(&cf),
                ALL
            )),
            Some(UpdateStatus::UpdateAvailable)
        );

        checked[0].mark_updated((Source::Curseforge, "c"), Channel::Stable, "2.0", "Addon");
        let after = current_reviews(Some(&checked), std::slice::from_ref(&cf), ALL);
        assert_eq!(status(&after), Some(UpdateStatus::UpToDate));
        assert_eq!(
            after[0].local,
            LocalStatus::Release {
                source: Source::Curseforge,
                version: "2.0".to_owned()
            }
        );
    }

    #[test]
    fn confirming_the_preselected_source_shows_its_update_at_once() {
        use addonium_core::UpdateStatus;
        let m = found(vec![candidate(
            Source::Curseforge,
            "c",
            Confidence::High,
            false,
        )]);
        let mut checked = reviews(std::slice::from_ref(&m), &[], ALL);
        let prospective = prospective_mappings("_retail_", &checked, &[]);
        assert_eq!(prospective.len(), 1, "the preselected source is prepared");
        let releases = HashMap::from([((Source::Curseforge, "c".to_owned()), release_list("c"))]);
        attach_updates(&mut checked, &[m], &prospective, &versions(), &releases);
        assert_eq!(checked[0].update, None, "nothing shown before confirming");

        let mut cf = mapping(Source::Curseforge, true);
        cf.project_id = "c".to_owned();
        let after = current_reviews(Some(&checked), &[cf], ALL);
        assert_eq!(
            after[0].update.as_ref().map(|u| u.status),
            Some(UpdateStatus::UpdateAvailable)
        );
    }

    #[test]
    fn clients_only_for_enabled_sources_with_keys() {
        let key = || Some(Secret::new("k".to_owned()));
        let all =
            Clients::for_sources(&ORDER, key(), key().as_ref(), key(), key()).expect("clients");
        assert!(all.curseforge.is_some() && all.wago.is_some() && all.wowinterface.is_some());
        assert!(all.github.is_some() && all.gitlab.is_some());

        let no_keys = Clients::for_sources(&ORDER, None, None, None, None).expect("clients");
        assert!(no_keys.curseforge.is_none() && no_keys.wago.is_none());
        assert!(
            no_keys.wowinterface.is_some() && no_keys.github.is_some() && no_keys.gitlab.is_some(),
            "none of these needs a key"
        );

        let wowi_off =
            Clients::for_sources(&[Source::Curseforge], key(), None, None, None).expect("clients");
        assert!(wowi_off.curseforge.is_some() && wowi_off.wowinterface.is_none());
        assert!(wowi_off.github.is_none() && wowi_off.gitlab.is_none());
    }
}
