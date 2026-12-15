//! Domain types, the local state database and sync snapshots.
//!
//! Part of [Addonium](https://github.com/addonium-app/addonium). Stub crate: logic lands with
//! the milestone that owns it (see `docs/developers/roadmap.md`).
//!
//! Rules that apply here:
//! - Atomic writes everywhere: write to a temp file, verify, rename (hard rule 7).
//! - API keys never appear in domain types that are persisted or exported (hard rule 5).

use serde::Serialize;

/// Basic facts about the running application, shown in the UI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AppInfo {
    pub name: &'static str,
    pub version: &'static str,
}

/// Returns the application name and version.
#[must_use]
pub fn app_info() -> AppInfo {
    AppInfo {
        name: "Addonium",
        version: env!("CARGO_PKG_VERSION"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_info_reports_name_and_workspace_version() {
        let info = app_info();
        assert_eq!(info.name, "Addonium");
        assert!(!info.version.is_empty());
    }
}
