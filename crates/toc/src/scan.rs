//! Reading one game version's `Interface/AddOns` into logical addons (read-only).

use std::path::Path;

use addonium_core::{
    AddonFolder, AddonScan, AddonStatus, InstalledAddon, InterfaceStatus, Source, SourceIdList,
    SourceLink,
};

use crate::group::{FolderInput, group_folders};
use crate::select::{
    ClientFamily, Compatibility, choose_toc, compatibility, interface_from_version, load_allowed,
};
use crate::toc::{Toc, parse_toc};

/// Links to the addon's pages, built from TOC project IDs. URL formats verified 2026-12-15 (an
/// unknown ID gives 404). CurseForge page URLs need the project slug, which only its API returns,
/// so that link comes with matching (M2).
fn source_links(ids: &SourceIdList) -> Vec<SourceLink> {
    let mut links = Vec::new();
    if let Some(id) = ids
        .wago
        .as_deref()
        .filter(|id| id.chars().all(char::is_alphanumeric))
    {
        links.push(SourceLink {
            source: Source::Wago,
            url: format!("https://addons.wago.io/addons/{id}"),
        });
    }
    if let Some(id) = ids
        .wowinterface
        .as_deref()
        .filter(|id| id.chars().all(|c| c.is_ascii_digit()))
    {
        links.push(SourceLink {
            source: Source::Wowinterface,
            url: format!("https://www.wowinterface.com/downloads/info{id}"),
        });
    }
    links
}

/// Whether `url` is exactly a source page link that [`source_links`] can produce. Used to refuse
/// anything else before opening a URL in the browser.
#[must_use]
pub fn is_source_url(url: &str) -> bool {
    if let Some(id) = url.strip_prefix("https://addons.wago.io/addons/") {
        return !id.is_empty() && id.chars().all(char::is_alphanumeric);
    }
    if let Some(id) = url.strip_prefix("https://www.wowinterface.com/downloads/info") {
        return !id.is_empty() && id.chars().all(|c| c.is_ascii_digit());
    }
    false
}

/// When a folder was created on disk (its last install or replacement), falling back to its
/// modification time. Milliseconds since the Unix epoch.
fn folder_time_ms(dir: &Path) -> Option<f64> {
    let meta = std::fs::metadata(dir).ok()?;
    let time = meta.created().or_else(|_| meta.modified()).ok()?;
    let since = time.duration_since(std::time::UNIX_EPOCH).ok()?;
    #[allow(clippy::cast_precision_loss)] // ms since 1970 fit an f64 exactly for ~285,000 years
    Some(since.as_millis() as f64)
}

fn row_status(load_allowed: Option<bool>, interface: InterfaceStatus) -> AddonStatus {
    if load_allowed == Some(false) || interface == InterfaceStatus::OtherVersions {
        AddonStatus::NotForThisVersion
    } else if interface == InterfaceStatus::OutOfDate {
        AddonStatus::OutOfDate
    } else {
        AddonStatus::NotManaged
    }
}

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
        InterfaceStatus::OtherVersions => 3,
    };
    statuses
        .min_by_key(rank)
        .unwrap_or(InterfaceStatus::Unknown)
}

fn status(c: Compatibility) -> InterfaceStatus {
    match c {
        Compatibility::Current => InterfaceStatus::Current,
        Compatibility::OutOfDate => InterfaceStatus::OutOfDate,
        Compatibility::OtherVersions => InterfaceStatus::OtherVersions,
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
            Some((choice.file, parse_toc(&bytes).ok()?.for_family(family)))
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
                    ids.tukui = ids.tukui.take().or_else(|| s.tukui.map(|v| v.to_string()));
                    Some(AddonFolder {
                        name: name.clone(),
                        title: toc.title(None).unwrap_or_else(|| name.clone()),
                        toc_file: file.clone(),
                        reason: *reason,
                        interface_status: status(compatibility(toc, interface)),
                    })
                })
                .collect();
            let interface_status = best_status(folders.iter().map(|f| f.interface_status));
            let load_allowed = load_allowed(root_toc, family);
            let updated_locally_ms = folders
                .iter()
                .filter_map(|f| folder_time_ms(&addons_dir.join(&f.name)))
                .reduce(f64::max);
            let links = source_links(&ids);
            let mut addon = InstalledAddon {
                id: group.root.clone(),
                title: root_toc.title(None).unwrap_or_else(|| group.root.clone()),
                version: root_toc.version().map(str::to_owned),
                author: root_toc.author(),
                notes: root_toc.notes(None),
                source_ids: ids,
                interface_status,
                load_allowed,
                status: row_status(load_allowed, interface_status),
                updated_locally_ms,
                updated_at_source_ms: None,
                managed_from: None,
                links,
                folders,
                ambiguous_with: group.ambiguous_with,
                ignored: false,
                pinned: false,
                required_dependencies: Vec::new(),
                missing_dependencies: Vec::new(),
            };
            for (member, _) in &group.members {
                if let Some((_, _, toc)) = by_name(member) {
                    addon.add_required_dependencies(toc.dependencies().iter().map(String::as_str));
                }
            }
            Some(addon)
        })
        .collect();
    addons.sort_by_key(|a| sort_key(&a.title));
    let mut scan = AddonScan { addons, unloadable };
    scan.refresh_missing_dependencies();
    Ok(scan)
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

    /// Shaped like Questie (#159): the scan alone keeps them apart, because the root declares
    /// project IDs and the others are only optional dependencies. Matching merges them.
    #[test]
    fn a_download_named_only_as_optional_deps_stays_apart() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/addons/one-download");
        let scan = scan_addons(&dir, Some("1.60.1")).expect("scans");
        assert_eq!(scan.addons.len(), 3);
        for id in ["QuestLog", "QuestLogDB", "QuestLogTrace"] {
            assert_eq!(members(&scan, id), owned(&[(id, Root)]), "{id}");
        }
        let root = scan
            .addons
            .iter()
            .find(|a| a.id == "QuestLog")
            .expect("root");
        assert_eq!(root.source_ids.curseforge.as_deref(), Some("7007"));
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
        // A newer Forever patch: same game version family, older interface → out of date.
        let newer = scan_addons(&dir, Some("1.60.2")).expect("scans");
        assert!(
            newer
                .addons
                .iter()
                .all(|a| a.interface_status == InterfaceStatus::OutOfDate)
        );
        // Classic Era: the fixtures list only Forever → not for this game version.
        let other = scan_addons(&dir, Some("1.15.9")).expect("scans");
        assert!(other.addons.iter().all(|a| {
            a.interface_status == InterfaceStatus::OtherVersions
                && a.status == AddonStatus::NotForThisVersion
        }));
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

    /// Writes `Name/Name.toc` with the given metadata lines (current for 1.60.1).
    fn write_addon(root: &Path, name: &str, meta: &str) {
        std::fs::create_dir_all(root.join(name)).expect("mkdir");
        std::fs::write(
            root.join(name).join(format!("{name}.toc")),
            format!("## Interface: 16001\n{meta}"),
        )
        .expect("write");
    }

    /// #245: per-line load conditions resolve for the scanned game version.
    #[test]
    fn titles_and_dependencies_follow_per_line_conditions() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let root = tmp.path();
        write_addon(
            root,
            "Shell",
            "## Title: Shell Mists [AllowLoadGameType mists]\n\
             ## Title: Shell Forever [AllowLoadGameType camelot][ExcludeLoadGameType standard]\n\
             ## Dependencies: RetailOnlyLib [AllowLoadGameType standard]\n",
        );
        let scan = scan_addons(root, Some("1.60.1")).expect("scans");
        let shell = &scan.addons[0];
        assert_eq!(shell.title, "Shell Forever");
        assert!(shell.required_dependencies.is_empty());
        assert!(shell.missing_dependencies.is_empty());
    }

    #[test]
    fn lists_required_dependencies_and_the_missing_ones() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let root = tmp.path();
        write_addon(
            root,
            "Tracker",
            "## Dependencies: LibAlpha, libbeta, Blizzard_Calendar, MissingLib, Suite_Core\n\
             ## OptionalDeps: OptLib\n",
        );
        // Its own module requires the main folder (its own, so not listed) and more.
        write_addon(
            root,
            "Tracker_Options",
            "## Dependencies: Tracker\n## RequiredDeps: MISSINGLIB, OtherMissing\n",
        );
        write_addon(root, "LibAlpha", "");
        // A folder the game won't load (no TOC) still counts as installed.
        std::fs::create_dir_all(root.join("LibBeta")).expect("mkdir");
        // A folder that's part of another addon counts too.
        write_addon(root, "Suite", "");
        write_addon(root, "Suite_Core", "## X-Part-Of: Suite\n");

        let scan = scan_addons(root, Some("1.60.1")).expect("scans");
        assert_eq!(scan.unloadable, vec!["LibBeta"]);
        assert_eq!(
            members(&scan, "Tracker"),
            owned(&[("Tracker", Root), ("Tracker_Options", PrefixDependency)])
        );
        assert_eq!(
            members(&scan, "Suite"),
            owned(&[("Suite", Root), ("Suite_Core", Hint)])
        );
        let tracker = scan
            .addons
            .iter()
            .find(|a| a.id == "Tracker")
            .expect("tracker");
        assert_eq!(
            tracker.required_dependencies,
            vec![
                "LibAlpha",
                "libbeta",
                "Blizzard_Calendar",
                "MissingLib",
                "Suite_Core",
                "OtherMissing"
            ],
            "union over folders, first spelling kept, own folder and optional deps left out"
        );
        assert_eq!(
            tracker.missing_dependencies,
            vec!["MissingLib", "OtherMissing"],
            "case-insensitive; Blizzard's own addons never missing"
        );
        for other in ["LibAlpha", "Suite"] {
            let addon = scan.addons.iter().find(|a| a.id == other).expect("addon");
            assert!(addon.required_dependencies.is_empty(), "{other}");
            assert!(addon.missing_dependencies.is_empty(), "{other}");
        }
    }

    #[test]
    fn links_and_status() {
        let ids = SourceIdList {
            curseforge: Some("3358".to_owned()),
            wago: Some("qv633o6b".to_owned()),
            wowinterface: Some("25792".to_owned()),
            tukui: Some("-2".to_owned()),
        };
        assert_eq!(
            source_links(&ids),
            vec![
                SourceLink {
                    source: Source::Wago,
                    url: "https://addons.wago.io/addons/qv633o6b".to_owned()
                },
                SourceLink {
                    source: Source::Wowinterface,
                    url: "https://www.wowinterface.com/downloads/info25792".to_owned()
                },
            ]
        );
        let odd = SourceIdList {
            curseforge: None,
            wago: Some("../x".to_owned()),
            wowinterface: Some("12a".to_owned()),
            tukui: None,
        };
        assert!(
            source_links(&odd).is_empty(),
            "IDs that could alter the URL are dropped"
        );
        assert_eq!(
            row_status(Some(false), InterfaceStatus::Current),
            AddonStatus::NotForThisVersion
        );
        assert_eq!(
            row_status(None, InterfaceStatus::OutOfDate),
            AddonStatus::OutOfDate
        );
        assert_eq!(
            row_status(Some(true), InterfaceStatus::Current),
            AddonStatus::NotManaged
        );
    }

    #[test]
    fn only_generated_source_urls_are_allowed() {
        assert!(is_source_url("https://addons.wago.io/addons/qv633o6b"));
        assert!(is_source_url(
            "https://www.wowinterface.com/downloads/info25792"
        ));
        for bad in [
            "https://addons.wago.io/addons/",
            "https://addons.wago.io/addons/x/../../evil",
            "https://addons.wago.io/addons/x?y=1",
            "http://addons.wago.io/addons/abc",
            "https://www.wowinterface.com/downloads/info12a",
            "https://evil.example/https://addons.wago.io/addons/abc",
            "file:///etc/passwd",
            "",
        ] {
            assert!(!is_source_url(bad), "{bad}");
        }
    }

    #[test]
    fn reports_when_folders_were_installed() {
        let scan = fixture();
        let core = scan
            .addons
            .iter()
            .find(|a| a.id == "BossMods-Core")
            .expect("core");
        assert!(
            core.updated_locally_ms
                .is_some_and(|ms| ms > 1_600_000_000_000.0)
        );
        assert_eq!(core.updated_at_source_ms, None);
        assert_eq!(core.managed_from, None);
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
