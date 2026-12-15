//! Setting sources up: keys, enabled sources and their order (onboarding step 1 and Settings).
//!
//! The UI only ever learns whether a key is stored (hard rule 5). A pasted key is checked
//! ([`validate_key`]), verified against its source, and only then stored in the Keychain and the
//! source enabled. Calls happen only because the user clicked Verify (hard rule 8).

use addonium_core::{KeyRequirement, Source, SourceState, Store, StoreError};
use thiserror::Error;

use crate::curseforge::Curseforge;
use crate::wago::Wago;
use crate::wowinterface::Wowinterface;
use crate::{Secret, SecretStore, SecretStoreError, SourceClient, SourceError, validate_key};

/// What can go wrong while setting a source up, worded for players.
#[derive(Debug, Error)]
pub enum SetupError {
    #[error("{0}")]
    Key(#[from] SecretStoreError),
    #[error("{0}")]
    Source(String),
    #[error("{0} needs a key before it can be turned on.")]
    NeedsKey(&'static str),
    #[error("{0} isn't available in this version of Addonium yet.")]
    Unavailable(&'static str),
    #[error("{0} doesn't use a key.")]
    NoKey(&'static str),
    #[error("Couldn't save the setting: {0}")]
    Store(#[from] StoreError),
}

/// The source's name as players know it.
#[must_use]
pub fn display_name(source: Source) -> &'static str {
    match source {
        Source::Curseforge => "CurseForge",
        Source::Wago => "Wago Addons",
        Source::Wowinterface => "WoWInterface",
        Source::Github => "GitHub",
    }
}

/// A verification failure, explained. Never contains the key: [`SourceError`] messages are
/// redacted where they're made.
fn explain(source: Source, error: &SourceError) -> String {
    let name = display_name(source);
    match error {
        SourceError::Unauthorized => {
            format!("{name} didn't accept this key. Check that you copied all of it.")
        }
        SourceError::RateLimited => {
            format!("{name} is busy right now. Wait a minute and try again.")
        }
        SourceError::Network(_) => {
            format!("Couldn't reach {name}. Check your internet connection and try again.")
        }
        SourceError::Unavailable(_) => format!("{name} is having problems. Try again later."),
        other => format!("{name} gave an unexpected answer: {other}"),
    }
}

/// Every source in the user's order, with its state.
///
/// # Errors
///
/// When the settings or the Keychain can't be read.
pub fn states(store: &Store, secrets: &dyn SecretStore) -> Result<Vec<SourceState>, SetupError> {
    let enabled = store.enabled_sources()?;
    store
        .source_order()?
        .into_iter()
        .map(|source| {
            Ok(SourceState {
                source,
                enabled: enabled.contains(&source) && source.available(),
                key: source.key_requirement(),
                has_key: source.key_requirement() != KeyRequirement::None && secrets.has(source)?,
                available: source.available(),
            })
        })
        .collect()
}

/// Checks a pasted key and verifies it with its source. Network: one request to that source.
///
/// # Errors
///
/// When the key is malformed, the source rejects it, or the source can't be reached.
pub async fn verify_key(source: Source, raw: &str) -> Result<Secret, SetupError> {
    if !source.available() {
        return Err(SetupError::Unavailable(display_name(source)));
    }
    if source.key_requirement() == KeyRequirement::None {
        return Err(SetupError::NoKey(display_name(source)));
    }
    let key = validate_key(raw)?;
    let verified = match source {
        Source::Curseforge => {
            Curseforge::new(key.clone())
                .map_err(|e| SetupError::Source(explain(source, &e)))?
                .verify()
                .await
        }
        Source::Wago => {
            Wago::new(&key)
                .map_err(|e| SetupError::Source(explain(source, &e)))?
                .verify()
                .await
        }
        Source::Wowinterface | Source::Github => unreachable_source(source),
    };
    verified.map_err(|e| SetupError::Source(explain(source, &e)))?;
    Ok(key)
}

/// Sources without a key verification path never reach the match in [`verify_key`]; kept as a
/// function so the match stays exhaustive without panicking.
fn unreachable_source(source: Source) -> Result<(), SourceError> {
    Err(SourceError::Unexpected {
        status: 0,
        detail: format!("{} has no key to verify", display_name(source)),
    })
}

/// Checks that WoWInterface answers (it has no key). Network: one request.
///
/// # Errors
///
/// When WoWInterface can't be reached.
pub async fn check_wowinterface() -> Result<(), SetupError> {
    let source = Source::Wowinterface;
    Wowinterface::new()
        .map_err(|e| SetupError::Source(explain(source, &e)))?
        .verify()
        .await
        .map_err(|e| SetupError::Source(explain(source, &e)))
}

/// Stores a verified key in the Keychain and enables the source.
///
/// # Errors
///
/// When the Keychain or the settings can't be written.
pub fn save_key(
    store: &Store,
    secrets: &dyn SecretStore,
    source: Source,
    key: &Secret,
) -> Result<(), SetupError> {
    secrets.set(source, key)?;
    set_enabled(store, secrets, source, true)
}

/// Removes a key; a source that requires one is turned off.
///
/// # Errors
///
/// When the Keychain or the settings can't be written.
pub fn remove_key(
    store: &Store,
    secrets: &dyn SecretStore,
    source: Source,
) -> Result<(), SetupError> {
    secrets.delete(source)?;
    if source.key_requirement() == KeyRequirement::Required {
        set_enabled(store, secrets, source, false)?;
    }
    Ok(())
}

/// Turns a source on or off. A source that requires a key can only be turned on with one.
///
/// # Errors
///
/// When the source isn't available, needs a key, or the settings can't be written.
pub fn set_enabled(
    store: &Store,
    secrets: &dyn SecretStore,
    source: Source,
    enabled: bool,
) -> Result<(), SetupError> {
    if enabled {
        if !source.available() {
            return Err(SetupError::Unavailable(display_name(source)));
        }
        if source.key_requirement() == KeyRequirement::Required && !secrets.has(source)? {
            return Err(SetupError::NeedsKey(display_name(source)));
        }
    }
    let mut sources = store.enabled_sources()?;
    sources.retain(|s| *s != source);
    if enabled {
        sources.push(source);
    }
    store.set_enabled_sources(&sources)?;
    Ok(())
}

/// Saves the user's source order (sources left out keep their relative place at the end).
///
/// # Errors
///
/// When the settings can't be written.
pub fn set_order(store: &Store, order: &[Source]) -> Result<(), SetupError> {
    store.set_source_order(order)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::MemoryStore;

    fn summary(states: &[SourceState]) -> Vec<(Source, bool, bool)> {
        states
            .iter()
            .map(|s| (s.source, s.enabled, s.has_key))
            .collect()
    }

    #[test]
    fn fresh_install_has_nothing_enabled() {
        let store = Store::open_in_memory().expect("store");
        let secrets = MemoryStore::default();
        let states = states(&store, &secrets).expect("states");
        assert_eq!(
            summary(&states),
            vec![
                (Source::Curseforge, false, false),
                (Source::Wago, false, false),
                (Source::Wowinterface, false, false),
                (Source::Github, false, false),
            ]
        );
        assert!(!states[3].available, "GitHub arrives with #92");
        assert_eq!(states[2].key, KeyRequirement::None);
    }

    #[test]
    fn saving_a_key_enables_and_removing_it_disables() {
        let store = Store::open_in_memory().expect("store");
        let secrets = MemoryStore::default();
        save_key(&store, &secrets, Source::Wago, &Secret::new("wago-key-123")).expect("save");
        let s = states(&store, &secrets).expect("states");
        assert_eq!(summary(&s)[1], (Source::Wago, true, true));
        remove_key(&store, &secrets, Source::Wago).expect("remove");
        assert_eq!(
            summary(&states(&store, &secrets).expect("states"))[1],
            (Source::Wago, false, false)
        );
    }

    #[test]
    fn enabling_rules() {
        let store = Store::open_in_memory().expect("store");
        let secrets = MemoryStore::default();
        assert!(matches!(
            set_enabled(&store, &secrets, Source::Curseforge, true),
            Err(SetupError::NeedsKey("CurseForge"))
        ));
        assert!(matches!(
            set_enabled(&store, &secrets, Source::Github, true),
            Err(SetupError::Unavailable("GitHub"))
        ));
        set_enabled(&store, &secrets, Source::Wowinterface, true).expect("no key needed");
        set_enabled(&store, &secrets, Source::Wowinterface, true).expect("twice is fine");
        assert_eq!(
            store.enabled_sources().expect("read"),
            vec![Source::Wowinterface]
        );
        set_enabled(&store, &secrets, Source::Wowinterface, false).expect("off");
        assert!(store.enabled_sources().expect("read").is_empty());
    }

    #[test]
    fn order_is_saved() {
        let store = Store::open_in_memory().expect("store");
        let secrets = MemoryStore::default();
        set_order(&store, &[Source::Wowinterface, Source::Wago]).expect("order");
        assert_eq!(
            states(&store, &secrets)
                .expect("states")
                .iter()
                .map(|s| s.source)
                .collect::<Vec<_>>(),
            vec![
                Source::Wowinterface,
                Source::Wago,
                Source::Curseforge,
                Source::Github
            ]
        );
    }

    #[tokio::test]
    async fn verify_rejects_before_any_network_call() {
        assert!(matches!(
            verify_key(Source::Curseforge, "  ").await,
            Err(SetupError::Key(SecretStoreError::Empty))
        ));
        assert!(matches!(
            verify_key(Source::Wowinterface, "x").await,
            Err(SetupError::NoKey("WoWInterface"))
        ));
        assert!(matches!(
            verify_key(Source::Github, "x").await,
            Err(SetupError::Unavailable("GitHub"))
        ));
    }

    #[test]
    fn explanations_are_plain_and_keyless() {
        let msg = explain(Source::Curseforge, &SourceError::Unauthorized);
        assert_eq!(
            msg,
            "CurseForge didn't accept this key. Check that you copied all of it."
        );
        let msg = explain(Source::Wago, &SourceError::Network("dns error".into()));
        assert!(msg.starts_with("Couldn't reach Wago Addons."), "{msg}");
    }
}
