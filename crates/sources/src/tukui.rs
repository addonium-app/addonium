//! Tukui (`api.tukui.org/v1`): ElvUI and Tukui. No key (ADR-0012).
//!
//! - **Permission:** Tukui's API states that using it needs permission from Tukui staff. They
//!   granted it on 2026-12-21, asking only for a proper User-Agent (#143). Every request sends
//!   the shared `Addonium/<version> (+https://addonium.app)` from [`Http`]; downloads send the
//!   same one from the downloader.
//! - **One list:** `/v1/addons` returns every addon (two today) with its current version, folders
//!   and supported patches. It's fetched at most once per client and kept in memory only
//!   (ADR-0010). Create a new client for each user action.
//! - **One current release per addon**, like WoWInterface: no history or channels.
//! - **Game versions** come from `patch` (`"5.5.4"` → Mists) through interface numbers.
//! - **Download URLs carry a per-request token**, so they're used straight away and never
//!   stored. Tukui offers no checksum.

use std::sync::Arc;

use addonium_toc::ClientFamily;
use serde::Deserialize;
use tokio::sync::OnceCell;

use crate::model::{Distribution, Listing, Module, Project, Release, https_url};
use crate::wowinterface::ProjectFolders;
use crate::{Channel, Http, Policy, Source, SourceClient, SourceError};

/// The public API.
pub const BASE_URL: &str = "https://api.tukui.org";

/// The Tukui client.
#[derive(Debug, Clone)]
pub struct Tukui {
    http: Http,
    list: Arc<OnceCell<Arc<Vec<WireAddon>>>>,
}

impl Tukui {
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

    async fn list(&self) -> Result<Arc<Vec<WireAddon>>, SourceError> {
        self.list
            .get_or_try_init(|| async {
                let addons: Vec<WireAddon> = self.http.get_json("/v1/addons").await?;
                Ok(Arc::new(addons))
            })
            .await
            .cloned()
    }

    async fn find(&self, id: &str) -> Result<WireAddon, SourceError> {
        let id = id.trim();
        self.list()
            .await?
            .iter()
            .find(|a| a.id.to_string() == id || a.slug.eq_ignore_ascii_case(id))
            .cloned()
            .ok_or(SourceError::NotFound)
    }

    /// Projects by ID (as TOCs declare them in `X-Tukui-ProjectID`). Unknown IDs are left out.
    ///
    /// # Errors
    ///
    /// When the list can't be fetched.
    pub async fn projects_by_id(&self, ids: &[i64]) -> Result<Vec<Project>, SourceError> {
        Ok(self
            .list()
            .await?
            .iter()
            .filter(|a| ids.contains(&a.id))
            .map(WireAddon::to_project)
            .collect())
    }

    /// Projects by slug (ignoring case), as other managers record them (`elvui`), from the same
    /// list. Unknown slugs are left out. Gives each slug as asked with its project.
    ///
    /// # Errors
    ///
    /// When the list can't be fetched.
    pub async fn projects_by_slug(
        &self,
        slugs: &[&str],
    ) -> Result<Vec<(String, Project)>, SourceError> {
        let list = self.list().await?;
        Ok(slugs
            .iter()
            .filter_map(|slug| {
                let found = list
                    .iter()
                    .find(|a| a.slug.eq_ignore_ascii_case(slug.trim()))?;
                Some(((*slug).to_owned(), found.to_project()))
            })
            .collect())
    }

    /// Projects with a folder named like one of `names` (ignoring case) that support the family,
    /// with all of their folders.
    ///
    /// # Errors
    ///
    /// When the list can't be fetched.
    pub async fn projects_with_folders(
        &self,
        names: &[String],
        family: ClientFamily,
    ) -> Result<Vec<ProjectFolders>, SourceError> {
        Ok(self
            .list()
            .await?
            .iter()
            .filter(|a| a.supports(family))
            .filter(|a| {
                a.directories
                    .iter()
                    .any(|d| names.iter().any(|n| n.eq_ignore_ascii_case(d)))
            })
            .map(|a| ProjectFolders {
                project: a.to_project(),
                folders: a.directories.clone(),
            })
            .collect())
    }
}

/// `"5.5.4"` → 50504. `None` for anything that isn't a version.
fn interface_of(patch: &str) -> Option<u32> {
    let mut parts = patch.trim().split('.');
    let major: u32 = parts.next()?.parse().ok()?;
    let minor: u32 = parts.next().map_or(Some(0), |p| p.parse().ok())?;
    let patch: u32 = parts.next().map_or(Some(0), |p| p.parse().ok())?;
    if minor > 99 || patch > 99 {
        return None;
    }
    major.checked_mul(10_000)?.checked_add(minor * 100 + patch)
}

/// `"2026-12-02"` → milliseconds since the Unix epoch at midnight UTC.
fn date_ms(date: &str) -> Option<f64> {
    crate::rfc3339_ms(&format!("{}T00:00:00Z", date.trim()))
}

impl SourceClient for Tukui {
    fn kind(&self) -> Source {
        Source::Tukui
    }

    /// There's no key; checks that the API answers with its list.
    async fn verify(&self) -> Result<(), SourceError> {
        self.list().await.map(|_| ())
    }

    async fn project(&self, id: &str) -> Result<Project, SourceError> {
        Ok(self.find(id).await?.to_project())
    }

    async fn search(&self, text: &str, family: ClientFamily) -> Result<Vec<Project>, SourceError> {
        let needle = text.trim().to_lowercase();
        if needle.is_empty() {
            return Ok(Vec::new());
        }
        Ok(self
            .list()
            .await?
            .iter()
            .filter(|a| a.supports(family))
            .filter(|a| {
                a.name.to_lowercase().contains(&needle)
                    || a.slug.eq_ignore_ascii_case(text.trim())
                    || a.directories
                        .iter()
                        .any(|d| d.eq_ignore_ascii_case(text.trim()))
            })
            .map(WireAddon::to_project)
            .collect())
    }

    async fn releases(
        &self,
        project_id: &str,
        family: ClientFamily,
    ) -> Result<Vec<Release>, SourceError> {
        let addon = self.find(project_id).await?;
        if !addon.supports(family) {
            return Ok(Vec::new());
        }
        Ok(vec![Release {
            project_id: addon.id.to_string(),
            // No file IDs; the version identifies the upload.
            id: addon.version.clone(),
            version: addon.version.clone(),
            file_name: format!("{}-{}.zip", addon.slug, addon.version),
            channel: Channel::Stable,
            released_ms: addon.last_update.as_deref().and_then(date_ms),
            download_url: addon.url.clone().filter(|u| u.starts_with("https://")),
            game_versions: addon.patch.clone(),
            modules: addon
                .directories
                .iter()
                .map(|d| Module {
                    folder: d.clone(),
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

#[derive(Clone, Deserialize)]
struct WireAddon {
    id: i64,
    slug: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    author: Option<String>,
    /// The download URL, with a per-request token.
    #[serde(default)]
    url: Option<String>,
    #[serde(default)]
    version: String,
    #[serde(default)]
    patch: Vec<String>,
    #[serde(default)]
    last_update: Option<String>,
    #[serde(default)]
    web_url: Option<String>,
    #[serde(default)]
    git_url: Option<String>,
    #[serde(default)]
    small_desc: Option<String>,
    #[serde(default)]
    directories: Vec<String>,
    #[serde(default)]
    logo_square_url: Option<String>,
    #[serde(default)]
    logo_url: Option<String>,
}

impl std::fmt::Debug for WireAddon {
    // The download URL carries a token; keep it out of debug output.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WireAddon")
            .field("id", &self.id)
            .field("slug", &self.slug)
            .finish_non_exhaustive()
    }
}

impl WireAddon {
    fn supports(&self, family: ClientFamily) -> bool {
        self.patch
            .iter()
            .filter_map(|p| interface_of(p))
            .any(|i| ClientFamily::for_interface(i) == Some(family))
    }

    fn to_project(&self) -> Project {
        Project {
            source: Source::Tukui,
            id: self.id.to_string(),
            name: self.name.clone(),
            summary: self.small_desc.clone().unwrap_or_default(),
            authors: self.author.clone().into_iter().collect(),
            url: self.web_url.clone().filter(|u| u.starts_with("https://")),
            source_code_url: self.git_url.clone().filter(|u| u.starts_with("https://")),
            distribution: Distribution::Allowed,
            // Tukui publishes no download counts.
            listing: Listing {
                downloads: None,
                updated_ms: self.last_update.as_deref().and_then(date_ms),
                logo_url: https_url(self.logo_square_url.as_deref())
                    .or_else(|| https_url(self.logo_url.as_deref())),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wiremock::matchers::path;
    use wiremock::{Mock, MockServer, ResponseTemplate};

    fn fixture(name: &str) -> serde_json::Value {
        let path = format!(
            "{}/../../fixtures/sources/tukui/{name}",
            env!("CARGO_MANIFEST_DIR")
        );
        let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
        serde_json::from_str(&text).expect("fixture is JSON")
    }

    async fn mock() -> (MockServer, Tukui) {
        let server = MockServer::start().await;
        Mock::given(path("/v1/addons"))
            .respond_with(ResponseTemplate::new(200).set_body_json(fixture("addons.json")))
            .mount(&server)
            .await;
        let client = Tukui::with_base_url(&server.uri()).expect("client");
        (server, client)
    }

    #[test]
    fn reads_patches_and_dates() {
        assert_eq!(interface_of("5.5.4"), Some(50_504));
        assert_eq!(interface_of("1.60.1"), Some(16_001));
        assert_eq!(interface_of("12.1.5"), Some(120_105));
        assert_eq!(interface_of("next"), None);
        assert_eq!(date_ms("2026-12-02"), Some(1_796_169_600_000.0));
    }

    #[tokio::test]
    async fn projects_by_id_slug_and_folder_from_one_list() {
        let (server, tukui) = mock().await;
        let by_id = tukui.project("-2").await.expect("by id");
        assert_eq!(by_id.name, "ExampleUI");
        assert_eq!(
            by_id.listing,
            Listing {
                downloads: None,
                updated_ms: Some(1_796_169_600_000.0),
                logo_url: Some("https://example.invalid/logo-square.png".to_owned()),
            }
        );
        assert_eq!(by_id.source, Source::Tukui);
        assert_eq!(
            by_id.url.as_deref(),
            Some("https://tukui.example/exampleui")
        );
        assert_eq!(tukui.project("exampleui").await.expect("by slug").id, "-2");
        assert_eq!(tukui.project("-9").await, Err(SourceError::NotFound));
        assert_eq!(
            tukui
                .projects_by_id(&[-1, -2, 7])
                .await
                .expect("ids")
                .iter()
                .map(|p| p.id.as_str())
                .collect::<Vec<_>>(),
            vec!["-2", "-1"]
        );
        assert_eq!(
            tukui
                .projects_by_slug(&["ExampleUI", "unknown"])
                .await
                .expect("slugs")
                .iter()
                .map(|(slug, p)| (slug.as_str(), p.id.as_str()))
                .collect::<Vec<_>>(),
            vec![("ExampleUI", "-2")],
            "slugs ignore case; unknown slugs are left out"
        );
        let found = tukui
            .projects_with_folders(&["exampleui_options".to_owned()], ClientFamily::Mists)
            .await
            .expect("folders");
        assert_eq!(found.len(), 1);
        assert_eq!(
            found[0].folders,
            vec!["ExampleUI", "ExampleUI_Libraries", "ExampleUI_Options"]
        );
        assert!(
            tukui
                .projects_with_folders(&["ExampleUI".to_owned()], ClientFamily::Cata)
                .await
                .expect("folders")
                .is_empty(),
            "no Cata patch listed"
        );
        let requests = server.received_requests().await.expect("recorded");
        assert_eq!(requests.len(), 1, "the list is fetched once per client");
    }

    #[tokio::test]
    async fn one_current_release_for_supported_versions() {
        let (_server, tukui) = mock().await;
        let releases = tukui
            .releases("-2", ClientFamily::Forever)
            .await
            .expect("releases");
        assert_eq!(releases.len(), 1);
        let r = &releases[0];
        assert_eq!(r.version, "16.04");
        assert_eq!(r.id, "16.04");
        assert_eq!(r.channel, Channel::Stable);
        assert_eq!(r.released_ms, Some(1_796_169_600_000.0));
        assert!(!r.withheld());
        assert_eq!(r.modules.len(), 3);
        assert!(
            tukui
                .releases("-1", ClientFamily::Retail)
                .await
                .expect("ok")
                .is_empty(),
            "the small UI lists no Retail patch"
        );
        assert_eq!(
            tukui
                .search("example", ClientFamily::Vanilla)
                .await
                .expect("search")
                .len(),
            2
        );
        assert!(
            !format!("{:?}", tukui.list().await.expect("list")).contains("token"),
            "download tokens stay out of debug output"
        );
    }
}
