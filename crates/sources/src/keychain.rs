//! Where source keys live: the operating system's credential store (hard rule 5: never in
//! SQLite, config files or logs). macOS uses the login Keychain; other platforms get their own
//! store later (ADR-0006). Keys go in and are used for requests; nothing hands them back to the UI.

use std::collections::HashMap;
use std::sync::Mutex;

use thiserror::Error;

use crate::{Secret, Source};

/// Keychain "service" for all of Addonium's entries; the account is the source's name.
pub const KEYCHAIN_SERVICE: &str = "app.addonium.addonium";

/// The longest key we accept. Real keys are far shorter; this only stops absurd input.
const MAX_KEY_LEN: usize = 512;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum SecretStoreError {
    #[error("the key is empty")]
    Empty,
    #[error("the key is too long")]
    TooLong,
    #[error("the key contains characters that can't be part of an API key")]
    InvalidCharacters,
    #[error("the system keychain isn't available: {0}")]
    Unavailable(String),
    #[error("keychain error: {0}")]
    Keychain(String),
}

/// Checks pasted key text and wraps it as a [`Secret`]. Surrounding whitespace is removed
/// (a common copy-paste artefact); anything else unusual is rejected, not altered.
///
/// # Errors
///
/// Empty, overlong, or containing whitespace or control characters inside.
pub fn validate_key(raw: &str) -> Result<Secret, SecretStoreError> {
    let key = raw.trim();
    if key.is_empty() {
        return Err(SecretStoreError::Empty);
    }
    if key.len() > MAX_KEY_LEN {
        return Err(SecretStoreError::TooLong);
    }
    if key.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err(SecretStoreError::InvalidCharacters);
    }
    Ok(Secret::new(key))
}

/// The Keychain account name for a source.
#[must_use]
pub fn account(source: Source) -> &'static str {
    match source {
        Source::Curseforge => "curseforge",
        Source::Wago => "wago",
        Source::Wowinterface => "wowinterface",
        Source::Github => "github",
    }
}

/// Stores and retrieves source keys.
pub trait SecretStore: Send + Sync {
    /// The stored key, or `None` if there isn't one.
    ///
    /// # Errors
    ///
    /// When the store can't be read.
    fn get(&self, source: Source) -> Result<Option<Secret>, SecretStoreError>;

    /// Stores (or replaces) the key.
    ///
    /// # Errors
    ///
    /// When the store can't be written.
    fn set(&self, source: Source, key: &Secret) -> Result<(), SecretStoreError>;

    /// Removes the key; removing a key that isn't there is fine.
    ///
    /// # Errors
    ///
    /// When the store can't be written.
    fn delete(&self, source: Source) -> Result<(), SecretStoreError>;

    /// Whether a key is stored, without handing it out.
    ///
    /// # Errors
    ///
    /// When the store can't be read.
    fn has(&self, source: Source) -> Result<bool, SecretStoreError> {
        Ok(self.get(source)?.is_some())
    }
}

/// In-memory store for tests and for platforms without a keychain implementation yet.
#[derive(Debug, Default)]
pub struct MemoryStore {
    keys: Mutex<HashMap<&'static str, Secret>>,
}

impl SecretStore for MemoryStore {
    fn get(&self, source: Source) -> Result<Option<Secret>, SecretStoreError> {
        let keys = self
            .keys
            .lock()
            .map_err(|_| SecretStoreError::Unavailable("lock poisoned".to_owned()))?;
        Ok(keys.get(account(source)).cloned())
    }

    fn set(&self, source: Source, key: &Secret) -> Result<(), SecretStoreError> {
        let mut keys = self
            .keys
            .lock()
            .map_err(|_| SecretStoreError::Unavailable("lock poisoned".to_owned()))?;
        keys.insert(account(source), key.clone());
        Ok(())
    }

    fn delete(&self, source: Source) -> Result<(), SecretStoreError> {
        let mut keys = self
            .keys
            .lock()
            .map_err(|_| SecretStoreError::Unavailable("lock poisoned".to_owned()))?;
        keys.remove(account(source));
        Ok(())
    }
}

#[cfg(target_os = "macos")]
pub use mac::KeychainStore;

#[cfg(target_os = "macos")]
mod mac {
    use std::sync::Arc;

    use keyring_core::{CredentialStore, Entry, Error};

    use super::{KEYCHAIN_SERVICE, SecretStore, SecretStoreError, account};
    use crate::{Secret, Source};

    /// The macOS login Keychain.
    pub struct KeychainStore {
        store: Arc<CredentialStore>,
        service: String,
    }

    impl std::fmt::Debug for KeychainStore {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.debug_struct("KeychainStore")
                .field("service", &self.service)
                .finish_non_exhaustive()
        }
    }

    /// Maps keychain errors to messages that never include stored bytes.
    fn map_err(e: &Error) -> SecretStoreError {
        match e {
            Error::NoStorageAccess(inner) => SecretStoreError::Unavailable(inner.to_string()),
            Error::BadEncoding(_) => {
                SecretStoreError::Keychain("the stored key isn't valid text".to_owned())
            }
            other => SecretStoreError::Keychain(other.to_string()),
        }
    }

    impl KeychainStore {
        /// Addonium's entries in the login Keychain.
        ///
        /// # Errors
        ///
        /// When the Keychain can't be opened.
        pub fn new() -> Result<Self, SecretStoreError> {
            Self::with_service(KEYCHAIN_SERVICE)
        }

        /// A store under a different service name (tests use a throwaway one).
        ///
        /// # Errors
        ///
        /// When the Keychain can't be opened.
        pub fn with_service(service: &str) -> Result<Self, SecretStoreError> {
            let store: Arc<CredentialStore> =
                apple_native_keyring_store::keychain::Store::new().map_err(|e| map_err(&e))?;
            Ok(Self {
                store,
                service: service.to_owned(),
            })
        }

        fn entry(&self, source: Source) -> Result<Entry, SecretStoreError> {
            Entry::new_in_store(&self.store, &self.service, account(source))
                .map_err(|e| map_err(&e))
        }
    }

    impl SecretStore for KeychainStore {
        fn get(&self, source: Source) -> Result<Option<Secret>, SecretStoreError> {
            match self.entry(source)?.get_password() {
                Ok(value) => Ok(Some(Secret::new(value))),
                Err(Error::NoEntry) => Ok(None),
                Err(e) => Err(map_err(&e)),
            }
        }

        fn set(&self, source: Source, key: &Secret) -> Result<(), SecretStoreError> {
            self.entry(source)?
                .set_password(key.expose())
                .map_err(|e| map_err(&e))
        }

        fn delete(&self, source: Source) -> Result<(), SecretStoreError> {
            match self.entry(source)?.delete_credential() {
                Ok(()) | Err(Error::NoEntry) => Ok(()),
                Err(e) => Err(map_err(&e)),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_pasted_keys() {
        assert_eq!(
            validate_key("  abc123XYZ\n").expect("valid").expose(),
            "abc123XYZ"
        );
        assert_eq!(validate_key("   ").err(), Some(SecretStoreError::Empty));
        assert_eq!(
            validate_key("ab cd").err(),
            Some(SecretStoreError::InvalidCharacters)
        );
        assert_eq!(
            validate_key("ab\u{7}cd").err(),
            Some(SecretStoreError::InvalidCharacters)
        );
        assert_eq!(
            validate_key(&"x".repeat(MAX_KEY_LEN + 1)).err(),
            Some(SecretStoreError::TooLong)
        );
    }

    #[test]
    fn memory_store_round_trip() {
        let store = MemoryStore::default();
        assert!(!store.has(Source::Curseforge).expect("has"));
        store
            .set(Source::Curseforge, &Secret::new("key-one"))
            .expect("set");
        store
            .set(Source::Curseforge, &Secret::new("key-two"))
            .expect("replace");
        assert_eq!(
            store
                .get(Source::Curseforge)
                .expect("get")
                .map(|s| s.expose().to_owned())
                .as_deref(),
            Some("key-two")
        );
        assert!(!store.has(Source::Wago).expect("other source untouched"));
        store.delete(Source::Curseforge).expect("delete");
        store
            .delete(Source::Curseforge)
            .expect("deleting again is fine");
        assert_eq!(store.get(Source::Curseforge).expect("get"), None);
    }

    /// Writes, reads, replaces and deletes a real Keychain entry under a throwaway service name.
    /// Opt-in: `cargo test -p addonium-sources keychain -- --ignored`.
    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "touches the real login Keychain"]
    fn real_keychain_round_trip() {
        let service = format!("{KEYCHAIN_SERVICE}.test-{}", std::process::id());
        let store = KeychainStore::with_service(&service).expect("keychain");
        store.delete(Source::Github).expect("clean start");
        assert_eq!(store.get(Source::Github).expect("get"), None);
        store
            .set(Source::Github, &Secret::new("first-test-value"))
            .expect("set");
        store
            .set(Source::Github, &Secret::new("second-test-value"))
            .expect("replace");
        let got = store.get(Source::Github).expect("get").expect("stored");
        assert_eq!(got.expose(), "second-test-value");
        store.delete(Source::Github).expect("delete");
        assert_eq!(store.get(Source::Github).expect("get"), None, "cleaned up");
    }
}
