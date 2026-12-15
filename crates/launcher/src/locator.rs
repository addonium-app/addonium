//! Where to look for World of Warcraft installs. Platform-specific (ADR-0006): each platform
//! provides an [`InstallLocator`]; Windows and Linux add their own implementations later.

use std::path::PathBuf;

/// Lists candidate install folders on this platform. Candidates may not exist.
pub trait InstallLocator {
    fn candidate_roots(&self) -> Vec<PathBuf>;
}

/// macOS: Battle.net's default location. Users can add others manually (persisted with the
/// state database, #22).
#[derive(Debug, Default, Clone, Copy)]
pub struct MacOsLocator;

impl InstallLocator for MacOsLocator {
    fn candidate_roots(&self) -> Vec<PathBuf> {
        vec![PathBuf::from("/Applications/World of Warcraft")]
    }
}

/// Platforms without a known default location yet.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoDefaultLocator;

impl InstallLocator for NoDefaultLocator {
    fn candidate_roots(&self) -> Vec<PathBuf> {
        Vec::new()
    }
}

/// The locator for the platform this build targets.
#[must_use]
pub fn default_locator() -> Box<dyn InstallLocator + Send + Sync> {
    if cfg!(target_os = "macos") {
        Box::new(MacOsLocator)
    } else {
        Box::new(NoDefaultLocator)
    }
}
