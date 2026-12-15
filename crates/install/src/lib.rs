//! Download, verify, atomic install, rollback and WTF backups.
//!
//! Part of [Addonium](https://github.com/addonium-app/addonium). Stub crate: logic lands with
//! the milestone that owns it (see `docs/developers/roadmap.md`).
//!
//! Rules that apply here:
//! - Writes only inside `Interface/AddOns` and our own backup locations (hard rule 2).
//! - Atomic writes: temp, verify, rename; interrupted operations leave the previous version intact (hard rule 7).

/// Crate name, so the stub has something to test until real code lands.
pub const CRATE: &str = env!("CARGO_PKG_NAME");

#[cfg(test)]
mod tests {
    #[test]
    fn crate_name_is_set() {
        assert_eq!(super::CRATE, "addonium-install");
    }
}
