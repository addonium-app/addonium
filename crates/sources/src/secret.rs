//! API keys as a type that can't leak by accident (hard rule 5).

/// An API key or token. Its `Debug` output is redacted, it has no `Display`, and it isn't
/// `Serialize`, so it can't end up in logs, errors or files by accident. Use [`Secret::expose`]
/// only where the value is sent to its own source.
#[derive(Clone, PartialEq, Eq)]
pub struct Secret(String);

impl Secret {
    #[must_use]
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    /// The raw value, for the request header sent to the key's own source. Nowhere else.
    #[must_use]
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Secret(***)")
    }
}

/// Replaces every occurrence of each secret in `text` with `***`. Applied to every error
/// message that could contain server output or request details.
#[must_use]
pub fn redact(text: &str, secrets: &[&Secret]) -> String {
    let mut out = text.to_owned();
    for secret in secrets {
        let raw = secret.expose();
        // Very short "secrets" would redact ordinary words; real keys are long.
        if raw.len() >= 8 {
            out = out.replace(raw, "***");
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_never_shows_the_value() {
        let key = Secret::new("super-secret-key-123");
        assert_eq!(format!("{key:?}"), "Secret(***)");
        assert_eq!(format!("{:?}", Some(&key)), "Some(Secret(***))");
    }

    #[test]
    fn redacts_every_occurrence() {
        let key = Secret::new("abcdef123456");
        assert_eq!(
            redact("bad key abcdef123456 (abcdef123456)", &[&key]),
            "bad key *** (***)"
        );
        assert_eq!(redact("nothing here", &[&key]), "nothing here");
    }

    #[test]
    fn ignores_implausibly_short_secrets() {
        let short = Secret::new("a");
        assert_eq!(redact("a cat", &[&short]), "a cat");
    }
}
