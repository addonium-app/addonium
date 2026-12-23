//! GitLab Releases (`gitlab.com/api/v4`), gitlab.com only. The token is optional (ADR-0012).
//!
//! - **A project is its full path**, `group/project` or `group/subgroup/project`, lowercased
//!   (GitLab finds paths regardless of case). GitLab isn't searched by name, like GitHub: projects
//!   come from other sources' links, pasted links and imported records.
//! - **Quota:** without a token, gitlab.com allows 60 API requests an hour per IP. A check costs
//!   one request per project. The token is sent as `PRIVATE-TOKEN`.
//! - **Files:** a release lists links, which may point at any host, with no size or checksum.
//!   Which file suits a game version is decided in `forge.rs`, among all of them; a file chosen
//!   on another host is refused, so downloads stay on gitlab.com (https). The generated source
//!   archives are never used (they're unpackaged). Upcoming releases (dated in the future) are
//!   skipped.

use addonium_toc::ClientFamily;
use reqwest::header::HeaderName;
use serde::Deserialize;

use crate::forge::{self, Asset, ForgeRelease, Manifest};
use crate::model::{Distribution, Listing, Project, Release};
use crate::time::rfc3339_ms;
use crate::{Http, Policy, Secret, Source, SourceClient, SourceError};

/// The REST API.
pub const API_URL: &str = "https://gitlab.com/api/v4";

/// Where release files are downloaded from: only links under it are used.
pub const WEB_URL: &str = "https://gitlab.com";

/// Releases read per project (newest first).
const RELEASES_PER_PAGE: u32 = 10;

/// Release manifests fetched per project at most (the newest releases).
const MANIFESTS: usize = 5;

/// The most path levels accepted (GitLab allows 20 levels of subgroups).
const MAX_LEVELS: usize = 21;

/// The project path from a bare path or a gitlab.com URL, lowercased. In URLs, the path ends at
/// `/-/` (`https://gitlab.com/group/sub/project/-/releases`), and a trailing `.git` is dropped.
/// `None` for anything else.
#[must_use]
pub fn project_path(text: &str) -> Option<String> {
    let text = text.trim();
    let unschemed = text
        .strip_prefix("https://")
        .or_else(|| text.strip_prefix("http://"));
    let bare = unschemed.unwrap_or(text);
    let bare = bare.strip_prefix("www.").unwrap_or(bare);
    let rest = match bare.strip_prefix("gitlab.com/") {
        Some(rest) => rest,
        // A URL must be on gitlab.com; without a scheme, it's a bare path.
        None if unschemed.is_some() || bare.contains("://") => return None,
        None => bare,
    };
    let rest = rest.split(['?', '#']).next().unwrap_or_default();
    let mut parts: Vec<&str> = rest
        .split('/')
        .take_while(|p| *p != "-")
        .filter(|p| !p.is_empty())
        .collect();
    if let Some(last) = parts.last_mut() {
        *last = last.strip_suffix(".git").unwrap_or(last);
    }
    let valid = |s: &&str| {
        !s.is_empty()
            && s.len() <= 255
            && *s != "."
            && *s != ".."
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
    };
    ((2..=MAX_LEVELS).contains(&parts.len()) && parts.iter().all(valid))
        .then(|| parts.join("/").to_ascii_lowercase())
}

/// The GitLab client.
#[derive(Debug, Clone)]
pub struct Gitlab {
    api: Http,
    /// Downloads, without the token. Release links outside it are never used.
    web: Http,
}

impl Gitlab {
    /// A client for gitlab.com, with the user's token if they gave one.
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
        let auth = token.map(|t| (HeaderName::from_static("private-token"), t));
        Ok(Self {
            api: Http::new(api, policy, auth)?,
            web: Http::new(web, policy, None)?,
        })
    }

    /// The API's form of a project ID: its path, with `/` encoded.
    fn encoded(id: &str) -> Result<String, SourceError> {
        // Paths hold only letters, digits, `-`, `_`, `.` and `/` (see `project_path`).
        project_path(id)
            .map(|p| p.replace('/', "%2F"))
            .ok_or(SourceError::NotFound)
    }

    /// The packager's manifest for a release, if it has one on gitlab.com. A manifest that
    /// fails to download or parse is ignored: file names decide instead.
    async fn manifest(&self, release: &ForgeRelease) -> Option<Manifest> {
        let asset = release.manifest_asset()?;
        let path = self.web.path_of(&asset.url)?;
        self.web.get_json(path).await.ok()
    }
}

impl SourceClient for Gitlab {
    fn kind(&self) -> Source {
        Source::Gitlab
    }

    /// Checks that GitLab answers: one public project list entry. With a token, a rejected
    /// token fails here too, since GitLab refuses requests that carry one it doesn't accept.
    async fn verify(&self) -> Result<(), SourceError> {
        let _: serde_json::Value = self
            .api
            .get_json("/projects?per_page=1&simple=true")
            .await?;
        Ok(())
    }

    async fn project(&self, id: &str) -> Result<Project, SourceError> {
        let encoded = Self::encoded(id)?;
        let project: WireProject = self.api.get_json(&format!("/projects/{encoded}")).await?;
        project.into_project()
    }

    /// GitLab isn't searched by name (ADR-0012).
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
        let path = project_path(project_id).ok_or(SourceError::NotFound)?;
        let encoded = Self::encoded(&path)?;
        let wire: Vec<WireRelease> = self
            .api
            .get_json(&format!(
                "/projects/{encoded}/releases?per_page={RELEASES_PER_PAGE}"
            ))
            .await?;
        let releases: Vec<ForgeRelease> = wire
            .into_iter()
            .filter(|r| !r.upcoming_release)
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
                // The file is chosen among all the release's links, so a file elsewhere still
                // counts as that game version's; it's then refused rather than replaced.
                self.web.path_of(&asset.url)?;
                Some(forge::to_release(&path, release, asset, versions))
            })
            .collect())
    }
}

// ---- Wire format (only the fields we use) ----

#[derive(Deserialize)]
struct WireProject {
    path_with_namespace: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    web_url: Option<String>,
}

impl WireProject {
    fn into_project(self) -> Result<Project, SourceError> {
        let id = project_path(&self.path_with_namespace).ok_or(SourceError::NotFound)?;
        let url = self.web_url.filter(|u| u.starts_with("https://"));
        Ok(Project {
            source: Source::Gitlab,
            // The top-level group or user, as GitHub gives the repository's owner.
            authors: self
                .path_with_namespace
                .split('/')
                .next()
                .map(str::to_owned)
                .into_iter()
                .collect(),
            id,
            name: self.name,
            summary: self.description.unwrap_or_default(),
            url: url.clone(),
            source_code_url: url,
            // Public releases have no distribution restriction.
            distribution: Distribution::Allowed,
            // GitLab has no search here (ADR-0012), so nothing to list.
            listing: Listing::default(),
        })
    }
}

#[derive(Deserialize)]
struct WireRelease {
    tag_name: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    released_at: Option<String>,
    /// Set (to true) only on releases dated in the future.
    #[serde(default)]
    upcoming_release: bool,
    #[serde(default)]
    assets: WireAssets,
}

#[derive(Deserialize, Default)]
struct WireAssets {
    /// Uploaded or linked files. `sources` (generated archives) are never read.
    #[serde(default)]
    links: Vec<WireLink>,
}

#[derive(Deserialize)]
struct WireLink {
    id: u64,
    name: String,
    url: String,
    #[serde(default)]
    link_type: Option<String>,
}

impl WireRelease {
    fn into_forge(self) -> ForgeRelease {
        ForgeRelease {
            tag: self.tag_name,
            name: self.name.unwrap_or_default(),
            // GitLab has no prerelease flag: the tag or name decides.
            prerelease: false,
            released_ms: self.released_at.as_deref().and_then(rfc3339_ms),
            assets: self
                .assets
                .links
                .into_iter()
                // Not screenshots or runbooks. Links to other hosts stay, so they count when
                // choosing a file; one chosen there is refused (see `releases`).
                .filter(|l| !matches!(l.link_type.as_deref(), Some("image" | "runbook")))
                .map(|l| Asset {
                    id: l.id.to_string(),
                    name: l.name,
                    url: l.url,
                    size: None,
                    hash: None,
                })
                .collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Channel;
    use wiremock::matchers::{header, path, query_param};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    const TOKEN: &str = "test-token-0123456789";
    const PROJECT: &str = "/api/v4/projects/examplegroup%2Faddons%2Fexample-meters";

    /// A fixture with `{web}` and `{elsewhere}` replaced by servers' addresses.
    fn fixture(name: &str, web: &str, elsewhere: &str) -> serde_json::Value {
        let path = format!(
            "{}/../../fixtures/sources/gitlab/{name}",
            env!("CARGO_MANIFEST_DIR")
        );
        let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
        serde_json::from_str(&text.replace("{web}", web).replace("{elsewhere}", elsewhere))
            .expect("fixture is JSON")
    }

    struct Servers {
        api: MockServer,
        web: MockServer,
        elsewhere: MockServer,
        client: Gitlab,
    }

    async fn servers(token: Option<&str>) -> Servers {
        let api = MockServer::start().await;
        let web = MockServer::start().await;
        let elsewhere = MockServer::start().await;
        let f = |name| fixture(name, &web.uri(), &elsewhere.uri());
        Mock::given(path(PROJECT))
            .respond_with(ResponseTemplate::new(200).set_body_json(f("project.json")))
            .mount(&api)
            .await;
        Mock::given(path(format!("{PROJECT}/releases")))
            .and(query_param("per_page", "10"))
            .respond_with(ResponseTemplate::new(200).set_body_json(f("releases.json")))
            .mount(&api)
            .await;
        Mock::given(path(
            "/examplegroup/addons/example-meters/-/package_files/4003/download",
        ))
        .respond_with(ResponseTemplate::new(200).set_body_json(f("release.json")))
        .mount(&web)
        .await;
        let client = Gitlab::with_urls(
            &format!("{}/api/v4", api.uri()),
            &web.uri(),
            token.map(Secret::new),
        )
        .expect("client");
        Servers {
            api,
            web,
            elsewhere,
            client,
        }
    }

    #[test]
    fn reads_project_paths() {
        let p = |t| project_path(t);
        assert_eq!(p("group/project").as_deref(), Some("group/project"));
        assert_eq!(
            p("https://gitlab.com/Group/Sub/Project/-/releases?x#y").as_deref(),
            Some("group/sub/project")
        );
        assert_eq!(p("https://www.gitlab.com/a/b.git").as_deref(), Some("a/b"));
        assert_eq!(p("gitlab.com/a/b/").as_deref(), Some("a/b"));
        assert_eq!(p("https://github.com/a/b"), None);
        assert_eq!(p("https://gitlab.com.example.invalid/a/b"), None);
        assert_eq!(p("ftp://gitlab.com/a/b"), None);
        assert_eq!(p("https://gitlab.com/a"), None, "a project is in a group");
        assert_eq!(p("a/../b"), None);
        assert_eq!(p("a/b%2Fc"), None);
        assert_eq!(p(&vec!["g"; 22].join("/")), None, "too deep");
    }

    #[tokio::test]
    async fn reads_a_project_in_a_subgroup() {
        let s = servers(None).await;
        let project = s
            .client
            .project("https://gitlab.com/ExampleGroup/addons/example-meters")
            .await
            .expect("project");
        assert_eq!(project.source, Source::Gitlab);
        assert_eq!(project.id, "examplegroup/addons/example-meters");
        assert_eq!(project.name, "Example Meters");
        assert_eq!(project.summary, "Example damage meters on GitLab.");
        assert_eq!(project.authors, vec!["ExampleGroup"]);
        assert_eq!(
            project.url.as_deref(),
            Some("https://gitlab.com/ExampleGroup/addons/example-meters")
        );
        assert_eq!(project.distribution, Distribution::Allowed);
        assert_eq!(
            s.client.project("not a path").await,
            Err(SourceError::NotFound)
        );
        assert!(
            s.client
                .search("meters", ClientFamily::Retail)
                .await
                .expect("ok")
                .is_empty()
        );
    }

    #[tokio::test]
    async fn picks_gitlab_files_and_skips_upcoming_releases() {
        let s = servers(None).await;
        let retail = s
            .client
            .releases("examplegroup/addons/example-meters", ClientFamily::Retail)
            .await
            .expect("releases");
        // v4.1.0 is upcoming; v4.0.0 has a manifest; the others are named by file.
        assert_eq!(
            retail
                .iter()
                .map(|r| r.version.as_str())
                .collect::<Vec<_>>(),
            vec!["v4.0.0", "v3.9.0-beta", "v3.8.0"]
        );
        let newest = &retail[0];
        assert_eq!(newest.file_name, "ExampleMeters-v4.0.0.zip");
        assert_eq!(newest.game_versions, vec!["12.1.0", "5.5.1"]);
        assert_eq!(newest.channel, Channel::Stable);
        assert_eq!(newest.id, "4001");
        assert_eq!(newest.project_id, "examplegroup/addons/example-meters");
        assert_eq!((newest.size, &newest.hash), (None, &None));
        assert_eq!(
            newest.download_url,
            Some(format!(
                "{}/examplegroup/addons/example-meters/-/package_files/4001/download",
                s.web.uri()
            ))
        );
        assert_eq!(newest.released_ms, Some(1_797_000_000_000.0));
        assert_eq!(retail[1].channel, Channel::Beta, "from the tag");

        let mists = s
            .client
            .releases("examplegroup/addons/example-meters", ClientFamily::Mists)
            .await
            .expect("releases");
        // v3.9.0-beta's Mists file is on another host, so that release offers nothing for Mists.
        assert_eq!(
            mists
                .iter()
                .map(|r| r.file_name.as_str())
                .collect::<Vec<_>>(),
            vec!["ExampleMeters-v4.0.0.zip", "ExampleMeters-v3.8.0-mists.zip"]
        );
        assert!(
            s.elsewhere
                .received_requests()
                .await
                .expect("recorded")
                .is_empty(),
            "nothing is fetched from another host"
        );
    }

    #[tokio::test]
    async fn sends_the_token_to_the_api_only() {
        let s = servers(Some(TOKEN)).await;
        Mock::given(path("/api/v4/projects"))
            .and(header("private-token", TOKEN))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!([])))
            .mount(&s.api)
            .await;
        s.client.verify().await.expect("token accepted");
        s.client
            .releases("examplegroup/addons/example-meters", ClientFamily::Retail)
            .await
            .expect("releases");
        let downloads = s.web.received_requests().await.expect("recorded");
        assert!(!downloads.is_empty(), "the manifest was downloaded");
        assert!(
            downloads
                .iter()
                .all(|r| !r.headers.contains_key("private-token")),
            "downloads go without the token"
        );
    }

    #[tokio::test]
    async fn a_rejected_token_is_reported() {
        let api = MockServer::start().await;
        Mock::given(path("/projects"))
            .respond_with(ResponseTemplate::new(401).set_body_string(format!("bad {TOKEN}")))
            .mount(&api)
            .await;
        let gl = Gitlab::with_urls(&api.uri(), &api.uri(), Some(Secret::new(TOKEN))).expect("ok");
        assert_eq!(gl.verify().await, Err(SourceError::Unauthorized));
    }
}
