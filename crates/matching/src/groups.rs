//! Addons that ship in one download (#159).
//!
//! The scan groups folders from their TOCs alone, conservatively. It never joins a folder to an
//! addon that declares project IDs on name grounds only. So Questie's `QuestieDB` and
//! `QuestieTrace` show as addons of their own, and each matches the same Questie release.
//! An exact match tells the truth: the release's module list names every folder it ships.

use std::collections::BTreeSet;

use addonium_core::{Confidence, Source, SourceIdList};

use crate::{AddonInput, AddonMatch, FolderInput};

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
        Source::Github | Source::Gitlab => None,
    }
}

/// Groups that exact matches reveal. Only [`Confidence::Certain`] candidates count, and a folder
/// counts as shipped only when the release lists it **with the same fingerprint or Wago hash**
/// as the installed folder: its files are exactly that module. A release's folder names alone are never
/// trusted, so a source listing someone else's folder can't pull it in. Grouping lets the root's
/// updates replace the members' folders. Another addon joins when all its folders are shipped
/// that way and it declares no other project for the source. Sources whose modules carry
/// neither (WoWInterface, GitHub) group nothing.
///
/// The root is the addon that declares the matched project in its TOC. Otherwise it's the one
/// whose name starts every other member's name, then the shortest name. Groups with the same
/// root merge. An addon that groups with different roots is left alone, and so is a group whose
/// root another group claims.
#[must_use]
pub fn release_groups(matches: &[AddonMatch], addons: &[AddonInput]) -> Vec<ReleaseGroup> {
    use std::collections::BTreeMap;

    let find = |id: &str| addons.iter().find(|a| a.addon == id);
    // Root → members, and every root each addon was given.
    let mut by_root: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut roots_of: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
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
            // The same files: CurseForge fingerprint or Wago hash, as the source lists them.
            let shipped = |f: &FolderInput| {
                release.modules.iter().any(|m| {
                    m.folder.eq_ignore_ascii_case(&f.name)
                        && ((m.fingerprint.is_some() && m.fingerprint == f.fingerprint)
                            || m.wago_hash.as_deref().is_some_and(|h| {
                                f.wago_hash
                                    .as_deref()
                                    .is_some_and(|w| w.eq_ignore_ascii_case(h))
                            }))
                })
            };
            let whole = |a: &AddonInput| !a.folders.is_empty() && a.folders.iter().all(shipped);
            if !whole(own) {
                continue;
            }
            let mut set = BTreeSet::from([own.addon.clone()]);
            for other in addons.iter().filter(|a| a.addon != own.addon) {
                let conflicts = declared(&other.ids, c.source).is_some_and(|id| id != c.project.id);
                if whole(other) && !conflicts {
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
            let root = pick_root(&set, &claim);
            for addon in &set {
                roots_of
                    .entry(addon.clone())
                    .or_default()
                    .insert(root.clone());
            }
            by_root.entry(root).or_default().extend(set);
        }
    }
    let ambiguous = |addon: &str| roots_of.get(addon).is_some_and(|r| r.len() > 1);
    by_root
        .into_iter()
        .filter(|(root, _)| !ambiguous(root))
        .filter_map(|(root, set)| {
            let members: Vec<String> = set
                .into_iter()
                .filter(|a| *a != root && !ambiguous(a))
                .collect();
            (!members.is_empty()).then_some(ReleaseGroup { root, members })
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
    use crate::{Candidate, LocalState};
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
                    listing: Default::default(),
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
                            wago_hash: None,
                        })
                        .collect(),
                    size: None,
                    hash: None,
                }),
            }],
            local: LocalState::Unknown,
            source_code_hints: vec![],
            contested: vec![],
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

    /// Wago lists each folder's hash, not CurseForge fingerprints: QuestieDB joins through it.
    #[test]
    fn wago_hashes_prove_a_folder_ships_too() {
        let wago = SourceIdList {
            wago: Some("qv634BKb".to_owned()),
            ..SourceIdList::default()
        };
        let mut questie = input("Questie", &["Questie"], wago);
        questie.folders[0].fingerprint = None;
        questie.folders[0].wago_hash = Some("cd34".to_owned());
        let mut db = input("QuestieDB", &["QuestieDB"], SourceIdList::default());
        db.folders[0].fingerprint = None;
        db.folders[0].wago_hash = Some("ab12".to_owned());
        let mut found = matched(
            "QuestieDB",
            Source::Wago,
            "qv634BKb",
            Confidence::Certain,
            &[],
        );
        if let Some(release) = found.candidates[0].release.as_mut() {
            release.modules = [("Questie", "CD34"), ("QuestieDB", "AB12")]
                .iter()
                .map(|(folder, hash)| Module {
                    folder: (*folder).to_owned(),
                    fingerprint: None,
                    wago_hash: Some((*hash).to_owned()),
                })
                .collect();
        }
        assert_eq!(
            release_groups(std::slice::from_ref(&found), &[questie.clone(), db.clone()]),
            vec![ReleaseGroup {
                root: "Questie".to_owned(),
                members: vec!["QuestieDB".to_owned()],
            }]
        );
        // A different hash is different files.
        db.folders[0].wago_hash = Some("ffff".to_owned());
        assert!(release_groups(&[found], &[questie, db]).is_empty());
    }

    /// A release naming someone else's folder can't take it over: the files must be the
    /// release's module, fingerprint and all.
    #[test]
    fn a_folder_only_named_by_the_release_stays_apart() {
        let mut other = input("Auctionator", &["Auctionator"], SourceIdList::default());
        other.folders[0].fingerprint = Some(2);
        let addons = [input("Questie", &["Questie"], cf("334372")), other];
        let modules = &["Questie", "Auctionator"];
        let matches = [matched(
            "Questie",
            Source::Curseforge,
            "334372",
            Confidence::Certain,
            modules,
        )];
        assert!(release_groups(&matches, &addons).is_empty());
    }

    /// Groups never chain across roots: an addon two different releases claim stays alone.
    #[test]
    fn an_addon_claimed_by_two_roots_stays_alone() {
        let addons = [
            input("Alpha", &["Alpha"], cf("1")),
            input("Beta", &["Beta"], cf("2")),
            input("SharedLib", &["SharedLib"], SourceIdList::default()),
            input("AlphaData", &["AlphaData"], SourceIdList::default()),
        ];
        let matches = [
            matched(
                "Alpha",
                Source::Curseforge,
                "1",
                Confidence::Certain,
                &["Alpha", "AlphaData", "SharedLib"],
            ),
            matched(
                "Beta",
                Source::Curseforge,
                "2",
                Confidence::Certain,
                &["Beta", "SharedLib"],
            ),
        ];
        assert_eq!(
            release_groups(&matches, &addons),
            vec![ReleaseGroup {
                root: "Alpha".to_owned(),
                members: vec!["AlphaData".to_owned()],
            }]
        );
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
