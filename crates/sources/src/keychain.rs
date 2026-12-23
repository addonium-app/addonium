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
        Source::Tukui => "tukui",
        Source::Gitlab => "gitlab",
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

/// The Keychain account holding every source's key, as one item. One item means one
/// permission prompt (if any) per launch, instead of one per source.
pub const BUNDLE_ACCOUNT: &str = "source-keys";

/// Where a bundle of keys is kept: a single secret string.
pub trait Vault: Send + Sync {
    /// The stored string, or `None` if nothing is stored.
    ///
    /// # Errors
    ///
    /// When the vault can't be read.
    fn read(&self) -> Result<Option<String>, SecretStoreError>;

    /// Stores (or replaces) the string.
    ///
    /// # Errors
    ///
    /// When the vault can't be written.
    fn write(&self, value: &str) -> Result<(), SecretStoreError>;

    /// Removes the string; removing nothing is fine.
    ///
    /// # Errors
    ///
    /// When the vault can't be written.
    fn remove(&self) -> Result<(), SecretStoreError>;
}

/// All source keys in one [`Vault`] item, as a JSON map from source to key. The vault is read at
/// most once per session (on first use) and the keys kept in memory for the session only: never
/// written anywhere else, logged or shown.
pub struct BundledStore<V: Vault> {
    vault: V,
    cache: Mutex<Option<HashMap<String, String>>>,
}

impl<V: Vault> std::fmt::Debug for BundledStore<V> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BundledStore").finish_non_exhaustive()
    }
}

impl<V: Vault> BundledStore<V> {
    pub fn new(vault: V) -> Self {
        Self {
            vault,
            cache: Mutex::new(None),
        }
    }

    /// Runs `f` on the keys, loading them from the vault the first time.
    fn with_keys<T>(
        &self,
        f: impl FnOnce(&mut HashMap<String, String>) -> Result<T, SecretStoreError>,
    ) -> Result<T, SecretStoreError> {
        let mut cache = self
            .cache
            .lock()
            .map_err(|_| SecretStoreError::Unavailable("lock poisoned".to_owned()))?;
        if cache.is_none() {
            let keys = match self.vault.read()? {
                None => HashMap::new(),
                // Never include the stored text in an error: it holds keys.
                Some(text) => serde_json::from_str(&text).map_err(|_| {
                    SecretStoreError::Keychain("the stored keys couldn't be read".to_owned())
                })?,
            };
            *cache = Some(keys);
        }
        let keys = cache.get_or_insert_with(HashMap::new);
        f(keys)
    }

    /// Writes `keys` to the vault (or removes the item when empty).
    fn persist(&self, keys: &HashMap<String, String>) -> Result<(), SecretStoreError> {
        if keys.is_empty() {
            return self.vault.remove();
        }
        let text = serde_json::to_string(keys)
            .map_err(|_| SecretStoreError::Keychain("couldn't encode the keys".to_owned()))?;
        self.vault.write(&text)
    }
}

impl<V: Vault> SecretStore for BundledStore<V> {
    fn get(&self, source: Source) -> Result<Option<Secret>, SecretStoreError> {
        self.with_keys(|keys| Ok(keys.get(account(source)).map(Secret::new)))
    }

    fn set(&self, source: Source, key: &Secret) -> Result<(), SecretStoreError> {
        self.with_keys(|keys| {
            let mut next = keys.clone();
            next.insert(account(source).to_owned(), key.expose().to_owned());
            self.persist(&next)?;
            *keys = next;
            Ok(())
        })
    }

    fn delete(&self, source: Source) -> Result<(), SecretStoreError> {
        self.with_keys(|keys| {
            if !keys.contains_key(account(source)) {
                return Ok(());
            }
            let mut next = keys.clone();
            next.remove(account(source));
            self.persist(&next)?;
            *keys = next;
            Ok(())
        })
    }
}

#[cfg(target_os = "macos")]
pub use mac::KeychainStore;

#[cfg(target_os = "macos")]
mod mac {
    use std::sync::Arc;

    use keyring_core::{CredentialStore, Entry, Error};

    use super::{
        BUNDLE_ACCOUNT, BundledStore, KEYCHAIN_SERVICE, SecretStore, SecretStoreError, Vault,
    };
    use crate::{Secret, Source};

    /// Maps keychain errors to messages that never include stored bytes.
    fn map_err(e: &Error) -> SecretStoreError {
        match e {
            Error::NoStorageAccess(inner) => SecretStoreError::Unavailable(inner.to_string()),
            Error::BadEncoding(_) => {
                SecretStoreError::Keychain("the stored keys aren't valid text".to_owned())
            }
            other => SecretStoreError::Keychain(other.to_string()),
        }
    }

    /// One generic-password item in the login Keychain.
    struct KeychainItem {
        entry: Entry,
    }

    impl Vault for KeychainItem {
        fn read(&self) -> Result<Option<String>, SecretStoreError> {
            match self.entry.get_password() {
                Ok(value) => Ok(Some(value)),
                Err(Error::NoEntry) => Ok(None),
                Err(e) => Err(map_err(&e)),
            }
        }

        fn write(&self, value: &str) -> Result<(), SecretStoreError> {
            self.entry.set_password(value).map_err(|e| map_err(&e))
        }

        fn remove(&self) -> Result<(), SecretStoreError> {
            match self.entry.delete_credential() {
                Ok(()) | Err(Error::NoEntry) => Ok(()),
                Err(e) => Err(map_err(&e)),
            }
        }
    }

    /// The macOS login Keychain: every source's key in one item (service
    /// `app.addonium.addonium`, account `source-keys`).
    pub struct KeychainStore {
        inner: BundledStore<KeychainItem>,
        service: String,
    }

    impl std::fmt::Debug for KeychainStore {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.debug_struct("KeychainStore")
                .field("service", &self.service)
                .finish_non_exhaustive()
        }
    }

    impl KeychainStore {
        /// Addonium's item in the login Keychain.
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
            let entry =
                Entry::new_in_store(&store, service, BUNDLE_ACCOUNT).map_err(|e| map_err(&e))?;
            Ok(Self {
                inner: BundledStore::new(KeychainItem { entry }),
                service: service.to_owned(),
            })
        }
    }

    impl SecretStore for KeychainStore {
        fn get(&self, source: Source) -> Result<Option<Secret>, SecretStoreError> {
            self.inner.get(source)
        }

        fn set(&self, source: Source, key: &Secret) -> Result<(), SecretStoreError> {
            self.inner.set(source, key)
        }

        fn delete(&self, source: Source) -> Result<(), SecretStoreError> {
            self.inner.delete(source)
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

    /// A vault that counts reads and can be told to fail writes.
    #[derive(Default)]
    struct FakeVault {
        value: Mutex<Option<String>>,
        reads: std::sync::atomic::AtomicUsize,
        fail_writes: std::sync::atomic::AtomicBool,
    }

    impl Vault for &FakeVault {
        fn read(&self) -> Result<Option<String>, SecretStoreError> {
            self.reads.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Ok(self.value.lock().expect("lock").clone())
        }
        fn write(&self, value: &str) -> Result<(), SecretStoreError> {
            if self.fail_writes.load(std::sync::atomic::Ordering::SeqCst) {
                return Err(SecretStoreError::Unavailable("locked".to_owned()));
            }
            *self.value.lock().expect("lock") = Some(value.to_owned());
            Ok(())
        }
        fn remove(&self) -> Result<(), SecretStoreError> {
            if self.fail_writes.load(std::sync::atomic::Ordering::SeqCst) {
                return Err(SecretStoreError::Unavailable("locked".to_owned()));
            }
            *self.value.lock().expect("lock") = None;
            Ok(())
        }
    }

    #[test]
    fn bundled_store_reads_the_vault_once_per_session() {
        let vault = FakeVault::default();
        let store = BundledStore::new(&vault);
        // Listing every source (as the sources step does) reads the vault once.
        for source in [
            Source::Curseforge,
            Source::Wago,
            Source::Github,
            Source::Wowinterface,
        ] {
            assert!(!store.has(source).expect("has"));
        }
        store
            .set(Source::Curseforge, &Secret::new("cf-key-1"))
            .expect("set");
        store
            .set(Source::Wago, &Secret::new("wago-key-1"))
            .expect("set");
        assert_eq!(
            store
                .get(Source::Wago)
                .expect("get")
                .map(|k| k.expose().to_owned())
                .as_deref(),
            Some("wago-key-1")
        );
        assert_eq!(vault.reads.load(std::sync::atomic::Ordering::SeqCst), 1);

        // A new session (app restart) reads the one item again, once.
        let restarted = BundledStore::new(&vault);
        assert!(restarted.has(Source::Curseforge).expect("has"));
        assert!(restarted.has(Source::Wago).expect("has"));
        assert_eq!(vault.reads.load(std::sync::atomic::Ordering::SeqCst), 2);

        // Removing the last key removes the item.
        restarted.delete(Source::Curseforge).expect("delete");
        restarted.delete(Source::Wago).expect("delete");
        restarted.delete(Source::Wago).expect("again is fine");
        assert_eq!(*vault.value.lock().expect("lock"), None);
    }

    #[test]
    fn bundled_store_keeps_memory_and_vault_in_step_when_a_write_fails() {
        let vault = FakeVault::default();
        let store = BundledStore::new(&vault);
        store
            .set(Source::Curseforge, &Secret::new("cf-key-1"))
            .expect("set");
        vault
            .fail_writes
            .store(true, std::sync::atomic::Ordering::SeqCst);
        assert!(store.set(Source::Wago, &Secret::new("wago-key-1")).is_err());
        assert!(
            !store.has(Source::Wago).expect("has"),
            "not kept in memory either"
        );
        assert!(store.delete(Source::Curseforge).is_err());
        assert!(
            store.has(Source::Curseforge).expect("has"),
            "still there, as in the vault"
        );
    }

    #[test]
    fn unreadable_vault_contents_never_appear_in_errors() {
        let vault = FakeVault::default();
        *vault.value.lock().expect("lock") = Some("not json secret-abc-123".to_owned());
        let store = BundledStore::new(&vault);
        let err = store.get(Source::Curseforge).expect_err("unreadable");
        assert!(!format!("{err} {err:?}").contains("secret-abc-123"));
    }

    /// Writes, reads, replaces and deletes real Keychain keys under a throwaway service name.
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
            .set(Source::Wago, &Secret::new("other-test-value"))
            .expect("second source, same item");
        store
            .set(Source::Github, &Secret::new("second-test-value"))
            .expect("replace");
        // A fresh store (as after a restart) reads both from the one item.
        let reopened = KeychainStore::with_service(&service).expect("keychain");
        let got = reopened.get(Source::Github).expect("get").expect("stored");
        assert_eq!(got.expose(), "second-test-value");
        assert!(reopened.has(Source::Wago).expect("has"));
        reopened.delete(Source::Github).expect("delete");
        reopened.delete(Source::Wago).expect("delete");
        let after = KeychainStore::with_service(&service).expect("keychain");
        assert_eq!(after.get(Source::Wago).expect("get"), None, "cleaned up");
    }
}
