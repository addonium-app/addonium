//! Setting sources up: keys, enabled sources and their order (onboarding step 1 and Settings).
//!
//! The UI only ever learns whether a key is stored (hard rule 5). A pasted key is checked
//! ([`validate_key`]), verified against its source, and only then stored in the keychain and the
//! source enabled. Calls happen only because the user clicked Verify (hard rule 8).
//!
//! **The keychain is read only when a key is needed** for something the user asked for or
//! switched on ([`key_for`]). Whether a key is stored is recorded in the settings, so listing and
//! toggling sources never touch the keychain (no permission prompt, no secret in memory).

use std::future::Future;

use addonium_core::{
    KeyImport, KeyImportOutcome, KeyRequirement, Source, SourceState, Store, StoreError,
};
use thiserror::Error;

use crate::curseforge::Curseforge;
use crate::github::Github;
use crate::gitlab::Gitlab;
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
    #[error("{0} lists older releases, so rolling back downloads them; nothing needs keeping.")]
    KeepNotNeeded(&'static str),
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
        Source::Tukui => "Tukui",
        Source::Gitlab => "GitLab",
    }
}

/// Whether the source lists a project's older releases, so rolling back can download one again.
/// Wago lists the newest release per channel, WoWInterface and Tukui only the current one: rolling
/// back on those needs a kept copy (#177, ADR-0014).
#[must_use]
pub fn lists_older_releases(source: Source) -> bool {
    match source {
        Source::Curseforge | Source::Github | Source::Gitlab => true,
        Source::Wago | Source::Wowinterface | Source::Tukui => false,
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
pub fn states(store: &Store) -> Result<Vec<SourceState>, SetupError> {
    let enabled = store.enabled_sources()?;
    let with_keys = store.sources_with_keys()?;
    let keep = store.keep_previous_sources()?;
    store
        .source_order()?
        .into_iter()
        .map(|source| {
            Ok(SourceState {
                source,
                // A source that needs a key is never shown as on without one.
                enabled: enabled.contains(&source)
                    && source.available()
                    && (source.key_requirement() != KeyRequirement::Required
                        || with_keys.contains(&source)),
                key: source.key_requirement(),
                has_key: source.key_requirement() != KeyRequirement::None
                    && with_keys.contains(&source),
                available: source.available(),
                keep_previous: (!lists_older_releases(source)).then(|| keep.contains(&source)),
            })
        })
        .collect()
}

/// The sources Addonium can use now, in the user's order: turned on, available, and with a key
/// where one is needed. The same sources the matching clients are built for, read from the
/// settings alone (no Keychain access), so reviews shown without a check agree with it (#219).
///
/// # Errors
///
/// When the settings can't be read.
pub fn usable_sources(store: &Store) -> Result<Vec<Source>, SetupError> {
    Ok(states(store)?
        .into_iter()
        .filter(|s| s.enabled)
        .map(|s| s.source)
        .collect())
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
        Source::Github => {
            Github::new(Some(key.clone()))
                .map_err(|e| SetupError::Source(explain(source, &e)))?
                .verify()
                .await
        }
        Source::Gitlab => {
            Gitlab::new(Some(key.clone()))
                .map_err(|e| SetupError::Source(explain(source, &e)))?
                .verify()
                .await
        }
        Source::Wowinterface | Source::Tukui => unreachable_source(source),
    };
    verified.map_err(|e| SetupError::Source(explain(source, &e)))?;
    Ok(key)
}

/// The sources whose keys can be imported from another manager, in the order results are shown.
const IMPORTABLE: [Source; 3] = [Source::Curseforge, Source::Wago, Source::Github];

/// Checks keys brought over from another manager (#152). Sources in `with_keys` keep their key;
/// every other key is verified with `verify` (normally [`verify_key`]), one request each. Returns
/// the verified keys, for [`save_key`], and a result per importable source. Results never hold a
/// key: a rejection carries [`verify_key`]'s redacted explanation.
pub async fn check_imported_keys<F, Fut>(
    found: Vec<(Source, Secret)>,
    with_keys: &[Source],
    verify: F,
) -> (Vec<(Source, Secret)>, Vec<KeyImport>)
where
    F: Fn(Source, Secret) -> Fut,
    Fut: Future<Output = Result<Secret, SetupError>>,
{
    let mut found = found;
    let mut verified = Vec::new();
    let mut results = Vec::new();
    for source in IMPORTABLE {
        let outcome = match found.iter().position(|(s, _)| *s == source) {
            None => KeyImportOutcome::Missing,
            Some(_) if with_keys.contains(&source) => KeyImportOutcome::Kept,
            Some(i) => {
                let (_, key) = found.swap_remove(i);
                match verify(source, key).await {
                    Ok(key) => {
                        verified.push((source, key));
                        KeyImportOutcome::Imported
                    }
                    Err(e) => KeyImportOutcome::Rejected {
                        message: match e {
                            SetupError::Source(message) => message,
                            other => other.to_string(),
                        },
                    },
                }
            }
        };
        results.push(KeyImport { source, outcome });
    }
    (verified, results)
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
    store.set_source_has_key(source, true)?;
    set_enabled(store, source, true)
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
    store.set_source_has_key(source, false)?;
    if source.key_requirement() == KeyRequirement::Required {
        set_enabled(store, source, false)?;
    }
    Ok(())
}

/// Turns a source on or off. A source that requires a key can only be turned on with one.
///
/// # Errors
///
/// When the source isn't available, needs a key, or the settings can't be written.
pub fn set_enabled(store: &Store, source: Source, enabled: bool) -> Result<(), SetupError> {
    if enabled {
        if !source.available() {
            return Err(SetupError::Unavailable(display_name(source)));
        }
        if source.key_requirement() == KeyRequirement::Required
            && !store.sources_with_keys()?.contains(&source)
        {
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

/// Turns keeping previous versions for rolling back on or off for a source (#177). Only sources
/// that don't list older releases offer it. Deleting kept copies when it's turned off is the
/// caller's job (they're in each game version's `AddOns`).
///
/// # Errors
///
/// When the source lists older releases, or on a database error.
pub fn set_keep_previous(store: &Store, source: Source, keep: bool) -> Result<(), SetupError> {
    if lists_older_releases(source) {
        return Err(SetupError::KeepNotNeeded(display_name(source)));
    }
    let mut sources = store.keep_previous_sources()?;
    sources.retain(|s| *s != source);
    if keep {
        sources.push(source);
    }
    store.set_keep_previous_sources(&sources)?;
    Ok(())
}

/// The stored key for a source, read from the keychain now. Call it only when a key is needed
/// for something the user asked for or switched on: the first call in a session may show the
/// system's keychain permission prompt. If the key was removed outside Addonium, the record is
/// corrected and `None` returned.
///
/// # Errors
///
/// When the keychain or the settings can't be read or written.
pub fn key_for(
    store: &Store,
    secrets: &dyn SecretStore,
    source: Source,
) -> Result<Option<Secret>, SetupError> {
    let key = secrets.get(source)?;
    if key.is_none() && store.sources_with_keys()?.contains(&source) {
        store.set_source_has_key(source, false)?;
        if source.key_requirement() == KeyRequirement::Required {
            set_enabled(store, source, false)?;
        }
    }
    Ok(key)
}

/// Turns off sources that are enabled but can't work: unavailable in this version, or needing a
/// key that isn't recorded (for example after a key was removed outside Addonium). Compares
/// settings only; never reads the keychain. Returns the sources turned off, for telling the user.
///
/// # Errors
///
/// When the settings can't be read or written.
pub fn reconcile(store: &Store) -> Result<Vec<Source>, SetupError> {
    let with_keys = store.sources_with_keys()?;
    let enabled = store.enabled_sources()?;
    let (keep, off): (Vec<Source>, Vec<Source>) = enabled.into_iter().partition(|s| {
        s.available() && (s.key_requirement() != KeyRequirement::Required || with_keys.contains(s))
    });
    if !off.is_empty() {
        store.set_enabled_sources(&keep)?;
    }
    Ok(off)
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

    /// One source's (source, enabled, has key), wherever it is in the order.
    fn state_of(states: &[SourceState], source: Source) -> (Source, bool, bool) {
        summary(states)
            .into_iter()
            .find(|(s, _, _)| *s == source)
            .expect("listed")
    }

    fn summary(states: &[SourceState]) -> Vec<(Source, bool, bool)> {
        states
            .iter()
            .map(|s| (s.source, s.enabled, s.has_key))
            .collect()
    }

    #[test]
    fn fresh_install_has_nothing_enabled() {
        let store = Store::open_in_memory().expect("store");
        let states = states(&store).expect("states");
        assert_eq!(
            summary(&states),
            vec![
                (Source::Tukui, false, false),
                (Source::Curseforge, false, false),
                (Source::Wago, false, false),
                (Source::Wowinterface, false, false),
                (Source::Github, false, false),
                (Source::Gitlab, false, false),
            ],
            "Tukui first for new setups (ADR-0012)"
        );
        for state in &states {
            assert!(state.available, "{:?}", state.source);
        }
        assert_eq!(
            states
                .iter()
                .find(|s| s.source == Source::Github)
                .map(|s| s.key),
            Some(KeyRequirement::Optional)
        );
        assert_eq!(
            states
                .iter()
                .find(|s| s.source == Source::Wowinterface)
                .map(|s| s.key),
            Some(KeyRequirement::None)
        );
    }

    #[test]
    fn saving_a_key_enables_and_removing_it_disables() {
        let store = Store::open_in_memory().expect("store");
        let secrets = MemoryStore::default();
        save_key(&store, &secrets, Source::Wago, &Secret::new("wago-key-123")).expect("save");
        let s = states(&store).expect("states");
        assert_eq!(state_of(&s, Source::Wago), (Source::Wago, true, true));
        remove_key(&store, &secrets, Source::Wago).expect("remove");
        assert_eq!(
            state_of(&states(&store).expect("states"), Source::Wago),
            (Source::Wago, false, false)
        );
    }

    #[test]
    fn usable_sources_are_on_and_have_a_key_where_needed() {
        let store = Store::open_in_memory().expect("store");
        let secrets = MemoryStore::default();
        set_enabled(&store, Source::Github, true).expect("no token needed");
        set_enabled(&store, Source::Wowinterface, true).expect("no key needed");
        save_key(&store, &secrets, Source::Wago, &Secret::new("wago-key-123")).expect("save");
        assert_eq!(
            usable_sources(&store).expect("read"),
            vec![Source::Wago, Source::Wowinterface, Source::Github],
            "in the user's order"
        );
        // Turned on in the settings, but its key is gone.
        store
            .set_source_has_key(Source::Wago, false)
            .expect("forget");
        assert_eq!(
            usable_sources(&store).expect("read"),
            vec![Source::Wowinterface, Source::Github]
        );
    }

    #[test]
    fn enabling_rules() {
        let store = Store::open_in_memory().expect("store");
        assert!(matches!(
            set_enabled(&store, Source::Curseforge, true),
            Err(SetupError::NeedsKey("CurseForge"))
        ));
        set_enabled(&store, Source::Wowinterface, true).expect("no key needed");
        set_enabled(&store, Source::Wowinterface, true).expect("twice is fine");
        assert_eq!(
            store.enabled_sources().expect("read"),
            vec![Source::Wowinterface]
        );
        set_enabled(&store, Source::Wowinterface, false).expect("off");
        assert!(store.enabled_sources().expect("read").is_empty());
    }

    #[test]
    fn github_works_without_a_token_and_stays_on_when_it_is_removed() {
        let store = Store::open_in_memory().expect("store");
        let secrets = MemoryStore::default();
        set_enabled(&store, Source::Github, true).expect("no token needed");
        save_key(
            &store,
            &secrets,
            Source::Github,
            &Secret::new("gh-token-123"),
        )
        .expect("save");
        assert_eq!(
            state_of(&states(&store).expect("states"), Source::Github),
            (Source::Github, true, true)
        );
        remove_key(&store, &secrets, Source::Github).expect("remove");
        assert_eq!(
            state_of(&states(&store).expect("states"), Source::Github),
            (Source::Github, true, false),
            "the token is optional, so GitHub stays on"
        );
        store
            .set_source_has_key(Source::Github, false)
            .expect("record");
        assert!(reconcile(&store).expect("reconcile").is_empty());
    }

    #[test]
    fn order_is_saved() {
        let store = Store::open_in_memory().expect("store");
        set_order(&store, &[Source::Wowinterface, Source::Wago]).expect("order");
        assert_eq!(
            states(&store)
                .expect("states")
                .iter()
                .map(|s| s.source)
                .collect::<Vec<_>>(),
            vec![
                Source::Wowinterface,
                Source::Wago,
                Source::Tukui,
                Source::Curseforge,
                Source::Github,
                Source::Gitlab
            ]
        );
    }

    #[test]
    fn listing_and_toggling_never_touch_the_keychain() {
        let store = Store::open_in_memory().expect("store");
        save_key(
            &store,
            &MemoryStore::default(),
            Source::Wago,
            &Secret::new("wago-key-123"),
        )
        .expect("save");
        // These functions take no secret store at all: they can't read the keychain.
        let s = states(&store).expect("states");
        assert_eq!(state_of(&s, Source::Wago), (Source::Wago, true, true));
        set_enabled(&store, Source::Wago, false).expect("off");
        set_enabled(&store, Source::Wago, true).expect("on again: the key is recorded");
        set_order(&store, &[Source::Wago]).expect("order");
    }

    #[test]
    fn reconcile_turns_off_sources_without_their_key() {
        let store = Store::open_in_memory().expect("store");
        // Enabled without a recorded key (as left by an older version), plus WoWInterface.
        store
            .set_enabled_sources(&[Source::Curseforge, Source::Wago, Source::Wowinterface])
            .expect("set");
        store
            .set_source_has_key(Source::Wago, true)
            .expect("record");
        assert!(
            !states(&store).expect("states")[0].enabled,
            "never shown as on"
        );
        assert_eq!(
            reconcile(&store).expect("reconcile"),
            vec![Source::Curseforge]
        );
        assert_eq!(
            store.enabled_sources().expect("read"),
            vec![Source::Wago, Source::Wowinterface]
        );
        assert!(
            reconcile(&store).expect("again").is_empty(),
            "nothing left to fix"
        );
    }

    #[test]
    fn key_for_reads_the_keychain_and_corrects_a_missing_key() {
        let store = Store::open_in_memory().expect("store");
        let secrets = MemoryStore::default();
        save_key(
            &store,
            &secrets,
            Source::Curseforge,
            &Secret::new("cf-key-1234"),
        )
        .expect("save");
        let key = key_for(&store, &secrets, Source::Curseforge)
            .expect("read")
            .expect("present");
        assert_eq!(key.expose(), "cf-key-1234");
        // Deleted outside Addonium (for example in Keychain Access).
        secrets.delete(Source::Curseforge).expect("delete");
        assert_eq!(
            key_for(&store, &secrets, Source::Curseforge).expect("read"),
            None
        );
        let s = states(&store).expect("states");
        assert_eq!(
            state_of(&s, Source::Curseforge),
            (Source::Curseforge, false, false),
            "record corrected"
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
            verify_key(Source::Github, "  ").await,
            Err(SetupError::Key(SecretStoreError::Empty))
        ));
    }

    #[tokio::test]
    async fn imported_keys_are_verified_and_existing_ones_kept() {
        let found = vec![
            (Source::Github, Secret::new("gh-imported-1")),
            (Source::Curseforge, Secret::new("cf-imported-1")),
            (Source::Wago, Secret::new("wago-imported-1")),
        ];
        let asked = std::sync::Mutex::new(Vec::new());
        let (verified, results) = check_imported_keys(found, &[Source::Wago], |source, key| {
            asked.lock().expect("lock").push(source);
            async move {
                if source == Source::Github {
                    Err(SetupError::Source(format!(
                        "GitHub didn't accept this key ({} redacted)",
                        key.expose().len()
                    )))
                } else {
                    Ok(key)
                }
            }
        })
        .await;
        assert_eq!(
            results,
            vec![
                KeyImport {
                    source: Source::Curseforge,
                    outcome: KeyImportOutcome::Imported
                },
                KeyImport {
                    source: Source::Wago,
                    outcome: KeyImportOutcome::Kept
                },
                KeyImport {
                    source: Source::Github,
                    outcome: KeyImportOutcome::Rejected {
                        message: "GitHub didn't accept this key (13 redacted)".into()
                    }
                },
            ]
        );
        assert_eq!(
            *asked.lock().expect("lock"),
            vec![Source::Curseforge, Source::Github],
            "a source that already has a key isn't asked"
        );
        assert_eq!(verified.len(), 1);
        assert_eq!(verified[0].0, Source::Curseforge);
        assert_eq!(verified[0].1.expose(), "cf-imported-1");

        let (none, results) =
            check_imported_keys(Vec::new(), &[], |_, key| async move { Ok(key) }).await;
        assert!(none.is_empty());
        assert!(
            results
                .iter()
                .all(|r| r.outcome == KeyImportOutcome::Missing)
        );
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
