//! Wago Addons (`addons.wago.io`), with the user's own API key. Wago gives keys to its Patreon
//! supporters, who see theirs only at `addons.wago.io/patreon` after signing in with Patreon.
//!
//! The client endpoints under `/api/external` aren't in Wago's public docs (which cover the
//! author upload API and game data). Everything here was verified live (#91):
//!
//! - `GET /api/external/addons/{id}?game_version=…`: project details and the newest release per
//!   channel (`recent_release.stable|beta|alpha`) for that game type; 404 for an unknown ID.
//! - `GET /api/external/addons/_search?query=…&game_version=…`
//! - `POST /api/external/addons/_match` with `{game_version, addons: [{name, hash}]}`: one result
//!   per matched project, with the matched release, its `modules` (folder → hash), and the
//!   project's CurseForge and WoWInterface IDs. The hash is computed by
//!   `addonium_matching::wago_hash`.
//! - Auth: `Authorization: Bearer <key>`; no key gives 401. Rate limit (documented): 60 requests
//!   per minute per account, so requests are paced one per second.
//! - Game types (documented, `GET /api/data/game_versions`): `retail`, `mop`, `wotlk`, `bc`,
//!   `forever`, `classic`. There's no Cataclysm (asking for `cata` gives a server error).

use std::collections::{BTreeMap, HashSet};
use std::time::Duration;

use addonium_toc::ClientFamily;
use reqwest::header::AUTHORIZATION;
use serde::Deserialize;

use crate::model::{Distribution, Listing, Module, Project, Release, count, https_url};
use crate::time::rfc3339_ms;
use crate::{Channel, Http, Policy, Secret, Source, SourceClient, SourceError};

/// The public API.
pub const BASE_URL: &str = "https://addons.wago.io";

/// Folders per match request.
const MATCH_BATCH: usize = 100;

/// Wago's game type for a client family; `None` where Wago has none (Cataclysm Classic).
#[must_use]
pub fn game_type(family: ClientFamily) -> Option<&'static str> {
    match family {
        ClientFamily::Vanilla => Some("classic"),
        ClientFamily::Forever => Some("forever"),
        ClientFamily::Tbc => Some("bc"),
        ClientFamily::Wrath => Some("wotlk"),
        ClientFamily::Cata => None,
        ClientFamily::Mists => Some("mop"),
        ClientFamily::Retail => Some("retail"),
    }
}

/// The page for a project. Verified format: `https://addons.wago.io/addons/<id or slug>`.
#[must_use]
pub fn project_url(id: &str) -> String {
    format!("https://addons.wago.io/addons/{id}")
}

/// An installed folder to look up.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WagoFolder {
    pub folder: String,
    /// `addonium_matching::wago_hash` of the folder.
    pub hash: String,
}

/// A Wago release containing a folder with exactly this name and hash.
#[derive(Debug, Clone, PartialEq)]
pub struct WagoHit {
    pub folder: String,
    pub project: Project,
    pub release: Release,
    /// The project's newest release per channel for the game type.
    pub latest: Vec<Release>,
    /// The same addon's CurseForge project ID, as Wago records it.
    pub curseforge_id: Option<String>,
    /// The same addon's WoWInterface project ID, as Wago records it.
    pub wowinterface_id: Option<String>,
}

/// The Wago Addons client.
#[derive(Debug, Clone)]
pub struct Wago {
    http: Http,
}

impl Wago {
    /// A client using the user's key.
    ///
    /// # Errors
    ///
    /// Only if the HTTP stack can't be set up.
    pub fn new(key: &Secret) -> Result<Self, SourceError> {
        Self::with_base_url(BASE_URL, key)
    }

    /// A client against another server (tests use a local mock).
    ///
    /// # Errors
    ///
    /// Only if the HTTP stack can't be set up.
    pub fn with_base_url(base_url: &str, key: &Secret) -> Result<Self, SourceError> {
        let policy = Policy {
            // Documented limit: 60 requests per minute per account. A scan's lookups go out
            // together; a little headroom is kept below the limit.
            burst: 50,
            window: Duration::from_secs(60),
            ..Policy::default()
        };
        let http = Http::new(base_url, policy, Some((AUTHORIZATION, key.clone())))?
            .with_auth_prefix("Bearer ");
        Ok(Self { http })
    }

    /// What downloads need: Wago's download links are on its own host and require the key,
    /// unlike other sources' CDN links.
    #[must_use]
    pub fn download_auth(&self) -> Option<crate::download::DownloadAuth> {
        self.http.download_auth()
    }

    async fn details(&self, id: &str, game_type: &str) -> Result<WireAddon, SourceError> {
        let id = clean_id(id)?;
        self.http
            .get_json(&format!(
                "/api/external/addons/{id}?{}",
                query(&[("game_version", game_type)])
            ))
            .await
    }

    /// Looks up installed folders by Wago hash, in batches. A hit counts only for a folder whose
    /// name and hash are a module of the matched release.
    ///
    /// # Errors
    ///
    /// See [`SourceError`].
    pub async fn match_folders(
        &self,
        folders: &[WagoFolder],
        family: ClientFamily,
    ) -> Result<Vec<WagoHit>, SourceError> {
        let Some(game_type) = game_type(family) else {
            return Ok(Vec::new());
        };
        let mut hits = Vec::new();
        let mut seen: HashSet<(String, String)> = HashSet::new();
        for batch in folders.chunks(MATCH_BATCH) {
            let body = serde_json::json!({
                "game_version": game_type,
                "addons": batch
                    .iter()
                    .map(|f| serde_json::json!({ "name": f.folder, "hash": f.hash }))
                    .collect::<Vec<_>>(),
            });
            let response: WireMatches = self
                .http
                .post_json("/api/external/addons/_match", &body)
                .await?;
            for found in response.addons {
                let Some(release) = found.matched_release.as_ref() else {
                    continue;
                };
                let modules = &found.modules;
                for folder in batch {
                    let valid = modules.iter().any(|(name, m)| {
                        name.eq_ignore_ascii_case(&folder.folder)
                            && m.hash.eq_ignore_ascii_case(&folder.hash)
                    });
                    if !valid || !seen.insert((folder.folder.to_lowercase(), found.id.clone())) {
                        continue;
                    }
                    let module_list: Vec<Module> = modules
                        .iter()
                        .map(|(name, m)| Module {
                            folder: name.clone(),
                            fingerprint: None,
                            wago_hash: (!m.hash.is_empty()).then(|| m.hash.to_lowercase()),
                        })
                        .collect();
                    hits.push(WagoHit {
                        folder: folder.folder.clone(),
                        project: found.to_project(),
                        release: release.to_release(&found.id, None, game_type, &module_list),
                        latest: found
                            .recent_releases
                            .iter()
                            .filter_map(|(channel, r)| {
                                Some(r.as_ref()?.to_release(
                                    &found.id,
                                    channel_of(channel),
                                    game_type,
                                    &[],
                                ))
                            })
                            .collect(),
                        curseforge_id: found.cf.as_ref().and_then(id_text),
                        wowinterface_id: found.wowi.as_ref().and_then(id_text),
                    });
                }
            }
        }
        Ok(hits)
    }
}

fn query(pairs: &[(&str, &str)]) -> String {
    let mut out = form_urlencoded::Serializer::new(String::new());
    for (k, v) in pairs {
        out.append_pair(k, v);
    }
    out.finish()
}

/// Wago IDs are short alphanumeric strings, and slugs (which the same endpoint accepts, and other
/// managers record, #201) add `-` and `_`. Anything else can't exist, and never reaches a URL.
fn clean_id(id: &str) -> Result<&str, SourceError> {
    let id = id.trim();
    if id.is_empty()
        || id.len() > 64
        || !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        || !id.bytes().any(|b| b.is_ascii_alphanumeric())
    {
        return Err(SourceError::NotFound);
    }
    Ok(id)
}

fn channel_of(name: &str) -> Option<Channel> {
    match name {
        "stable" => Some(Channel::Stable),
        "beta" => Some(Channel::Beta),
        "alpha" => Some(Channel::Alpha),
        _ => None,
    }
}

/// Cross-source IDs arrive as strings or numbers, sometimes null.
fn id_text(value: &serde_json::Value) -> Option<String> {
    match value {
        serde_json::Value::String(s) if !s.trim().is_empty() => Some(s.trim().to_owned()),
        serde_json::Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

impl SourceClient for Wago {
    fn kind(&self) -> Source {
        Source::Wago
    }

    /// Checks the key with a small authenticated search (a bad key gives 401).
    async fn verify(&self) -> Result<(), SourceError> {
        let _: serde_json::Value = self
            .http
            .get_json(&format!(
                "/api/external/addons/_search?{}",
                query(&[("query", "wago"), ("game_version", "retail")])
            ))
            .await?;
        Ok(())
    }

    async fn project(&self, id: &str) -> Result<Project, SourceError> {
        // Details are per game type; retail is fine for name, summary and authors.
        Ok(self.details(id, "retail").await?.to_project())
    }

    async fn search(&self, text: &str, family: ClientFamily) -> Result<Vec<Project>, SourceError> {
        let Some(game_type) = game_type(family) else {
            return Ok(Vec::new());
        };
        let text = text.trim();
        if text.is_empty() {
            return Ok(Vec::new());
        }
        let response: WireSearch = self
            .http
            .get_json(&format!(
                "/api/external/addons/_search?{}",
                query(&[("query", text), ("game_version", game_type)])
            ))
            .await?;
        Ok(response.data.iter().map(WireAddon::to_project).collect())
    }

    async fn releases(
        &self,
        project_id: &str,
        family: ClientFamily,
    ) -> Result<Vec<Release>, SourceError> {
        Ok(self.project_and_releases(project_id, family).await?.1)
    }
}

impl Wago {
    /// A project and its recent releases for a client family, from one request where the family
    /// has a Wago game type (the project alone otherwise).
    ///
    /// # Errors
    ///
    /// See [`SourceError`].
    pub async fn project_and_releases(
        &self,
        project_id: &str,
        family: ClientFamily,
    ) -> Result<(Project, Vec<Release>), SourceError> {
        let Some(game_type) = game_type(family) else {
            return Ok((self.project(project_id).await?, Vec::new()));
        };
        let addon = self.details(project_id, game_type).await?;
        let mut releases: Vec<Release> = addon
            .recent_release
            .iter()
            .filter_map(|(channel, r)| {
                Some(
                    r.as_ref()?
                        .to_release(&addon.id, channel_of(channel), game_type, &[]),
                )
            })
            .collect();
        releases.sort_by_key(|r| r.channel);
        Ok((addon.to_project(), releases))
    }
}

// ---- Wire format (only the fields we use) ----

#[derive(Deserialize)]
struct WireAddon {
    id: String,
    #[serde(default, alias = "name")]
    display_name: Option<String>,
    #[serde(default)]
    summary: Option<String>,
    #[serde(default)]
    authors: Vec<serde_json::Value>,
    #[serde(default)]
    website_url: Option<String>,
    #[serde(default)]
    website: Option<String>,
    /// Details: newest release per channel for the requested game type.
    #[serde(default)]
    recent_release: BTreeMap<String, Option<WireRelease>>,
    /// Search results: the same, under another name.
    #[serde(default)]
    releases: BTreeMap<String, Option<WireRelease>>,
    #[serde(default)]
    download_count: Option<f64>,
    #[serde(default)]
    thumbnail_image: Option<String>,
}

#[derive(Deserialize)]
struct WireSearch {
    #[serde(default)]
    data: Vec<WireAddon>,
}

#[derive(Deserialize)]
struct WireMatches {
    #[serde(default)]
    addons: Vec<WireMatch>,
}

#[derive(Deserialize)]
struct WireMatch {
    id: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    authors: Vec<serde_json::Value>,
    #[serde(default)]
    website_url: Option<String>,
    #[serde(default)]
    matched_release: Option<WireRelease>,
    #[serde(default)]
    recent_releases: BTreeMap<String, Option<WireRelease>>,
    #[serde(default)]
    modules: BTreeMap<String, WireModule>,
    #[serde(default)]
    cf: Option<serde_json::Value>,
    #[serde(default)]
    wowi: Option<serde_json::Value>,
}

#[derive(Deserialize)]
struct WireModule {
    #[serde(default)]
    hash: String,
}

/// A release, in either of Wago's two shapes (details or match).
#[derive(Deserialize)]
struct WireRelease {
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    label: String,
    #[serde(default)]
    stability: Option<String>,
    #[serde(default)]
    created_at: Option<String>,
    #[serde(default, alias = "download_link")]
    link: Option<String>,
    #[serde(default)]
    supported_patches: Vec<String>,
    #[serde(flatten)]
    rest: BTreeMap<String, serde_json::Value>,
}

fn author_names(authors: &[serde_json::Value]) -> Vec<String> {
    authors
        .iter()
        .filter_map(|a| match a {
            serde_json::Value::String(s) => Some(s.clone()),
            serde_json::Value::Object(o) => o
                .get("name")
                .or_else(|| o.get("display_name"))
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned),
            _ => None,
        })
        .collect()
}

fn https(url: Option<&String>) -> Option<String> {
    url.filter(|u| u.starts_with("https://")).cloned()
}

impl WireAddon {
    fn to_project(&self) -> Project {
        Project {
            source: Source::Wago,
            id: self.id.clone(),
            name: self.display_name.clone().unwrap_or_else(|| self.id.clone()),
            summary: self.summary.clone().unwrap_or_default(),
            authors: author_names(&self.authors),
            url: https(self.website_url.as_ref()).or_else(|| Some(project_url(&self.id))),
            source_code_url: https(self.website.as_ref()).filter(|u| u.contains("github.com")),
            // Wago has no per-project restriction for clients.
            distribution: Distribution::Allowed,
            listing: Listing {
                downloads: count(self.download_count),
                // The newest release on any channel.
                updated_ms: self
                    .recent_release
                    .values()
                    .chain(self.releases.values())
                    .flatten()
                    .filter_map(|r| r.created_at.as_deref().and_then(rfc3339_ms))
                    .reduce(f64::max),
                logo_url: https_url(self.thumbnail_image.as_deref()),
            },
        }
    }
}

impl WireMatch {
    fn to_project(&self) -> Project {
        Project {
            source: Source::Wago,
            id: self.id.clone(),
            name: self.name.clone().unwrap_or_else(|| self.id.clone()),
            summary: String::new(),
            authors: author_names(&self.authors),
            url: https(self.website_url.as_ref()).or_else(|| Some(project_url(&self.id))),
            source_code_url: None,
            distribution: Distribution::Allowed,
            listing: Listing::default(),
        }
    }
}

impl WireRelease {
    /// The release ID: given in match results, else the download link's path segment
    /// (`/external/download/<id>?link=…`), which carries the same ID.
    fn release_id(&self) -> Option<String> {
        self.id.clone().filter(|i| !i.is_empty()).or_else(|| {
            let link = self.link.as_deref()?;
            let path = link.split('?').next()?;
            path.rsplit('/')
                .next()
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
        })
    }

    fn to_release(
        &self,
        project_id: &str,
        channel: Option<Channel>,
        game_type: &str,
        modules: &[Module],
    ) -> Release {
        let channel = channel
            .or_else(|| self.stability.as_deref().and_then(channel_of))
            .unwrap_or(Channel::Stable);
        // Details list `supported_<type>_patches`; match results list `supported_patches`.
        let key = format!("supported_{game_type}_patches");
        let game_versions = if self.supported_patches.is_empty() {
            self.rest
                .get(&key)
                .and_then(serde_json::Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(serde_json::Value::as_str)
                        .map(str::to_owned)
                        .collect()
                })
                .unwrap_or_default()
        } else {
            self.supported_patches.clone()
        };
        let link = self.link.clone().filter(|l| l.starts_with("https://"));
        Release {
            project_id: project_id.to_owned(),
            id: self.release_id().unwrap_or_else(|| self.label.clone()),
            version: self.label.clone(),
            file_name: String::new(),
            channel,
            released_ms: self.created_at.as_deref().and_then(rfc3339_ms),
            download_url: link,
            game_versions,
            modules: modules.to_vec(),
            size: None,
            hash: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wiremock::matchers::{body_partial_json, header, method, path, query_param};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    const KEY: &str = "synthetic-wago-key-0123";

    fn fixture(name: &str) -> serde_json::Value {
        let path = format!(
            "{}/../../fixtures/sources/wago/{name}",
            env!("CARGO_MANIFEST_DIR")
        );
        let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
        serde_json::from_str(&text).expect("fixture is JSON")
    }

    async fn client() -> (MockServer, Wago) {
        let server = MockServer::start().await;
        let wago = Wago::with_base_url(&server.uri(), &Secret::new(KEY)).expect("client");
        (server, wago)
    }

    /// Wago's download links are on its own host and need the key, as a bearer token (#25).
    #[tokio::test]
    async fn downloads_carry_the_key() {
        let (server, wago) = client().await;
        Mock::given(path("/external/download/rElSt4bl"))
            .and(header("authorization", format!("Bearer {KEY}").as_str()))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(b"zip".to_vec()))
            .mount(&server)
            .await;
        let auth = wago.download_auth().expect("auth");
        assert!(!format!("{auth:?}").contains(KEY), "the key is redacted");
        let d = crate::download::Downloader::for_local_tests().expect("downloader");
        let mut got = Vec::new();
        let mut sink = |chunk: &[u8]| {
            got.extend_from_slice(chunk);
            Ok(())
        };
        let url = format!("{}/external/download/rElSt4bl?link=synthetic", server.uri());
        d.fetch_with(&url, Some(&auth), 10, &mut sink)
            .await
            .expect("downloaded");
        assert_eq!(got, b"zip");
    }

    #[test]
    fn game_types_and_ids() {
        assert_eq!(game_type(ClientFamily::Forever), Some("forever"));
        assert_eq!(game_type(ClientFamily::Cata), None);
        assert!(clean_id("baNDDpNo").is_ok());
        assert_eq!(clean_id(" deadly-boss_mods "), Ok("deadly-boss_mods"));
        for hostile in [
            "../x",
            "",
            "-",
            "a/b",
            "..",
            "a.b",
            "a?b=1",
            "a#b",
            "a%2Fb",
            "a b",
            "a\\b",
            "a\nb",
            "caf\u{e9}",
            "x@evil.example",
        ] {
            assert_eq!(clean_id(hostile), Err(SourceError::NotFound), "{hostile:?}");
        }
        assert_eq!(clean_id(&"a".repeat(65)), Err(SourceError::NotFound));
    }

    #[tokio::test]
    async fn sends_the_key_as_a_bearer_token() {
        let (server, wago) = client().await;
        Mock::given(path("/api/external/addons/_search"))
            .and(header("authorization", format!("Bearer {KEY}").as_str()))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(serde_json::json!({ "data": [] })),
            )
            .mount(&server)
            .await;
        assert_eq!(wago.verify().await, Ok(()));
    }

    #[tokio::test]
    async fn a_rejected_key_is_unauthorized() {
        let (server, wago) = client().await;
        Mock::given(path("/api/external/addons/_search"))
            .respond_with(ResponseTemplate::new(401))
            .mount(&server)
            .await;
        assert_eq!(wago.verify().await, Err(SourceError::Unauthorized));
    }

    #[tokio::test]
    async fn the_bare_key_is_never_echoed_in_errors() {
        let (server, wago) = client().await;
        Mock::given(path("/api/external/addons/_search"))
            // A misbehaving server echoing the bare key.
            .respond_with(ResponseTemplate::new(400).set_body_string(format!("bad token {KEY}")))
            .mount(&server)
            .await;
        let err = wago.verify().await.expect_err("rejected");
        assert!(
            matches!(err, SourceError::Unexpected { status: 400, .. }),
            "{err:?}"
        );
        assert!(!format!("{err} {err:?}").contains(KEY), "{err:?}");
    }

    #[tokio::test]
    async fn reads_a_project_and_its_releases_per_channel() {
        let (server, wago) = client().await;
        Mock::given(path("/api/external/addons/exAmPl3a"))
            .and(query_param("game_version", "forever"))
            .respond_with(ResponseTemplate::new(200).set_body_json(fixture("addon.json")))
            .mount(&server)
            .await;
        Mock::given(path("/api/external/addons/exAmPl3a"))
            .and(query_param("game_version", "retail"))
            .respond_with(ResponseTemplate::new(200).set_body_json(fixture("addon.json")))
            .mount(&server)
            .await;
        let project = wago.project("exAmPl3a").await.expect("project");
        assert_eq!(project.source, Source::Wago);
        assert_eq!(project.name, "Example Cooldowns");
        assert_eq!(project.authors, vec!["ExampleAuthor"]);
        assert_eq!(
            project.url.as_deref(),
            Some("https://addons.wago.io/addons/example-cooldowns")
        );
        assert_eq!(
            project.source_code_url.as_deref(),
            Some("https://github.com/example/example-cooldowns")
        );

        let releases = wago
            .releases("exAmPl3a", ClientFamily::Forever)
            .await
            .expect("releases");
        let summary: Vec<(&str, &str, Channel, Vec<String>)> = releases
            .iter()
            .map(|r| {
                (
                    r.id.as_str(),
                    r.version.as_str(),
                    r.channel,
                    r.game_versions.clone(),
                )
            })
            .collect();
        assert_eq!(
            summary,
            vec![
                (
                    "rElSt4bl",
                    "2.0.0",
                    Channel::Stable,
                    vec!["1.60.1".to_owned()]
                ),
                (
                    "rElB3ta1",
                    "2.1.0-beta.1",
                    Channel::Beta,
                    vec!["1.60.1".to_owned()]
                ),
            ]
        );
        assert_eq!(releases[0].released_ms, Some(1_797_099_663_000.0));
        assert!(!releases[0].withheld());
        assert!(
            wago.releases("exAmPl3a", ClientFamily::Cata)
                .await
                .expect("ok")
                .is_empty(),
            "Wago has no Cataclysm"
        );
    }

    #[tokio::test]
    async fn unknown_projects_are_not_found() {
        let (server, wago) = client().await;
        Mock::given(path("/api/external/addons/zzzzzzzz"))
            .respond_with(ResponseTemplate::new(404).set_body_json(
                serde_json::json!({ "message": "No query results for model [App\\Models\\Addon]." }),
            ))
            .mount(&server)
            .await;
        assert_eq!(wago.project("zzzzzzzz").await, Err(SourceError::NotFound));
    }

    #[tokio::test]
    async fn searches_per_game_type() {
        let (server, wago) = client().await;
        Mock::given(path("/api/external/addons/_search"))
            .and(query_param("query", "example & co"))
            .and(query_param("game_version", "mop"))
            .respond_with(ResponseTemplate::new(200).set_body_json(fixture("search.json")))
            .mount(&server)
            .await;
        let found = wago
            .search(" example & co ", ClientFamily::Mists)
            .await
            .expect("search");
        assert_eq!(
            found
                .iter()
                .map(|p| (p.id.as_str(), p.name.as_str()))
                .collect::<Vec<_>>(),
            vec![
                ("exAmPl3a", "Example Cooldowns"),
                ("exAmPl3c", "Example Bars")
            ]
        );
        assert_eq!(
            found[0].listing,
            Listing {
                downloads: Some(10),
                updated_ms: Some(1_793_491_200_000.0),
                logo_url: Some("https://example.invalid/wago-thumb.png".to_owned()),
            }
        );
    }

    #[tokio::test]
    async fn matches_only_folders_with_the_same_name_and_hash() {
        let (server, wago) = client().await;
        Mock::given(method("POST"))
            .and(path("/api/external/addons/_match"))
            .and(body_partial_json(
                serde_json::json!({ "game_version": "retail" }),
            ))
            .respond_with(ResponseTemplate::new(200).set_body_json(fixture("match.json")))
            .mount(&server)
            .await;
        let folders = [
            ("ExampleCooldowns", "11111111111111111111111111111111"),
            (
                "examplecooldowns_config",
                "22222222222222222222222222222222",
            ),
            ("ExampleEdited", "99999999999999999999999999999999"), // hash differs
            ("Renamed", "33333333333333333333333333333333"),       // hash of another folder
        ]
        .map(|(folder, hash)| WagoFolder {
            folder: folder.to_owned(),
            hash: hash.to_owned(),
        });
        let hits = wago
            .match_folders(&folders, ClientFamily::Retail)
            .await
            .expect("match");
        let got: Vec<(&str, &str, &str)> = hits
            .iter()
            .map(|h| {
                (
                    h.folder.as_str(),
                    h.project.id.as_str(),
                    h.release.id.as_str(),
                )
            })
            .collect();
        assert_eq!(
            got,
            vec![
                ("ExampleCooldowns", "exAmPl3a", "rElSt4bl"),
                ("examplecooldowns_config", "exAmPl3a", "rElSt4bl"),
            ]
        );
        let hit = &hits[0];
        assert_eq!(hit.curseforge_id.as_deref(), Some("900101"));
        assert_eq!(hit.wowinterface_id.as_deref(), Some("90001"));
        assert_eq!(hit.release.game_versions, vec!["12.1.7"]);
        assert_eq!(
            hit.latest
                .iter()
                .map(|r| (r.channel, r.version.as_str()))
                .collect::<Vec<_>>(),
            vec![(Channel::Beta, "2.1.0-beta.1"), (Channel::Stable, "2.0.0")]
        );
        assert_eq!(hit.release.modules.len(), 3);
        // Each module keeps its hash, so grouping can check the files are the same (#159).
        assert!(
            hit.release
                .modules
                .iter()
                .any(|m| m.folder == "ExampleCooldowns_Config"
                    && m.wago_hash.as_deref() == Some("22222222222222222222222222222222"))
        );
        assert!(
            wago.match_folders(&folders, ClientFamily::Cata)
                .await
                .expect("ok")
                .is_empty()
        );
    }
}
