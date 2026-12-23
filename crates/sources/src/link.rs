//! Project page links a user pastes (#208): which source and project a link names, read from the
//! link alone. Nothing is fetched here; only https links to the sources' own hosts are accepted.

use addonium_core::Source;
use reqwest::Url;

/// The longest link accepted.
pub const MAX_LEN: usize = 2048;

/// A project a link names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectLink {
    pub source: Source,
    pub target: Target,
}

/// How the link names its project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    /// An ID (or slug) the source's own `project` lookup accepts: a WoWInterface number, a Wago
    /// ID or slug, `owner/repo` on GitHub, a GitLab project path, a Tukui slug.
    Project(String),
    /// A CurseForge slug, which only its search can turn into a project ID.
    CurseforgeSlug(String),
}

/// Why a link names no project Addonium can install.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LinkError {
    #[error("that isn't a web address")]
    NotALink,
    #[error("only https links are accepted")]
    NotHttps,
    #[error(
        "Addonium installs from CurseForge, Wago, WoWInterface, GitHub, GitLab and Tukui links only"
    )]
    UnknownSite,
    #[error("that link isn't an addon's page on {0}")]
    NotAProject(&'static str),
}

/// Which source and project `text` links to.
///
/// # Errors
///
/// See [`LinkError`]: anything but an https link to a known host, on its standard port and with
/// no user name or password, naming a project page.
pub fn parse(text: &str) -> Result<ProjectLink, LinkError> {
    let text = text.trim();
    if text.len() > MAX_LEN {
        return Err(LinkError::NotALink);
    }
    let url = Url::parse(text).map_err(|_| LinkError::NotALink)?;
    if url.scheme() != "https" {
        return Err(if url.scheme() == "http" {
            LinkError::NotHttps
        } else {
            LinkError::NotALink
        });
    }
    if !url.username().is_empty() || url.password().is_some() || url.port().is_some() {
        return Err(LinkError::UnknownSite);
    }
    let host = url.host_str().unwrap_or_default();
    let host = host.strip_prefix("www.").unwrap_or(host);
    let segments: Vec<&str> = url
        .path_segments()
        .map(|s| s.filter(|p| !p.is_empty()).collect())
        .unwrap_or_default();
    let project = |source, id: Option<String>, name| {
        id.map(|id| ProjectLink {
            source,
            target: Target::Project(id),
        })
        .ok_or(LinkError::NotAProject(name))
    };
    match host {
        "curseforge.com" => match segments.as_slice() {
            ["wow", "addons", slug, ..] if is_slug(slug) => Ok(ProjectLink {
                source: Source::Curseforge,
                target: Target::CurseforgeSlug(slug.to_ascii_lowercase()),
            }),
            _ => Err(LinkError::NotAProject("CurseForge")),
        },
        "addons.wago.io" => project(
            Source::Wago,
            match segments.as_slice() {
                ["addons", id, ..] if is_slug(id) => Some((*id).to_owned()),
                _ => None,
            },
            "Wago",
        ),
        "wowinterface.com" => project(
            Source::Wowinterface,
            wowinterface_id(&url, &segments),
            "WoWInterface",
        ),
        "github.com" => project(
            Source::Github,
            match segments.as_slice() {
                [owner, repo, ..] => {
                    crate::forge::repo_path(&format!("{owner}/{repo}"), "github.com")
                }
                _ => None,
            },
            "GitHub",
        ),
        "tukui.org" => project(
            Source::Tukui,
            segments
                .last()
                .map(|s| s.strip_suffix(".php").unwrap_or(s))
                .filter(|s| {
                    is_slug(s)
                        && !matches!(*s, "addons" | "download" | "about" | "welcome" | "index")
                })
                .map(str::to_ascii_lowercase),
            "Tukui",
        ),
        // The project path may include subgroups, and ends at `/-/` on GitLab's pages.
        "gitlab.com" => project(
            Source::Gitlab,
            crate::gitlab::project_path(&segments.join("/")),
            "GitLab",
        ),
        _ => Err(LinkError::UnknownSite),
    }
}

/// `downloads/info<id>[-Name].html`, `downloads/download<id>[-Name]` or
/// `downloads/fileinfo.php?id=<id>`.
fn wowinterface_id(url: &Url, segments: &[&str]) -> Option<String> {
    let ["downloads", page] = segments else {
        return None;
    };
    let digits = if *page == "fileinfo.php" {
        url.query_pairs()
            .find(|(k, _)| k == "id")
            .map(|(_, v)| v.into_owned())?
    } else {
        let rest = page
            .strip_prefix("info")
            .or_else(|| page.strip_prefix("download"))?;
        rest.split(['-', '.']).next()?.to_owned()
    };
    (!digits.is_empty() && digits.len() <= 12 && digits.bytes().all(|b| b.is_ascii_digit()))
        .then_some(digits)
}

/// Letters, digits, `-` and `_`, at most 64, with a letter or digit.
fn is_slug(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= 64
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        && text.bytes().any(|b| b.is_ascii_alphanumeric())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(source: Source, id: &str) -> Result<ProjectLink, LinkError> {
        Ok(ProjectLink {
            source,
            target: Target::Project(id.to_owned()),
        })
    }

    #[test]
    fn reads_each_sources_project_pages() {
        assert_eq!(
            parse("https://www.curseforge.com/wow/addons/Example-Map-Pins/files"),
            Ok(ProjectLink {
                source: Source::Curseforge,
                target: Target::CurseforgeSlug("example-map-pins".to_owned()),
            })
        );
        assert_eq!(
            parse("https://addons.wago.io/addons/example-pins"),
            id(Source::Wago, "example-pins")
        );
        assert_eq!(
            parse("  https://www.wowinterface.com/downloads/info12345-ExamplePins.html  "),
            id(Source::Wowinterface, "12345")
        );
        assert_eq!(
            parse("https://www.wowinterface.com/downloads/fileinfo.php?id=678&x=1"),
            id(Source::Wowinterface, "678")
        );
        assert_eq!(
            parse("https://wowinterface.com/downloads/download42-Example"),
            id(Source::Wowinterface, "42")
        );
        assert_eq!(
            parse("https://github.com/example/map-pins/releases?x#y"),
            id(Source::Github, "example/map-pins")
        );
        assert_eq!(
            parse("https://GitHub.com/example/map-pins.git"),
            id(Source::Github, "example/map-pins")
        );
        assert_eq!(parse("https://tukui.org/elvui"), id(Source::Tukui, "elvui"));
        assert_eq!(
            parse("https://www.tukui.org/addon/ExampleUI"),
            id(Source::Tukui, "exampleui")
        );
    }

    #[test]
    fn refuses_anything_else() {
        assert_eq!(parse("ElvUI"), Err(LinkError::NotALink));
        assert_eq!(parse("javascript:alert(1)"), Err(LinkError::NotALink));
        assert_eq!(parse("file:///etc/passwd"), Err(LinkError::NotALink));
        assert_eq!(
            parse("http://github.com/example/pins"),
            Err(LinkError::NotHttps)
        );
        for hostile in [
            "https://github.com.example.invalid/example/pins",
            "https://github.com@example.invalid/example/pins",
            "https://user:pw@github.com/example/pins",
            "https://github.com:8443/example/pins",
            "https://example.invalid/?u=https://github.com/example/pins",
            "https://notgithub.com/example/pins",
            "https://legacy.curseforge.com/wow/addons/pins",
        ] {
            assert_eq!(parse(hostile), Err(LinkError::UnknownSite), "{hostile}");
        }
        assert_eq!(
            parse("https://gitlab.com/Example/Sub/pins/-/releases"),
            id(Source::Gitlab, "example/sub/pins")
        );
        assert_eq!(
            parse("https://www.curseforge.com/minecraft/mc-mods/pins"),
            Err(LinkError::NotAProject("CurseForge"))
        );
        assert_eq!(
            parse("https://github.com/example"),
            Err(LinkError::NotAProject("GitHub"))
        );
        assert_eq!(
            parse("https://github.com/example/%2e%2e"),
            Err(LinkError::NotAProject("GitHub"))
        );
        assert_eq!(
            parse("https://addons.wago.io/addons/..%2Fx"),
            Err(LinkError::NotAProject("Wago"))
        );
        assert_eq!(
            parse("https://www.wowinterface.com/downloads/infoabc.html"),
            Err(LinkError::NotAProject("WoWInterface"))
        );
        assert_eq!(
            parse("https://tukui.org/"),
            Err(LinkError::NotAProject("Tukui"))
        );
        assert_eq!(
            parse(&format!("https://github.com/a/{}", "b".repeat(MAX_LEN))),
            Err(LinkError::NotALink)
        );
    }
}
