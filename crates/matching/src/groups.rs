//! Addons that ship in one download (#159).
//!
//! The scan groups folders from their TOCs alone, conservatively. It never joins a folder to an
//! addon that declares project IDs on name grounds only. So Questie's `QuestieDB` and
//! `QuestieTrace` show as addons of their own, and each matches the same Questie release.
//! An exact match tells the truth: the release's module list names every folder it ships.

use std::collections::BTreeSet;

use addonium_core::{Confidence, Source, SourceIdList};

use crate::{AddonInput, AddonMatch};

/// Addons (by main folder) that one release ships together: `members` belong under `root`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseGroup {
    pub root: String,
    pub members: Vec<String>,
}

fn declared(ids: &SourceIdList, source: Source) -> Option<&str> {
    match source {
        Source::Curseforge => ids.curseforge.as_deref(),
        Source::Wago => ids.wago.as_deref(),
        Source::Wowinterface => ids.wowinterface.as_deref(),
        Source::Tukui => ids.tukui.as_deref(),
        Source::Github => None,
    }
}

/// Groups that exact matches reveal. Only [`Confidence::Certain`] candidates count: every
/// fingerprinted folder of the matched addon is in the release, so its module list is the real
/// file list. Another addon joins when all its folders are in that list and it declares no
/// other project for the source.
///
/// The root is the addon that declares the matched project in its TOC. Otherwise it's the one
/// whose name starts every other member's name, then the shortest name.
#[must_use]
pub fn release_groups(matches: &[AddonMatch], addons: &[AddonInput]) -> Vec<ReleaseGroup> {
    let find = |id: &str| addons.iter().find(|a| a.addon == id);
    // Sets of addons that ship together, and the addons claiming each set's project.
    let mut sets: Vec<(BTreeSet<String>, BTreeSet<String>)> = Vec::new();
    for found in matches {
        let Some(own) = find(&found.addon) else {
            continue;
        };
        for c in found
            .candidates
            .iter()
            .filter(|c| c.confidence == Confidence::Certain)
        {
            let Some(release) = &c.release else { continue };
            let ships = |name: &str| {
                release
                    .modules
                    .iter()
                    .any(|m| m.folder.eq_ignore_ascii_case(name))
            };
            if !own.folders.iter().all(|f| ships(&f.name)) {
                continue;
            }
            let mut set = BTreeSet::from([own.addon.clone()]);
            for other in addons.iter().filter(|a| a.addon != own.addon) {
                let fits =
                    !other.folders.is_empty() && other.folders.iter().all(|f| ships(&f.name));
                let conflicts = declared(&other.ids, c.source).is_some_and(|id| id != c.project.id);
                if fits && !conflicts {
                    set.insert(other.addon.clone());
                }
            }
            if set.len() < 2 {
                continue;
            }
            let claim: BTreeSet<String> = set
                .iter()
                .filter(|a| find(a).and_then(|a| declared(&a.ids, c.source)) == Some(&c.project.id))
                .cloned()
                .collect();
            // Join with every set it overlaps.
            let mut merged = (set, claim);
            sets.retain(|(s, cl)| {
                if s.is_disjoint(&merged.0) {
                    true
                } else {
                    merged.0.extend(s.iter().cloned());
                    merged.1.extend(cl.iter().cloned());
                    false
                }
            });
            sets.push(merged);
        }
    }
    sets.into_iter()
        .map(|(set, claim)| {
            let root = pick_root(&set, &claim);
            ReleaseGroup {
                members: set.into_iter().filter(|a| *a != root).collect(),
                root,
            }
        })
        .collect()
}

fn pick_root(set: &BTreeSet<String>, claim: &BTreeSet<String>) -> String {
    if claim.len() == 1
        && let Some(only) = claim.first()
    {
        return only.clone();
    }
    let pool: Vec<&String> = if claim.is_empty() {
        set.iter().collect()
    } else {
        claim.iter().collect()
    };
    let lower = |s: &str| s.to_ascii_lowercase();
    pool.iter()
        .find(|a| set.iter().all(|b| lower(b).starts_with(&lower(a))))
        .or_else(|| pool.iter().min_by_key(|a| (a.len(), a.as_str())))
        .map(|a| (*a).clone())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Candidate, FolderInput, LocalState};
    use addonium_core::{Channel, MatchedBy};
    use addonium_sources::{Distribution, Module, Project, Release};

    fn input(id: &str, folders: &[&str], ids: SourceIdList) -> AddonInput {
        AddonInput {
            addon: id.to_owned(),
            title: id.to_owned(),
            folders: folders
                .iter()
                .map(|f| FolderInput {
                    name: (*f).to_owned(),
                    fingerprint: Some(1),
                    wago_hash: None,
                })
                .collect(),
            ids,
        }
    }

    fn cf(id: &str) -> SourceIdList {
        SourceIdList {
            curseforge: Some(id.to_owned()),
            ..SourceIdList::default()
        }
    }

    fn matched(
        addon: &str,
        source: Source,
        project: &str,
        confidence: Confidence,
        modules: &[&str],
    ) -> AddonMatch {
        AddonMatch {
            addon: addon.to_owned(),
            candidates: vec![Candidate {
                source,
                project: Project {
                    source,
                    id: project.to_owned(),
                    name: "Questie".to_owned(),
                    summary: String::new(),
                    authors: vec![],
                    url: None,
                    source_code_url: None,
                    distribution: Distribution::Allowed,
                },
                matched_by: MatchedBy::Fingerprint,
                confidence,
                release: Some(Release {
                    project_id: project.to_owned(),
                    id: "r".to_owned(),
                    version: "12.18.0".to_owned(),
                    file_name: "Questie.zip".to_owned(),
                    channel: Channel::Stable,
                    released_ms: None,
                    download_url: None,
                    game_versions: vec![],
                    modules: modules
                        .iter()
                        .map(|m| Module {
                            folder: (*m).to_owned(),
                            fingerprint: Some(1),
                        })
                        .collect(),
                    size: None,
                    hash: None,
                }),
            }],
            local: LocalState::Unknown,
            source_code_hints: vec![],
        }
    }

    const QUESTIE: &[&str] = &["Questie", "QuestieDB", "QuestieTrace"];

    /// The real case: each folder matched separately, on two sources.
    #[test]
    fn questie_is_one_addon_rooted_at_the_folder_declaring_the_project() {
        let addons = [
            input("Questie", &["Questie"], cf("334372")),
            input("QuestieDB", &["QuestieDB"], SourceIdList::default()),
            input("QuestieTrace", &["QuestieTrace"], SourceIdList::default()),
            input("Auctionator", &["Auctionator"], SourceIdList::default()),
        ];
        let matches = [
            matched(
                "Questie",
                Source::Curseforge,
                "334372",
                Confidence::Certain,
                QUESTIE,
            ),
            matched(
                "QuestieDB",
                Source::Wago,
                "qv634BKb",
                Confidence::Certain,
                QUESTIE,
            ),
            matched(
                "QuestieTrace",
                Source::Curseforge,
                "334372",
                Confidence::Certain,
                QUESTIE,
            ),
            matched(
                "Auctionator",
                Source::Wago,
                "a",
                Confidence::Certain,
                &["Auctionator"],
            ),
        ];
        assert_eq!(
            release_groups(&matches, &addons),
            vec![ReleaseGroup {
                root: "Questie".to_owned(),
                members: vec!["QuestieDB".to_owned(), "QuestieTrace".to_owned()],
            }]
        );
    }

    #[test]
    fn only_exact_matches_and_whole_addons_count() {
        let addons = [
            input("Questie", &["Questie"], cf("334372")),
            input(
                "QuestieDB",
                &["QuestieDB", "QuestieDB_Extra"],
                SourceIdList::default(),
            ),
            input("QuestieTrace", &["QuestieTrace"], cf("999")),
        ];
        // A likely match proves nothing about the files.
        let high = [matched(
            "Questie",
            Source::Curseforge,
            "334372",
            Confidence::High,
            QUESTIE,
        )];
        assert!(release_groups(&high, &addons).is_empty());
        // QuestieDB has a folder the release lacks; QuestieTrace declares another project.
        let exact = [matched(
            "Questie",
            Source::Curseforge,
            "334372",
            Confidence::Certain,
            QUESTIE,
        )];
        assert!(release_groups(&exact, &addons).is_empty());
    }

    #[test]
    fn without_a_declared_project_the_common_prefix_is_the_root() {
        let addons = [
            input("PackData", &["PackData"], SourceIdList::default()),
            input("Pack", &["Pack"], SourceIdList::default()),
        ];
        let modules = &["Pack", "PackData"];
        let matches = [matched(
            "PackData",
            Source::Wago,
            "p",
            Confidence::Certain,
            modules,
        )];
        assert_eq!(
            release_groups(&matches, &addons),
            vec![ReleaseGroup {
                root: "Pack".to_owned(),
                members: vec!["PackData".to_owned()],
            }]
        );
    }
}
