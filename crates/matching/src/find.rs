//! Finding addons to install (#253): one search per usable source, results naming the same
//! addon merged into one. Live calls only; nothing is stored (ADR-0010).

use addonium_core::{FoundAddon, FoundOffer, Source};
use addonium_sources::{Distribution, Project, SourceClient, SourceError};
use addonium_toc::ClientFamily;

use crate::Clients;

/// What each source found (best first), and the sources that failed.
pub type Searched = (Vec<(Source, Vec<Project>)>, Vec<(Source, SourceError)>);

/// Searches every source in `clients` that can search (GitHub can't, ADR-0012) for `text` in
/// `family`'s game versions, at once. [`merge`] makes addons of the results.
pub async fn search(clients: &Clients, text: &str, family: ClientFamily) -> Searched {
    async fn one<C: SourceClient>(
        client: Option<&C>,
        source: Source,
        text: &str,
        family: ClientFamily,
    ) -> Option<(Source, Result<Vec<Project>, SourceError>)> {
        Some((source, client?.search(text, family).await))
    }
    let (cf, wago, wowi, tukui) = futures_util::join!(
        one(
            clients.curseforge.as_ref(),
            Source::Curseforge,
            text,
            family
        ),
        one(clients.wago.as_ref(), Source::Wago, text, family),
        one(
            clients.wowinterface.as_ref(),
            Source::Wowinterface,
            text,
            family
        ),
        one(clients.tukui.as_ref(), Source::Tukui, text, family),
    );
    let mut lists = Vec::new();
    let mut failures = Vec::new();
    for (source, result) in [cf, wago, wowi, tukui].into_iter().flatten() {
        match result {
            Ok(projects) => lists.push((source, projects)),
            Err(e) => failures.push((source, e)),
        }
    }
    (lists, failures)
}

/// Lower-case letters and digits only, for comparing names.
fn key(text: &str) -> String {
    text.chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

/// Whether two author lists name someone in common, or either names nobody.
fn same_authors(a: &[String], b: &[String]) -> bool {
    a.is_empty()
        || b.is_empty()
        || a.iter()
            .any(|x| b.iter().any(|y| !key(x).is_empty() && key(x) == key(y)))
}

fn offer(project: &Project) -> FoundOffer {
    #[allow(clippy::cast_precision_loss)] // Download counts for display.
    let downloads = project.listing.downloads.map(|d| d as f64);
    FoundOffer {
        source: project.source,
        project_id: project.id.clone(),
        url: project.url.clone(),
        downloads,
        updated_ms: project.listing.updated_ms,
        has_logo: project.listing.logo_url.is_some(),
        withheld: project.distribution == Distribution::Withheld,
        source_usable: true,
    }
}

/// Merges each source's results (best first) into addons: projects with the same name and a
/// common author (or none named) are one addon. Results take turns by rank, sources in the
/// user's `order`, so every source's best results come first; an addon keeps the place its
/// first project gave it. Each addon's offers follow `order`, and its preselected source is the
/// first that can deliver it.
#[must_use]
pub fn merge(lists: Vec<(Source, Vec<Project>)>, order: &[Source]) -> Vec<FoundAddon> {
    let rank = |s: Source| order.iter().position(|o| *o == s).unwrap_or(usize::MAX);
    let mut lists = lists;
    lists.sort_by_key(|(s, _)| rank(*s));
    let longest = lists.iter().map(|(_, l)| l.len()).max().unwrap_or(0);
    let mut found: Vec<FoundAddon> = Vec::new();
    for i in 0..longest {
        for (_, list) in &lists {
            let Some(project) = list.get(i) else { continue };
            let name = key(&project.name);
            let existing = found.iter_mut().find(|f| {
                key(&f.name) == name
                    && same_authors(&f.authors, &project.authors)
                    && !f.offers.iter().any(|o| o.source == project.source)
            });
            match existing {
                Some(addon) => {
                    addon.offers.push(offer(project));
                    if addon.summary.is_empty() {
                        addon.summary.clone_from(&project.summary);
                    }
                    for author in &project.authors {
                        if !addon.authors.iter().any(|a| key(a) == key(author)) {
                            addon.authors.push(author.clone());
                        }
                    }
                }
                None => found.push(FoundAddon {
                    name: project.name.clone(),
                    summary: project.summary.clone(),
                    authors: project.authors.clone(),
                    offers: vec![offer(project)],
                    preselected: None,
                    installed: None,
                }),
            }
        }
    }
    for addon in &mut found {
        addon.offers.sort_by_key(|o| rank(o.source));
        addon.preselected = addon
            .offers
            .iter()
            .find(|o| !o.withheld && o.source_usable)
            .map(|o| o.source);
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use addonium_sources::Listing;

    fn project(source: Source, id: &str, name: &str, author: &str) -> Project {
        Project {
            source,
            id: id.to_owned(),
            name: name.to_owned(),
            summary: format!("{name} on {source:?}"),
            authors: if author.is_empty() {
                vec![]
            } else {
                vec![author.to_owned()]
            },
            url: None,
            source_code_url: None,
            distribution: Distribution::Allowed,
            listing: Listing::default(),
        }
    }

    const ORDER: [Source; 5] = [
        Source::Curseforge,
        Source::Wago,
        Source::Wowinterface,
        Source::Github,
        Source::Tukui,
    ];

    #[test]
    fn merges_the_same_addon_and_takes_turns_by_rank() {
        let mut withheld = project(Source::Curseforge, "1", "Example Bars", "Ann");
        withheld.distribution = Distribution::Withheld;
        let found = merge(
            vec![
                (
                    Source::Wowinterface,
                    vec![
                        project(Source::Wowinterface, "w1", "Example Pins", "Bob"),
                        project(Source::Wowinterface, "w2", "Example-Bars", "ann"),
                    ],
                ),
                (
                    Source::Curseforge,
                    vec![
                        withheld,
                        project(Source::Curseforge, "2", "Example Pins", "Someone Else"),
                    ],
                ),
                (
                    Source::Wago,
                    vec![project(Source::Wago, "g1", "Example Pins", "")],
                ),
            ],
            &ORDER,
        );
        type Summary<'a> = (&'a str, Vec<(Source, &'a str)>, Option<Source>);
        let summary: Vec<Summary> = found
            .iter()
            .map(|f| {
                (
                    f.name.as_str(),
                    f.offers
                        .iter()
                        .map(|o| (o.source, o.project_id.as_str()))
                        .collect(),
                    f.preselected,
                )
            })
            .collect();
        assert_eq!(
            summary,
            vec![
                // CurseForge's best first; WoWInterface's copy by the same author joins it, and
                // is preselected because CurseForge withholds it.
                (
                    "Example Bars",
                    vec![(Source::Curseforge, "1"), (Source::Wowinterface, "w2")],
                    Some(Source::Wowinterface)
                ),
                // Wago names no author, so its project joins WoWInterface's.
                (
                    "Example Pins",
                    vec![(Source::Wago, "g1"), (Source::Wowinterface, "w1")],
                    Some(Source::Wago)
                ),
                // Another author's addon of the same name stays separate.
                (
                    "Example Pins",
                    vec![(Source::Curseforge, "2")],
                    Some(Source::Curseforge)
                ),
            ]
        );
        assert_eq!(found[0].summary, "Example Bars on Curseforge");
    }

    #[test]
    fn nothing_deliverable_preselects_nothing() {
        let mut withheld = project(Source::Curseforge, "1", "Example", "Ann");
        withheld.distribution = Distribution::Withheld;
        let found = merge(vec![(Source::Curseforge, vec![withheld])], &ORDER);
        assert_eq!(found[0].preselected, None);
        assert!(found[0].offers[0].withheld);
    }
}
