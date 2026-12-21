//! WoWInterface (`api.mmoui.com`, the public "MMOUI" API). No key needed.
//!
//! - **One current file per project.** WoWInterface has no release history or channels, so
//!   [`SourceClient::releases`] returns at most one stable release.
//! - **Compatibility and folders come from the file list** (`filelist.json`, about 4 MB, every
//!   addon): `gameVersions` (empty for many entries) and, per folder, `apiVersion` interface
//!   numbers. The download link comes from the per-project details.
//! - **The file list is fetched at most once per client**, on first use, and kept in memory only
//!   (ADR-0010). Create a new client for each user action (matching, Check sources) so results
//!   are current and nothing is fetched in the background.

use std::sync::Arc;

use addonium_toc::ClientFamily;
use serde::Deserialize;
use tokio::sync::OnceCell;

use crate::model::{Distribution, Listing, Module, Project, Release, count};
use crate::{Channel, Http, Policy, Source, SourceClient, SourceError};

/// The public API.
pub const BASE_URL: &str = "https://api.mmoui.com";

/// Search results per query.
const SEARCH_LIMIT: usize = 20;

/// Longest summary taken from a project description.
const SUMMARY_CHARS: usize = 200;

/// A WoWInterface project and the folders its current file contains.
#[derive(Debug, Clone, PartialEq)]
pub struct ProjectFolders {
    pub project: Project,
    pub folders: Vec<String>,
}

/// The WoWInterface client.
#[derive(Debug, Clone)]
pub struct Wowinterface {
    http: Http,
    list: Arc<OnceCell<Arc<Vec<WireListEntry>>>>,
}

impl Wowinterface {
    /// A client for the public API.
    ///
    /// # Errors
    ///
    /// Only if the HTTP stack can't be set up.
    pub fn new() -> Result<Self, SourceError> {
        Self::with_base_url(BASE_URL)
    }

    /// A client against another server (tests use a local mock).
    ///
    /// # Errors
    ///
    /// Only if the HTTP stack can't be set up.
    pub fn with_base_url(base_url: &str) -> Result<Self, SourceError> {
        Ok(Self {
            http: Http::new(base_url, Policy::default(), None)?,
            list: Arc::new(OnceCell::new()),
        })
    }

    /// The file list, fetched on first use.
    async fn list(&self) -> Result<Arc<Vec<WireListEntry>>, SourceError> {
        self.list
            .get_or_try_init(|| async {
                let entries: Vec<WireListEntry> =
                    self.http.get_json("/v4/game/WOW/filelist.json").await?;
                Ok(Arc::new(entries))
            })
            .await
            .cloned()
    }

    /// Projects by ID, from the file list (no per-project requests). Unknown IDs are left out.
    ///
    /// # Errors
    ///
    /// When the file list can't be fetched.
    pub async fn projects_by_id(&self, ids: &[u64]) -> Result<Vec<Project>, SourceError> {
        let list = self.list().await?;
        Ok(list
            .iter()
            .filter(|e| ids.contains(&e.id))
            .map(WireListEntry::to_project)
            .collect())
    }

    /// Projects whose current file contains a folder named like one of `names` (ignoring case)
    /// and that may support the family, with all of their folders.
    ///
    /// # Errors
    ///
    /// When the file list can't be fetched.
    pub async fn projects_with_folders(
        &self,
        names: &[String],
        family: ClientFamily,
    ) -> Result<Vec<ProjectFolders>, SourceError> {
        let wanted: std::collections::HashSet<String> =
            names.iter().map(|n| n.to_lowercase()).collect();
        let list = self.list().await?;
        Ok(list
            .iter()
            .filter(|e| e.supports(family) != Some(false))
            .filter(|e| {
                e.addons
                    .iter()
                    .any(|a| wanted.contains(&a.path.to_lowercase()))
            })
            .map(|e| ProjectFolders {
                project: e.to_project(),
                folders: e.addons.iter().map(|a| a.path.clone()).collect(),
            })
            .collect())
    }

    async fn details(&self, id: u64) -> Result<WireDetails, SourceError> {
        let mut found: Vec<WireDetails> = self
            .http
            .get_json(&format!("/v4/game/WOW/filedetails/{id}.json"))
            .await?;
        found.pop().ok_or(SourceError::NotFound)
    }
}

/// The page for a project. Verified format: `https://www.wowinterface.com/downloads/info<id>`.
#[must_use]
pub fn project_url(id: u64) -> String {
    format!("https://www.wowinterface.com/downloads/info{id}")
}

fn parse_id(id: &str) -> Result<u64, SourceError> {
    id.trim().parse().map_err(|_| SourceError::NotFound)
}

/// `"6.1"` → 60100, `"1.15.7"` → 11507. Missing parts count as zero.
fn interface_for_game_version(version: &str) -> Option<u32> {
    let mut parts = version.trim().split('.');
    let major: u32 = parts.next()?.parse().ok()?;
    let minor: u32 = parts.next().map_or(Some(0), |p| p.parse().ok())?;
    let patch: u32 = parts.next().map_or(Some(0), |p| p.parse().ok())?;
    if minor > 99 || patch > 99 {
        return None;
    }
    major.checked_mul(10_000)?.checked_add(minor * 100 + patch)
}

/// The client family for an interface number. Retail interfaces from 6.x to 9.x have no Classic
/// client, so they're old (out-of-date) Retail versions rather than unknown.
fn family_of(interface: u32) -> Option<ClientFamily> {
    ClientFamily::for_interface(interface).or_else(|| {
        (60_000..100_000)
            .contains(&interface)
            .then_some(ClientFamily::Retail)
    })
}

/// A rough plain-text summary from WoWInterface's BBCode description: tags removed, the first
/// paragraph, shortened.
fn summary_from(description: &str) -> String {
    let mut text = String::with_capacity(description.len());
    let mut in_tag = false;
    for c in description.chars() {
        match c {
            '[' => in_tag = true,
            ']' if in_tag => in_tag = false,
            _ if !in_tag => text.push(c),
            _ => {}
        }
    }
    let text = text.replace("\r\n", "\n");
    let paragraph = text
        .split("\n\n")
        .map(str::trim)
        .find(|p| !p.is_empty())
        .unwrap_or("");
    let flat: String = paragraph.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() > SUMMARY_CHARS {
        let cut: String = flat.chars().take(SUMMARY_CHARS).collect();
        format!("{}…", cut.trim_end())
    } else {
        flat
    }
}

impl SourceClient for Wowinterface {
    fn kind(&self) -> Source {
        Source::Wowinterface
    }

    /// There's no key; checks that the API answers (a cheap details request).
    async fn verify(&self) -> Result<(), SourceError> {
        // A long-standing, stable project (HandyNotes); any answer but a server error will do.
        match self.details(15_716).await {
            Ok(_) | Err(SourceError::NotFound) => Ok(()),
            Err(e) => Err(e),
        }
    }

    async fn project(&self, id: &str) -> Result<Project, SourceError> {
        let id = parse_id(id)?;
        let details = self.details(id).await?;
        Ok(Project {
            source: Source::Wowinterface,
            id: details.id.to_string(),
            name: details.title,
            summary: summary_from(details.description.as_deref().unwrap_or("")),
            authors: details.author.into_iter().collect(),
            url: Some(project_url(details.id)),
            source_code_url: None,
            // WoWInterface has no per-project distribution restriction for clients.
            distribution: Distribution::Allowed,
            // Its images are screenshots, not logos.
            listing: Listing {
                downloads: count(details.downloads),
                updated_ms: details.last_update,
                logo_url: None,
            },
        })
    }

    async fn search(&self, text: &str, family: ClientFamily) -> Result<Vec<Project>, SourceError> {
        let needle = text.trim().to_lowercase();
        if needle.is_empty() {
            return Ok(Vec::new());
        }
        let list = self.list().await?;
        let mut found: Vec<&WireListEntry> = list
            .iter()
            .filter(|e| e.supports(family) != Some(false))
            .filter(|e| {
                e.title.to_lowercase().contains(&needle)
                    || e.addons
                        .iter()
                        .any(|a| a.path.eq_ignore_ascii_case(text.trim()))
            })
            .collect();
        found.sort_by(|a, b| b.downloads.cmp(&a.downloads).then(a.id.cmp(&b.id)));
        Ok(found
            .into_iter()
            .take(SEARCH_LIMIT)
            .map(WireListEntry::to_project)
            .collect())
    }

    async fn releases(
        &self,
        project_id: &str,
        family: ClientFamily,
    ) -> Result<Vec<Release>, SourceError> {
        let id = parse_id(project_id)?;
        let list = self.list().await?;
        let Some(entry) = list.iter().find(|e| e.id == id) else {
            return Err(SourceError::NotFound);
        };
        if entry.supports(family) == Some(false) {
            return Ok(Vec::new());
        }
        let details = self.details(id).await?;
        Ok(vec![Release {
            project_id: id.to_string(),
            // No file IDs on WoWInterface; the archive's checksum identifies the upload.
            id: details
                .checksum
                .clone()
                .unwrap_or_else(|| entry.version.clone()),
            version: details.version,
            file_name: details.file_name.unwrap_or_default(),
            channel: Channel::Stable,
            released_ms: details.last_update,
            download_url: details.download_uri.filter(|u| !u.trim().is_empty()),
            game_versions: entry.game_versions.clone(),
            modules: entry
                .addons
                .iter()
                .map(|a| Module {
                    folder: a.path.clone(),
                    fingerprint: None,
                    wago_hash: None,
                })
                .collect(),
            size: None,
            hash: None,
        }])
    }
}

// ---- Wire format (only the fields we use) ----

/// Treats an explicit `null` like a missing field (the file list sends both).
fn null_as_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Default + Deserialize<'de>,
{
    Ok(Option::<T>::deserialize(deserializer)?.unwrap_or_default())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WireListEntry {
    id: u64,
    #[serde(default, deserialize_with = "null_as_default")]
    title: String,
    #[serde(default)]
    author: Option<String>,
    #[serde(default, deserialize_with = "null_as_default")]
    version: String,
    #[serde(default, deserialize_with = "null_as_default")]
    downloads: u64,
    /// Milliseconds since the Unix epoch.
    #[serde(default)]
    last_update: Option<f64>,
    #[serde(default, deserialize_with = "null_as_default")]
    game_versions: Vec<String>,
    #[serde(default, deserialize_with = "null_as_default")]
    addons: Vec<WireFolder>,
}

impl std::fmt::Debug for WireListEntry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WireListEntry")
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WireFolder {
    #[serde(default, deserialize_with = "null_as_default")]
    path: String,
    #[serde(default)]
    api_version: Option<String>,
}

impl WireListEntry {
    /// Interface numbers this file declares, from both fields. Non-numeric tokens (unfilled
    /// placeholders such as `#######` occur) are ignored.
    fn interfaces(&self) -> Vec<u32> {
        let from_folders = self
            .addons
            .iter()
            .filter_map(|a| a.api_version.as_deref())
            .flat_map(str::split_whitespace)
            .filter_map(|t| t.parse::<u32>().ok());
        let from_versions = self
            .game_versions
            .iter()
            .filter_map(|v| interface_for_game_version(v));
        from_folders.chain(from_versions).collect()
    }

    /// Whether the file supports a family: `None` when it declares nothing at all.
    fn supports(&self, family: ClientFamily) -> Option<bool> {
        let interfaces = self.interfaces();
        if interfaces.is_empty() {
            return None;
        }
        Some(interfaces.into_iter().any(|i| family_of(i) == Some(family)))
    }

    fn to_project(&self) -> Project {
        Project {
            source: Source::Wowinterface,
            id: self.id.to_string(),
            name: self.title.clone(),
            summary: String::new(),
            authors: self.author.clone().into_iter().collect(),
            url: Some(project_url(self.id)),
            source_code_url: None,
            distribution: Distribution::Allowed,
            listing: Listing {
                downloads: Some(self.downloads),
                updated_ms: self.last_update,
                logo_url: None,
            },
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WireDetails {
    id: u64,
    #[serde(default, deserialize_with = "null_as_default")]
    title: String,
    #[serde(default)]
    author: Option<String>,
    #[serde(default, deserialize_with = "null_as_default")]
    version: String,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    downloads: Option<f64>,
    /// Milliseconds since the Unix epoch.
    #[serde(default)]
    last_update: Option<f64>,
    #[serde(default)]
    checksum: Option<String>,
    #[serde(default)]
    file_name: Option<String>,
    #[serde(default)]
    download_uri: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use wiremock::matchers::path;
    use wiremock::{Mock, MockServer, ResponseTemplate};

    fn fixture(name: &str) -> serde_json::Value {
        let path = format!(
            "{}/../../fixtures/sources/wowinterface/{name}",
            env!("CARGO_MANIFEST_DIR")
        );
        let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
        serde_json::from_str(&text).expect("fixture is JSON")
    }

    async fn mock() -> (MockServer, Wowinterface) {
        let server = MockServer::start().await;
        Mock::given(path("/v4/game/WOW/filelist.json"))
            .respond_with(ResponseTemplate::new(200).set_body_json(fixture("filelist.json")))
            .mount(&server)
            .await;
        Mock::given(path("/v4/game/WOW/filedetails/90001.json"))
            .respond_with(ResponseTemplate::new(200).set_body_json(fixture("filedetails.json")))
            .mount(&server)
            .await;
        Mock::given(path("/v4/game/WOW/filedetails/99999.json"))
            .respond_with(
                ResponseTemplate::new(404)
                    .set_body_json(serde_json::json!({ "ERROR": "No AddOn found." })),
            )
            .mount(&server)
            .await;
        let client = Wowinterface::with_base_url(&server.uri()).expect("client");
        (server, client)
    }

    #[test]
    fn converts_game_versions() {
        assert_eq!(interface_for_game_version("1.15.7"), Some(11_507));
        assert_eq!(interface_for_game_version("6.1"), Some(60_100));
        assert_eq!(interface_for_game_version("12.1.0"), Some(120_100));
        assert_eq!(interface_for_game_version("Classic"), None);
        assert_eq!(interface_for_game_version("1.150.0"), None);
    }

    #[test]
    fn summarises_bbcode() {
        let text = "[size=5][b]Example[/b][/size] tracks bosses.\r\n\r\nSecond paragraph.";
        assert_eq!(summary_from(text), "Example tracks bosses.");
        assert!(summary_from(&"word ".repeat(100)).ends_with('…'));
        assert_eq!(summary_from(""), "");
    }

    #[tokio::test]
    async fn reads_a_project_and_maps_unknown_ids() {
        let (_server, wowi) = mock().await;
        let project = wowi.project("90001").await.expect("project");
        assert_eq!(project.source, Source::Wowinterface);
        assert_eq!(project.name, "Example Map Pins");
        assert_eq!(project.authors, vec!["ExampleAuthor"]);
        assert_eq!(project.summary, "Example Map Pins adds pins to the map.");
        assert_eq!(
            project.url.as_deref(),
            Some("https://www.wowinterface.com/downloads/info90001")
        );
        assert_eq!(project.distribution, Distribution::Allowed);
        assert_eq!(wowi.project("99999").await, Err(SourceError::NotFound));
        assert_eq!(wowi.project("x").await, Err(SourceError::NotFound));
    }

    #[tokio::test]
    async fn one_release_with_folders_and_download_when_the_family_is_supported() {
        let (_server, wowi) = mock().await;
        let releases = wowi
            .releases("90001", ClientFamily::Forever)
            .await
            .expect("releases");
        assert_eq!(releases.len(), 1);
        let release = &releases[0];
        assert_eq!(release.version, "2.4.0");
        assert_eq!(release.channel, Channel::Stable);
        assert_eq!(release.id, "0123456789abcdef0123456789abcdef");
        assert_eq!(release.released_ms, Some(1_797_099_663_000.0));
        assert!(!release.withheld());
        assert_eq!(
            release
                .modules
                .iter()
                .map(|m| m.folder.as_str())
                .collect::<Vec<_>>(),
            vec!["ExampleMapPins", "ExampleMapPins_Data"]
        );
        // Declares 120100, 11507 and 16001: no Mists support.
        assert!(
            wowi.releases("90001", ClientFamily::Mists)
                .await
                .expect("ok")
                .is_empty()
        );
        assert_eq!(
            wowi.releases("12345678", ClientFamily::Retail).await,
            Err(SourceError::NotFound)
        );
    }

    #[tokio::test]
    async fn finds_projects_by_id_and_by_folder_from_one_list() {
        let (server, wowi) = mock().await;
        let by_id = wowi
            .projects_by_id(&[90_002, 90_001, 12_345])
            .await
            .expect("ids");
        assert_eq!(
            by_id.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(),
            vec!["90001", "90002"]
        );
        let found = wowi
            .projects_with_folders(&["examplemappins_data".to_owned()], ClientFamily::Forever)
            .await
            .expect("folders");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].project.id, "90001");
        assert_eq!(
            found[0].folders,
            vec!["ExampleMapPins", "ExampleMapPins_Data"]
        );
        assert!(
            wowi.projects_with_folders(&["ExampleClassicOnly".to_owned()], ClientFamily::Retail)
                .await
                .expect("folders")
                .is_empty(),
            "a Vanilla-only project isn't offered for Retail"
        );
        let lists = server
            .received_requests()
            .await
            .expect("recorded")
            .iter()
            .filter(|r| r.url.path().ends_with("filelist.json"))
            .count();
        assert_eq!(lists, 1);
    }

    #[tokio::test]
    async fn searches_titles_and_folder_names_by_popularity() {
        let (server, wowi) = mock().await;
        let names = |found: Vec<Project>| found.into_iter().map(|p| p.name).collect::<Vec<_>>();
        let pins = wowi
            .search("map pins", ClientFamily::Retail)
            .await
            .expect("search");
        assert_eq!(
            pins[0].listing,
            Listing {
                downloads: Some(5000),
                updated_ms: Some(1_797_099_663_000.0),
                logo_url: None,
            }
        );
        assert_eq!(
            names(
                wowi.search("example", ClientFamily::Retail)
                    .await
                    .expect("search")
            ),
            // The Vanilla-only entry is left out; those declaring nothing (or null) are kept.
            vec![
                "Example Map Pins",
                "Example Undeclared",
                "Example Old Retail",
                "Example Nulls"
            ]
        );
        assert_eq!(
            names(
                wowi.search("example", ClientFamily::Vanilla)
                    .await
                    .expect("search")
            ),
            vec![
                "Example Map Pins",
                "Example Classic Only",
                "Example Undeclared",
                "Example Nulls"
            ]
        );
        assert_eq!(
            names(
                wowi.search("ExampleMapPins_Data", ClientFamily::Forever)
                    .await
                    .expect("search")
            ),
            vec!["Example Map Pins"]
        );
        assert!(
            wowi.search("  ", ClientFamily::Retail)
                .await
                .expect("ok")
                .is_empty()
        );
        let list_requests = server
            .received_requests()
            .await
            .expect("recorded")
            .iter()
            .filter(|r| r.url.path().ends_with("filelist.json"))
            .count();
        assert_eq!(list_requests, 1, "the file list is fetched once per client");
    }
}
