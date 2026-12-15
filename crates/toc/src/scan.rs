//! Reading one game version's `Interface/AddOns` into logical addons (read-only).

use std::path::Path;

use addonium_core::{AddonFolder, AddonScan, InstalledAddon, InterfaceStatus, SourceIdList};

use crate::group::{FolderInput, group_folders};
use crate::select::{
    ClientFamily, Compatibility, choose_toc, compatibility, interface_from_version, load_allowed,
};
use crate::toc::{Toc, parse_toc};

/// Sort key that ignores decorative leading punctuation (`<DBM Core> Main` sorts under D).
fn sort_key(title: &str) -> String {
    title
        .trim_start_matches(|c: char| !c.is_alphanumeric())
        .to_lowercase()
}

/// An addon is as current as its best folder: the game loads each folder separately, so a pack
/// whose main folder targets another game version can still have current modules.
fn best_status(statuses: impl Iterator<Item = InterfaceStatus>) -> InterfaceStatus {
    let rank = |s: &InterfaceStatus| match s {
        InterfaceStatus::Current => 0,
        InterfaceStatus::OutOfDate => 1,
        InterfaceStatus::Unknown => 2,
    };
    statuses
        .min_by_key(rank)
        .unwrap_or(InterfaceStatus::Unknown)
}

fn status(c: Compatibility) -> InterfaceStatus {
    match c {
        Compatibility::Current => InterfaceStatus::Current,
        Compatibility::OutOfDate => InterfaceStatus::OutOfDate,
        Compatibility::Unknown => InterfaceStatus::Unknown,
    }
}

/// Scans `addons_dir` for a game at `game_version` (for example `1.15.9.71313`), choosing the TOC
/// each folder loads for that version, and groups the folders into addons.
///
/// # Errors
///
/// Fails only if `addons_dir` itself can't be read; unreadable folders are listed as unloadable.
pub fn scan_addons(addons_dir: &Path, game_version: Option<&str>) -> std::io::Result<AddonScan> {
    let interface = game_version.and_then(interface_from_version);
    let family = interface.and_then(ClientFamily::for_interface);

    let mut names: Vec<String> = std::fs::read_dir(addons_dir)?
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| !n.starts_with('.'))
        .collect();
    names.sort_by_key(|n| n.to_ascii_lowercase());

    let mut loaded: Vec<(String, String, Toc)> = Vec::new();
    let mut unloadable = Vec::new();
    for name in names {
        let dir = addons_dir.join(&name);
        let files: Vec<String> = std::fs::read_dir(&dir)
            .map(|rd| {
                rd.filter_map(Result::ok)
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .collect()
            })
            .unwrap_or_default();
        let toc = choose_toc(&name, &files, family).and_then(|choice| {
            let bytes = std::fs::read(dir.join(&choice.file)).ok()?;
            Some((choice.file, parse_toc(&bytes).ok()?))
        });
        match toc {
            Some((file, toc)) => loaded.push((name, file, toc)),
            None => unloadable.push(name),
        }
    }

    let inputs: Vec<FolderInput<'_>> = loaded
        .iter()
        .map(|(name, _, toc)| FolderInput { name, toc })
        .collect();
    let by_name = |n: &str| loaded.iter().find(|(name, _, _)| name == n);

    let mut addons: Vec<InstalledAddon> = group_folders(&inputs)
        .into_iter()
        .filter_map(|group| {
            let (_, _, root_toc) = by_name(&group.root)?;
            let mut ids = SourceIdList::default();
            let folders: Vec<AddonFolder> = group
                .members
                .iter()
                .filter_map(|(member, reason)| {
                    let (name, file, toc) = by_name(member)?;
                    let s = toc.source_ids();
                    ids.curseforge = ids
                        .curseforge
                        .take()
                        .or_else(|| s.curseforge.map(|v| v.to_string()));
                    ids.wago = ids.wago.take().or(s.wago);
                    ids.wowinterface = ids
                        .wowinterface
                        .take()
                        .or_else(|| s.wowinterface.map(|v| v.to_string()));
                    Some(AddonFolder {
                        name: name.clone(),
                        title: toc.title(None).unwrap_or_else(|| name.clone()),
                        toc_file: file.clone(),
                        reason: *reason,
                        interface_status: status(compatibility(toc, interface)),
                    })
                })
                .collect();
            Some(InstalledAddon {
                id: group.root.clone(),
                title: root_toc.title(None).unwrap_or_else(|| group.root.clone()),
                version: root_toc.version().map(str::to_owned),
                author: root_toc.author(),
                notes: root_toc.notes(None),
                source_ids: ids,
                interface_status: best_status(folders.iter().map(|f| f.interface_status)),
                load_allowed: load_allowed(root_toc, family),
                folders,
                ambiguous_with: group.ambiguous_with,
            })
        })
        .collect();
    addons.sort_by_key(|a| sort_key(&a.title));
    Ok(AddonScan { addons, unloadable })
}

#[cfg(test)]
mod tests {
    use super::*;
    use addonium_core::GroupReason::{self, *};

    fn fixture() -> AddonScan {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/addons/grouping");
        scan_addons(&dir, Some("1.60.1")).expect("scans")
    }

    fn members(scan: &AddonScan, id: &str) -> Vec<(String, GroupReason)> {
        scan.addons
            .iter()
            .find(|a| a.id == id)
            .unwrap_or_else(|| panic!("no addon {id}"))
            .folders
            .iter()
            .map(|f| (f.name.clone(), f.reason))
            .collect()
    }

    fn owned(list: &[(&str, GroupReason)]) -> Vec<(String, GroupReason)> {
        list.iter().map(|(n, r)| ((*n).to_owned(), *r)).collect()
    }

    #[test]
    fn groups_a_suite_split_over_three_projects() {
        let scan = fixture();
        assert_eq!(
            members(&scan, "BossMods-Core"),
            owned(&[
                ("BossMods-Core", Root),
                ("BossMods-Arena-One", PrefixDependency),
                ("BossMods-Arena-Two", Hint),
                ("BossMods-Brawl", PrefixDependency),
                ("BossMods-GUI", Hint),
                ("BossMods-Raids-New", SharedSourceId),
                ("BossMods-Timers", Hint),
            ])
        );
        assert_eq!(
            members(&scan, "BossMods-Party-Alpha"),
            owned(&[
                ("BossMods-Party-Alpha", Root),
                ("BossMods-Party-Beta", SharedSourceId),
                ("BossMods-Party-Delta", SiblingPrefix),
                ("BossMods-Party-Gamma", SiblingPrefix),
            ])
        );
        assert_eq!(
            members(&scan, "BossMods-Challenges"),
            owned(&[("BossMods-Challenges", Root)])
        );
        let core = scan
            .addons
            .iter()
            .find(|a| a.id == "BossMods-Core")
            .expect("core");
        assert_eq!(core.title, "Boss Mods Core", "escape codes stripped");
        assert_eq!(core.source_ids.curseforge.as_deref(), Some("1001"));
        assert_eq!(core.version.as_deref(), Some("12.1.0"));
    }

    #[test]
    fn groups_by_hint_dependency_and_name() {
        let scan = fixture();
        assert_eq!(
            members(&scan, "Voices"),
            owned(&[
                ("Voices", Root),
                ("Voices_Quests", Hint),
                ("VoicesAudioA", Hint)
            ])
        );
        assert_eq!(
            members(&scan, "GearKit"),
            owned(&[
                ("GearKit", Root),
                ("GearKit_MAGE", PrefixDependency),
                ("GearKit_ROGUE", PrefixDependency)
            ])
        );
        assert_eq!(
            members(&scan, "XpTool"),
            owned(&[
                ("XpTool", Root),
                ("XpTool_deDE", NameExtension),
                ("XpTool_Nav", PrefixDependency)
            ])
        );
    }

    #[test]
    fn keeps_unrelated_addons_apart_and_flags_ambiguity() {
        let scan = fixture();
        for alone in [
            "LibShared",
            "Minimap",
            "Minimap-Plus",
            "MinimapExtras",
            "Kit-Alpha",
            "Kit-Beta",
        ] {
            assert_eq!(members(&scan, alone).len(), 1, "{alone} stays alone");
        }
        let bridge = scan
            .addons
            .iter()
            .find(|a| a.id == "Kit-Bridge")
            .expect("bridge");
        assert_eq!(bridge.ambiguous_with, vec!["Kit-Alpha", "Kit-Beta"]);
        assert_eq!(scan.unloadable, vec!["Broken"]);
    }

    #[test]
    fn interface_status_follows_the_game_version() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/addons/grouping");
        let current = scan_addons(&dir, Some("1.60.1")).expect("scans");
        assert!(
            current
                .addons
                .iter()
                .all(|a| a.interface_status == InterfaceStatus::Current)
        );
        let other = scan_addons(&dir, Some("1.15.9")).expect("scans");
        assert!(
            other
                .addons
                .iter()
                .all(|a| a.interface_status == InterfaceStatus::OutOfDate)
        );
        let unknown = scan_addons(&dir, None).expect("scans");
        assert!(
            unknown
                .addons
                .iter()
                .all(|a| a.interface_status == InterfaceStatus::Unknown)
        );
    }

    #[test]
    fn a_pack_is_current_if_any_folder_is() {
        let tmp = tempfile::tempdir().expect("tempdir");
        for (name, iface, cf) in [("Pack-Old", "20506", "9"), ("Pack-New", "16001", "9")] {
            std::fs::create_dir_all(tmp.path().join(name)).expect("mkdir");
            std::fs::write(
                tmp.path().join(name).join(format!("{name}.toc")),
                format!("## Interface: {iface}\n## X-Curse-Project-ID: {cf}\n"),
            )
            .expect("write");
        }
        let scan = scan_addons(tmp.path(), Some("1.60.1")).expect("scans");
        assert_eq!(scan.addons.len(), 1);
        assert_eq!(scan.addons[0].interface_status, InterfaceStatus::Current);
    }

    #[test]
    fn sorting_ignores_decorative_prefixes() {
        assert!(sort_key("<DBM Core> Main") < sort_key("Details"));
        assert!(sort_key("AllTheThings") < sort_key("<DBM Core> Main"));
        assert_eq!(sort_key("|| ***"), "");
    }

    #[test]
    fn total_folder_count_is_preserved() {
        let scan = fixture();
        let grouped: usize = scan.addons.iter().map(|a| a.folders.len()).sum();
        assert_eq!(grouped + scan.unloadable.len(), 29);
    }
}
