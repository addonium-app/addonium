//! CurseForge (`api.curseforge.com`, "CurseForge for Studios"), with the user's own key.
//!
//! - **Withheld distribution:** when an author sets `allowModDistribution: false`, CurseForge
//!   returns files with `downloadUrl: null` (and the download-url endpoint answers 403 with an
//!   empty body). Such releases come back with no download URL and are never fetched another way
//!   on CurseForge (hard rule 6); the project is marked [`Distribution::Withheld`].
//! - **Fingerprints:** looked up in batches. A hit only counts when the returned file is a World
//!   of Warcraft file with a module whose name and fingerprint equal the folder's: the lookup
//!   also matches whole-file fingerprints from other games (#89).
//! - Nothing returned here is persisted (ADR-0010).

use std::collections::{BTreeMap, HashSet};

use addonium_toc::ClientFamily;
use reqwest::header::HeaderName;
use serde::Deserialize;

use crate::model::{
    Distribution, FileHash, HashAlgorithm, Listing, Module, Project, Release, count, https_url,
};
use crate::time::rfc3339_ms;
use crate::{Channel, Http, Policy, Secret, Source, SourceClient, SourceError};

/// The public API.
pub const BASE_URL: &str = "https://api.curseforge.com";

/// CurseForge's game ID for World of Warcraft.
const WOW_GAME_ID: u64 = 1;

/// Fingerprints per lookup request.
const FINGERPRINT_BATCH: usize = 200;

/// Files per release listing (the newest come first).
const FILES_PAGE: u32 = 50;

/// Search results per query.
const SEARCH_PAGE: u32 = 20;

/// CurseForge's game version types for a client family (`GET /v1/games/1/version-types`).
#[must_use]
pub fn version_types(family: ClientFamily) -> &'static [u32] {
    match family {
        ClientFamily::Vanilla => &[67_408],
        ClientFamily::Forever => &[88_568],
        ClientFamily::Tbc => &[73_246],
        // Wrath Classic and Wrath "Titan Reforged" (3.80) are both Wrath-family clients.
        ClientFamily::Wrath => &[73_713, 81_212],
        ClientFamily::Cata => &[77_522],
        ClientFamily::Mists => &[79_434],
        ClientFamily::Retail => &[517],
    }
}

/// An installed folder to look up.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderFingerprint {
    pub folder: String,
    pub fingerprint: u32,
}

/// A CurseForge release containing a folder with exactly this name and fingerprint.
#[derive(Debug, Clone, PartialEq)]
pub struct FingerprintHit {
    pub folder: String,
    pub fingerprint: u32,
    pub project_id: String,
    pub release: Release,
    /// CurseForge reported every module of the release as installed (an exact match), not only
    /// some of them.
    pub exact: bool,
}

/// The CurseForge client.
#[derive(Debug, Clone)]
pub struct Curseforge {
    http: Http,
}

impl Curseforge {
    /// A client using the user's key.
    ///
    /// # Errors
    ///
    /// Only if the HTTP stack can't be set up.
    pub fn new(key: Secret) -> Result<Self, SourceError> {
        Self::with_base_url(BASE_URL, key)
    }

    /// A client against another server (tests use a local mock).
    ///
    /// # Errors
    ///
    /// Only if the HTTP stack can't be set up.
    pub fn with_base_url(base_url: &str, key: Secret) -> Result<Self, SourceError> {
        let http = Http::new(
            base_url,
            Policy::default(),
            Some((HeaderName::from_static("x-api-key"), key)),
        )?;
        Ok(Self { http })
    }

    /// Several projects in one request. Unknown IDs are left out.
    ///
    /// # Errors
    ///
    /// See [`SourceError`].
    pub async fn projects(&self, ids: &[u64]) -> Result<Vec<Project>, SourceError> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let body = serde_json::json!({ "modIds": ids });
        let response: Envelope<Vec<WireMod>> = self.http.post_json("/v1/mods", &body).await?;
        Ok(response
            .data
            .into_iter()
            .filter(WireMod::is_wow)
            .map(WireMod::into_project)
            .collect())
    }

    /// Looks up installed folders by fingerprint, in batches. Returns every valid hit: a folder
    /// can appear in several releases (unchanged folders keep their fingerprint).
    ///
    /// # Errors
    ///
    /// See [`SourceError`].
    pub async fn match_fingerprints(
        &self,
        folders: &[FolderFingerprint],
    ) -> Result<Vec<FingerprintHit>, SourceError> {
        let mut unique: Vec<u32> = folders.iter().map(|f| f.fingerprint).collect();
        unique.sort_unstable();
        unique.dedup();

        let mut hits = Vec::new();
        let mut seen: HashSet<(String, String)> = HashSet::new();
        for batch in unique.chunks(FINGERPRINT_BATCH) {
            let body = serde_json::json!({ "fingerprints": batch });
            let response: Envelope<WireFingerprints> = self
                .http
                .post_json(&format!("/v1/fingerprints/{WOW_GAME_ID}"), &body)
                .await?;
            let matches = response
                .data
                .exact_matches
                .into_iter()
                .map(|m| (m, true))
                .chain(
                    response
                        .data
                        .partial_matches
                        .into_iter()
                        .map(|m| (m, false)),
                );
            for (wire, exact) in matches {
                if wire.file.game_id != Some(WOW_GAME_ID) {
                    continue; // a fingerprint collision with another game
                }
                let release = wire.file.into_release();
                for folder in folders {
                    let valid = release.modules.iter().any(|m| {
                        m.fingerprint == Some(folder.fingerprint)
                            && m.folder.eq_ignore_ascii_case(&folder.folder)
                    });
                    if valid && seen.insert((folder.folder.to_lowercase(), release.id.clone())) {
                        hits.push(FingerprintHit {
                            folder: folder.folder.clone(),
                            fingerprint: folder.fingerprint,
                            project_id: release.project_id.clone(),
                            release: release.clone(),
                            exact,
                        });
                    }
                }
            }
        }
        Ok(hits)
    }
}

impl Curseforge {
    /// The project whose page is `curseforge.com/wow/addons/<slug>`, from a pasted link (#208).
    /// Only CurseForge's search can turn a slug into a project.
    ///
    /// # Errors
    ///
    /// [`SourceError::NotFound`] when no World of Warcraft project has that slug; otherwise see
    /// [`SourceError`].
    pub async fn project_by_slug(&self, slug: &str) -> Result<Project, SourceError> {
        let slug = slug.trim();
        if slug.is_empty() {
            return Err(SourceError::NotFound);
        }
        let pairs = [
            ("gameId", WOW_GAME_ID.to_string()),
            ("slug", slug.to_owned()),
        ];
        let response: Envelope<Vec<WireMod>> = self
            .http
            .get_json(&format!("/v1/mods/search?{}", query(&pairs)))
            .await?;
        response
            .data
            .into_iter()
            .filter(WireMod::is_wow)
            .find(|m| {
                m.slug
                    .as_deref()
                    .is_some_and(|s| s.eq_ignore_ascii_case(slug))
            })
            .map(WireMod::into_project)
            .ok_or(SourceError::NotFound)
    }
}

fn parse_id(id: &str) -> Result<u64, SourceError> {
    id.trim().parse().map_err(|_| SourceError::NotFound)
}

/// `key=value&…`, percent-encoded.
fn query(pairs: &[(&str, String)]) -> String {
    let mut out = form_urlencoded::Serializer::new(String::new());
    for (k, v) in pairs {
        out.append_pair(k, v);
    }
    out.finish()
}

impl SourceClient for Curseforge {
    fn kind(&self) -> Source {
        Source::Curseforge
    }

    async fn verify(&self) -> Result<(), SourceError> {
        let _: Envelope<serde_json::Value> = self
            .http
            .get_json(&format!("/v1/games/{WOW_GAME_ID}"))
            .await?;
        Ok(())
    }

    async fn project(&self, id: &str) -> Result<Project, SourceError> {
        let id = parse_id(id)?;
        let response: Envelope<WireMod> = self.http.get_json(&format!("/v1/mods/{id}")).await?;
        if !response.data.is_wow() {
            return Err(SourceError::NotFound);
        }
        Ok(response.data.into_project())
    }

    async fn search(&self, text: &str, family: ClientFamily) -> Result<Vec<Project>, SourceError> {
        let mut pairs = vec![
            ("gameId", WOW_GAME_ID.to_string()),
            ("searchFilter", text.trim().to_owned()),
            ("sortField", "2".to_owned()), // popularity
            ("sortOrder", "desc".to_owned()),
            ("pageSize", SEARCH_PAGE.to_string()),
        ];
        // Only filter when the family maps to one version type; otherwise search them all.
        if let [only] = version_types(family) {
            pairs.push(("gameVersionTypeId", only.to_string()));
        }
        let response: Envelope<Vec<WireMod>> = self
            .http
            .get_json(&format!("/v1/mods/search?{}", query(&pairs)))
            .await?;
        Ok(response
            .data
            .into_iter()
            .filter(WireMod::is_wow)
            .map(WireMod::into_project)
            .collect())
    }

    async fn releases(
        &self,
        project_id: &str,
        family: ClientFamily,
    ) -> Result<Vec<Release>, SourceError> {
        let id = parse_id(project_id)?;
        let mut by_id: BTreeMap<u64, Release> = BTreeMap::new();
        for version_type in version_types(family) {
            let pairs = [
                ("gameVersionTypeId", version_type.to_string()),
                ("pageSize", FILES_PAGE.to_string()),
            ];
            let response: Envelope<Vec<WireFile>> = self
                .http
                .get_json(&format!("/v1/mods/{id}/files?{}", query(&pairs)))
                .await?;
            for file in response.data.into_iter().filter(|f| f.is_available) {
                by_id.entry(file.id).or_insert_with(|| file.into_release());
            }
        }
        let mut releases: Vec<Release> = by_id.into_values().collect();
        releases.sort_by(|a, b| {
            b.released_ms
                .partial_cmp(&a.released_ms)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| b.id.cmp(&a.id))
        });
        Ok(releases)
    }
}

// ---- Wire format (only the fields we use; everything else is ignored) ----

#[derive(Deserialize)]
struct Envelope<T> {
    data: T,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WireMod {
    id: u64,
    game_id: Option<u64>,
    name: String,
    #[serde(default)]
    slug: Option<String>,
    #[serde(default)]
    summary: Option<String>,
    #[serde(default)]
    authors: Vec<WireAuthor>,
    #[serde(default)]
    links: Option<WireLinks>,
    allow_mod_distribution: Option<bool>,
    #[serde(default)]
    download_count: Option<f64>,
    #[serde(default)]
    date_modified: Option<String>,
    #[serde(default)]
    logo: Option<WireLogo>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WireLogo {
    #[serde(default)]
    thumbnail_url: Option<String>,
    #[serde(default)]
    url: Option<String>,
}

#[derive(Deserialize)]
struct WireAuthor {
    name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WireLinks {
    website_url: Option<String>,
    source_url: Option<String>,
}

fn non_empty(value: Option<String>) -> Option<String> {
    value.filter(|v| !v.trim().is_empty())
}

impl WireMod {
    fn is_wow(&self) -> bool {
        self.game_id.is_none_or(|g| g == WOW_GAME_ID)
    }

    fn into_project(self) -> Project {
        let (url, source_code_url) = self
            .links
            .map(|l| (non_empty(l.website_url), non_empty(l.source_url)))
            .unwrap_or_default();
        let listing = Listing {
            downloads: count(self.download_count),
            updated_ms: self.date_modified.as_deref().and_then(rfc3339_ms),
            logo_url: self.logo.and_then(|l| {
                https_url(l.thumbnail_url.as_deref()).or_else(|| https_url(l.url.as_deref()))
            }),
        };
        Project {
            source: Source::Curseforge,
            id: self.id.to_string(),
            name: self.name,
            summary: self.summary.unwrap_or_default(),
            authors: self.authors.into_iter().map(|a| a.name).collect(),
            url,
            source_code_url,
            // `null` (seen on old projects) means CurseForge hasn't restricted it.
            distribution: if self.allow_mod_distribution == Some(false) {
                Distribution::Withheld
            } else {
                Distribution::Allowed
            },
            listing,
        }
    }
}

const fn available_by_default() -> bool {
    true
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WireFile {
    id: u64,
    game_id: Option<u64>,
    mod_id: u64,
    display_name: String,
    file_name: String,
    release_type: u8,
    file_date: Option<String>,
    download_url: Option<String>,
    #[serde(default)]
    game_versions: Vec<String>,
    #[serde(default)]
    modules: Vec<WireModule>,
    #[serde(default = "available_by_default")]
    is_available: bool,
    #[serde(default)]
    file_length: Option<u64>,
    #[serde(default)]
    hashes: Vec<WireHash>,
}

#[derive(Deserialize)]
struct WireHash {
    value: String,
    /// 1 is SHA-1, 2 is MD5.
    algo: u8,
}

#[derive(Deserialize)]
struct WireModule {
    name: String,
    fingerprint: Option<u64>,
}

impl WireFile {
    fn into_release(self) -> Release {
        Release {
            project_id: self.mod_id.to_string(),
            id: self.id.to_string(),
            version: self.display_name,
            file_name: self.file_name,
            channel: match self.release_type {
                1 => Channel::Stable,
                2 => Channel::Beta,
                // 3 is alpha; anything unknown is treated as the least stable.
                _ => Channel::Alpha,
            },
            released_ms: self.file_date.as_deref().and_then(rfc3339_ms),
            download_url: non_empty(self.download_url),
            game_versions: self.game_versions,
            modules: self
                .modules
                .into_iter()
                .map(|m| Module {
                    folder: m.name,
                    fingerprint: m.fingerprint.and_then(|f| u32::try_from(f).ok()),
                    wago_hash: None,
                })
                .collect(),
            size: self.file_length.filter(|s| *s > 0),
            hash: self
                .hashes
                .iter()
                .filter(|h| h.algo == 1)
                .find_map(|h| FileHash::new(HashAlgorithm::Sha1, &h.value)),
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WireFingerprints {
    #[serde(default)]
    exact_matches: Vec<WireMatch>,
    #[serde(default)]
    partial_matches: Vec<WireMatch>,
}

#[derive(Deserialize)]
struct WireMatch {
    file: WireFile,
}

#[cfg(test)]
mod tests {
    use super::*;
    use wiremock::matchers::{body_partial_json, header, method, path, query_param};
    use wiremock::{Mock, MockServer, Request, ResponseTemplate};

    const KEY: &str = "synthetic-test-key-000";

    fn fixture(name: &str) -> serde_json::Value {
        let path = format!(
            "{}/../../fixtures/sources/curseforge/{name}",
            env!("CARGO_MANIFEST_DIR")
        );
        let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
        serde_json::from_str(&text).expect("fixture is JSON")
    }

    async fn client() -> (MockServer, Curseforge) {
        let server = MockServer::start().await;
        let cf = Curseforge::with_base_url(&server.uri(), Secret::new(KEY)).expect("client");
        (server, cf)
    }

    #[test]
    fn every_family_has_version_types() {
        for family in [
            ClientFamily::Vanilla,
            ClientFamily::Forever,
            ClientFamily::Tbc,
            ClientFamily::Wrath,
            ClientFamily::Cata,
            ClientFamily::Mists,
            ClientFamily::Retail,
        ] {
            assert!(!version_types(family).is_empty(), "{family:?}");
        }
    }

    #[tokio::test]
    async fn verify_maps_a_rejected_key() {
        let (server, cf) = client().await;
        Mock::given(path("/v1/games/1"))
            .respond_with(ResponseTemplate::new(403))
            .mount(&server)
            .await;
        assert_eq!(cf.verify().await, Err(SourceError::Unauthorized));
    }

    #[tokio::test]
    async fn verify_sends_the_key() {
        let (server, cf) = client().await;
        Mock::given(path("/v1/games/1"))
            .and(header("x-api-key", KEY))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_json(serde_json::json!({ "data": { "id": 1 } })),
            )
            .mount(&server)
            .await;
        assert_eq!(cf.verify().await, Ok(()));
    }

    #[tokio::test]
    async fn reads_a_project() {
        let (server, cf) = client().await;
        Mock::given(path("/v1/mods/900101"))
            .respond_with(ResponseTemplate::new(200).set_body_json(fixture("mod.json")))
            .mount(&server)
            .await;
        let project = cf.project("900101").await.expect("project");
        assert_eq!(project.source, Source::Curseforge);
        assert_eq!(project.id, "900101");
        assert_eq!(project.name, "Example Boss Timers");
        assert_eq!(project.authors, vec!["ExampleAuthor"]);
        assert_eq!(
            project.url.as_deref(),
            Some("https://www.curseforge.com/wow/addons/example-boss-timers")
        );
        assert_eq!(
            project.source_code_url.as_deref(),
            Some("https://github.com/example/example-boss-timers")
        );
        assert_eq!(project.distribution, Distribution::Allowed);
        assert_eq!(cf.project("not-a-number").await, Err(SourceError::NotFound));
    }

    #[tokio::test]
    async fn finds_a_project_by_its_slug() {
        let (server, cf) = client().await;
        Mock::given(path("/v1/mods/search"))
            .and(query_param("slug", "example-boss-timers"))
            .respond_with(ResponseTemplate::new(200).set_body_json(fixture("search.json")))
            .mount(&server)
            .await;
        let project = cf
            .project_by_slug("example-boss-timers")
            .await
            .expect("project");
        assert_eq!(project.id, "900101");
        assert_eq!(
            cf.project_by_slug("example-boss-timers-classic-nope").await,
            Err(SourceError::NotFound),
            "only an exact slug counts"
        );
    }

    #[tokio::test]
    async fn marks_withheld_projects() {
        let (server, cf) = client().await;
        Mock::given(method("POST"))
            .and(path("/v1/mods"))
            .and(body_partial_json(
                serde_json::json!({ "modIds": [900101, 900202, 900303] }),
            ))
            .respond_with(ResponseTemplate::new(200).set_body_json(fixture("mods.json")))
            .mount(&server)
            .await;
        let projects = cf
            .projects(&[900_101, 900_202, 900_303])
            .await
            .expect("projects");
        let by_id: BTreeMap<&str, Distribution> = projects
            .iter()
            .map(|p| (p.id.as_str(), p.distribution))
            .collect();
        assert_eq!(by_id.get("900101"), Some(&Distribution::Allowed));
        assert_eq!(by_id.get("900202"), Some(&Distribution::Withheld));
        assert_eq!(
            by_id.get("900303"),
            Some(&Distribution::Allowed),
            "null means unrestricted"
        );
        assert_eq!(
            projects.len(),
            3,
            "the non-WoW project in the response is dropped"
        );
    }

    #[tokio::test]
    async fn lists_releases_newest_first_with_channels_and_withheld_downloads() {
        let (server, cf) = client().await;
        Mock::given(path("/v1/mods/900101/files"))
            .and(query_param("gameVersionTypeId", "88568"))
            .respond_with(ResponseTemplate::new(200).set_body_json(fixture("files.json")))
            .mount(&server)
            .await;
        let releases = cf
            .releases("900101", ClientFamily::Forever)
            .await
            .expect("releases");
        let summary: Vec<(&str, Channel, bool)> = releases
            .iter()
            .map(|r| (r.version.as_str(), r.channel, r.withheld()))
            .collect();
        assert_eq!(
            summary,
            vec![
                ("2.1.0-alpha", Channel::Alpha, false),
                ("2.1.0-beta", Channel::Beta, false),
                ("2.0.0", Channel::Stable, false),
                ("1.9.0", Channel::Stable, true),
            ],
            "the unavailable file is left out"
        );
        assert_eq!(releases[2].released_ms, Some(1_797_099_663_000.0));
        assert_eq!(releases[0].size, Some(1000), "fileLength");
        assert_eq!(
            releases[0].hash,
            FileHash::new(HashAlgorithm::Sha1, &"0".repeat(40)),
            "the SHA-1 of hashes (algo 1)"
        );
        assert_eq!(
            releases[2].modules,
            vec![
                Module {
                    folder: "ExampleBossTimers".to_owned(),
                    fingerprint: Some(111),
                    wago_hash: None
                },
                Module {
                    folder: "ExampleBossTimers_Options".to_owned(),
                    fingerprint: Some(222),
                    wago_hash: None
                },
            ]
        );
    }

    #[tokio::test]
    async fn merges_releases_of_every_version_type_of_a_family() {
        let (server, cf) = client().await;
        for version_type in ["73713", "81212"] {
            Mock::given(path("/v1/mods/900101/files"))
                .and(query_param("gameVersionTypeId", version_type))
                .respond_with(ResponseTemplate::new(200).set_body_json(fixture("files.json")))
                .expect(1)
                .mount(&server)
                .await;
        }
        let releases = cf
            .releases("900101", ClientFamily::Wrath)
            .await
            .expect("releases");
        assert_eq!(
            releases.len(),
            4,
            "the same files from both types are merged"
        );
    }

    #[tokio::test]
    async fn searches_with_an_encoded_query() {
        let (server, cf) = client().await;
        Mock::given(path("/v1/mods/search"))
            .and(query_param("gameId", "1"))
            .and(query_param("searchFilter", "boss & timers"))
            .and(query_param("gameVersionTypeId", "517"))
            .respond_with(ResponseTemplate::new(200).set_body_json(fixture("search.json")))
            .mount(&server)
            .await;
        let found = cf
            .search(" boss & timers ", ClientFamily::Retail)
            .await
            .expect("search");
        assert_eq!(
            found.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(),
            vec!["Example Boss Timers", "Example Boss Timers Classic"]
        );
        assert_eq!(
            found[0].listing,
            Listing {
                downloads: Some(1234),
                updated_ms: Some(1_797_099_663_000.0),
                logo_url: Some("https://example.invalid/cf-thumb.png".to_owned()),
            }
        );
        assert_eq!(found[1].listing.logo_url, None, "no logo");
    }

    #[tokio::test]
    async fn accepts_only_wow_modules_with_the_folders_name() {
        let (server, cf) = client().await;
        Mock::given(method("POST"))
            .and(path("/v1/fingerprints/1"))
            .respond_with(ResponseTemplate::new(200).set_body_json(fixture("fingerprints.json")))
            .mount(&server)
            .await;
        let folders = [
            ("ExampleBossTimers", 111),         // exact match
            ("examplebosstimers_options", 222), // name differs only in case
            ("ExampleBossTimers_Voice", 444),   // partial match
            ("Collides", 333),                  // only a Minecraft file has this fingerprint
            ("Renamed", 555),                   // fingerprint matches a module with another name
        ]
        .map(|(folder, fingerprint)| FolderFingerprint {
            folder: folder.to_owned(),
            fingerprint,
        });
        let hits = cf.match_fingerprints(&folders).await.expect("lookup");
        let got: Vec<(&str, &str, bool)> = hits
            .iter()
            .map(|h| (h.folder.as_str(), h.project_id.as_str(), h.exact))
            .collect();
        assert_eq!(
            got,
            vec![
                ("ExampleBossTimers", "900101", true),
                ("examplebosstimers_options", "900101", true),
                ("ExampleBossTimers_Voice", "900404", false),
            ]
        );
    }

    #[tokio::test]
    async fn batches_fingerprint_lookups() {
        let (server, cf) = client().await;
        Mock::given(method("POST"))
            .and(path("/v1/fingerprints/1"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "data": { "exactMatches": [], "partialMatches": [] }
            })))
            .mount(&server)
            .await;
        let folders: Vec<FolderFingerprint> = (0..450_u32)
            .map(|i| FolderFingerprint {
                folder: format!("F{i}"),
                fingerprint: i % 430, // some duplicates, sent once
            })
            .collect();
        assert!(
            cf.match_fingerprints(&folders)
                .await
                .expect("lookup")
                .is_empty()
        );
        let requests: Vec<Request> = server.received_requests().await.expect("recorded");
        let sizes: Vec<usize> = requests
            .iter()
            .map(|r| {
                let body: serde_json::Value = serde_json::from_slice(&r.body).expect("json");
                body["fingerprints"].as_array().map_or(0, Vec::len)
            })
            .collect();
        assert_eq!(sizes, vec![200, 200, 30]);
    }
}
