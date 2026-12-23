//! Matching installed addons to source projects, per game version (spec §5.6, #19).
//!
//! Two phases, so the rules are testable without a network:
//!
//! 1. [`gather`] asks the enabled sources for **evidence**: CurseForge fingerprint hits and the
//!    projects behind TOC IDs and hits; WoWInterface projects by TOC ID and by folder name; and,
//!    for addons still unclear, a name search.
//! 2. [`decide`] turns evidence into ranked [`Candidate`]s per addon, with a [`Confidence`] and
//!    whether the installed files are a known release ([`LocalState`]).
//!
//! [`match_addons`] runs both, searching by name only for addons that need it. A source that
//! fails is reported and skipped; the others carry on. Nothing here is stored: the caller saves
//! only the mappings the user confirms (ADR-0010).

use std::collections::{HashMap, HashSet};
use std::path::Path;

use addonium_core::{
    Confidence, DEFAULT_SOURCE_ORDER, InstalledAddon, MatchedBy, Source, SourceIdList,
};
use addonium_sources::curseforge::{Curseforge, FingerprintHit, FolderFingerprint};
use addonium_sources::github::Github;
use addonium_sources::gitlab::Gitlab;
use addonium_sources::tukui::Tukui;
use addonium_sources::wago::{Wago, WagoFolder, WagoHit};
use addonium_sources::wowinterface::{ProjectFolders, Wowinterface};
use addonium_sources::{Distribution, Project, Release, SourceClient, SourceError};
use addonium_toc::ClientFamily;

use crate::folder_hashes;
use crate::import::ImportedRecord;

/// Name-search results kept per source and addon.
const SEARCH_RESULTS: usize = 5;

/// One installed folder of an addon.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderInput {
    pub name: String,
    /// Its CurseForge fingerprint, when it could be computed.
    pub fingerprint: Option<u32>,
    /// Its Wago hash, when it could be computed.
    pub wago_hash: Option<String>,
}

/// One installed addon (a group of folders) to match.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AddonInput {
    /// The root folder's name: the addon's ID within its game version.
    pub addon: String,
    pub title: String,
    /// Root folder first.
    pub folders: Vec<FolderInput>,
    /// Project IDs from the addon's TOCs.
    pub ids: SourceIdList,
}

impl AddonInput {
    /// Builds the input for a scanned addon, computing each folder's fingerprint. Reads files:
    /// call it off the async runtime.
    #[must_use]
    pub fn from_installed(addons_dir: &Path, addon: &InstalledAddon) -> Self {
        Self {
            addon: addon.id.clone(),
            title: addon.title.clone(),
            folders: addon
                .folders
                .iter()
                .map(|f| {
                    let hashes = folder_hashes(&addons_dir.join(&f.name)).unwrap_or_default();
                    FolderInput {
                        name: f.name.clone(),
                        fingerprint: hashes.curseforge,
                        wago_hash: hashes.wago,
                    }
                })
                .collect(),
            ids: addon.source_ids.clone(),
        }
    }

    /// Inputs for many addons, hashing them in parallel across the CPU's cores. Reads files:
    /// call it off the async runtime.
    #[must_use]
    pub fn from_installed_all(addons_dir: &Path, addons: &[InstalledAddon]) -> Vec<Self> {
        let threads = std::thread::available_parallelism()
            .map_or(4, std::num::NonZeroUsize::get)
            .clamp(1, 8);
        let chunk = addons.len().div_ceil(threads).max(1);
        std::thread::scope(|scope| {
            let handles: Vec<_> = addons
                .chunks(chunk)
                .map(|part| {
                    scope.spawn(move || {
                        part.iter()
                            .map(|a| Self::from_installed(addons_dir, a))
                            .collect::<Vec<_>>()
                    })
                })
                .collect();
            handles
                .into_iter()
                // A panicking hasher thread loses only its own addons' hashes.
                .flat_map(|h| h.join().unwrap_or_default())
                .collect()
        })
    }

    fn root(&self) -> Option<&FolderInput> {
        self.folders.first()
    }
}

/// A source project an addon might be.
#[derive(Debug, Clone, PartialEq)]
pub struct Candidate {
    pub source: Source,
    pub project: Project,
    pub matched_by: MatchedBy,
    pub confidence: Confidence,
    /// The release whose files match the installed ones, when fingerprints identify it.
    pub release: Option<Release>,
}

impl Candidate {
    /// Whether this source withholds the addon from third-party clients.
    #[must_use]
    pub fn withheld(&self) -> bool {
        self.project.distribution == Distribution::Withheld
    }
}

/// What the installed files are, as far as fingerprints and hashes can tell (CurseForge, Wago).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LocalState {
    /// No fingerprint evidence (no CurseForge project, or CurseForge isn't enabled).
    Unknown,
    /// The root folder is exactly this release's.
    Release {
        source: Source,
        project_id: String,
        release_id: String,
        version: String,
    },
    /// The addon's project is known (from its TOC), but no release on any source has these
    /// files: edited locally, or a build none of the enabled sources has. Never overwritten
    /// without asking (spec §5.9).
    ModifiedLocally { source: Source, project_id: String },
}

/// The outcome for one addon.
#[derive(Debug, Clone, PartialEq)]
pub struct AddonMatch {
    pub addon: String,
    /// Best first: confidence, then the user's source order, then name.
    pub candidates: Vec<Candidate>,
    pub local: LocalState,
    /// Source repositories listed by withheld projects: where the same addon may be available
    /// (GitHub, #92).
    pub source_code_hints: Vec<String>,
    /// Projects that equally strong evidence names on one source, such as two managers' records
    /// naming different GitHub repositories (#218): demoted to [`Confidence::Medium`], all of
    /// them proposed, for the user to pick from. By source, in candidate order.
    pub contested: Vec<(Source, String)>,
}

impl AddonMatch {
    /// The best candidate if it's at least [`Confidence::High`].
    #[must_use]
    pub fn confident(&self) -> Option<&Candidate> {
        self.candidates
            .first()
            .filter(|c| c.confidence >= Confidence::High)
    }

    /// The best candidate per source, at least [`Confidence::Medium`]: what to propose as
    /// mappings for the user to confirm. On a [contested](Self::contested) source, every
    /// contested project instead.
    #[must_use]
    pub fn proposals(&self) -> Vec<&Candidate> {
        let mut seen = HashSet::new();
        self.candidates
            .iter()
            .filter(|c| c.confidence >= Confidence::Medium)
            .filter(|c| {
                if self.is_contested(c.source) {
                    self.contested
                        .iter()
                        .any(|(s, id)| *s == c.source && *id == c.project.id)
                } else {
                    seen.insert(c.source)
                }
            })
            .collect()
    }

    /// Whether equally strong evidence names more than one project on `source`.
    #[must_use]
    pub fn is_contested(&self, source: Source) -> bool {
        self.contested.iter().any(|(s, _)| *s == source)
    }

    /// Whether a name search could help: nothing confident, or every confident candidate is
    /// withheld (look for the same addon elsewhere, spec §4).
    #[must_use]
    pub fn needs_search(&self) -> bool {
        let confident: Vec<&Candidate> = self
            .candidates
            .iter()
            .filter(|c| c.confidence >= Confidence::High)
            .collect();
        confident.is_empty() || confident.iter().all(|c| c.withheld())
    }
}

/// Everything the sources said, keyed for [`decide`].
#[derive(Debug, Clone, Default)]
pub struct Evidence {
    /// Validated CurseForge fingerprint hits.
    pub cf_hits: Vec<FingerprintHit>,
    /// CurseForge projects by ID (from TOC IDs and hits).
    pub cf_projects: HashMap<String, Project>,
    /// Recent releases of CurseForge projects named in TOCs whose root folder had no hit: the
    /// fallback when a fingerprint collision hides the real file (#89).
    pub cf_releases: HashMap<String, Vec<Release>>,
    /// WoWInterface projects by ID (from TOC IDs).
    pub wowi_projects: HashMap<String, Project>,
    /// WoWInterface projects containing one of the installed root folders.
    pub wowi_folders: Vec<ProjectFolders>,
    /// Tukui projects by ID (from TOC IDs).
    pub tukui_projects: HashMap<String, Project>,
    /// Tukui projects containing one of the installed root folders.
    pub tukui_folders: Vec<ProjectFolders>,
    /// Name-search results per addon.
    pub searched: HashMap<String, Vec<Project>>,
    /// Other managers' records for this game version (#105).
    pub imported: Vec<ImportedRecord>,
    /// Validated Wago hash hits.
    pub wago_hits: Vec<WagoHit>,
    /// Wago projects named in TOCs (`X-Wago-ID`) that no hit already covers.
    pub wago_projects: HashMap<String, Project>,
    /// Wago projects other managers recorded by slug (#201), by slug as recorded.
    pub wago_slugs: HashMap<String, Project>,
    /// Tukui projects other managers recorded by slug (`elvui`), by slug as recorded.
    pub tukui_slugs: HashMap<String, Project>,
}

/// The result of a matching run.
#[derive(Debug, Clone, PartialEq)]
pub struct MatchReport {
    pub matches: Vec<AddonMatch>,
    /// Sources that failed; their evidence is missing, the rest is used.
    pub failures: Vec<(Source, SourceError)>,
}

/// The source clients to use: only enabled sources are given.
#[derive(Debug, Clone, Default)]
pub struct Clients {
    pub curseforge: Option<Curseforge>,
    pub wowinterface: Option<Wowinterface>,
    pub wago: Option<Wago>,
    pub github: Option<Github>,
    pub tukui: Option<Tukui>,
    pub gitlab: Option<Gitlab>,
}

fn normalized(text: &str) -> String {
    text.chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

/// Whether a word looks like a version: `v1.1.10`, `1.2.3`, `12.1.30-2-g8d4bd76`, `r275`.
fn is_version_word(word: &str) -> bool {
    let w = word.trim_matches(|c: char| !c.is_ascii_alphanumeric());
    let lower = w.to_ascii_lowercase();
    if let Some(rest) = lower.strip_prefix('r')
        && !rest.is_empty()
        && rest.bytes().all(|b| b.is_ascii_digit())
    {
        return true;
    }
    let digits = lower.strip_prefix('v').unwrap_or(&lower);
    digits
        .split_once('.')
        .is_some_and(|(major, _)| !major.is_empty() && major.bytes().all(|b| b.is_ascii_digit()))
}

/// The text to search for: the title without version words, or the folder name when nothing
/// else is left. Titles often carry a version (`QuestieDB v1.1.10`), which derails searches.
fn search_text(addon: &AddonInput) -> String {
    let cleaned = addon
        .title
        .split_whitespace()
        .filter(|w| !is_version_word(w))
        .collect::<Vec<_>>()
        .join(" ");
    if normalized(&cleaned).is_empty() {
        addon.addon.clone()
    } else {
        cleaned
    }
}

pub(crate) fn module_matches(release: &Release, folder: &FolderInput) -> bool {
    folder.fingerprint.is_some_and(|fp| {
        release
            .modules
            .iter()
            .any(|m| m.fingerprint == Some(fp) && m.folder.eq_ignore_ascii_case(&folder.name))
    })
}

/// Certain when every fingerprinted folder of the addon is in the release, else High.
pub(crate) fn release_confidence(addon: &AddonInput, release: &Release) -> Confidence {
    let fingerprinted: Vec<&FolderInput> = addon
        .folders
        .iter()
        .filter(|f| f.fingerprint.is_some())
        .collect();
    if !fingerprinted.is_empty() && fingerprinted.iter().all(|f| module_matches(release, f)) {
        Confidence::Certain
    } else {
        Confidence::High
    }
}

/// CurseForge candidates and the local state for one addon.
fn decide_curseforge(addon: &AddonInput, ev: &Evidence) -> (Vec<Candidate>, LocalState) {
    let mut out = Vec::new();
    let mut local = LocalState::Unknown;
    let Some(root) = addon.root() else {
        return (out, local);
    };

    // Releases containing the root folder, newest first, grouped by project.
    let mut by_project: Vec<(String, Vec<&Release>)> = Vec::new();
    for hit in ev.cf_hits.iter().filter(|h| {
        h.folder.eq_ignore_ascii_case(&root.name) && Some(h.fingerprint) == root.fingerprint
    }) {
        match by_project.iter_mut().find(|(id, _)| *id == hit.project_id) {
            Some((_, releases)) => releases.push(&hit.release),
            None => by_project.push((hit.project_id.clone(), vec![&hit.release])),
        }
    }
    let ambiguous = by_project.len() > 1;
    for (project_id, mut releases) in by_project {
        let Some(project) = ev.cf_projects.get(&project_id) else {
            continue;
        };
        releases.sort_by(|a, b| {
            b.released_ms
                .partial_cmp(&a.released_ms)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        let release = releases[0];
        let confidence = if ambiguous {
            Confidence::Medium
        } else {
            release_confidence(addon, release)
        };
        if !ambiguous {
            local = LocalState::Release {
                source: Source::Curseforge,
                project_id: project_id.clone(),
                release_id: release.id.clone(),
                version: release.version.clone(),
            };
        }
        out.push(Candidate {
            source: Source::Curseforge,
            project: project.clone(),
            matched_by: MatchedBy::Fingerprint,
            confidence,
            release: Some(release.clone()),
        });
    }

    // The TOC's project ID, when fingerprints didn't already find that project.
    if let Some(toc_id) = addon.ids.curseforge.as_deref()
        && !out.iter().any(|c| c.project.id == toc_id)
        && let Some(project) = ev.cf_projects.get(toc_id)
    {
        let fallback = ev
            .cf_releases
            .get(toc_id)
            .and_then(|releases| releases.iter().find(|r| module_matches(r, root)));
        match fallback {
            Some(release) => {
                local = LocalState::Release {
                    source: Source::Curseforge,
                    project_id: toc_id.to_owned(),
                    release_id: release.id.clone(),
                    version: release.version.clone(),
                };
                out.push(Candidate {
                    source: Source::Curseforge,
                    project: project.clone(),
                    matched_by: MatchedBy::Fingerprint,
                    confidence: release_confidence(addon, release),
                    release: Some(release.clone()),
                });
            }
            None => {
                if root.fingerprint.is_some() && matches!(local, LocalState::Unknown) {
                    local = LocalState::ModifiedLocally {
                        source: Source::Curseforge,
                        project_id: toc_id.to_owned(),
                    };
                }
                out.push(Candidate {
                    source: Source::Curseforge,
                    project: project.clone(),
                    matched_by: MatchedBy::TocId,
                    confidence: Confidence::High,
                    release: None,
                });
            }
        }
    }
    (out, local)
}

/// Wago candidates and the local state for one addon.
fn decide_wago(addon: &AddonInput, ev: &Evidence) -> (Vec<Candidate>, LocalState) {
    let mut out = Vec::new();
    let mut local = LocalState::Unknown;
    let Some(root) = addon.root() else {
        return (out, local);
    };
    let hit_for = |folder: &FolderInput, project: &str| {
        ev.wago_hits.iter().find(|h| {
            h.project.id == project
                && h.folder.eq_ignore_ascii_case(&folder.name)
                && folder.wago_hash.is_some()
        })
    };
    let mut projects: Vec<&WagoHit> = Vec::new();
    for hit in ev
        .wago_hits
        .iter()
        .filter(|h| h.folder.eq_ignore_ascii_case(&root.name))
    {
        if !projects.iter().any(|p| p.project.id == hit.project.id) {
            projects.push(hit);
        }
    }
    let ambiguous = projects.len() > 1;
    for hit in &projects {
        let hashed: Vec<&FolderInput> = addon
            .folders
            .iter()
            .filter(|f| f.wago_hash.is_some())
            .collect();
        let confidence = if ambiguous {
            Confidence::Medium
        } else if hashed.iter().all(|f| hit_for(f, &hit.project.id).is_some()) {
            Confidence::Certain
        } else {
            Confidence::High
        };
        if !ambiguous {
            local = LocalState::Release {
                source: Source::Wago,
                project_id: hit.project.id.clone(),
                release_id: hit.release.id.clone(),
                version: hit.release.version.clone(),
            };
        }
        out.push(Candidate {
            source: Source::Wago,
            project: hit.project.clone(),
            matched_by: MatchedBy::Fingerprint,
            confidence,
            release: Some(hit.release.clone()),
        });
    }
    if let Some(toc_id) = addon.ids.wago.as_deref()
        && !out.iter().any(|c| c.project.id == toc_id)
        && let Some(project) = ev.wago_projects.get(toc_id)
    {
        if root.wago_hash.is_some() && matches!(local, LocalState::Unknown) {
            local = LocalState::ModifiedLocally {
                source: Source::Wago,
                project_id: toc_id.to_owned(),
            };
        }
        out.push(Candidate {
            source: Source::Wago,
            project: project.clone(),
            matched_by: MatchedBy::TocId,
            confidence: Confidence::High,
            release: None,
        });
    }
    (out, local)
}

/// One local state from several sources: a release match from any source wins (a Wago build
/// isn't "modified" just because CurseForge's build differs), in the user's source order;
/// "modified locally" only when no source recognises the files.
fn combine_local(states: Vec<LocalState>, order: &[Source]) -> LocalState {
    let rank = |s: &LocalState| match s {
        LocalState::Release { source, .. } | LocalState::ModifiedLocally { source, .. } => {
            order.iter().position(|o| o == source).unwrap_or(usize::MAX)
        }
        LocalState::Unknown => usize::MAX,
    };
    let mut releases: Vec<LocalState> = states
        .iter()
        .filter(|s| matches!(s, LocalState::Release { .. }))
        .cloned()
        .collect();
    releases.sort_by_key(rank);
    if let Some(first) = releases.into_iter().next() {
        return first;
    }
    let mut modified: Vec<LocalState> = states
        .into_iter()
        .filter(|s| matches!(s, LocalState::ModifiedLocally { .. }))
        .collect();
    modified.sort_by_key(rank);
    modified.into_iter().next().unwrap_or(LocalState::Unknown)
}

/// WoWInterface candidates for one addon.
fn decide_wowinterface(addon: &AddonInput, ev: &Evidence) -> Vec<Candidate> {
    decide_listed(
        Source::Wowinterface,
        addon,
        addon.ids.wowinterface.as_deref(),
        &ev.wowi_projects,
        &ev.wowi_folders,
    )
}

/// Tukui candidates for one addon.
fn decide_tukui(addon: &AddonInput, ev: &Evidence) -> Vec<Candidate> {
    decide_listed(
        Source::Tukui,
        addon,
        addon.ids.tukui.as_deref(),
        &ev.tukui_projects,
        &ev.tukui_folders,
    )
}

/// Candidates from a source that lists each project's folders (WoWInterface, Tukui): the TOC's
/// project ID, then projects containing the main folder (High when the only one and its folders
/// are exactly the installed ones).
fn decide_listed(
    source: Source,
    addon: &AddonInput,
    toc_id: Option<&str>,
    projects: &HashMap<String, Project>,
    listed: &[ProjectFolders],
) -> Vec<Candidate> {
    let mut out = Vec::new();
    if let Some(project) = toc_id.and_then(|id| projects.get(id)) {
        out.push(Candidate {
            source,
            project: project.clone(),
            matched_by: MatchedBy::TocId,
            confidence: Confidence::High,
            release: None,
        });
    }
    let Some(root) = addon.root() else {
        return out;
    };
    let installed: HashSet<String> = addon
        .folders
        .iter()
        .map(|f| f.name.to_lowercase())
        .collect();
    let containing: Vec<&ProjectFolders> = listed
        .iter()
        .filter(|p| p.folders.iter().any(|f| f.eq_ignore_ascii_case(&root.name)))
        .collect();
    let unique = containing.len() == 1;
    for found in containing {
        let theirs: HashSet<String> = found.folders.iter().map(|f| f.to_lowercase()).collect();
        let confidence = if unique && theirs == installed {
            Confidence::High
        } else {
            Confidence::Medium
        };
        out.push(Candidate {
            source,
            project: found.project.clone(),
            matched_by: MatchedBy::Folders,
            confidence,
            release: None,
        });
    }
    out
}

/// The page for a project known only from an imported record.
fn imported_url(source: Source, id: &str, recorded: Option<&str>) -> Option<String> {
    match source {
        // Verified format; an unknown ID gives a 404.
        Source::Wago => Some(format!("https://addons.wago.io/addons/{id}")),
        Source::Wowinterface => id
            .parse::<u64>()
            .ok()
            .map(addonium_sources::wowinterface::project_url),
        Source::Curseforge => recorded
            .filter(|u| u.starts_with("https://www.curseforge.com/"))
            .map(str::to_owned),
        Source::Github => recorded
            .filter(|u| u.starts_with("https://github.com/"))
            .map(str::to_owned),
        Source::Tukui => recorded
            .filter(|u| u.starts_with("https://tukui.org/"))
            .map(str::to_owned),
        Source::Gitlab => addonium_sources::gitlab::project_path(id)
            .map(|path| format!("https://gitlab.com/{path}")),
    }
}

/// Candidates from other managers' records covering the addon's main folder.
fn decide_imported(addon: &AddonInput, ev: &Evidence) -> Vec<Candidate> {
    let Some(root) = addon.root() else {
        return Vec::new();
    };
    let folder = normalized(&root.name);
    let title = normalized(&search_text(addon));
    let mut out = Vec::new();
    for record in ev.imported.iter().filter(|r| r.covers(&root.name)) {
        // A record can list folders that are separate projects today (an old bundle, such as
        // QuestieDB inside a Questie record). It's only High when it's about this addon: its
        // name equals the title or contains the main folder's name.
        let name = normalized(&record.name);
        let about_this_addon = !name.is_empty() && (name == title || name.contains(&folder));
        // Merely listed in another addon's package: weaker than an exact project name.
        let confidence = if about_this_addon {
            Confidence::High
        } else {
            Confidence::Low
        };
        for (source, id) in &record.ids {
            let known_wago = ev
                .wago_hits
                .iter()
                .map(|h| &h.project)
                .chain(ev.wago_projects.values())
                .find(|p| p.id == *id);
            let project = match (source, ev.cf_projects.get(id), known_wago) {
                (Source::Curseforge, Some(known), _) | (Source::Wago, _, Some(known)) => {
                    known.clone()
                }
                // A CurseForge ID the API doesn't know (deleted or not WoW): not a candidate.
                (Source::Curseforge, None, _) => continue,
                _ => Project {
                    source: *source,
                    id: id.clone(),
                    name: record.name.clone(),
                    summary: String::new(),
                    authors: Vec::new(),
                    url: imported_url(*source, id, record.url.as_deref()),
                    source_code_url: None,
                    distribution: Distribution::Allowed,
                    listing: Default::default(),
                },
            };
            out.push(Candidate {
                source: *source,
                project,
                matched_by: MatchedBy::Imported,
                confidence,
                release: None,
            });
        }
        // Slugs count once the source resolved them to its project; the rest are dropped.
        for (source, slug) in &record.slugs {
            let resolved = match source {
                Source::Wago => ev.wago_slugs.get(slug),
                Source::Tukui => ev.tukui_slugs.get(slug),
                _ => None,
            };
            if let Some(project) = resolved {
                out.push(Candidate {
                    source: *source,
                    project: project.clone(),
                    matched_by: MatchedBy::Imported,
                    confidence,
                    release: None,
                });
            }
        }
    }
    out
}

/// Ranks and de-duplicates evidence into a match for one addon.
fn decide_one(addon: &AddonInput, ev: &Evidence, order: &[Source]) -> AddonMatch {
    let (mut candidates, cf_local) = decide_curseforge(addon, ev);
    let (wago_candidates, wago_local) = decide_wago(addon, ev);
    candidates.extend(wago_candidates);
    let local = combine_local(vec![cf_local, wago_local], order);
    candidates.extend(decide_wowinterface(addon, ev));
    candidates.extend(decide_tukui(addon, ev));
    candidates.extend(decide_imported(addon, ev));
    let names = [normalized(&search_text(addon)), normalized(&addon.addon)];
    for project in ev.searched.get(&addon.addon).into_iter().flatten() {
        let name = normalized(&project.name);
        candidates.push(Candidate {
            source: project.source,
            project: project.clone(),
            matched_by: MatchedBy::Name,
            confidence: if !name.is_empty() && names.contains(&name) {
                Confidence::Medium
            } else {
                Confidence::Low
            },
            release: None,
        });
    }

    let rank = |s: Source| order.iter().position(|o| *o == s).unwrap_or(usize::MAX);
    candidates.sort_by(|a, b| {
        b.confidence
            .cmp(&a.confidence)
            .then(rank(a.source).cmp(&rank(b.source)))
            .then(a.project.name.cmp(&b.project.name))
    });
    // One entry per project: the strongest evidence wins.
    let mut seen = HashSet::new();
    candidates.retain(|c| seen.insert((c.source, c.project.id.clone())));
    let contested = contest(&mut candidates);
    if !contested.is_empty() {
        candidates.sort_by(|a, b| {
            b.confidence
                .cmp(&a.confidence)
                .then(rank(a.source).cmp(&rank(b.source)))
                .then(a.project.name.cmp(&b.project.name))
        });
    }

    let source_code_hints = candidates
        .iter()
        .filter(|c| c.withheld())
        .filter_map(|c| c.project.source_code_url.clone())
        .collect::<Vec<_>>();
    AddonMatch {
        addon: addon.addon.clone(),
        candidates,
        local,
        source_code_hints,
        contested,
    }
}

/// Demotes equally strong, conflicting evidence on one source to [`Confidence::Medium`] (#218):
/// two or more projects at High on a source without a Certain one, such as two managers'
/// records naming different repositories. Returns those projects. `candidates` hold one entry
/// per project.
fn contest(candidates: &mut [Candidate]) -> Vec<(Source, String)> {
    let mut contested = Vec::new();
    for source in DEFAULT_SOURCE_ORDER {
        let on_source = || candidates.iter().filter(|c| c.source == source);
        let high = on_source()
            .filter(|c| c.confidence == Confidence::High)
            .count();
        let settled = on_source().any(|c| c.confidence == Confidence::Certain);
        if high < 2 || settled {
            continue;
        }
        for c in candidates
            .iter_mut()
            .filter(|c| c.source == source && c.confidence == Confidence::High)
        {
            c.confidence = Confidence::Medium;
            contested.push((source, c.project.id.clone()));
        }
    }
    contested
}

/// Turns evidence into a match per addon, in input order.
#[must_use]
pub fn decide(addons: &[AddonInput], ev: &Evidence, order: &[Source]) -> Vec<AddonMatch> {
    addons.iter().map(|a| decide_one(a, ev, order)).collect()
}

/// One source's answer to a name search.
type SearchOutcome = (Source, Result<Vec<Project>, SourceError>);

/// Requests in flight at once within one phase. Each source's own rate limit still applies.
const CONCURRENCY: usize = 8;

/// Asks the enabled sources for evidence about `addons` (everything but name search). The
/// sources are asked at the same time, and each one's per-addon lookups run concurrently. A
/// source that fails part-way keeps the evidence it gathered and reports the error.
pub async fn gather(
    clients: &Clients,
    family: ClientFamily,
    addons: &[AddonInput],
    imported: &[ImportedRecord],
) -> (Evidence, Vec<(Source, SourceError)>) {
    let (cf, wowi, wago, tukui) = futures_util::join!(
        async {
            match &clients.curseforge {
                Some(cf) => Some(gather_curseforge(cf, family, addons, imported).await),
                None => None,
            }
        },
        async {
            match &clients.wowinterface {
                Some(wowi) => Some(gather_wowinterface(wowi, family, addons).await),
                None => None,
            }
        },
        async {
            match &clients.wago {
                Some(wago) => Some(gather_wago(wago, family, addons, imported).await),
                None => None,
            }
        },
        async {
            match &clients.tukui {
                Some(tukui) => Some(gather_tukui(tukui, family, addons, imported).await),
                None => None,
            }
        },
    );

    let mut ev = Evidence {
        imported: imported.to_vec(),
        ..Evidence::default()
    };
    let mut failures = Vec::new();
    if let Some((part, error)) = cf {
        ev.cf_hits = part.cf_hits;
        ev.cf_projects = part.cf_projects;
        ev.cf_releases = part.cf_releases;
        failures.extend(error.map(|e| (Source::Curseforge, e)));
    }
    if let Some((part, error)) = wowi {
        ev.wowi_projects = part.wowi_projects;
        ev.wowi_folders = part.wowi_folders;
        failures.extend(error.map(|e| (Source::Wowinterface, e)));
    }
    if let Some((part, error)) = wago {
        ev.wago_hits = part.wago_hits;
        ev.wago_projects = part.wago_projects;
        ev.wago_slugs = part.wago_slugs;
        failures.extend(error.map(|e| (Source::Wago, e)));
    }
    if let Some((part, error)) = tukui {
        ev.tukui_projects = part.tukui_projects;
        ev.tukui_folders = part.tukui_folders;
        ev.tukui_slugs = part.tukui_slugs;
        failures.extend(error.map(|e| (Source::Tukui, e)));
    }
    (ev, failures)
}

/// Runs `lookup` for each ID with bounded concurrency; returns the successes and the first error.
async fn each<'a, T, F, Fut>(
    ids: Vec<&'a str>,
    lookup: F,
) -> (Vec<(String, T)>, Option<SourceError>)
where
    F: Fn(&'a str) -> Fut,
    Fut: std::future::Future<Output = Result<T, SourceError>>,
{
    use futures_util::stream::{self, StreamExt};
    let results: Vec<(&str, Result<T, SourceError>)> = stream::iter(ids)
        .map(|id| {
            let call = lookup(id);
            async move { (id, call.await) }
        })
        .buffer_unordered(CONCURRENCY)
        .collect()
        .await;
    let mut found = Vec::new();
    let mut error = None;
    for (id, result) in results {
        match result {
            Ok(value) => found.push((id.to_owned(), value)),
            Err(e) => {
                error.get_or_insert(e);
            }
        }
    }
    (found, error)
}

/// The slugs for `source` in imported records that cover one of `addons`' main folders, once
/// each. Only these are looked up: records for addons that aren't installed cost nothing.
fn imported_slugs<'a>(
    source: Source,
    addons: &[AddonInput],
    imported: &'a [ImportedRecord],
) -> Vec<&'a str> {
    let mut slugs: Vec<&str> = imported
        .iter()
        .filter(|r| {
            addons
                .iter()
                .any(|a| a.root().is_some_and(|root| r.covers(&root.name)))
        })
        .flat_map(|r| &r.slugs)
        .filter(|(s, _)| *s == source)
        .map(|(_, slug)| slug.as_str())
        .collect();
    slugs.sort_unstable();
    slugs.dedup();
    slugs
}

/// Whether a Wago project is the one `slug` names: its ID, or its page's last path segment
/// (`https://addons.wago.io/addons/<slug>`).
fn wago_slug_names(project: &Project, slug: &str) -> bool {
    project.id == slug
        || project
            .url
            .as_deref()
            .and_then(|u| u.trim_end_matches('/').rsplit('/').next())
            .is_some_and(|last| last.eq_ignore_ascii_case(slug))
}

async fn gather_wago(
    wago: &Wago,
    family: ClientFamily,
    addons: &[AddonInput],
    imported: &[ImportedRecord],
) -> (Evidence, Option<SourceError>) {
    let mut ev = Evidence::default();
    let folders: Vec<WagoFolder> = addons
        .iter()
        .flat_map(|a| &a.folders)
        .filter_map(|f| {
            Some(WagoFolder {
                folder: f.name.clone(),
                hash: f.wago_hash.clone()?,
            })
        })
        .collect();
    match wago.match_folders(&folders, family).await {
        Ok(hits) => ev.wago_hits = hits,
        Err(e) => return (ev, Some(e)),
    }
    // TOC-named projects that no hit covers, looked up together (within Wago's rate limit).
    let mut wanted: Vec<&str> = addons
        .iter()
        .filter_map(|a| a.ids.wago.as_deref())
        .filter(|id| !ev.wago_hits.iter().any(|h| h.project.id == *id))
        .collect();
    wanted.sort_unstable();
    wanted.dedup();
    let (found, error) = each(wanted, |id| async move {
        match wago.project(id).await {
            Ok(project) => Ok(Some(project)),
            Err(SourceError::NotFound) => Ok(None),
            Err(e) => Err(e),
        }
    })
    .await;
    for (id, project) in found {
        if let Some(project) = project {
            ev.wago_projects.insert(id, project);
        }
    }
    // Slugs other managers recorded: those a project already found names cost nothing; the
    // rest are looked up by slug. One that isn't found is dropped.
    let mut lookups = Vec::new();
    for slug in imported_slugs(Source::Wago, addons, imported) {
        let known = ev
            .wago_hits
            .iter()
            .map(|h| &h.project)
            .chain(ev.wago_projects.values())
            .find(|p| wago_slug_names(p, slug))
            .cloned();
        match known {
            Some(project) => {
                ev.wago_slugs.insert(slug.to_owned(), project);
            }
            None => lookups.push(slug),
        }
    }
    let (found, slug_error) = each(lookups, |slug| async move {
        match wago.project(slug).await {
            Ok(project) => Ok(Some(project)),
            Err(SourceError::NotFound) => Ok(None),
            Err(e) => Err(e),
        }
    })
    .await;
    for (slug, project) in found {
        if let Some(project) = project {
            ev.wago_slugs.insert(slug, project);
        }
    }
    (ev, error.or(slug_error))
}

async fn gather_curseforge(
    cf: &Curseforge,
    family: ClientFamily,
    addons: &[AddonInput],
    imported: &[ImportedRecord],
) -> (Evidence, Option<SourceError>) {
    let mut ev = Evidence::default();
    let folders: Vec<FolderFingerprint> = addons
        .iter()
        .flat_map(|a| &a.folders)
        .filter_map(|f| {
            f.fingerprint.map(|fingerprint| FolderFingerprint {
                folder: f.name.clone(),
                fingerprint,
            })
        })
        .collect();
    match cf.match_fingerprints(&folders).await {
        Ok(hits) => ev.cf_hits = hits,
        Err(e) => return (ev, Some(e)),
    }

    let mut ids: Vec<u64> = addons
        .iter()
        .filter_map(|a| a.ids.curseforge.as_deref()?.parse().ok())
        .chain(ev.cf_hits.iter().filter_map(|h| h.project_id.parse().ok()))
        .chain(
            imported
                .iter()
                .flat_map(|r| &r.ids)
                .filter(|(s, _)| *s == Source::Curseforge)
                .filter_map(|(_, id)| id.parse::<u64>().ok()),
        )
        .collect();
    ids.sort_unstable();
    ids.dedup();
    match cf.projects(&ids).await {
        Ok(projects) => {
            for project in projects {
                ev.cf_projects.insert(project.id.clone(), project);
            }
        }
        Err(e) => return (ev, Some(e)),
    }

    // Collision fallback: TOC-named projects whose root folder had no hit in that project,
    // looked up together.
    let mut wanted: Vec<&str> = addons
        .iter()
        .filter_map(|addon| {
            let toc_id = addon.ids.curseforge.as_deref()?;
            let root = addon.root()?;
            root.fingerprint?;
            let hit = ev.cf_hits.iter().any(|h| {
                h.project_id == toc_id
                    && h.folder.eq_ignore_ascii_case(&root.name)
                    && Some(h.fingerprint) == root.fingerprint
            });
            (!hit && ev.cf_projects.contains_key(toc_id)).then_some(toc_id)
        })
        .collect();
    wanted.sort_unstable();
    wanted.dedup();
    let (found, error) = each(wanted, |id| cf.releases(id, family)).await;
    ev.cf_releases.extend(found);
    (ev, error)
}

async fn gather_wowinterface(
    wowi: &Wowinterface,
    family: ClientFamily,
    addons: &[AddonInput],
) -> (Evidence, Option<SourceError>) {
    let mut ev = Evidence::default();
    let ids: Vec<u64> = addons
        .iter()
        .filter_map(|a| a.ids.wowinterface.as_deref()?.parse().ok())
        .collect();
    // Both lookups use the one file list, fetched once.
    match wowi.projects_by_id(&ids).await {
        Ok(projects) => {
            for project in projects {
                ev.wowi_projects.insert(project.id.clone(), project);
            }
        }
        Err(e) => return (ev, Some(e)),
    }
    let roots: Vec<String> = addons
        .iter()
        .filter_map(|a| a.root().map(|r| r.name.clone()))
        .collect();
    match wowi.projects_with_folders(&roots, family).await {
        Ok(found) => ev.wowi_folders = found,
        Err(e) => return (ev, Some(e)),
    }
    (ev, None)
}

async fn gather_tukui(
    tukui: &Tukui,
    family: ClientFamily,
    addons: &[AddonInput],
    imported: &[ImportedRecord],
) -> (Evidence, Option<SourceError>) {
    let mut ev = Evidence::default();
    let ids: Vec<i64> = addons
        .iter()
        .filter_map(|a| a.ids.tukui.as_deref()?.parse().ok())
        .collect();
    // Both lookups use the one list, fetched once.
    match tukui.projects_by_id(&ids).await {
        Ok(projects) => {
            for project in projects {
                ev.tukui_projects.insert(project.id.clone(), project);
            }
        }
        Err(e) => return (ev, Some(e)),
    }
    let roots: Vec<String> = addons
        .iter()
        .filter_map(|a| a.root().map(|r| r.name.clone()))
        .collect();
    match tukui.projects_with_folders(&roots, family).await {
        Ok(found) => ev.tukui_folders = found,
        Err(e) => return (ev, Some(e)),
    }
    let slugs = imported_slugs(Source::Tukui, addons, imported);
    if !slugs.is_empty() {
        match tukui.projects_by_slug(&slugs).await {
            Ok(found) => ev.tukui_slugs = found.into_iter().collect(),
            Err(e) => return (ev, Some(e)),
        }
    }
    (ev, None)
}

/// Matches addons for one game version: gathers evidence, decides, then searches by name for
/// addons that need it (concurrently, every enabled source at once) and decides again.
pub async fn match_addons(
    clients: &Clients,
    family: ClientFamily,
    addons: &[AddonInput],
    imported: &[ImportedRecord],
    order: &[Source],
) -> MatchReport {
    match_addons_progressively(clients, family, addons, imported, order, &|_| {}).await
}

/// [`match_addons`], reporting each addon's match as soon as it's settled: right after
/// gathering for addons that need no name search, and as each search returns for the others.
pub async fn match_addons_progressively(
    clients: &Clients,
    family: ClientFamily,
    addons: &[AddonInput],
    imported: &[ImportedRecord],
    order: &[Source],
    on_match: &(dyn Fn(&AddonMatch) + Sync),
) -> MatchReport {
    use futures_util::stream::{self, StreamExt};

    let (mut ev, mut failures) = gather(clients, family, addons, imported).await;
    let first = decide(addons, &ev, order);
    for settled in first.iter().filter(|m| !m.needs_search()) {
        on_match(settled);
    }

    // Sources that failed during gathering aren't searched.
    let failed: HashSet<Source> = failures.iter().map(|(s, _)| *s).collect();
    let usable = |s: Source| !failed.contains(&s);
    let needing: Vec<(&AddonInput, String)> = addons
        .iter()
        .zip(&first)
        .filter(|(_, result)| result.needs_search())
        .map(|(addon, _)| (addon, search_text(addon)))
        .collect();
    let mut searched = stream::iter(needing)
        .map(|(addon, text)| async move {
            let (cf, wago, wowi) = futures_util::join!(
                async {
                    match &clients.curseforge {
                        Some(c) if usable(Source::Curseforge) => {
                            Some((Source::Curseforge, c.search(&text, family).await))
                        }
                        _ => None,
                    }
                },
                async {
                    match &clients.wago {
                        Some(w) if usable(Source::Wago) => {
                            Some((Source::Wago, w.search(&text, family).await))
                        }
                        _ => None,
                    }
                },
                async {
                    match &clients.wowinterface {
                        Some(w) if usable(Source::Wowinterface) => {
                            Some((Source::Wowinterface, w.search(&text, family).await))
                        }
                        _ => None,
                    }
                },
            );
            (
                addon.addon.clone(),
                [cf, wago, wowi].into_iter().flatten().collect(),
            )
        })
        .buffer_unordered(CONCURRENCY);
    while let Some((addon, outcomes)) = searched.next().await {
        let outcomes: Vec<SearchOutcome> = outcomes;
        let mut found = Vec::new();
        for (source, outcome) in outcomes {
            match outcome {
                Ok(projects) => found.extend(projects.into_iter().take(SEARCH_RESULTS)),
                Err(e) => {
                    if !failures.iter().any(|(f, _)| *f == source) {
                        failures.push((source, e));
                    }
                }
            }
        }
        ev.searched.insert(addon.clone(), found);
        if let Some(input) = addons.iter().find(|a| a.addon == addon) {
            on_match(&decide_one(input, &ev, order));
        }
    }

    MatchReport {
        matches: decide(addons, &ev, order),
        failures,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use addonium_sources::{Channel, Module};

    const ORDER: [Source; 6] = addonium_core::DEFAULT_SOURCE_ORDER;

    fn project(source: Source, id: &str, name: &str) -> Project {
        Project {
            source,
            id: id.to_owned(),
            name: name.to_owned(),
            summary: String::new(),
            authors: vec![],
            url: None,
            source_code_url: None,
            distribution: Distribution::Allowed,
            listing: Default::default(),
        }
    }

    fn release(project_id: &str, id: &str, modules: &[(&str, u32)]) -> Release {
        Release {
            project_id: project_id.to_owned(),
            id: id.to_owned(),
            version: format!("v{id}"),
            file_name: format!("{id}.zip"),
            channel: Channel::Stable,
            released_ms: id.parse().ok(),
            download_url: Some("https://example.invalid/x.zip".to_owned()),
            game_versions: vec![],
            modules: modules
                .iter()
                .map(|(folder, fp)| Module {
                    folder: (*folder).to_owned(),
                    fingerprint: Some(*fp),
                    wago_hash: None,
                })
                .collect(),
            size: None,
            hash: None,
        }
    }

    fn addon(folders: &[(&str, Option<u32>)], title: &str) -> AddonInput {
        AddonInput {
            addon: folders[0].0.to_owned(),
            title: title.to_owned(),
            folders: folders
                .iter()
                .map(|(name, fp)| FolderInput {
                    name: (*name).to_owned(),
                    fingerprint: *fp,
                    wago_hash: None,
                })
                .collect(),
            ids: SourceIdList::default(),
        }
    }

    fn hit(folder: &str, fp: u32, r: &Release) -> FingerprintHit {
        FingerprintHit {
            folder: folder.to_owned(),
            fingerprint: fp,
            project_id: r.project_id.clone(),
            release: r.clone(),
            exact: true,
        }
    }

    fn with_cf(ev: &mut Evidence, id: &str, name: &str) {
        ev.cf_projects
            .insert(id.to_owned(), project(Source::Curseforge, id, name));
    }

    fn summary(m: &AddonMatch) -> Vec<(Source, String, MatchedBy, Confidence)> {
        m.candidates
            .iter()
            .map(|c| (c.source, c.project.id.clone(), c.matched_by, c.confidence))
            .collect()
    }

    #[test]
    fn all_folders_in_one_release_is_certain() {
        let a = addon(
            &[("Timers", Some(1)), ("Timers_Options", Some(2))],
            "Timers",
        );
        let r = release("10", "100", &[("Timers", 1), ("Timers_Options", 2)]);
        let mut ev = Evidence {
            cf_hits: vec![hit("Timers", 1, &r), hit("Timers_Options", 2, &r)],
            ..Evidence::default()
        };
        with_cf(&mut ev, "10", "Timers");
        let m = &decide(&[a], &ev, &ORDER)[0];
        assert_eq!(
            summary(m),
            vec![(
                Source::Curseforge,
                "10".into(),
                MatchedBy::Fingerprint,
                Confidence::Certain
            )]
        );
        assert_eq!(
            m.local,
            LocalState::Release {
                source: Source::Curseforge,
                project_id: "10".into(),
                release_id: "100".into(),
                version: "v100".into()
            }
        );
        assert!(!m.needs_search());
    }

    #[test]
    fn only_the_root_matching_is_high_and_the_newest_release_is_named() {
        let a = addon(&[("Timers", Some(1)), ("Timers_Edited", Some(9))], "Timers");
        let old = release("10", "100", &[("Timers", 1), ("Timers_Edited", 2)]);
        let new = release("10", "200", &[("Timers", 1), ("Timers_Edited", 3)]);
        let mut ev = Evidence {
            cf_hits: vec![hit("Timers", 1, &old), hit("Timers", 1, &new)],
            ..Evidence::default()
        };
        with_cf(&mut ev, "10", "Timers");
        let m = &decide(&[a], &ev, &ORDER)[0];
        assert_eq!(m.candidates[0].confidence, Confidence::High);
        assert_eq!(
            m.candidates[0].release.as_ref().map(|r| r.id.as_str()),
            Some("200")
        );
    }

    #[test]
    fn root_in_two_projects_is_ambiguous() {
        let a = addon(&[("Lib", Some(1))], "Lib");
        let mut ev = Evidence {
            cf_hits: vec![
                hit("Lib", 1, &release("10", "100", &[("Lib", 1)])),
                hit("Lib", 1, &release("20", "200", &[("Lib", 1)])),
            ],
            ..Evidence::default()
        };
        with_cf(&mut ev, "10", "Lib A");
        with_cf(&mut ev, "20", "Lib B");
        let m = &decide(&[a], &ev, &ORDER)[0];
        assert!(
            m.candidates
                .iter()
                .all(|c| c.confidence == Confidence::Medium)
        );
        assert_eq!(m.local, LocalState::Unknown);
        assert!(m.needs_search());
    }

    #[test]
    fn toc_id_with_a_collision_falls_back_to_the_projects_releases() {
        let mut a = addon(&[("Notes", Some(7))], "Notes");
        a.ids.curseforge = Some("14".into());
        let mut ev = Evidence::default();
        with_cf(&mut ev, "14", "Notes");
        ev.cf_releases.insert(
            "14".into(),
            vec![
                release("14", "300", &[("Notes", 6)]),
                release("14", "299", &[("Notes", 7)]),
            ],
        );
        let m = &decide(&[a], &ev, &ORDER)[0];
        assert_eq!(
            summary(m),
            vec![(
                Source::Curseforge,
                "14".into(),
                MatchedBy::Fingerprint,
                Confidence::Certain
            )]
        );
        assert!(matches!(&m.local, LocalState::Release { release_id, .. } if release_id == "299"));
    }

    #[test]
    fn toc_id_without_a_matching_release_is_modified_locally() {
        let mut a = addon(&[("Notes", Some(7))], "Notes");
        a.ids.curseforge = Some("14".into());
        let mut ev = Evidence::default();
        with_cf(&mut ev, "14", "Notes");
        ev.cf_releases
            .insert("14".into(), vec![release("14", "300", &[("Notes", 6)])]);
        let m = &decide(&[a.clone()], &ev, &ORDER)[0];
        assert_eq!(
            summary(m),
            vec![(
                Source::Curseforge,
                "14".into(),
                MatchedBy::TocId,
                Confidence::High
            )]
        );
        assert_eq!(
            m.local,
            LocalState::ModifiedLocally {
                source: Source::Curseforge,
                project_id: "14".into()
            }
        );

        // Without a fingerprint nothing can be said about the files.
        a.folders[0].fingerprint = None;
        assert_eq!(decide(&[a], &ev, &ORDER)[0].local, LocalState::Unknown);
    }

    #[test]
    fn toc_id_of_an_unknown_project_gives_nothing() {
        let mut a = addon(&[("Gone", Some(7))], "Gone");
        a.ids.curseforge = Some("404".into());
        let m = &decide(&[a], &Evidence::default(), &ORDER)[0];
        assert!(m.candidates.is_empty());
        assert!(m.needs_search());
    }

    #[test]
    fn wowinterface_by_toc_id_and_by_folders() {
        let mut a = addon(&[("Pins", None), ("Pins_Data", None)], "Pins");
        let mut ev = Evidence {
            wowi_folders: vec![ProjectFolders {
                project: project(Source::Wowinterface, "900", "Pins"),
                folders: vec!["pins".into(), "PINS_DATA".into()],
            }],
            ..Evidence::default()
        };
        let m = &decide(&[a.clone()], &ev, &ORDER)[0];
        assert_eq!(
            summary(m),
            vec![(
                Source::Wowinterface,
                "900".into(),
                MatchedBy::Folders,
                Confidence::High
            )]
        );

        // A second project containing the root folder makes both uncertain.
        ev.wowi_folders.push(ProjectFolders {
            project: project(Source::Wowinterface, "901", "Pins Fork"),
            folders: vec!["Pins".into(), "Pins_Data".into(), "Pins_Extra".into()],
        });
        let m = &decide(&[a.clone()], &ev, &ORDER)[0];
        assert!(
            m.candidates
                .iter()
                .all(|c| c.confidence == Confidence::Medium)
        );

        // The TOC's ID settles it.
        a.ids.wowinterface = Some("900".into());
        ev.wowi_projects
            .insert("900".into(), project(Source::Wowinterface, "900", "Pins"));
        let m = &decide(&[a], &ev, &ORDER)[0];
        assert_eq!(
            summary(m)[0],
            (
                Source::Wowinterface,
                "900".into(),
                MatchedBy::TocId,
                Confidence::High
            )
        );
        assert_eq!(m.candidates.len(), 2, "one entry per project");
    }

    #[test]
    fn name_search_results_rank_below_evidence() {
        let a = addon(&[("BossTimers", None)], "Boss Timers!");
        let mut ev = Evidence::default();
        ev.searched.insert(
            "BossTimers".into(),
            vec![
                project(Source::Curseforge, "1", "Boss Timers Classic"),
                project(Source::Wowinterface, "2", "boss-timers"),
            ],
        );
        let m = &decide(&[a], &ev, &ORDER)[0];
        assert_eq!(
            summary(m),
            vec![
                (
                    Source::Wowinterface,
                    "2".into(),
                    MatchedBy::Name,
                    Confidence::Medium
                ),
                (
                    Source::Curseforge,
                    "1".into(),
                    MatchedBy::Name,
                    Confidence::Low
                ),
            ]
        );
        assert!(m.confident().is_none());
        assert_eq!(m.proposals().len(), 1, "Low isn't proposed");
    }

    #[test]
    fn version_words_are_left_out_of_searches() {
        for word in [
            "v1.1.10",
            "1.2.3",
            "12.1.30-2-g8d4bd76",
            "r275",
            "(v2.0)",
            "V3.4",
        ] {
            assert!(is_version_word(word), "{word}");
        }
        for word in ["QuestieDB", "r", "rare", "v", "Version", "2D", "x.y"] {
            assert!(!is_version_word(word), "{word}");
        }
        let a = addon(&[("QuestieDB", None)], "QuestieDB v1.1.10");
        assert_eq!(search_text(&a), "QuestieDB");
        let only_version = addon(&[("Weird", None)], "v1.0");
        assert_eq!(
            search_text(&only_version),
            "Weird",
            "falls back to the folder name"
        );
    }

    #[test]
    fn exact_name_ignores_the_version_and_accepts_the_folder_name() {
        let a = addon(&[("QuestieDB", None)], "QuestieDB v1.1.10");
        let ev = Evidence {
            searched: HashMap::from([(
                "QuestieDB".to_owned(),
                vec![
                    project(Source::Curseforge, "1", "Guidelime: CatchUp"),
                    project(Source::Curseforge, "2", "QuestieDB"),
                ],
            )]),
            ..Evidence::default()
        };
        let m = &decide(&[a], &ev, &ORDER)[0];
        assert_eq!(
            summary(m),
            vec![
                (
                    Source::Curseforge,
                    "2".into(),
                    MatchedBy::Name,
                    Confidence::Medium
                ),
                (
                    Source::Curseforge,
                    "1".into(),
                    MatchedBy::Name,
                    Confidence::Low
                ),
            ]
        );
    }

    #[test]
    fn imported_records_are_high_confidence_per_source() {
        use crate::import::{ImportedRecord, Manager};
        let a = addon(
            &[("Cooldowns", None), ("Cooldowns_Config", None)],
            "Cooldowns",
        );
        let record = |ids: Vec<(Source, &str)>| ImportedRecord {
            manager: Manager::Wowup,
            game_dir: None,
            name: "Cooldowns".into(),
            folders: vec!["Cooldowns".into(), "Cooldowns_Config".into()],
            installed_version: Some("1.0".into()),
            ids: ids.into_iter().map(|(s, i)| (s, i.to_owned())).collect(),
            slugs: Vec::new(),
            url: Some("https://wowup.io/addons/1".into()),
            channel: Channel::Stable,
        };
        let mut ev = Evidence {
            imported: vec![
                record(vec![(Source::Wago, "abcDEF12"), (Source::Curseforge, "10")]),
                record(vec![(Source::Curseforge, "404")]),
            ],
            ..Evidence::default()
        };
        with_cf(&mut ev, "10", "Cooldowns");
        let m = &decide(&[a], &ev, &ORDER)[0];
        assert_eq!(
            summary(m),
            vec![
                (
                    Source::Curseforge,
                    "10".into(),
                    MatchedBy::Imported,
                    Confidence::High
                ),
                (
                    Source::Wago,
                    "abcDEF12".into(),
                    MatchedBy::Imported,
                    Confidence::High
                ),
            ],
            "the CurseForge ID unknown to the API is dropped"
        );
        assert_eq!(
            m.candidates[1].project.url.as_deref(),
            Some("https://addons.wago.io/addons/abcDEF12"),
            "not the recorded WowUp Hub link"
        );
        assert!(!m.needs_search());
    }

    #[test]
    fn imported_slugs_count_once_resolved() {
        use crate::import::{ImportedRecord, Manager};
        let frames = addon(&[("ExampleRaidFrames", None)], "Example Raid Frames");
        let elv = addon(&[("ElvUI", None)], "ElvUI");
        let gone = addon(&[("ExampleGone", None)], "Example Gone");
        let record = |name: &str, folder: &str, source: Source, slug: &str| ImportedRecord {
            manager: Manager::Cursebreaker,
            game_dir: None,
            name: name.into(),
            folders: vec![folder.into()],
            installed_version: None,
            ids: Vec::new(),
            slugs: vec![(source, slug.to_owned())],
            url: None,
            channel: Channel::Stable,
        };
        let project = |source: Source, id: &str| Project {
            source,
            id: id.into(),
            name: id.into(),
            summary: String::new(),
            authors: vec![],
            url: None,
            source_code_url: None,
            distribution: Distribution::Allowed,
            listing: Default::default(),
        };
        let mut ev = Evidence {
            imported: vec![
                record(
                    "Example Raid Frames",
                    "ExampleRaidFrames",
                    Source::Wago,
                    "example-raid-frames",
                ),
                record("ElvUI", "ElvUI", Source::Tukui, "elvui"),
                record("Example Gone", "ExampleGone", Source::Wago, "example-gone"),
            ],
            ..Evidence::default()
        };
        ev.wago_slugs.insert(
            "example-raid-frames".into(),
            project(Source::Wago, "exRaid01"),
        );
        ev.tukui_slugs
            .insert("elvui".into(), project(Source::Tukui, "-2"));
        let m = decide(&[frames, elv, gone], &ev, &ORDER);
        assert_eq!(
            summary(&m[0]),
            vec![(
                Source::Wago,
                "exRaid01".into(),
                MatchedBy::Imported,
                Confidence::High
            )],
            "the slug becomes the project's ID"
        );
        assert_eq!(
            summary(&m[1]),
            vec![(
                Source::Tukui,
                "-2".into(),
                MatchedBy::Imported,
                Confidence::High
            )]
        );
        assert!(m[2].candidates.is_empty(), "an unresolved slug is dropped");
    }

    #[test]
    fn slugs_are_looked_up_only_for_installed_addons() {
        use crate::import::{ImportedRecord, Manager};
        let record = |folder: &str, slug: &str| ImportedRecord {
            manager: Manager::Cursebreaker,
            game_dir: None,
            name: folder.into(),
            folders: vec![folder.into()],
            installed_version: None,
            ids: Vec::new(),
            slugs: vec![
                (Source::Wago, slug.to_owned()),
                (Source::Tukui, "elvui".into()),
            ],
            url: None,
            channel: Channel::Stable,
        };
        let imported = [
            record("ExampleA", "slug-a"),
            record("ExampleA", "slug-a"),
            record("NotInstalled", "slug-b"),
        ];
        let addons = [addon(&[("ExampleA", None)], "Example A")];
        assert_eq!(
            imported_slugs(Source::Wago, &addons, &imported),
            vec!["slug-a"]
        );
        assert_eq!(
            imported_slugs(Source::Tukui, &addons, &imported),
            vec!["elvui"]
        );
        let project = Project {
            source: Source::Wago,
            id: "exAmPl3a".into(),
            name: String::new(),
            summary: String::new(),
            authors: vec![],
            url: Some("https://addons.wago.io/addons/Example-Cooldowns/".into()),
            source_code_url: None,
            distribution: Distribution::Allowed,
            listing: Default::default(),
        };
        assert!(wago_slug_names(&project, "example-cooldowns"));
        assert!(wago_slug_names(&project, "exAmPl3a"));
        assert!(!wago_slug_names(&project, "example"));
    }

    #[test]
    fn a_record_merely_listing_the_folder_is_only_low() {
        use crate::import::{ImportedRecord, Manager};
        let db = addon(&[("QuestieDB", None)], "QuestieDB v1.1.10");
        let details = addon(&[("Details", None)], "Details");
        let record = |name: &str, folders: &[&str], id: &str| ImportedRecord {
            manager: Manager::WowupCf,
            game_dir: None,
            name: name.into(),
            folders: folders.iter().map(|f| (*f).to_owned()).collect(),
            installed_version: None,
            ids: vec![(Source::Wago, id.to_owned())],
            slugs: Vec::new(),
            url: None,
            channel: Channel::Stable,
        };
        let ev = Evidence {
            imported: vec![
                record("Questie", &["Questie", "QuestieDB", "QuestieTrace"], "q"),
                record(
                    "Details! Damage Meter",
                    &["Details", "Details_Streamer"],
                    "d",
                ),
            ],
            ..Evidence::default()
        };
        let m = decide(&[db, details], &ev, &ORDER);
        assert_eq!(
            m[0].candidates[0].confidence,
            Confidence::Low,
            "Questie's record"
        );
        assert_eq!(
            m[1].candidates[0].confidence,
            Confidence::High,
            "name contains the folder"
        );
    }

    fn named_record(
        manager: crate::import::Manager,
        source: Source,
        id: &str,
    ) -> crate::import::ImportedRecord {
        crate::import::ImportedRecord {
            manager,
            game_dir: None,
            name: "Cooldowns".into(),
            folders: vec!["Cooldowns".into()],
            installed_version: None,
            ids: vec![(source, id.to_owned())],
            slugs: Vec::new(),
            url: None,
            channel: Channel::Stable,
        }
    }

    /// Two managers name different projects on one source, as strongly (#218): both are
    /// proposed, below High, so the user picks.
    #[test]
    fn conflicting_records_on_one_source_are_all_proposed_and_contested() {
        use crate::import::Manager;
        let mut a = addon(&[("Cooldowns", None)], "Cooldowns");
        a.ids.wowinterface = Some("20".into());
        let mut ev = Evidence {
            imported: vec![
                named_record(Manager::Wowup, Source::Github, "old/cooldowns"),
                named_record(Manager::Instawow, Source::Github, "fork/cooldowns"),
            ],
            ..Evidence::default()
        };
        ev.wowi_projects.insert(
            "20".into(),
            project(Source::Wowinterface, "20", "Cooldowns"),
        );
        let m = &decide(&[a], &ev, &ORDER)[0];
        assert_eq!(
            summary(m),
            vec![
                (
                    Source::Wowinterface,
                    "20".into(),
                    MatchedBy::TocId,
                    Confidence::High
                ),
                (
                    Source::Github,
                    "old/cooldowns".into(),
                    MatchedBy::Imported,
                    Confidence::Medium
                ),
                (
                    Source::Github,
                    "fork/cooldowns".into(),
                    MatchedBy::Imported,
                    Confidence::Medium
                ),
            ],
            "the uncontested source keeps its confidence"
        );
        assert!(m.is_contested(Source::Github));
        assert!(!m.is_contested(Source::Wowinterface));
        let proposed: Vec<(Source, &str)> = m
            .proposals()
            .iter()
            .map(|c| (c.source, c.project.id.as_str()))
            .collect();
        assert_eq!(
            proposed,
            vec![
                (Source::Wowinterface, "20"),
                (Source::Github, "old/cooldowns"),
                (Source::Github, "fork/cooldowns"),
            ],
            "both GitHub projects are proposed"
        );

        // The same project from both managers is no conflict.
        let a = addon(&[("Cooldowns", None)], "Cooldowns");
        let ev = Evidence {
            imported: vec![
                named_record(Manager::Wowup, Source::Github, "old/cooldowns"),
                named_record(Manager::Instawow, Source::Github, "old/cooldowns"),
            ],
            ..Evidence::default()
        };
        let m = &decide(&[a], &ev, &ORDER)[0];
        assert!(m.contested.is_empty());
        assert_eq!(m.proposals().len(), 1);
        assert_eq!(m.proposals()[0].confidence, Confidence::High);
    }

    /// Files that are exactly one project's release settle a conflict on that source.
    #[test]
    fn a_certain_match_settles_conflicting_records() {
        use crate::import::Manager;
        let a = addon(&[("Cooldowns", Some(7))], "Cooldowns");
        let r = release("10", "100", &[("Cooldowns", 7)]);
        let mut ev = Evidence {
            cf_hits: vec![hit("Cooldowns", 7, &r)],
            imported: vec![
                named_record(Manager::Wowup, Source::Curseforge, "11"),
                named_record(Manager::CurseforgeApp, Source::Curseforge, "12"),
            ],
            ..Evidence::default()
        };
        with_cf(&mut ev, "10", "Cooldowns");
        with_cf(&mut ev, "11", "Cooldowns Classic");
        with_cf(&mut ev, "12", "Cooldowns Old");
        let m = &decide(&[a], &ev, &ORDER)[0];
        assert!(m.contested.is_empty());
        assert_eq!(m.candidates[0].confidence, Confidence::Certain);
        let proposed: Vec<&str> = m
            .proposals()
            .iter()
            .map(|c| c.project.id.as_str())
            .collect();
        assert_eq!(proposed, vec!["10"], "one proposal per source again");
    }

    fn wago_hit(folder: &str, project_id: &str, release_id: &str) -> WagoHit {
        WagoHit {
            folder: folder.to_owned(),
            project: project(Source::Wago, project_id, "Cooldowns"),
            release: release(project_id, release_id, &[]),
            latest: vec![],
            curseforge_id: None,
            wowinterface_id: None,
        }
    }

    fn hashed(folders: &[&str]) -> AddonInput {
        let mut a = addon(
            &folders.iter().map(|f| (*f, None)).collect::<Vec<_>>(),
            "Cooldowns",
        );
        for f in &mut a.folders {
            f.wago_hash = Some(format!("hash-of-{}", f.name));
        }
        a
    }

    #[test]
    fn wago_hits_on_every_folder_are_certain() {
        let a = hashed(&["Cooldowns", "Cooldowns_Config"]);
        let ev = Evidence {
            wago_hits: vec![
                wago_hit("Cooldowns", "wAg0", "r1"),
                wago_hit("Cooldowns_Config", "wAg0", "r1"),
            ],
            ..Evidence::default()
        };
        let m = &decide(std::slice::from_ref(&a), &ev, &ORDER)[0];
        assert_eq!(
            summary(m),
            vec![(
                Source::Wago,
                "wAg0".into(),
                MatchedBy::Fingerprint,
                Confidence::Certain
            )]
        );
        assert!(
            matches!(&m.local, LocalState::Release { source: Source::Wago, release_id, .. } if release_id == "r1")
        );

        let only_root = Evidence {
            wago_hits: vec![wago_hit("Cooldowns", "wAg0", "r1")],
            ..Evidence::default()
        };
        assert_eq!(
            decide(&[a], &only_root, &ORDER)[0].candidates[0].confidence,
            Confidence::High
        );
    }

    #[test]
    fn a_wago_build_is_not_modified_locally_just_because_curseforge_differs() {
        // The TOC names a CurseForge project whose releases don't have these files (a Wago
        // build), but Wago recognises them.
        let mut a = hashed(&["Cooldowns"]);
        a.folders[0].fingerprint = Some(7);
        a.ids.curseforge = Some("14".into());
        let mut ev = Evidence {
            wago_hits: vec![wago_hit("Cooldowns", "wAg0", "r1")],
            ..Evidence::default()
        };
        with_cf(&mut ev, "14", "Cooldowns");
        ev.cf_releases
            .insert("14".into(), vec![release("14", "300", &[("Cooldowns", 6)])]);
        let m = &decide(&[a.clone()], &ev, &ORDER)[0];
        assert!(
            matches!(
                &m.local,
                LocalState::Release {
                    source: Source::Wago,
                    ..
                }
            ),
            "{:?}",
            m.local
        );

        // Without the Wago hit, it is modified locally (as far as CurseForge can tell).
        ev.wago_hits.clear();
        assert_eq!(
            decide(&[a], &ev, &ORDER)[0].local,
            LocalState::ModifiedLocally {
                source: Source::Curseforge,
                project_id: "14".into()
            }
        );
    }

    #[test]
    fn equal_confidence_follows_the_users_source_order() {
        let mut a = addon(&[("Addon", Some(1))], "Addon");
        a.ids.curseforge = Some("10".into());
        a.ids.wowinterface = Some("20".into());
        let mut ev = Evidence::default();
        with_cf(&mut ev, "10", "Addon");
        ev.wowi_projects
            .insert("20".into(), project(Source::Wowinterface, "20", "Addon"));
        let wowi_first = [Source::Wowinterface, Source::Curseforge];
        let m = &decide(&[a.clone()], &ev, &wowi_first)[0];
        assert_eq!(m.candidates[0].source, Source::Wowinterface);
        let m = &decide(&[a], &ev, &ORDER)[0];
        assert_eq!(m.candidates[0].source, Source::Curseforge);
        assert_eq!(m.proposals().len(), 2, "one proposal per source");
    }

    #[test]
    fn withheld_matches_still_ask_for_alternatives() {
        let a = addon(&[("Meters", Some(5))], "Meters");
        let r = release("30", "300", &[("Meters", 5)]);
        let mut ev = Evidence {
            cf_hits: vec![hit("Meters", 5, &r)],
            ..Evidence::default()
        };
        let mut withheld = project(Source::Curseforge, "30", "Meters");
        withheld.distribution = Distribution::Withheld;
        withheld.source_code_url = Some("https://github.com/example/meters".into());
        ev.cf_projects.insert("30".into(), withheld);
        let m = &decide(&[a], &ev, &ORDER)[0];
        assert_eq!(m.candidates[0].confidence, Confidence::Certain);
        assert!(m.candidates[0].withheld());
        assert!(m.needs_search(), "look for the addon on other sources");
        assert_eq!(
            m.source_code_hints,
            vec!["https://github.com/example/meters"]
        );
    }
}

#[cfg(test)]
mod flow {
    use super::*;
    use addonium_sources::Secret;
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    fn fixture(source: &str, name: &str) -> serde_json::Value {
        let path = format!(
            "{}/../../fixtures/sources/{source}/{name}",
            env!("CARGO_MANIFEST_DIR")
        );
        serde_json::from_str(&std::fs::read_to_string(&path).expect("fixture")).expect("json")
    }

    fn input(addon: &str, folders: &[(&str, Option<u32>)], ids: SourceIdList) -> AddonInput {
        AddonInput {
            addon: addon.to_owned(),
            title: addon.to_owned(),
            folders: folders
                .iter()
                .map(|(n, fp)| FolderInput {
                    name: (*n).to_owned(),
                    fingerprint: *fp,
                    wago_hash: None,
                })
                .collect(),
            ids,
        }
    }

    /// A check's input for an addon that was hashed (not left out as an untouched install).
    pub(crate) fn checked(input: AddonInput, toc_version: Option<&str>) -> crate::CheckAddon {
        crate::CheckAddon {
            input,
            toc_version: toc_version.map(str::to_owned),
            unchanged_since_install: false,
            matches_installed_record: false,
        }
    }

    /// Slugs other managers recorded resolve through the sources that are on: Wago by its
    /// details endpoint, Tukui from its list. A slug Wago doesn't know is dropped.
    #[tokio::test]
    async fn imported_slugs_resolve_through_the_sources() {
        use crate::import::{ImportedRecord, Manager};
        let wago_server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/api/external/addons/_match"))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(serde_json::json!({ "addons": [] })),
            )
            .mount(&wago_server)
            .await;
        Mock::given(method("GET"))
            .and(path("/api/external/addons/example-cooldowns"))
            .respond_with(ResponseTemplate::new(200).set_body_json(fixture("wago", "addon.json")))
            .expect(1)
            .mount(&wago_server)
            .await;
        Mock::given(method("GET"))
            .and(path("/api/external/addons/_search"))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(serde_json::json!({ "data": [] })),
            )
            .mount(&wago_server)
            .await;
        Mock::given(method("GET"))
            .and(path("/api/external/addons/example-gone"))
            .respond_with(ResponseTemplate::new(404))
            .mount(&wago_server)
            .await;
        let tukui_server = MockServer::start().await;
        Mock::given(path("/v1/addons"))
            .respond_with(ResponseTemplate::new(200).set_body_json(fixture("tukui", "addons.json")))
            .mount(&tukui_server)
            .await;
        let clients = Clients {
            curseforge: None,
            wowinterface: None,
            github: None,
            wago: Some(
                Wago::with_base_url(&wago_server.uri(), &Secret::new("synthetic-key-123"))
                    .expect("wago"),
            ),
            tukui: Some(Tukui::with_base_url(&tukui_server.uri()).expect("tukui")),
            gitlab: None,
        };
        let record = |name: &str, folder: &str, source: Source, slug: &str| ImportedRecord {
            manager: Manager::Cursebreaker,
            game_dir: None,
            name: name.into(),
            folders: vec![folder.into()],
            installed_version: None,
            ids: Vec::new(),
            slugs: vec![(source, slug.to_owned())],
            url: None,
            channel: addonium_core::Channel::Stable,
        };
        let imported = [
            record(
                "Example Cooldowns",
                "ExampleCooldowns",
                Source::Wago,
                "example-cooldowns",
            ),
            record("ExampleUI", "ExampleUI", Source::Tukui, "exampleui"),
            record("Example Gone", "ExampleGone", Source::Wago, "example-gone"),
            // Not installed: never looked up (the mock would answer 404 to anything else).
            record("Elsewhere", "Elsewhere", Source::Wago, "elsewhere"),
        ];
        let addons = [
            input(
                "Example Cooldowns",
                &[("ExampleCooldowns", None)],
                SourceIdList::default(),
            ),
            input("ExampleUI", &[("ExampleUI", None)], SourceIdList::default()),
            input(
                "Example Gone",
                &[("ExampleGone", None)],
                SourceIdList::default(),
            ),
        ];
        let report = match_addons(
            &clients,
            ClientFamily::Retail,
            &addons,
            &imported,
            &addonium_core::DEFAULT_SOURCE_ORDER,
        )
        .await;
        assert!(report.failures.is_empty(), "{:?}", report.failures);
        let imported_candidates = |i: usize| {
            report.matches[i]
                .candidates
                .iter()
                .filter(|c| c.matched_by == MatchedBy::Imported)
                .map(|c| (c.source, c.project.id.clone()))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            imported_candidates(0),
            vec![(Source::Wago, "exAmPl3a".to_owned())]
        );
        assert_eq!(
            imported_candidates(1),
            vec![(Source::Tukui, "-2".to_owned())]
        );
        assert!(imported_candidates(2).is_empty(), "unknown slug dropped");
        let asked: Vec<String> = wago_server
            .received_requests()
            .await
            .expect("requests")
            .iter()
            .map(|r| r.url.path().to_owned())
            .collect();
        assert!(
            !asked.iter().any(|p| p.ends_with("/elsewhere")),
            "{asked:?}"
        );
    }

    async fn wowi_server() -> MockServer {
        let server = MockServer::start().await;
        Mock::given(path("/v4/game/WOW/filelist.json"))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(fixture("wowinterface", "filelist.json")),
            )
            .mount(&server)
            .await;
        server
    }

    #[tokio::test]
    async fn collision_fallback_through_the_real_client() {
        let cf_server = MockServer::start().await;
        // The lookup finds nothing (as when a collision hides the file)…
        Mock::given(method("POST"))
            .and(path("/v1/fingerprints/1"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "data": { "exactMatches": [], "partialMatches": [] }
            })))
            .mount(&cf_server)
            .await;
        Mock::given(method("POST"))
            .and(path("/v1/mods"))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(fixture("curseforge", "mods.json")),
            )
            .mount(&cf_server)
            .await;
        // …so the TOC's project is checked release by release.
        Mock::given(path("/v1/mods/900101/files"))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(fixture("curseforge", "files.json")),
            )
            .expect(1)
            .mount(&cf_server)
            .await;
        let clients = Clients {
            github: None,
            tukui: None,
            curseforge: Some(
                Curseforge::with_base_url(&cf_server.uri(), Secret::new("synthetic-key-123"))
                    .expect("cf"),
            ),
            wowinterface: None,
            wago: None,
            gitlab: None,
        };
        let addons = [input(
            "ExampleBossTimers",
            &[
                ("ExampleBossTimers", Some(111)),
                ("ExampleBossTimers_Options", Some(222)),
            ],
            SourceIdList {
                curseforge: Some("900101".into()),
                ..SourceIdList::default()
            },
        )];
        let report = match_addons(
            &clients,
            ClientFamily::Forever,
            &addons,
            &[],
            &addonium_core::DEFAULT_SOURCE_ORDER,
        )
        .await;
        assert!(report.failures.is_empty(), "{:?}", report.failures);
        let m = &report.matches[0];
        let best = m.confident().expect("confident");
        assert_eq!(
            (best.project.id.as_str(), best.confidence, best.matched_by),
            ("900101", Confidence::Certain, MatchedBy::Fingerprint)
        );
        // files.json: 111/222 are in every release; the newest available one is named.
        assert!(
            matches!(&m.local, LocalState::Release { project_id, .. } if project_id == "900101")
        );
    }

    #[tokio::test]
    async fn a_check_reports_each_addon_as_it_goes() {
        let cf_server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/v1/fingerprints/1"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "data": { "exactMatches": [], "partialMatches": [] }
            })))
            .mount(&cf_server)
            .await;
        Mock::given(method("POST"))
            .and(path("/v1/mods"))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(fixture("curseforge", "mods.json")),
            )
            .mount(&cf_server)
            .await;
        Mock::given(path("/v1/mods/900101/files"))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(fixture("curseforge", "files.json")),
            )
            .mount(&cf_server)
            .await;
        let clients = Clients {
            github: None,
            tukui: None,
            curseforge: Some(
                Curseforge::with_base_url(&cf_server.uri(), Secret::new("synthetic-key-123"))
                    .expect("cf"),
            ),
            wowinterface: None,
            wago: None,
            gitlab: None,
        };
        let addons = [checked(
            input(
                "ExampleBossTimers",
                &[
                    ("ExampleBossTimers", Some(111)),
                    ("ExampleBossTimers_Options", Some(222)),
                ],
                SourceIdList {
                    curseforge: Some("900101".into()),
                    ..SourceIdList::default()
                },
            ),
            None,
        )];
        let seen = std::sync::Mutex::new(Vec::new());
        let run = crate::check(
            &clients,
            crate::CheckScope {
                game_folder: "_retail_",
                family: ClientFamily::Forever,
                addons: &addons,
                imported: &[],
                order: &addonium_core::DEFAULT_SOURCE_ORDER,
                mappings: &[],
                installed: &[],
                hash_addon: &|_| None,
            },
            &|p| seen.lock().expect("lock").push(p),
        )
        .await;
        let seen = seen.into_inner().expect("lock");
        // Matched first, its release lookup still under way; then again once it returned.
        assert_eq!(
            seen.iter().map(|p| p.pending).collect::<Vec<_>>(),
            vec![true, false]
        );
        assert_eq!(seen[0].review.preselected, Some(Source::Curseforge));
        assert!(seen[0].review.prepared_updates.is_empty());
        assert_eq!(seen[1].review.prepared_updates.len(), 3, "one per channel");
        // The last message matches the final result.
        assert_eq!(seen[1].review, run.reviews[0]);
    }

    /// The TOC names a CurseForge project with no release for this game version and a
    /// WoWInterface one that has one: CurseForge comes first in the order, but WoWInterface is
    /// preselected once CurseForge's releases show none fit, and its releases are fetched (#229).
    #[tokio::test]
    async fn a_project_without_a_release_hands_over_to_the_next_source() {
        let cf_server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/v1/fingerprints/1"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "data": { "exactMatches": [], "partialMatches": [] }
            })))
            .mount(&cf_server)
            .await;
        Mock::given(method("POST"))
            .and(path("/v1/mods"))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(fixture("curseforge", "mods.json")),
            )
            .mount(&cf_server)
            .await;
        Mock::given(path("/v1/mods/900101/files"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "data": [], "pagination": { "index": 0, "pageSize": 50, "resultCount": 0, "totalCount": 0 }
            })))
            .mount(&cf_server)
            .await;
        let wowi = wowi_server().await;
        Mock::given(path("/v4/game/WOW/filedetails/90001.json"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_json(fixture("wowinterface", "filedetails.json")),
            )
            .expect(1..)
            .mount(&wowi)
            .await;
        let clients = Clients {
            github: None,
            tukui: None,
            curseforge: Some(
                Curseforge::with_base_url(&cf_server.uri(), Secret::new("synthetic-key-123"))
                    .expect("cf"),
            ),
            wowinterface: Some(Wowinterface::with_base_url(&wowi.uri()).expect("wowi")),
            wago: None,
            gitlab: None,
        };
        let addons = [checked(
            input(
                "ExampleMapPins",
                &[("ExampleMapPins", Some(111)), ("ExampleMapPins_Data", None)],
                SourceIdList {
                    curseforge: Some("900101".into()),
                    wowinterface: Some("90001".into()),
                    ..SourceIdList::default()
                },
            ),
            Some("r1-old"),
        )];
        let run = crate::check(
            &clients,
            crate::CheckScope {
                game_folder: "_retail_",
                family: ClientFamily::Retail,
                addons: &addons,
                imported: &[],
                order: &addonium_core::DEFAULT_SOURCE_ORDER,
                mappings: &[],
                installed: &[],
                hash_addon: &|_| None,
            },
            &|_| {},
        )
        .await;
        let r = &run.reviews[0];
        assert!(run.failures.is_empty(), "{:?}", run.failures);
        assert_eq!(r.no_release, vec![Source::Curseforge]);
        assert_eq!(r.preselected, Some(Source::Wowinterface));
        assert!(
            r.prepared_updates
                .iter()
                .any(|u| u.source == Source::Wowinterface
                    && u.channel == addonium_core::Channel::Stable
                    && u.latest.is_some()),
            "{:?}",
            r.prepared_updates
        );
    }

    /// A WoWInterface addon has no fingerprints, and its TOC version ("r1-old") says nothing
    /// about the source's "2.4.0". What Addonium recorded at install decides instead.
    #[tokio::test]
    async fn a_recorded_install_counts_as_the_installed_release() {
        let wowi = wowi_server().await;
        Mock::given(path("/v4/game/WOW/filedetails/90001.json"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_json(fixture("wowinterface", "filedetails.json")),
            )
            .mount(&wowi)
            .await;
        let clients = Clients {
            github: None,
            tukui: None,
            curseforge: None,
            wowinterface: Some(Wowinterface::with_base_url(&wowi.uri()).expect("wowi")),
            wago: None,
            gitlab: None,
        };
        let pins = |as_recorded: bool| crate::CheckAddon {
            matches_installed_record: as_recorded,
            ..checked(
                input(
                    "ExampleMapPins",
                    &[("ExampleMapPins", None), ("ExampleMapPins_Data", None)],
                    SourceIdList::default(),
                ),
                Some("r1-old"),
            )
        };
        let mapping = addonium_core::Mapping {
            game_folder: "_retail_".into(),
            addon: "ExampleMapPins".into(),
            source: Source::Wowinterface,
            project_id: "90001".into(),
            channel: addonium_core::Channel::Stable,
            matched_by: MatchedBy::User,
            confirmed: true,
        };
        let record = |toc_version: &str| addonium_core::InstalledRelease {
            game_folder: "_retail_".into(),
            addon: "ExampleMapPins".into(),
            source: Source::Wowinterface,
            project_id: "90001".into(),
            release_id: "0123456789abcdef0123456789abcdef".into(),
            version: "2.4.0".into(),
            folders: vec!["ExampleMapPins".into(), "ExampleMapPins_Data".into()],
            toc_version: Some(toc_version.into()),
            installed_ms: 0.0,
            previous_release_id: None,
            previous_version: None,
        };
        let review = |installed: Vec<addonium_core::InstalledRelease>, as_recorded: bool| {
            let (clients, mapping) = (&clients, &mapping);
            let addons = [pins(as_recorded)];
            async move {
                let run = crate::check(
                    clients,
                    crate::CheckScope {
                        game_folder: "_retail_",
                        family: ClientFamily::Retail,
                        addons: &addons,
                        imported: &[],
                        order: &addonium_core::DEFAULT_SOURCE_ORDER,
                        mappings: std::slice::from_ref(mapping),
                        installed: &installed,
                        hash_addon: &|_| None,
                    },
                    &|_| {},
                )
                .await;
                let r = run.reviews.into_iter().next().expect("one review");
                (r.local, r.update.map(|u| u.status))
            }
        };
        assert_eq!(
            review(vec![], false).await,
            (
                addonium_core::LocalStatus::Unknown,
                Some(addonium_core::UpdateStatus::UpdateAvailable)
            ),
            "by version text alone"
        );
        assert_eq!(
            review(vec![record("r1-old")], true).await,
            (
                addonium_core::LocalStatus::Release {
                    source: Source::Wowinterface,
                    version: "2.4.0".into()
                },
                Some(addonium_core::UpdateStatus::UpToDate)
            ),
            "untouched since the install: the record names the release"
        );
        assert_eq!(
            review(vec![record("r1-old")], false).await,
            (
                addonium_core::LocalStatus::ModifiedLocally,
                Some(addonium_core::UpdateStatus::Unknown)
            ),
            "the same TOC version, but the files changed since the install (#215)"
        );
        assert_eq!(
            review(vec![record("changed since")], false).await,
            (
                addonium_core::LocalStatus::Unknown,
                Some(addonium_core::UpdateStatus::UpdateAvailable)
            ),
            "another TOC version: the record no longer counts, so by version text"
        );
    }

    /// A CurseForge server with the example project, its releases and, if `fingerprints`, the
    /// fingerprint endpoint (else that endpoint must not be called).
    async fn cf_server(fingerprints: bool) -> MockServer {
        let server = MockServer::start().await;
        let lookups = Mock::given(method("POST")).and(path("/v1/fingerprints/1"));
        if fingerprints {
            lookups
                .respond_with(
                    ResponseTemplate::new(200)
                        .set_body_json(fixture("curseforge", "fingerprints.json")),
                )
                .mount(&server)
                .await;
        } else {
            lookups
                .respond_with(ResponseTemplate::new(500))
                .expect(0)
                .mount(&server)
                .await;
        }
        Mock::given(method("POST"))
            .and(path("/v1/mods"))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(fixture("curseforge", "mods.json")),
            )
            .mount(&server)
            .await;
        Mock::given(path("/v1/mods/900101/files"))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(fixture("curseforge", "files.json")),
            )
            .mount(&server)
            .await;
        server
    }

    fn cf_only(server: &MockServer) -> Clients {
        Clients {
            github: None,
            tukui: None,
            curseforge: Some(
                Curseforge::with_base_url(&server.uri(), Secret::new("synthetic-key-123"))
                    .expect("cf"),
            ),
            wowinterface: None,
            wago: None,
            gitlab: None,
        }
    }

    fn timers(root_fp: Option<u32>) -> AddonInput {
        input(
            "ExampleBossTimers",
            &[
                ("ExampleBossTimers", root_fp),
                ("ExampleBossTimers_Options", root_fp.map(|_| 222)),
            ],
            SourceIdList {
                curseforge: Some("900101".into()),
                ..SourceIdList::default()
            },
        )
    }

    fn confirmed_timers() -> addonium_core::Mapping {
        addonium_core::Mapping {
            game_folder: "_retail_".into(),
            addon: "ExampleBossTimers".into(),
            source: Source::Curseforge,
            project_id: "900101".into(),
            channel: addonium_core::Channel::Stable,
            matched_by: MatchedBy::User,
            confirmed: true,
        }
    }

    async fn check_one(
        clients: &Clients,
        addon: crate::CheckAddon,
        installed: &[addonium_core::InstalledRelease],
    ) -> crate::CheckRun {
        crate::check(
            clients,
            crate::CheckScope {
                game_folder: "_retail_",
                family: ClientFamily::Forever,
                addons: &[addon],
                imported: &[],
                order: &addonium_core::DEFAULT_SOURCE_ORDER,
                mappings: &[confirmed_timers()],
                installed,
                hash_addon: &|_| None,
            },
            &|_| {},
        )
        .await
    }

    async fn fingerprint_lookups(server: &MockServer) -> usize {
        server
            .received_requests()
            .await
            .expect("recorded")
            .iter()
            .filter(|r| r.url.path().starts_with("/v1/fingerprints"))
            .count()
    }

    /// The confirmed project's releases list each folder's fingerprint: they name the installed
    /// release, with no fingerprint lookup and no matching (#166).
    #[tokio::test]
    async fn a_confirmed_addon_skips_matching() {
        let server = cf_server(false).await;
        let run = check_one(&cf_only(&server), checked(timers(Some(111)), None), &[]).await;
        assert!(run.failures.is_empty(), "{:?}", run.failures);
        let r = &run.reviews[0];
        assert!(matches!(
            &r.local,
            addonium_core::LocalStatus::Release {
                source: Source::Curseforge,
                ..
            }
        ));
        assert_eq!(
            r.update.as_ref().map(|u| u.status),
            Some(addonium_core::UpdateStatus::UpToDate)
        );
        // Still shown as its project, for the source menu and links.
        assert_eq!(
            r.proposals
                .iter()
                .map(|p| (p.name.as_str(), p.confidence))
                .collect::<Vec<_>>(),
            vec![("Example Boss Timers", Confidence::Certain)]
        );
        assert_eq!(fingerprint_lookups(&server).await, 0);
    }

    /// Files no recent release has: modified, or older than the list. Matching tells which, as
    /// before.
    #[tokio::test]
    async fn a_confirmed_addon_with_unknown_files_is_matched() {
        let server = cf_server(true).await;
        let run = check_one(&cf_only(&server), checked(timers(Some(999)), None), &[]).await;
        assert!(run.failures.is_empty(), "{:?}", run.failures);
        assert_eq!(
            run.reviews[0].local,
            addonium_core::LocalStatus::ModifiedLocally
        );
        assert_eq!(
            run.reviews[0].update.as_ref().map(|u| u.status),
            Some(addonium_core::UpdateStatus::Unknown),
            "never \"up to date\" from files nobody recognises"
        );
        assert_eq!(fingerprint_lookups(&server).await, 1);
    }

    /// Untouched since Addonium installed it: the record names the release, without hashes.
    #[tokio::test]
    async fn an_untouched_install_needs_no_hashes_or_matching() {
        let server = cf_server(false).await;
        let record = addonium_core::InstalledRelease {
            game_folder: "_retail_".into(),
            addon: "ExampleBossTimers".into(),
            source: Source::Curseforge,
            project_id: "900101".into(),
            release_id: "800001".into(),
            version: "1.9.0".into(),
            folders: vec![
                "ExampleBossTimers".into(),
                "ExampleBossTimers_Options".into(),
            ],
            toc_version: Some("1.9.0".into()),
            installed_ms: 0.0,
            previous_release_id: None,
            previous_version: None,
        };
        let untouched = crate::CheckAddon {
            unchanged_since_install: true,
            matches_installed_record: true,
            ..checked(timers(None), Some("1.9.0"))
        };
        let run = check_one(&cf_only(&server), untouched, std::slice::from_ref(&record)).await;
        let r = &run.reviews[0];
        assert_eq!(
            r.local,
            addonium_core::LocalStatus::Release {
                source: Source::Curseforge,
                version: "1.9.0".into()
            }
        );
        assert_eq!(
            r.update.as_ref().map(|u| u.status),
            Some(addonium_core::UpdateStatus::UpdateAvailable)
        );
        assert_eq!(fingerprint_lookups(&server).await, 0);
    }

    /// An exact match that names an untouched install's folder needs that folder's hashes to
    /// group them: they're computed then.
    #[tokio::test]
    async fn release_groups_hash_untouched_installs_they_name() {
        let server = cf_server(true).await;
        let root = |root_fp: Option<u32>| {
            input(
                "ExampleBossTimers",
                &[("ExampleBossTimers", root_fp)],
                SourceIdList {
                    curseforge: Some("900101".into()),
                    ..SourceIdList::default()
                },
            )
        };
        let addons = [
            crate::CheckAddon {
                unchanged_since_install: true,
                matches_installed_record: true,
                ..checked(root(None), Some("2.0.0"))
            },
            checked(
                input(
                    "ExampleBossTimers_Options",
                    &[("ExampleBossTimers_Options", Some(222))],
                    SourceIdList::default(),
                ),
                None,
            ),
        ];
        let record = addonium_core::InstalledRelease {
            game_folder: "_retail_".into(),
            addon: "ExampleBossTimers".into(),
            source: Source::Curseforge,
            project_id: "900101".into(),
            release_id: "800003".into(),
            version: "2.0.0".into(),
            folders: vec!["ExampleBossTimers".into()],
            toc_version: Some("2.0.0".into()),
            installed_ms: 0.0,
            previous_release_id: None,
            previous_version: None,
        };
        let asked = std::sync::Mutex::new(Vec::new());
        let hash_addon = |addon: &str| {
            asked.lock().expect("lock").push(addon.to_owned());
            Some(root(Some(111)))
        };
        let run = crate::check(
            &cf_only(&server),
            crate::CheckScope {
                game_folder: "_retail_",
                family: ClientFamily::Forever,
                addons: &addons,
                imported: &[],
                order: &addonium_core::DEFAULT_SOURCE_ORDER,
                mappings: &[confirmed_timers()],
                installed: std::slice::from_ref(&record),
                hash_addon: &hash_addon,
            },
            &|_| {},
        )
        .await;
        assert_eq!(
            asked.into_inner().expect("lock"),
            vec!["ExampleBossTimers".to_owned()]
        );
        assert_eq!(
            run.groups,
            vec![crate::ReleaseGroup {
                root: "ExampleBossTimers".into(),
                members: vec!["ExampleBossTimers_Options".into()],
            }]
        );
    }

    #[tokio::test]
    async fn a_failing_source_degrades_only_itself() {
        let cf_server = MockServer::start().await;
        Mock::given(method("POST"))
            .respond_with(ResponseTemplate::new(403))
            .mount(&cf_server)
            .await;
        let wowi = wowi_server().await;
        let clients = Clients {
            github: None,
            tukui: None,
            curseforge: Some(
                Curseforge::with_base_url(&cf_server.uri(), Secret::new("synthetic-key-123"))
                    .expect("cf"),
            ),
            wowinterface: Some(Wowinterface::with_base_url(&wowi.uri()).expect("wowi")),
            wago: None,
            gitlab: None,
        };
        let addons = [
            input(
                "ExampleMapPins",
                &[
                    ("ExampleMapPins", Some(1)),
                    ("ExampleMapPins_Data", Some(2)),
                ],
                SourceIdList::default(),
            ),
            input(
                "Example Classic Only",
                &[("Nothing", None)],
                SourceIdList::default(),
            ),
        ];
        let report = match_addons(
            &clients,
            ClientFamily::Vanilla,
            &addons,
            &[],
            &addonium_core::DEFAULT_SOURCE_ORDER,
        )
        .await;
        assert_eq!(
            report.failures,
            vec![(Source::Curseforge, SourceError::Unauthorized)],
            "reported once; CurseForge isn't searched after failing"
        );
        let pins = &report.matches[0];
        assert_eq!(
            pins.confident()
                .map(|c| (c.source, c.project.id.as_str(), c.matched_by)),
            Some((Source::Wowinterface, "90001", MatchedBy::Folders))
        );
        // The unmatched addon was searched on WoWInterface by its title.
        let other = &report.matches[1];
        assert_eq!(
            other
                .candidates
                .first()
                .map(|c| (c.project.id.as_str(), c.matched_by, c.confidence)),
            Some(("90002", MatchedBy::Name, Confidence::Medium))
        );
        assert_eq!(
            cf_server.received_requests().await.expect("recorded").len(),
            1,
            "a rejected key isn't retried"
        );
    }
}
