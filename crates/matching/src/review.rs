//! Turning a matching run into what the user confirms (spec §5.6–5.9, #20).
//!
//! [`review`] builds one addon's [`AddonReview`] from its [`AddonMatch`] and its confirmed
//! mapping: proposals in the user's source order, and the source to preselect. **Availability
//! comes before order** (spec §4): a source that withholds the addon is never preselected, and
//! the sources passed over for that reason are listed so the UI can say why.

use addonium_core::{
    AddonReview, Confidence, ConfirmedSource, LocalStatus, Mapping, Proposal, Source,
};
use addonium_sources::Secret;
use addonium_sources::curseforge::Curseforge;
use addonium_sources::wago::Wago;
use addonium_sources::wowinterface::Wowinterface;

use crate::{AddonMatch, Clients, LocalState};

fn rank(order: &[Source], source: Source) -> usize {
    order
        .iter()
        .position(|o| *o == source)
        .unwrap_or(usize::MAX)
}

/// The source to preselect, and the withheld sources ordered above it.
///
/// Among the sources that can deliver the addon, the highest-ordered one with a High or Certain
/// match wins. Only when none is that sure does a Medium match get preselected, again by order
/// (the UI asks the user to look at those one by one).
fn preselect(proposals: &[Proposal]) -> (Option<Source>, Vec<Source>) {
    let deliverable = |p: &&Proposal| !p.withheld;
    let tier = if proposals
        .iter()
        .filter(deliverable)
        .any(|p| p.confidence >= Confidence::High)
    {
        Confidence::High
    } else {
        Confidence::Medium
    };
    let chosen = proposals
        .iter()
        .position(|p| !p.withheld && p.confidence >= tier);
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

fn confirmed_source(mapping: Option<&Mapping>) -> Option<ConfirmedSource> {
    mapping.filter(|m| m.confirmed).map(|m| ConfirmedSource {
        source: m.source,
        project_id: m.project_id.clone(),
    })
}

/// One addon's review: its matching outcome and its confirmed mapping, if any. `order` is the
/// user's source order.
#[must_use]
pub fn review(found: &AddonMatch, mapping: Option<&Mapping>, order: &[Source]) -> AddonReview {
    let mut proposals: Vec<Proposal> = found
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
        })
        .collect();
    proposals.sort_by_key(|p| rank(order, p.source));
    let (preselected, withheld_above) = preselect(&proposals);
    AddonReview {
        addon: found.addon.clone(),
        proposals,
        preselected,
        withheld_above,
        local: local_status(&found.local),
        confirmed: confirmed_source(mapping),
        source_code_hints: found.source_code_hints.clone(),
    }
}

/// Reviews for every matched addon, with the game version's stored mappings.
#[must_use]
pub fn reviews(matches: &[AddonMatch], mappings: &[Mapping], order: &[Source]) -> Vec<AddonReview> {
    matches
        .iter()
        .map(|m| {
            let mapping = mappings.iter().find(|s| s.addon == m.addon && s.confirmed);
            review(m, mapping, order)
        })
        .collect()
}

/// What the UI shows for a game version without checking again: the reviews from this session's
/// last check (if any) with their confirmations brought up to date, plus a review for every other
/// confirmed mapping (its source known, its project name not, until the next check).
#[must_use]
pub fn current_reviews(checked: Option<&[AddonReview]>, mappings: &[Mapping]) -> Vec<AddonReview> {
    let confirmed =
        |addon: &str| confirmed_source(mappings.iter().find(|m| m.addon == addon && m.confirmed));
    let mut out: Vec<AddonReview> = checked
        .unwrap_or_default()
        .iter()
        .map(|r| AddonReview {
            confirmed: confirmed(&r.addon),
            ..r.clone()
        })
        .collect();
    for mapping in mappings.iter().filter(|m| m.confirmed) {
        if !out.iter().any(|r| r.addon == mapping.addon) {
            out.push(AddonReview {
                addon: mapping.addon.clone(),
                proposals: vec![],
                preselected: None,
                withheld_above: vec![],
                local: LocalStatus::Unknown,
                confirmed: confirmed_source(Some(mapping)),
                source_code_hints: vec![],
            });
        }
    }
    out
}

impl Clients {
    /// Clients for the enabled sources. A source that needs a key and has none is left out (the
    /// settings turn such sources off; see `addonium_sources::setup::reconcile`). GitHub has no
    /// client yet (#92).
    ///
    /// # Errors
    ///
    /// When a client can't be built (its HTTP stack failed to start).
    pub fn for_sources(
        enabled: &[Source],
        curseforge_key: Option<Secret>,
        wago_key: Option<&Secret>,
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
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Candidate;
    use addonium_core::{Channel, DEFAULT_SOURCE_ORDER, MatchedBy};
    use addonium_sources::{Distribution, Project};

    const ORDER: [Source; 4] = DEFAULT_SOURCE_ORDER;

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
    fn preselects_by_order_among_sure_matches() {
        // Wago is sure but ordered below CurseForge, which is also sure: CurseForge wins.
        let r = review(
            &found(vec![
                candidate(Source::Wago, "w", Confidence::Certain, false),
                candidate(Source::Curseforge, "c", Confidence::High, false),
                candidate(Source::Wowinterface, "i", Confidence::Medium, false),
            ]),
            None,
            &ORDER,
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
            &ORDER,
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
            &ORDER,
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
            &ORDER,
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
            &ORDER,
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
            &ORDER,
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
            review(&m, Some(&mapping(Source::Wago, false)), &ORDER).confirmed,
            None
        );
        let done = review(&m, Some(&mapping(Source::Wago, true)), &ORDER);
        assert_eq!(
            done.confirmed,
            Some(ConfirmedSource {
                source: Source::Wago,
                project_id: "9".to_owned()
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
            &ORDER,
        );
        assert_eq!(checked[0].confirmed, None);

        let mut other = mapping(Source::Wowinterface, true);
        other.addon = "Other".to_owned();
        let stored = vec![mapping(Source::Wago, true), other];
        let now = current_reviews(Some(&checked), &stored);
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
        let unchecked = current_reviews(None, &stored);
        assert_eq!(unchecked.len(), 2);
        assert!(unchecked.iter().all(|r| r.confirmed.is_some()));
    }

    #[test]
    fn clients_only_for_enabled_sources_with_keys() {
        let key = || Some(Secret::new("k".to_owned()));
        let all = Clients::for_sources(&ORDER, key(), key().as_ref()).expect("clients");
        assert!(all.curseforge.is_some() && all.wago.is_some() && all.wowinterface.is_some());

        let no_keys = Clients::for_sources(&ORDER, None, None).expect("clients");
        assert!(no_keys.curseforge.is_none() && no_keys.wago.is_none());
        assert!(no_keys.wowinterface.is_some());

        let wowi_off = Clients::for_sources(&[Source::Curseforge], key(), None).expect("clients");
        assert!(wowi_off.curseforge.is_some() && wowi_off.wowinterface.is_none());
    }
}
