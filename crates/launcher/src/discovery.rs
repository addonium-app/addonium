//! Finds the game versions inside a World of Warcraft install folder. Read-only: nothing is
//! ever written here (hard rule 2).

use std::fs;
use std::path::{Path, PathBuf};

use addonium_core::{GameVersion, InstallState, WowInstall};
use thiserror::Error;

use crate::build_info::{BuildInfoError, BuildInfoRow, parse_build_info};
use crate::bundle::app_short_version;
use crate::flavor_info::parse_flavor_info;
use crate::products::{label_from_folder, product_for_folder, product_label, product_rank};

#[derive(Debug, Error)]
pub enum DiscoveryError {
    #[error("{0} doesn't look like a World of Warcraft install")]
    NotAnInstall(PathBuf),
    #[error("couldn't read {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("couldn't parse {path}: {source}")]
    BuildInfo {
        path: PathBuf,
        #[source]
        source: BuildInfoError,
    },
}

fn io_err(path: &Path) -> impl FnOnce(std::io::Error) -> DiscoveryError + '_ {
    move |source| DiscoveryError::Io {
        path: path.to_path_buf(),
        source,
    }
}

/// Game-version folders are named `_<something>_`, for example `_classic_era_`.
fn is_game_version_folder(name: &str) -> bool {
    name.len() > 2 && name.starts_with('_') && name.ends_with('_')
}

fn subdirs(dir: &Path) -> Result<Vec<String>, DiscoveryError> {
    let mut names = Vec::new();
    for entry in fs::read_dir(dir).map_err(io_err(dir))? {
        let entry = entry.map_err(io_err(dir))?;
        if entry.file_type().map_err(io_err(dir))?.is_dir() {
            names.push(entry.file_name().to_string_lossy().into_owned());
        }
    }
    Ok(names)
}

/// Discovers the game versions in `root`.
///
/// # Errors
///
/// `NotAnInstall` when `root` has neither `.build.info` nor any game-version folder; `Io` and
/// `BuildInfo` when files can't be read or `.build.info` is malformed.
pub fn discover(root: &Path) -> Result<WowInstall, DiscoveryError> {
    let build_info_path = root.join(".build.info");
    let rows: Vec<BuildInfoRow> = if build_info_path.is_file() {
        let text = fs::read_to_string(&build_info_path).map_err(io_err(&build_info_path))?;
        parse_build_info(&text).map_err(|source| DiscoveryError::BuildInfo {
            path: build_info_path.clone(),
            source,
        })?
    } else {
        Vec::new()
    };

    let mut folders: Vec<String> = subdirs(root)?
        .into_iter()
        .filter(|n| is_game_version_folder(n))
        .collect();
    if folders.is_empty() && rows.is_empty() {
        return Err(DiscoveryError::NotAnInstall(root.to_path_buf()));
    }
    folders.sort();

    let mut versions = folders
        .iter()
        .map(|folder| game_version(&root.join(folder), folder, &rows))
        .collect::<Result<Vec<_>, _>>()?;
    versions.sort_by(|a, b| {
        (a.state, product_rank(a.product.as_deref()), &a.folder).cmp(&(
            b.state,
            product_rank(b.product.as_deref()),
            &b.folder,
        ))
    });

    Ok(WowInstall {
        root: root.to_string_lossy().into_owned(),
        game_versions: versions,
        ignored_versions: Vec::new(),
    })
}

fn game_version(
    dir: &Path,
    folder: &str,
    rows: &[BuildInfoRow],
) -> Result<GameVersion, DiscoveryError> {
    let flavor_path = dir.join(".flavor.info");
    let flavor = if flavor_path.is_file() {
        parse_flavor_info(&fs::read_to_string(&flavor_path).map_err(io_err(&flavor_path))?)
    } else {
        None
    };
    let product_inferred = flavor.is_none();
    let product = flavor.or_else(|| product_for_folder(folder).map(str::to_owned));

    let children = subdirs(dir)?;
    let app_bundle = children
        .iter()
        .filter(|c| c.ends_with(".app"))
        .min()
        .map(|c| dir.join(c).to_string_lossy().into_owned());
    let has_app = app_bundle.is_some();
    let row = product.as_deref().and_then(|p| {
        rows.iter()
            .filter(|r| r.product == p)
            .max_by_key(|r| r.active)
    });
    let active = row.is_some_and(|r| r.active);

    let state = if active && has_app {
        InstallState::Installed
    } else if has_app || !product_inferred {
        InstallState::Inactive
    } else {
        InstallState::Leftover
    };

    let addons = dir.join("Interface").join("AddOns");
    let (addons_dir, addon_folders) = if addons.is_dir() {
        let count = subdirs(&addons)?
            .iter()
            .filter(|n| !n.starts_with('.'))
            .count();
        (
            Some(addons.to_string_lossy().into_owned()),
            u32::try_from(count).unwrap_or(u32::MAX),
        )
    } else {
        (None, 0)
    };

    let label = product
        .as_deref()
        .and_then(product_label)
        .map_or_else(|| label_from_folder(folder), str::to_owned);

    Ok(GameVersion {
        folder: folder.to_owned(),
        product,
        product_inferred,
        label,
        version: row
            .map(|r| r.version.clone())
            .filter(|v| !v.is_empty())
            .or_else(|| {
                app_bundle
                    .as_deref()
                    .and_then(|a| app_short_version(Path::new(a)))
            }),
        state,
        addons_dir,
        addon_folders,
        app_bundle,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    const BUILD_INFO: &str = "Branch!STRING:0|Active!DEC:1|Version!STRING:0|Product!STRING:0\n\
        eu|1|1.15.9.71313|wow_classic_era\n\
        eu|1|1.60.1.71427|wowf\n";

    /// Builds an install shaped like a real one: two active products, an inactive beta,
    /// a leftover retail folder without `.flavor.info`, and an unknown product.
    fn sample_install() -> tempfile::TempDir {
        let tmp = tempfile::tempdir().expect("tempdir");
        let root = tmp.path();
        fs::write(root.join(".build.info"), BUILD_INFO).expect("write");
        let version = |folder: &str, product: Option<&str>, app: Option<&str>, addons: &[&str]| {
            let dir = root.join(folder);
            fs::create_dir_all(dir.join("Interface/AddOns")).expect("mkdir");
            if let Some(p) = product {
                fs::write(
                    dir.join(".flavor.info"),
                    format!("Product Flavor!STRING:0\n{p}\n"),
                )
                .expect("write");
            }
            if let Some(a) = app {
                fs::create_dir_all(dir.join(a)).expect("mkdir");
            }
            for addon in addons {
                fs::create_dir_all(dir.join("Interface/AddOns").join(addon)).expect("mkdir");
            }
        };
        version(
            "_classic_era_",
            Some("wow_classic_era"),
            Some("World of Warcraft Classic.app"),
            &["Questie", "Details"],
        );
        version(
            "_forever_",
            Some("wowf"),
            Some("World of Warcraft.app"),
            &["Bartender4"],
        );
        version(
            "_classic_beta_",
            Some("wow_classic_beta"),
            Some("World of Warcraft Beta.app"),
            &[],
        );
        version(
            "_retail_",
            None,
            None,
            &["DBM-Core", "DBM-StatusBarTimers", ".hidden"],
        );
        version(
            "_camelot_",
            Some("wow_camelot"),
            Some("World of Warcraft Camelot.app"),
            &[],
        );
        fs::create_dir_all(root.join("Data")).expect("mkdir");
        tmp
    }

    #[test]
    fn classifies_game_versions() {
        let tmp = sample_install();
        let install = discover(tmp.path()).expect("discovers");
        let summary: Vec<_> = install
            .game_versions
            .iter()
            .map(|g| {
                (
                    g.folder.as_str(),
                    g.label.as_str(),
                    g.state,
                    g.version.as_deref(),
                    g.addon_folders,
                )
            })
            .collect();
        assert_eq!(
            summary,
            vec![
                (
                    "_classic_era_",
                    "Classic Era",
                    InstallState::Installed,
                    Some("1.15.9.71313"),
                    2
                ),
                (
                    "_forever_",
                    "Forever",
                    InstallState::Installed,
                    Some("1.60.1.71427"),
                    1
                ),
                (
                    "_classic_beta_",
                    "Classic Beta",
                    InstallState::Inactive,
                    None,
                    0
                ),
                ("_camelot_", "Camelot", InstallState::Inactive, None, 0),
                ("_retail_", "Retail", InstallState::Leftover, None, 2),
            ]
        );
    }

    #[test]
    fn records_where_the_product_came_from() {
        let tmp = sample_install();
        let install = discover(tmp.path()).expect("discovers");
        let retail = install
            .game_versions
            .iter()
            .find(|g| g.folder == "_retail_")
            .expect("retail");
        assert_eq!(retail.product.as_deref(), Some("wow"));
        assert!(retail.product_inferred);
        let camelot = install
            .game_versions
            .iter()
            .find(|g| g.folder == "_camelot_")
            .expect("camelot");
        assert_eq!(camelot.product.as_deref(), Some("wow_camelot"));
        assert!(!camelot.product_inferred);
    }

    #[test]
    fn rejects_folders_that_are_not_installs() {
        let tmp = tempfile::tempdir().expect("tempdir");
        fs::create_dir_all(tmp.path().join("Documents")).expect("mkdir");
        assert!(matches!(
            discover(tmp.path()),
            Err(DiscoveryError::NotAnInstall(_))
        ));
        assert!(matches!(
            discover(&tmp.path().join("missing")),
            Err(DiscoveryError::Io { .. })
        ));
    }

    #[test]
    fn reports_a_malformed_build_info() {
        let tmp = sample_install();
        fs::write(
            tmp.path().join(".build.info"),
            "Product!STRING:0|Version!STRING:0\nwow\n",
        )
        .expect("write");
        assert!(matches!(
            discover(tmp.path()),
            Err(DiscoveryError::BuildInfo { .. })
        ));
    }

    /// Runs against a real install when `ADDONIUM_WOW_ROOT` is set:
    /// `ADDONIUM_WOW_ROOT="/Applications/World of Warcraft" cargo test -p addonium-launcher -- --ignored --nocapture`
    #[test]
    #[ignore = "needs a real WoW install (set ADDONIUM_WOW_ROOT)"]
    fn discovers_a_real_install() {
        let Some(root) = std::env::var_os("ADDONIUM_WOW_ROOT") else {
            return;
        };
        let install = discover(Path::new(&root)).expect("discovers the real install");
        for g in &install.game_versions {
            println!(
                "{:<18} {:<14} {:<24} {:?} version={:?} addons={}",
                g.folder,
                g.label,
                format!(
                    "{:?}{}",
                    g.product,
                    if g.product_inferred {
                        " (inferred)"
                    } else {
                        ""
                    }
                ),
                g.state,
                g.version,
                g.addon_folders
            );
        }
        assert!(!install.game_versions.is_empty());
    }
}
