//! Clients for addon sources: CurseForge, Wago Addons, WoWInterface and GitHub Releases.
//!
//! Part of [Addonium](https://github.com/addonium-app/addonium). Design: ADR-0010.
//!
//! Rules that apply here:
//! - Calls go directly to each source with the user's own key; no proxy (hard rule 4, ADR-0001).
//! - Keys are [`Secret`]s and every error message is redacted (hard rule 5).
//! - Withheld distribution is respected; never worked around on that source (hard rule 6).
//! - Source API data is never persisted; only the mappings the user confirms are (ADR-0010).
//! - Calls happen only because the user asked (hard rule 8).

mod error;
mod http;
mod keychain;
mod secret;

pub use addonium_core::Source;
pub use error::SourceError;
pub use http::{Http, Policy};
#[cfg(target_os = "macos")]
pub use keychain::KeychainStore;
pub use keychain::{
    KEYCHAIN_SERVICE, MemoryStore, SecretStore, SecretStoreError, account, validate_key,
};
pub use secret::{Secret, redact};

/// What every source client offers. Grows as the clients land (#17, #90, #91, #92).
pub trait SourceClient {
    /// Which source this is.
    fn kind(&self) -> Source;

    /// Checks that the client can talk to the source (and that its key, if any, is accepted).
    fn verify(&self) -> impl std::future::Future<Output = Result<(), SourceError>> + Send;
}

#[cfg(test)]
mod live {
    use super::*;

    /// Talks to the real CurseForge API through [`Http`] (TLS, key header, JSON). Opt-in:
    /// `ADDONIUM_CF_KEY="$(op read 'op://Addonium/Addonium CF API key/password')" \
    ///   cargo test -p addonium-sources -- --ignored --nocapture`
    #[tokio::test]
    #[ignore = "needs a CurseForge API key (set ADDONIUM_CF_KEY)"]
    async fn curseforge_game_endpoint() {
        let Ok(key) = std::env::var("ADDONIUM_CF_KEY") else {
            return;
        };
        let http = Http::new(
            "https://api.curseforge.com",
            Policy::default(),
            Some((
                reqwest::header::HeaderName::from_static("x-api-key"),
                Secret::new(key),
            )),
        )
        .expect("client");
        let game: serde_json::Value = http.get_json("/v1/games/1").await.expect("game 1");
        println!("CurseForge game 1: {}", game["data"]["name"]);
        assert_eq!(game["data"]["id"], 1);
    }
}
