//! GitHub Releases (`api.github.com`). The token is optional (ADR-0012).
//!
//! - **A project is a repository**, `owner/repo`. GitHub has no addon catalogue, so there's no
//!   name search: projects come from other sources' links, imported records and the user.
//! - **Quota:** 60 API requests an hour without a token, 5,000 with one. A check costs one request
//!   per repository. An exhausted quota is reported as rate limiting, not as a bad token.
//! - **Files** are chosen by the rules in `forge.rs`. The packager's `release.json` is downloaded
//!   from github.com without the token (downloads don't count against the API quota).

use addonium_toc::ClientFamily;
use reqwest::header::HeaderName;
use serde::Deserialize;

use crate::forge::{self, Asset, ForgeRelease, Manifest};
use crate::model::{Distribution, FileHash, HashAlgorithm, Listing, Project, Release};
use crate::time::rfc3339_ms;
use crate::{Http, Policy, Secret, Source, SourceClient, SourceError};

/// The REST API.
pub const API_URL: &str = "https://api.github.com";

/// Where release files are downloaded from.
pub const WEB_URL: &str = "https://github.com";

/// Releases read per repository (newest first).
const RELEASES_PER_PAGE: u32 = 10;

/// Release manifests fetched per repository at most (the newest releases).
const MANIFESTS: usize = 5;

/// `owner/repo` from a repository path or a github.com URL, lowercased: GitHub ignores case in
/// repository paths, so one repository always has one ID (instawow records them lowercased).
#[must_use]
pub fn repo_path(text: &str) -> Option<String> {
    forge::repo_path(text, "github.com").map(|p| p.to_ascii_lowercase())
}

/// The GitHub client.
#[derive(Debug, Clone)]
pub struct Github {
    api: Http,
    /// Downloads, without the token.
    web: Http,
}

impl Github {
    /// A client for github.com, with the user's token if they gave one.
    ///
    /// # Errors
    ///
    /// Only if the HTTP stack can't be set up.
    pub fn new(token: Option<Secret>) -> Result<Self, SourceError> {
        Self::with_urls(API_URL, WEB_URL, token)
    }

    /// A client against other servers (tests use local mocks).
    ///
    /// # Errors
    ///
    /// Only if the HTTP stack can't be set up.
    pub fn with_urls(api: &str, web: &str, token: Option<Secret>) -> Result<Self, SourceError> {
        let policy = Policy {
            burst: 5,
            ..Policy::default()
        };
        let auth = token.map(|t| (HeaderName::from_static("authorization"), t));
        let has_token = auth.is_some();
        let mut api = Http::new(api, policy, auth)?
            .with_header("accept", "application/vnd.github+json")
            .with_header("x-github-api-version", "2022-11-28");
        if has_token {
            api = api.with_auth_prefix("Bearer ");
        }
        Ok(Self {
            api,
            web: Http::new(web, policy, None)?,
        })
    }

    fn path(id: &str) -> Result<String, SourceError> {
        repo_path(id).ok_or(SourceError::NotFound)
    }

    /// The packager's manifest for a release, if it has one we can fetch from github.com. A
    /// manifest that fails to download or parse is ignored: file names decide instead.
    async fn manifest(&self, release: &ForgeRelease) -> Option<Manifest> {
        let asset = release.manifest_asset()?;
        let path = self.web.path_of(&asset.url)?;
        self.web.get_json(path).await.ok()
    }
}

impl SourceClient for Github {
    fn kind(&self) -> Source {
        Source::Github
    }

    /// Checks the token (or, without one, that GitHub answers). `/rate_limit` doesn't count
    /// against the quota.
    async fn verify(&self) -> Result<(), SourceError> {
        let _: serde_json::Value = self.api.get_json("/rate_limit").await?;
        Ok(())
    }

    async fn project(&self, id: &str) -> Result<Project, SourceError> {
        let path = Self::path(id)?;
        let repo: WireRepo = self.api.get_json(&format!("/repos/{path}")).await?;
        Ok(repo.into_project())
    }

    /// GitHub isn't searched by name (ADR-0012).
    async fn search(
        &self,
        _text: &str,
        _family: ClientFamily,
    ) -> Result<Vec<Project>, SourceError> {
        Ok(Vec::new())
    }

    async fn releases(
        &self,
        project_id: &str,
        family: ClientFamily,
    ) -> Result<Vec<Release>, SourceError> {
        let path = Self::path(project_id)?;
        let wire: Vec<WireRelease> = self
            .api
            .get_json(&format!(
                "/repos/{path}/releases?per_page={RELEASES_PER_PAGE}"
            ))
            .await?;
        let releases: Vec<ForgeRelease> = wire
            .into_iter()
            .filter(|r| !r.draft)
            .map(WireRelease::into_forge)
            .collect();
        let manifests =
            futures_util::future::join_all(releases.iter().enumerate().map(|(i, r)| async move {
                if i < MANIFESTS {
                    self.manifest(r).await
                } else {
                    None
                }
            }))
            .await;
        Ok(releases
            .iter()
            .zip(&manifests)
            .filter_map(|(release, manifest)| {
                let (asset, versions) = forge::pick(release, manifest.as_ref(), family)?;
                Some(forge::to_release(&path, release, asset, versions))
            })
            .collect())
    }
}

// ---- Wire format (only the fields we use) ----

#[derive(Deserialize)]
struct WireRepo {
    full_name: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    description: Option<String>,
    html_url: String,
    #[serde(default)]
    owner: Option<WireOwner>,
}

#[derive(Deserialize)]
struct WireOwner {
    login: String,
}

impl WireRepo {
    fn into_project(self) -> Project {
        Project {
            source: Source::Github,
            id: self.full_name.to_ascii_lowercase(),
            name: self.name,
            summary: self.description.unwrap_or_default(),
            authors: self.owner.map(|o| o.login).into_iter().collect(),
            url: Some(self.html_url.clone()),
            source_code_url: Some(self.html_url),
            // Public releases have no distribution restriction.
            distribution: Distribution::Allowed,
            // GitHub has no search here (ADR-0012), so nothing to list.
            listing: Listing::default(),
        }
    }
}

#[derive(Deserialize)]
struct WireRelease {
    tag_name: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    published_at: Option<String>,
    #[serde(default)]
    assets: Vec<WireAsset>,
}

#[derive(Deserialize)]
struct WireAsset {
    id: u64,
    name: String,
    browser_download_url: String,
    #[serde(default)]
    state: Option<String>,
    #[serde(default)]
    size: Option<u64>,
    /// `sha256:<hex>`, on assets uploaded since mid-2025.
    #[serde(default)]
    digest: Option<String>,
}

impl WireRelease {
    fn into_forge(self) -> ForgeRelease {
        ForgeRelease {
            tag: self.tag_name,
            name: self.name.unwrap_or_default(),
            prerelease: self.prerelease,
            released_ms: self.published_at.as_deref().and_then(rfc3339_ms),
            assets: self
                .assets
                .into_iter()
                // Uploads still in progress aren't downloadable yet.
                .filter(|a| a.state.as_deref().is_none_or(|s| s == "uploaded"))
                .map(|a| Asset {
                    id: a.id.to_string(),
                    name: a.name,
                    url: a.browser_download_url,
                    size: a.size.filter(|s| *s > 0),
                    hash: a
                        .digest
                        .as_deref()
                        .and_then(|d| d.strip_prefix("sha256:"))
                        .and_then(|hex| FileHash::new(HashAlgorithm::Sha256, hex)),
                })
                .collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Channel;
    use wiremock::matchers::{header, header_exists, path, query_param};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    const TOKEN: &str = "test-token-0123456789";

    /// A fixture with `{web}` replaced by the download server's address.
    fn fixture(name: &str, web: &str) -> serde_json::Value {
        let path = format!(
            "{}/../../fixtures/sources/github/{name}",
            env!("CARGO_MANIFEST_DIR")
        );
        let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
        serde_json::from_str(&text.replace("{web}", web)).expect("fixture is JSON")
    }

    async fn servers(token: Option<&str>) -> (MockServer, MockServer, Github) {
        let api = MockServer::start().await;
        let web = MockServer::start().await;
        Mock::given(path("/repos/example/meters"))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(fixture("repo.json", &web.uri())),
            )
            .mount(&api)
            .await;
        Mock::given(path("/repos/example/meters/releases"))
            .and(query_param("per_page", "10"))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(fixture("releases.json", &web.uri())),
            )
            .mount(&api)
            .await;
        Mock::given(path(
            "/example/meters/releases/download/v3.0.0/release.json",
        ))
        .respond_with(ResponseTemplate::new(200).set_body_json(fixture("release.json", &web.uri())))
        .mount(&web)
        .await;
        let client =
            Github::with_urls(&api.uri(), &web.uri(), token.map(Secret::new)).expect("client");
        (api, web, client)
    }

    #[test]
    fn reads_repository_ids() {
        assert_eq!(repo_path("https://github.com/a/b").as_deref(), Some("a/b"));
        assert_eq!(
            repo_path("https://github.com/BigWigsMods/BigWigs").as_deref(),
            Some("bigwigsmods/bigwigs")
        );
        assert_eq!(repo_path("https://gitlab.com/a/b"), None);
    }

    #[tokio::test]
    async fn reads_a_repository_as_a_project() {
        let (_api, _web, gh) = servers(None).await;
        let project = gh
            .project("https://github.com/example/meters")
            .await
            .expect("project");
        assert_eq!(project.source, Source::Github);
        assert_eq!(project.id, "example/meters");
        assert_eq!(project.name, "meters");
        assert_eq!(project.summary, "Example damage meters.");
        assert_eq!(project.authors, vec!["example"]);
        assert_eq!(project.distribution, Distribution::Allowed);
        assert_eq!(gh.project("not a repo").await, Err(SourceError::NotFound));
        assert!(
            gh.search("meters", ClientFamily::Retail)
                .await
                .expect("ok")
                .is_empty()
        );
    }

    #[tokio::test]
    async fn picks_files_by_manifest_then_by_name_and_skips_drafts() {
        let (_api, web, gh) = servers(None).await;
        let retail = gh
            .releases("example/meters", ClientFamily::Retail)
            .await
            .expect("releases");
        // The draft (v3.1.0) is left out; v3.0.0 has a manifest, v2.9.0-beta and v2.8.0 don't.
        assert_eq!(
            retail
                .iter()
                .map(|r| r.version.as_str())
                .collect::<Vec<_>>(),
            vec!["v3.0.0", "v2.9.0-beta", "v2.8.0"]
        );
        let newest = &retail[0];
        assert_eq!(newest.file_name, "Meters-v3.0.0.zip");
        assert_eq!(newest.game_versions, vec!["12.1.0", "5.5.1"]);
        assert_eq!(newest.channel, Channel::Stable);
        assert_eq!(newest.id, "3001");
        assert_eq!(newest.size, Some(120_000));
        assert_eq!(
            newest.hash,
            FileHash::new(HashAlgorithm::Sha256, &"ab".repeat(32)),
            "from the asset's digest"
        );
        assert_eq!(retail[1].hash, None, "older uploads have no digest");
        assert_eq!(
            newest.download_url,
            Some(format!(
                "{}/example/meters/releases/download/v3.0.0/Meters-v3.0.0.zip",
                web.uri()
            ))
        );
        assert_eq!(newest.released_ms, Some(1_797_000_000_000.0));
        assert_eq!(retail[1].channel, Channel::Beta);

        let mists = gh
            .releases("example/meters", ClientFamily::Mists)
            .await
            .expect("releases");
        // v3.0.0's manifest lists Mists in the main file; older releases name a Mists file.
        assert_eq!(
            mists
                .iter()
                .map(|r| r.file_name.as_str())
                .collect::<Vec<_>>(),
            vec![
                "Meters-v3.0.0.zip",
                "Meters-v2.9.0-beta-mists.zip",
                "Meters-v2.8.0-mists.zip"
            ]
        );
        let tbc = gh
            .releases("example/meters", ClientFamily::Tbc)
            .await
            .expect("releases");
        assert!(tbc.is_empty(), "no file for TBC in any release: {tbc:?}");
    }

    #[tokio::test]
    async fn sends_the_token_to_the_api_only() {
        let (api, web, gh) = servers(Some(TOKEN)).await;
        Mock::given(path("/rate_limit"))
            .and(header("authorization", format!("Bearer {TOKEN}").as_str()))
            .and(header_exists("x-github-api-version"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({})))
            .mount(&api)
            .await;
        gh.verify().await.expect("token accepted");
        gh.releases("example/meters", ClientFamily::Retail)
            .await
            .expect("releases");
        let downloads = web.received_requests().await.expect("recorded");
        assert!(!downloads.is_empty(), "the manifest was downloaded");
        assert!(
            downloads
                .iter()
                .all(|r| !r.headers.contains_key("authorization")),
            "downloads go without the token"
        );
    }

    #[tokio::test]
    async fn a_rejected_token_and_an_exhausted_quota_differ() {
        let api = MockServer::start().await;
        Mock::given(path("/rate_limit"))
            .respond_with(ResponseTemplate::new(401).set_body_string(format!("bad {TOKEN}")))
            .mount(&api)
            .await;
        Mock::given(path("/repos/example/meters/releases"))
            .respond_with(ResponseTemplate::new(403).insert_header("x-ratelimit-remaining", "0"))
            .mount(&api)
            .await;
        let gh = Github::with_urls(&api.uri(), &api.uri(), Some(Secret::new(TOKEN))).expect("ok");
        assert_eq!(gh.verify().await, Err(SourceError::Unauthorized));
        assert_eq!(
            gh.releases("example/meters", ClientFamily::Retail).await,
            Err(SourceError::RateLimited)
        );
    }

    #[tokio::test]
    async fn a_manifest_elsewhere_is_never_fetched() {
        let api = MockServer::start().await;
        let web = MockServer::start().await;
        let elsewhere = MockServer::start().await;
        let release = serde_json::json!([{
            "tag_name": "v1", "draft": false, "prerelease": false,
            "assets": [
                { "id": 1, "name": "release.json",
                  "browser_download_url": format!("{}/release.json", elsewhere.uri()) },
                { "id": 2, "name": "Meters.zip",
                  "browser_download_url": format!("{}/o/r/Meters.zip", web.uri()) }
            ]
        }]);
        Mock::given(path("/repos/o/r/releases"))
            .respond_with(ResponseTemplate::new(200).set_body_json(release))
            .mount(&api)
            .await;
        let gh = Github::with_urls(&api.uri(), &web.uri(), None).expect("ok");
        let found = gh.releases("o/r", ClientFamily::Retail).await.expect("ok");
        assert_eq!(found.len(), 1, "file names decide instead");
        assert!(
            elsewhere
                .received_requests()
                .await
                .expect("recorded")
                .is_empty()
        );
    }
}
