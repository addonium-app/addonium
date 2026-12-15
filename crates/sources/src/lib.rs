//! Clients for addon sources: CurseForge, Wago Addons, WoWInterface and GitHub Releases.
//!
//! Part of [Addonium](https://github.com/addonium-app/addonium). Stub crate: logic lands with
//! the milestone that owns it (see `docs/developers/roadmap.md`).
//!
//! Rules that apply here:
//! - Calls go directly to each source with the user's own key; no proxy (hard rule 4).
//! - Keys are redacted from every error and log line (hard rule 5).
//! - Withheld distribution is respected; never worked around on that source (hard rule 6).

/// Crate name, so the stub has something to test until real code lands.
pub const CRATE: &str = env!("CARGO_PKG_NAME");

#[cfg(test)]
mod tests {
    #[test]
    fn crate_name_is_set() {
        assert_eq!(super::CRATE, "addonium-sources");
    }
}
