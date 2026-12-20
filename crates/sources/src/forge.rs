//! What GitHub Releases and GitLab Releases have in common (ADR-0012): a project is a repository
//! path, and a release is a tag with uploaded files. Which file suits a game version is decided
//! here, the same way for both forges.
//!
//! - **Only uploaded files are installed.** Generated source archives are unpackaged: libraries
//!   from `.pkgmeta` externals are missing and `@project-version@` isn't replaced.
//! - **The BigWigs packager's `release.json`** names the file for each game version, with
//!   interface numbers. It's the most reliable guide and is used when a release has one.
//! - **Otherwise file names decide:** `-classic`, `-mists` and the like name a game version. With
//!   no such marker, a file suits every game version, unless another file in the same release
//!   names one: then the unmarked file is the Retail build.
//! - `-nolib` files leave out embedded libraries and are skipped.

use addonium_toc::ClientFamily;
use serde::Deserialize;

use crate::Channel;
use crate::model::{FileHash, Release};

/// A file uploaded to a release.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Asset {
    /// The forge's ID for the upload.
    pub id: String,
    pub name: String,
    /// Where to download it (without a key).
    pub url: String,
    pub size: Option<u64>,
    pub hash: Option<FileHash>,
}

/// A release on a forge, in forge-independent terms.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ForgeRelease {
    pub tag: String,
    pub name: String,
    /// The forge marks it as a prerelease (GitHub; GitLab has no such flag).
    pub prerelease: bool,
    pub released_ms: Option<f64>,
    pub assets: Vec<Asset>,
}

impl ForgeRelease {
    /// The packager's manifest file, if the release has one.
    pub fn manifest_asset(&self) -> Option<&Asset> {
        self.assets.iter().find(|a| a.name == MANIFEST)
    }
}

/// The file name the BigWigs packager gives its manifest.
pub(crate) const MANIFEST: &str = "release.json";

/// The BigWigs packager's `release.json` (only the fields we use).
#[derive(Debug, Clone, Default, Deserialize)]
pub(crate) struct Manifest {
    #[serde(default)]
    releases: Vec<ManifestEntry>,
}

#[derive(Debug, Clone, Deserialize)]
struct ManifestEntry {
    filename: String,
    #[serde(default)]
    nolib: bool,
    #[serde(default)]
    metadata: Vec<ManifestFlavor>,
}

#[derive(Debug, Clone, Deserialize)]
struct ManifestFlavor {
    #[serde(default)]
    interface: Option<u32>,
}

/// `owner/repo` from a repository path or a web URL on `host` (`https://github.com/owner/repo`,
/// with or without `.git`, a trailing slash or a deeper page). `None` for anything else.
#[must_use]
pub fn repo_path(text: &str, host: &str) -> Option<String> {
    let text = text.trim();
    let unschemed = text
        .strip_prefix("https://")
        .or_else(|| text.strip_prefix("http://"));
    let bare = unschemed.unwrap_or(text);
    let bare = bare.strip_prefix("www.").unwrap_or(bare);
    let rest = match bare.strip_prefix(host).and_then(|r| r.strip_prefix('/')) {
        Some(rest) => rest,
        // A URL must be on `host`; without a scheme, it's a bare `owner/repo`.
        None if unschemed.is_some() => return None,
        None => bare,
    };
    let mut parts = rest.split('/');
    let owner = parts.next()?;
    let repo = parts.next()?;
    let repo = repo.strip_suffix(".git").unwrap_or(repo);
    let valid = |s: &str| {
        !s.is_empty()
            && s != "."
            && s != ".."
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
    };
    (valid(owner) && valid(repo)).then(|| format!("{owner}/{repo}"))
}

/// Lowercase words of a tag, name or file name.
fn words(text: &str) -> impl Iterator<Item = String> + '_ {
    text.split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_ascii_lowercase)
}

/// The channel: `alpha` or `beta` in the tag or name, else beta for a forge prerelease, else
/// stable.
#[must_use]
pub(crate) fn channel_of(release: &ForgeRelease) -> Channel {
    let mut channel = if release.prerelease {
        Channel::Beta
    } else {
        Channel::Stable
    };
    // `alpha`, `alpha3`; not `alphabet`.
    let is = |word: &str, label: &str| {
        word.strip_prefix(label)
            .is_some_and(|rest| rest.bytes().all(|b| b.is_ascii_digit()))
    };
    for word in words(&release.tag).chain(words(&release.name)) {
        if is(&word, "alpha") {
            return Channel::Alpha;
        }
        if is(&word, "beta") {
            channel = Channel::Beta;
        }
    }
    channel
}

/// The game version a file name marks, if any.
fn family_in_name(name: &str) -> Option<ClientFamily> {
    let stem = name.strip_suffix(".zip").unwrap_or(name);
    // The last marker wins: `Addon-classic-1.2-mists.zip` is unusual, but the suffix is the
    // packager's convention.
    words(stem).fold(None, |found, word| {
        let family = match word.as_str() {
            "mainline" | "retail" => ClientFamily::Retail,
            "classic" | "vanilla" | "era" => ClientFamily::Vanilla,
            "bcc" | "tbc" => ClientFamily::Tbc,
            "wrath" | "wotlk" | "wotlkc" => ClientFamily::Wrath,
            "cata" => ClientFamily::Cata,
            "mists" | "mop" => ClientFamily::Mists,
            _ => return found,
        };
        Some(family)
    })
}

fn is_nolib(name: &str) -> bool {
    words(name).any(|w| w == "nolib")
}

/// `110207` → `"11.2.7"`.
fn game_version(interface: u32) -> String {
    format!(
        "{}.{}.{}",
        interface / 10_000,
        interface / 100 % 100,
        interface % 100
    )
}

/// The file for `family` in a release, with the game versions it's for (when known).
#[must_use]
pub(crate) fn pick<'r>(
    release: &'r ForgeRelease,
    manifest: Option<&Manifest>,
    family: ClientFamily,
) -> Option<(&'r Asset, Vec<String>)> {
    if let Some(manifest) = manifest {
        return manifest
            .releases
            .iter()
            .filter(|e| !e.nolib)
            .find_map(|e| {
                let interfaces: Vec<u32> = e.metadata.iter().filter_map(|m| m.interface).collect();
                interfaces
                    .iter()
                    .any(|i| ClientFamily::for_interface(*i) == Some(family))
                    .then_some((e, interfaces))
            })
            .and_then(|(entry, interfaces)| {
                let asset = release.assets.iter().find(|a| a.name == entry.filename)?;
                Some((asset, interfaces.into_iter().map(game_version).collect()))
            });
    }
    let zips: Vec<&Asset> = release
        .assets
        .iter()
        .filter(|a| a.name.to_ascii_lowercase().ends_with(".zip") && !is_nolib(&a.name))
        .collect();
    let any_marked = zips.iter().any(|a| family_in_name(&a.name).is_some());
    let named = zips
        .iter()
        .find(|a| family_in_name(&a.name) == Some(family));
    let unmarked = zips.iter().find(|a| family_in_name(&a.name).is_none());
    let chosen = named.or_else(|| {
        // An unmarked file next to marked ones is the Retail build.
        unmarked.filter(|_| !any_marked || family == ClientFamily::Retail)
    })?;
    Some((chosen, Vec::new()))
}

/// The source-independent release for a chosen file.
#[must_use]
pub(crate) fn to_release(
    project_id: &str,
    release: &ForgeRelease,
    asset: &Asset,
    game_versions: Vec<String>,
) -> Release {
    Release {
        project_id: project_id.to_owned(),
        // The upload identifies the file, as a file ID does elsewhere.
        id: asset.id.clone(),
        version: release.tag.clone(),
        file_name: asset.name.clone(),
        channel: channel_of(release),
        released_ms: release.released_ms,
        download_url: Some(asset.url.clone()),
        game_versions,
        // Forges don't list a file's folders.
        modules: Vec::new(),
        size: asset.size,
        hash: asset.hash.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asset(name: &str) -> Asset {
        Asset {
            id: name.to_owned(),
            name: name.to_owned(),
            url: format!("https://example.invalid/{name}"),
            size: None,
            hash: None,
        }
    }

    fn release(tag: &str, prerelease: bool, names: &[&str]) -> ForgeRelease {
        ForgeRelease {
            tag: tag.to_owned(),
            name: String::new(),
            prerelease,
            released_ms: None,
            assets: names.iter().map(|n| asset(n)).collect(),
        }
    }

    fn picked(r: &ForgeRelease, m: Option<&Manifest>, family: ClientFamily) -> Option<String> {
        pick(r, m, family).map(|(a, _)| a.name.clone())
    }

    #[test]
    fn reads_repository_paths_and_urls() {
        let gh = |t: &str| repo_path(t, "github.com");
        assert_eq!(gh("owner/repo").as_deref(), Some("owner/repo"));
        assert_eq!(
            gh("https://github.com/Owner/Repo.git").as_deref(),
            Some("Owner/Repo")
        );
        assert_eq!(
            gh("https://www.github.com/o/r/releases/tag/v1").as_deref(),
            Some("o/r")
        );
        assert_eq!(gh("https://gitlab.com/o/r"), None);
        assert_eq!(gh("github.com/o/r").as_deref(), Some("o/r"));
        assert_eq!(gh("owner"), None);
        assert_eq!(gh("../etc"), None);
        assert_eq!(gh("o/r?x=1"), None);
        assert_eq!(
            repo_path("https://gitlab.com/group/project", "gitlab.com").as_deref(),
            Some("group/project")
        );
    }

    #[test]
    fn channels_come_from_the_flag_and_the_words() {
        assert_eq!(channel_of(&release("v1.2.0", false, &[])), Channel::Stable);
        assert_eq!(channel_of(&release("v1.2.0", true, &[])), Channel::Beta);
        assert_eq!(
            channel_of(&release("v1.2.0-beta2", false, &[])),
            Channel::Beta
        );
        assert_eq!(
            channel_of(&release("v1.2.0-alpha.3", true, &[])),
            Channel::Alpha
        );
        assert_eq!(
            channel_of(&release("v2-alpha3", false, &[])),
            Channel::Alpha
        );
        assert_eq!(
            channel_of(&release("alphabet-1.0", false, &[])),
            Channel::Stable
        );
        let mut named = release("r42", false, &[]);
        named.name = "Beta 42".into();
        assert_eq!(channel_of(&named), Channel::Beta);
    }

    #[test]
    fn file_names_pick_the_game_version() {
        let r = release(
            "v2",
            false,
            &[
                "Meters-v2.zip",
                "Meters-v2-classic.zip",
                "Meters-v2-mists.zip",
                "Meters-v2-nolib.zip",
                "Meters-v2.tar.gz",
            ],
        );
        assert_eq!(
            picked(&r, None, ClientFamily::Retail).as_deref(),
            Some("Meters-v2.zip")
        );
        assert_eq!(
            picked(&r, None, ClientFamily::Vanilla).as_deref(),
            Some("Meters-v2-classic.zip")
        );
        assert_eq!(
            picked(&r, None, ClientFamily::Mists).as_deref(),
            Some("Meters-v2-mists.zip")
        );
        assert_eq!(
            picked(&r, None, ClientFamily::Tbc),
            None,
            "the unmarked file is the Retail build when others are marked"
        );
        let single = release("v1", false, &["Meters.zip", "Meters-nolib.zip"]);
        assert_eq!(
            picked(&single, None, ClientFamily::Cata).as_deref(),
            Some("Meters.zip"),
            "one unmarked file suits every game version"
        );
        assert_eq!(
            picked(&release("v1", false, &[]), None, ClientFamily::Retail),
            None
        );
    }

    #[test]
    fn the_packager_manifest_decides_when_present() {
        let manifest: Manifest = serde_json::from_value(serde_json::json!({
            "releases": [
                { "name": "Meters", "version": "v3", "filename": "Meters-v3.zip", "nolib": false,
                  "metadata": [ { "flavor": "mainline", "interface": 120_100 },
                                { "flavor": "mists", "interface": 50_501 } ] },
                { "name": "Meters", "version": "v3", "filename": "Meters-v3-classic.zip",
                  "nolib": false,
                  "metadata": [ { "flavor": "vanilla", "interface": 11_507 } ] },
                { "name": "Meters", "version": "v3", "filename": "Meters-v3-nolib.zip",
                  "nolib": true,
                  "metadata": [ { "flavor": "wrath", "interface": 30_405 } ] }
            ]
        }))
        .expect("manifest");
        let r = release(
            "v3",
            false,
            &[
                "Meters-v3.zip",
                "Meters-v3-classic.zip",
                "Meters-v3-nolib.zip",
                "release.json",
            ],
        );
        let (asset, versions) = pick(&r, Some(&manifest), ClientFamily::Mists).expect("mists");
        assert_eq!(
            asset.name, "Meters-v3.zip",
            "one file can serve several versions"
        );
        assert_eq!(versions, vec!["12.1.0", "5.5.1"]);
        assert_eq!(
            picked(&r, Some(&manifest), ClientFamily::Vanilla).as_deref(),
            Some("Meters-v3-classic.zip")
        );
        assert_eq!(
            picked(&r, Some(&manifest), ClientFamily::Wrath),
            None,
            "nolib files are never picked"
        );
        assert_eq!(r.manifest_asset().map(|a| a.name.as_str()), Some(MANIFEST));
    }

    #[test]
    fn a_release_becomes_a_source_release() {
        let r = release("v4.1-beta", false, &["Meters.zip"]);
        let (asset, versions) = pick(&r, None, ClientFamily::Retail).expect("file");
        let out = to_release("o/meters", &r, asset, versions);
        assert_eq!(out.project_id, "o/meters");
        assert_eq!(out.version, "v4.1-beta");
        assert_eq!(out.channel, Channel::Beta);
        assert_eq!(
            out.download_url.as_deref(),
            Some("https://example.invalid/Meters.zip")
        );
        assert!(!out.withheld());
    }
}
