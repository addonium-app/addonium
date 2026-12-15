//! Battle.net `--exec` launching, the Blizzard Agent client and its watchdog.
//!
//! Part of [Addonium](https://github.com/addonium-app/addonium). Stub crate: logic lands with
//! the milestone that owns it (see `docs/developers/roadmap.md`).
//!
//! Rules that apply here:
//! - Never handles Battle.net credentials (hard rule 3).
//! - Undocumented Blizzard behaviour is marked as such and isolated behind traits.

/// Crate name, so the stub has something to test until real code lands.
pub const CRATE: &str = env!("CARGO_PKG_NAME");

#[cfg(test)]
mod tests {
    #[test]
    fn crate_name_is_set() {
        assert_eq!(super::CRATE, "addonium-launcher");
    }
}
