//! Clients for addon sources: CurseForge, Wago Addons, WoWInterface, GitHub Releases, GitLab
//! Releases and Tukui.
//!
//! Part of [Addonium](https://github.com/addonium-app/addonium). Design: ADR-0010.
//!
//! Rules that apply here:
//! - Calls go directly to each source with the user's own key; no proxy (hard rule 4, ADR-0001).
//! - Keys are [`Secret`]s and every error message is redacted (hard rule 5).
//! - Withheld distribution is respected; never worked around on that source (hard rule 6).
//! - Source API data is never persisted; only the mappings the user confirms are (ADR-0010).
//! - Calls happen only because the user asked (hard rule 8).

pub mod curseforge;
pub mod download;
mod error;
mod forge;
pub mod github;
pub mod gitlab;
mod http;
mod keychain;
pub mod link;
pub mod logo;
mod model;
mod secret;
pub mod setup;
mod time;
pub mod tukui;
pub mod wago;
pub mod wowinterface;

pub use addonium_core::{Channel, Source};
pub use error::SourceError;
pub use http::{Http, Policy};
#[cfg(target_os = "macos")]
pub use keychain::KeychainStore;
pub use keychain::{
    BUNDLE_ACCOUNT, BundledStore, KEYCHAIN_SERVICE, MemoryStore, SecretStore, SecretStoreError,
    Vault, account, validate_key,
};
pub use model::{Distribution, FileHash, HashAlgorithm, Listing, Module, Project, Release};
pub use secret::{Secret, redact};
pub use time::rfc3339_ms;

use addonium_toc::ClientFamily;
use std::future::Future;

/// What every source client offers. Project IDs are the source's own, as strings.
pub trait SourceClient {
    /// Which source this is.
    fn kind(&self) -> Source;

    /// Checks that the client can talk to the source (and that its key, if any, is accepted).
    fn verify(&self) -> impl Future<Output = Result<(), SourceError>> + Send;

    /// One project.
    fn project(&self, id: &str) -> impl Future<Output = Result<Project, SourceError>> + Send;

    /// Projects matching `text` that support the client family, most relevant first.
    fn search(
        &self,
        text: &str,
        family: ClientFamily,
    ) -> impl Future<Output = Result<Vec<Project>, SourceError>> + Send;

    /// Recent releases of a project for a client family, newest first, every channel.
    fn releases(
        &self,
        project_id: &str,
        family: ClientFamily,
    ) -> impl Future<Output = Result<Vec<Release>, SourceError>> + Send;
}

#[cfg(test)]
mod live {
    use super::curseforge::{Curseforge, FolderFingerprint};
    use super::*;

    /// The CurseForge client against the real API. Opt-in:
    /// `ADDONIUM_CF_KEY="$(op read 'op://Addonium/Addonium CF API key/password')" \
    ///   cargo test -p addonium-sources -- --ignored --nocapture`
    #[tokio::test]
    #[ignore = "needs a CurseForge API key (set ADDONIUM_CF_KEY)"]
    async fn curseforge_client() {
        let Ok(key) = std::env::var("ADDONIUM_CF_KEY") else {
            return;
        };
        let cf = Curseforge::new(Secret::new(key)).expect("client");
        cf.verify().await.expect("key accepted");

        // DBM withholds distribution on CurseForge; Questie allows it.
        let dbm = cf.project("3358").await.expect("DBM");
        let questie = cf.project("334372").await.expect("Questie");
        println!(
            "{} → {:?}; {} → {:?}",
            dbm.name, dbm.distribution, questie.name, questie.distribution
        );
        assert_eq!(dbm.distribution, Distribution::Withheld);
        assert_eq!(questie.distribution, Distribution::Allowed);

        let releases = cf
            .releases("3358", ClientFamily::Forever)
            .await
            .expect("releases");
        let newest = releases.first().expect("DBM has Forever releases");
        println!(
            "DBM for Forever: {} releases, newest {} ({:?})",
            releases.len(),
            newest.version,
            newest.channel
        );
        assert!(
            releases.iter().all(Release::withheld),
            "withheld project → no download URLs"
        );
        let questie_releases = cf
            .releases("334372", ClientFamily::Vanilla)
            .await
            .expect("releases");
        assert!(
            questie_releases.iter().any(|r| !r.withheld()),
            "Questie downloads are allowed"
        );

        let found = cf
            .search("Questie", ClientFamily::Vanilla)
            .await
            .expect("search");
        println!(
            "search 'Questie': {:?}",
            found.iter().take(3).map(|p| &p.name).collect::<Vec<_>>()
        );
        assert!(found.iter().any(|p| p.id == "334372"));

        // Real module fingerprints from the newest release must come back as hits.
        let folders: Vec<FolderFingerprint> = newest
            .modules
            .iter()
            .filter_map(|m| {
                m.fingerprint.map(|f| FolderFingerprint {
                    folder: m.folder.clone(),
                    fingerprint: f,
                })
            })
            .collect();
        let hits = cf.match_fingerprints(&folders).await.expect("fingerprints");
        println!(
            "fingerprint hits: {} for {} folders",
            hits.len(),
            folders.len()
        );
        for folder in &folders {
            assert!(
                hits.iter()
                    .any(|h| h.folder == folder.folder && h.project_id == "3358"),
                "{}",
                folder.folder
            );
        }
    }

    /// The WoWInterface client against the real API (no key). Opt-in:
    /// `cargo test -p addonium-sources wowinterface_client -- --ignored --nocapture`
    #[tokio::test]
    #[ignore = "talks to the real WoWInterface API"]
    async fn wowinterface_client() {
        let wowi = super::wowinterface::Wowinterface::new().expect("client");
        wowi.verify().await.expect("API answers");
        let project = wowi.project("15716").await.expect("HandyNotes");
        println!(
            "{} by {:?}: {}",
            project.name, project.authors, project.summary
        );
        let releases = wowi
            .releases("15716", ClientFamily::Retail)
            .await
            .expect("releases");
        let release = releases.first().expect("HandyNotes supports Retail");
        println!(
            "{} {} {:?} folders {:?}",
            release.version,
            release.file_name,
            release.released_ms,
            release
                .modules
                .iter()
                .map(|m| &m.folder)
                .collect::<Vec<_>>()
        );
        assert!(
            release
                .download_url
                .as_deref()
                .is_some_and(|u| u.starts_with("https://"))
        );
        let found = wowi
            .search("HandyNotes", ClientFamily::Vanilla)
            .await
            .expect("search");
        println!(
            "search: {} results, first {:?}",
            found.len(),
            found.first().map(|p| &p.name)
        );
        assert!(found.iter().any(|p| p.id == "15716"));
        assert_eq!(wowi.project("999999999").await, Err(SourceError::NotFound));
    }

    /// The Wago client against the real API. Opt-in:
    /// `ADDONIUM_WAGO_KEY="$(op read 'op://Addonium/Addonium Wago API key/password')" \
    ///   cargo test -p addonium-sources wago_client -- --ignored --nocapture`
    #[tokio::test]
    #[ignore = "needs a Wago API key (set ADDONIUM_WAGO_KEY)"]
    async fn wago_client() {
        let Ok(key) = std::env::var("ADDONIUM_WAGO_KEY") else {
            return;
        };
        let wago = super::wago::Wago::new(&Secret::new(key)).expect("client");
        wago.verify().await.expect("key accepted");
        let omnicc = wago.project("baNDDpNo").await.expect("OmniCC");
        println!("{} by {:?} ({:?})", omnicc.name, omnicc.authors, omnicc.url);
        assert_eq!(omnicc.name, "OmniCC");
        let questie = wago
            .releases("qv634BKb", ClientFamily::Forever)
            .await
            .expect("Questie");
        for r in &questie {
            println!(
                "Questie for Forever: {:?} {} {:?}",
                r.channel, r.version, r.game_versions
            );
        }
        assert!(
            questie
                .iter()
                .any(|r| r.channel == Channel::Stable && !r.withheld())
        );
        let found = wago
            .search("OmniCC", ClientFamily::Retail)
            .await
            .expect("search");
        assert!(found.iter().any(|p| p.id == "baNDDpNo"));
        assert_eq!(wago.project("zzzzzzzz").await, Err(SourceError::NotFound));
    }

    /// The GitHub client against the real API. Anonymous unless `ADDONIUM_GITHUB_TOKEN` is set;
    /// costs about three requests of the hourly quota. Opt-in:
    /// `cargo test -p addonium-sources github_client -- --ignored --nocapture`
    #[tokio::test]
    #[ignore = "talks to the real GitHub API"]
    async fn github_client() {
        let token = std::env::var("ADDONIUM_GITHUB_TOKEN").ok().map(Secret::new);
        let gh = super::github::Github::new(token).expect("client");
        gh.verify().await.expect("GitHub answers");
        let bigwigs = gh.project("BigWigsMods/BigWigs").await.expect("BigWigs");
        println!("{} by {:?}", bigwigs.name, bigwigs.authors);
        assert_eq!(bigwigs.id, "bigwigsmods/bigwigs");
        for family in [
            ClientFamily::Retail,
            ClientFamily::Vanilla,
            ClientFamily::Mists,
        ] {
            let releases = gh
                .releases("https://github.com/BigWigsMods/BigWigs", family)
                .await
                .expect("releases");
            for r in releases.iter().take(2) {
                println!(
                    "{family:?}: {:?} {} {} {:?}",
                    r.channel, r.version, r.file_name, r.game_versions
                );
            }
            assert!(
                releases.iter().any(|r| !r.withheld()),
                "BigWigs publishes {family:?} files"
            );
        }
    }

    /// One request for Tukui's list. Opt-in:
    /// `cargo test -p addonium-sources tukui_client -- --ignored --nocapture`
    #[tokio::test]
    #[ignore = "talks to the real Tukui API"]
    async fn tukui_client() {
        let tukui = super::tukui::Tukui::new().expect("client");
        let elvui = tukui.project("elvui").await.expect("ElvUI");
        assert_eq!(elvui.id, "-2");
        let folders = tukui
            .projects_with_folders(&["ElvUI".to_owned()], ClientFamily::Retail)
            .await
            .expect("folders");
        println!(
            "{} folders: {:?}",
            elvui.name,
            folders.first().map(|f| &f.folders)
        );
        for family in [
            ClientFamily::Retail,
            ClientFamily::Mists,
            ClientFamily::Vanilla,
        ] {
            let releases = tukui.releases("-2", family).await.expect("releases");
            for r in &releases {
                println!(
                    "{family:?}: {} {:?} {:?}",
                    r.version, r.released_ms, r.game_versions
                );
            }
            assert!(
                releases.iter().any(|r| !r.withheld()),
                "ElvUI supports {family:?}"
            );
        }
    }
}
