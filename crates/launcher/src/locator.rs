//! Where to look for World of Warcraft installs. Platform-specific (ADR-0006): each platform
//! provides an [`InstallLocator`]; Windows and Linux add their own implementations later.

use std::path::PathBuf;

/// Lists candidate install folders on this platform. Candidates may not exist.
pub trait InstallLocator {
    fn candidate_roots(&self) -> Vec<PathBuf>;
}

/// macOS: Battle.net's default location. Users can add others (stored in the settings,
/// see [`install_root_for`]).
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

/// The install root (the folder holding `.build.info`) for a folder the user picked: the root
/// itself, or a game version folder (`_retail_`) or app bundle inside it. `None` if it isn't
/// part of a World of Warcraft install.
#[must_use]
pub fn install_root_for(picked: &std::path::Path) -> Option<PathBuf> {
    picked
        .ancestors()
        .take(4)
        .find(|dir| dir.join(".build.info").is_file())
        .map(std::path::Path::to_path_buf)
}

#[cfg(test)]
mod root_tests {
    use super::*;

    #[test]
    fn finds_the_root_from_the_root_a_version_folder_or_an_app() {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path().join("World of Warcraft");
        let app = root
            .join("_retail_")
            .join("World of Warcraft.app")
            .join("Contents");
        std::fs::create_dir_all(&app).expect("mkdir");
        std::fs::write(root.join(".build.info"), "x").expect("write");
        for picked in [
            root.clone(),
            root.join("_retail_"),
            app.parent().expect("app").to_path_buf(),
        ] {
            assert_eq!(
                install_root_for(&picked),
                Some(root.clone()),
                "{}",
                picked.display()
            );
        }
        assert_eq!(
            install_root_for(dir.path()),
            None,
            "a folder above the install"
        );
        assert_eq!(install_root_for(&dir.path().join("elsewhere")), None);
    }
}
