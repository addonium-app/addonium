//! News feed fetching and normalisation.
//!
//! Part of [Addonium](https://github.com/addonium-app/addonium). Stub crate: logic lands with
//! the milestone that owns it (see `docs/developers/roadmap.md`).
//!
//! Rules that apply here:
//! - Excerpts and links only; never full articles.

/// Crate name, so the stub has something to test until real code lands.
pub const CRATE: &str = env!("CARGO_PKG_NAME");

#[cfg(test)]
mod tests {
    #[test]
    fn crate_name_is_set() {
        assert_eq!(super::CRATE, "addonium-news");
    }
}
