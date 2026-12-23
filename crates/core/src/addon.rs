//! Installed addons as the UI shows them: logical addons made of one or more folders.

use serde::{Deserialize, Serialize};

/// How an addon's TOC `## Interface` relates to the game version.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub enum InterfaceStatus {
    /// The game's interface number is listed.
    Current,
    /// This game version's family is listed, but not its current interface (an older or newer
    /// patch); the game treats the addon as out of date.
    OutOfDate,
    /// Only other game versions' interfaces are listed: not meant for this game version.
    OtherVersions,
    /// No usable interface information.
    Unknown,
}

/// The status icon shown first on each addon row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub enum AddonStatus {
    /// Managed by Addonium and at the latest release (from M3).
    UpToDate,
    /// Managed by Addonium and a newer release exists (from M3).
    UpdateAvailable,
    /// None of its folders list this game version's interface number.
    OutOfDate,
    /// Not meant for this game version: `## AllowLoadGameType` excludes it, or its folders list
    /// only other game versions' interfaces.
    NotForThisVersion,
    /// Found on disk but not (yet) managed by Addonium.
    NotManaged,
}

/// A source site that hosts the addon, from the IDs in its TOC.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub enum Source {
    Curseforge,
    Wago,
    Wowinterface,
    Github,
    Tukui,
    Gitlab,
}

/// A link to the addon's page on a source site.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct SourceLink {
    pub source: Source,
    pub url: String,
}

/// Why a folder was grouped into an addon (most to least certain).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub enum GroupReason {
    /// The addon's main folder.
    Root,
    /// `## X-Part-Of` or `## Group` names the addon.
    Hint,
    /// Declares the same source project ID.
    SharedSourceId,
    /// Shares a name prefix with the addon's other folders (for example `Mods-Party-*`).
    SiblingPrefix,
    /// Requires the addon and shares its name stem.
    PrefixDependency,
    /// Named after the addon's main folder (for example `Tool_deDE` next to `Tool`).
    NameExtension,
    /// Ships in the same download as the main folder: a release that matched exactly lists both
    /// (Questie, `QuestieDB` and `QuestieTrace`, #159), or Addonium installed them together.
    SameRelease,
}

/// Source project IDs declared in the TOC (strings, so large numbers survive JavaScript).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct SourceIdList {
    pub curseforge: Option<String>,
    pub wago: Option<String>,
    pub wowinterface: Option<String>,
    /// `X-Tukui-ProjectID` (ElvUI declares `-2`).
    pub tukui: Option<String>,
}

/// One folder in `Interface/AddOns`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct AddonFolder {
    pub name: String,
    /// Display title from its TOC (escape codes stripped), else the folder name.
    pub title: String,
    /// The TOC file the game loads for this game version.
    pub toc_file: String,
    pub reason: GroupReason,
    pub interface_status: InterfaceStatus,
}

/// A logical addon: its main folder plus any folders grouped with it.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct InstalledAddon {
    /// The main folder's name; unique within a game version.
    pub id: String,
    pub title: String,
    pub version: Option<String>,
    pub author: Option<String>,
    pub notes: Option<String>,
    /// IDs declared by any folder of the addon (they never conflict within a group).
    pub source_ids: SourceIdList,
    /// Best status among the addon's folders: the game loads each folder separately.
    pub interface_status: InterfaceStatus,
    /// `## AllowLoadGameType` verdict for this game version, when it can be judged.
    pub load_allowed: Option<bool>,
    /// What the row's status icon shows.
    pub status: AddonStatus,
    /// When the addon was last installed or replaced on disk: the newest creation time of its
    /// folders, in milliseconds since the Unix epoch.
    pub updated_locally_ms: Option<f64>,
    /// When the source last released it (milliseconds since the epoch); known after matching (M2).
    pub updated_at_source_ms: Option<f64>,
    /// Where Addonium downloaded it from, for addons it manages (M3).
    pub managed_from: Option<Source>,
    /// Pages on source sites, from the TOC's project IDs.
    pub links: Vec<SourceLink>,
    /// Main folder first, then the rest by name.
    pub folders: Vec<AddonFolder>,
    /// When grouping was ambiguous: the addons this one might belong to.
    pub ambiguous_with: Vec<String>,
    /// Addonium leaves it alone: no matching, update checks or updates. The user's choice, or by
    /// default when it's not for this game version (see [`AddonScan::apply_ignore_choices`]).
    pub ignored: bool,
    /// The user pinned it at its installed version: Addonium offers no updates for it (#25).
    pub pinned: bool,
    /// Required dependencies (`## Dependencies`, `## RequiredDeps`) of any of its folders, minus
    /// its own folders: each once (case-insensitive), spelled as the first TOC wrote it.
    pub required_dependencies: Vec<String>,
    /// The required dependencies with no folder of that name in this game version's AddOns
    /// (see [`AddonScan::refresh_missing_dependencies`]). The game usually won't load the addon.
    pub missing_dependencies: Vec<String>,
}

impl InstalledAddon {
    /// Adds required dependencies, skipping the addon's own folders and ones already listed
    /// (both case-insensitive).
    pub fn add_required_dependencies<'a>(&mut self, deps: impl IntoIterator<Item = &'a str>) {
        for dep in deps {
            let own = self
                .folders
                .iter()
                .any(|f| f.name.eq_ignore_ascii_case(dep));
            let listed = self
                .required_dependencies
                .iter()
                .any(|d| d.eq_ignore_ascii_case(dep));
            if !own && !listed {
                self.required_dependencies.push(dep.to_owned());
            }
        }
    }
}

/// The dependencies in `required` that aren't installed: no folder in `present` (lower-cased
/// folder names) has that name. Blizzard's own `Blizzard_*` addons ship inside the game, not in
/// AddOns, so they never count as missing.
fn missing_dependencies(
    required: &[String],
    present: &std::collections::HashSet<String>,
) -> Vec<String> {
    required
        .iter()
        .filter(|d| {
            let lower = d.to_ascii_lowercase();
            !lower.starts_with("blizzard_") && !present.contains(&lower)
        })
        .cloned()
        .collect()
}

/// Result of reading one game version's `Interface/AddOns`.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct AddonScan {
    /// Logical addons, sorted by title.
    pub addons: Vec<InstalledAddon>,
    /// Folders the game wouldn't load (no TOC named after the folder, or an unreadable one).
    pub unloadable: Vec<String>,
}

impl AddonScan {
    /// Moves the addon `member`'s folders into the addon `root` (both by main folder), because
    /// they ship in one download. `root` keeps its title, version and status; source IDs it
    /// lacks are taken from `member`. Returns whether both were there.
    pub fn merge_into(&mut self, member: &str, root: &str) -> bool {
        if member == root {
            return false;
        }
        let Some(m) = self.addons.iter().position(|a| a.id == member) else {
            return false;
        };
        if !self.addons.iter().any(|a| a.id == root) {
            return false;
        }
        let member = self.addons.remove(m);
        let Some(target) = self.addons.iter_mut().find(|a| a.id == root) else {
            return false;
        };
        target
            .folders
            .extend(member.folders.into_iter().map(|f| AddonFolder {
                reason: GroupReason::SameRelease,
                ..f
            }));
        let ids = &mut target.source_ids;
        let from = member.source_ids;
        ids.curseforge = ids.curseforge.take().or(from.curseforge);
        ids.wago = ids.wago.take().or(from.wago);
        ids.wowinterface = ids.wowinterface.take().or(from.wowinterface);
        ids.tukui = ids.tukui.take().or(from.tukui);
        target.updated_locally_ms = match (target.updated_locally_ms, member.updated_locally_ms) {
            (Some(a), Some(b)) => Some(a.max(b)),
            (a, b) => a.or(b),
        };
        target.ambiguous_with.retain(|a| *a != member.id);
        // The member's folders are the target's own now, so drop them from its dependencies.
        let mut deps = std::mem::take(&mut target.required_dependencies);
        deps.extend(member.required_dependencies);
        target.add_required_dependencies(deps.iter().map(String::as_str));
        for other in &mut self.addons {
            other.ambiguous_with.retain(|a| *a != member.id);
        }
        self.refresh_missing_dependencies();
        true
    }

    /// Recomputes each addon's `missing_dependencies` from its `required_dependencies`: a
    /// dependency is present if any folder in AddOns has its name (case-insensitive), whether it
    /// belongs to another addon, an ignored one, or is a folder the game wouldn't load.
    pub fn refresh_missing_dependencies(&mut self) {
        let present: std::collections::HashSet<String> = self
            .addons
            .iter()
            .flat_map(|a| a.folders.iter().map(|f| f.name.to_ascii_lowercase()))
            .chain(self.unloadable.iter().map(|n| n.to_ascii_lowercase()))
            .collect();
        for addon in &mut self.addons {
            addon.missing_dependencies =
                missing_dependencies(&addon.required_dependencies, &present);
        }
    }

    /// Sets each addon's `pinned` flag from the pinned main folders.
    pub fn apply_pins(&mut self, pinned: &std::collections::HashSet<String>) {
        for addon in &mut self.addons {
            addon.pinned = pinned.contains(&addon.id);
        }
    }

    /// Sets each addon's `ignored` flag: the user's choice for it (by main folder), else ignored
    /// when it's not for this game version.
    pub fn apply_ignore_choices(&mut self, choices: &std::collections::HashMap<String, bool>) {
        for addon in &mut self.addons {
            addon.ignored = choices
                .get(&addon.id)
                .copied()
                .unwrap_or(addon.status == AddonStatus::NotForThisVersion);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn addon(id: &str, status: AddonStatus) -> InstalledAddon {
        InstalledAddon {
            id: id.to_owned(),
            title: id.to_owned(),
            version: None,
            author: None,
            notes: None,
            source_ids: SourceIdList::default(),
            interface_status: InterfaceStatus::Current,
            load_allowed: None,
            status,
            updated_locally_ms: None,
            updated_at_source_ms: None,
            managed_from: None,
            links: vec![],
            folders: vec![],
            ambiguous_with: vec![],
            ignored: false,
            pinned: false,
            required_dependencies: vec![],
            missing_dependencies: vec![],
        }
    }

    fn folder(name: &str) -> AddonFolder {
        AddonFolder {
            name: name.to_owned(),
            title: name.to_owned(),
            toc_file: format!("{name}.toc"),
            reason: GroupReason::Root,
            interface_status: InterfaceStatus::Current,
        }
    }

    #[test]
    fn merging_moves_the_folders_under_the_root() {
        let mut questie = addon("Questie", AddonStatus::NotManaged);
        questie.folders = vec![folder("Questie")];
        questie.source_ids.curseforge = Some("334372".to_owned());
        questie.updated_locally_ms = Some(1.0);
        let mut db = addon("QuestieDB", AddonStatus::NotManaged);
        db.folders = vec![folder("QuestieDB")];
        db.source_ids.wago = Some("qv634BKb".to_owned());
        db.updated_locally_ms = Some(5.0);
        let mut other = addon("Other", AddonStatus::NotManaged);
        other.ambiguous_with = vec!["QuestieDB".to_owned()];
        let mut scan = AddonScan {
            addons: vec![questie, db, other],
            unloadable: vec![],
        };
        assert!(!scan.merge_into("QuestieDB", "Gone"), "no root, no change");
        assert!(!scan.merge_into("Questie", "Questie"));
        assert!(scan.merge_into("QuestieDB", "Questie"));
        assert_eq!(scan.addons.len(), 2);
        let q = &scan.addons[0];
        assert_eq!(
            q.folders
                .iter()
                .map(|f| (f.name.as_str(), f.reason))
                .collect::<Vec<_>>(),
            vec![
                ("Questie", GroupReason::Root),
                ("QuestieDB", GroupReason::SameRelease)
            ]
        );
        assert_eq!(q.source_ids.curseforge.as_deref(), Some("334372"));
        assert_eq!(q.source_ids.wago.as_deref(), Some("qv634BKb"));
        assert_eq!(q.updated_locally_ms, Some(5.0));
        assert!(scan.addons[1].ambiguous_with.is_empty());
        assert!(!scan.merge_into("QuestieDB", "Questie"), "already merged");
    }

    #[test]
    fn missing_dependencies_are_recomputed_when_addons_merge() {
        let mut main = addon("Main", AddonStatus::NotManaged);
        main.folders = vec![folder("Main")];
        main.add_required_dependencies(["Main_Data", "LibGone", "blizzard_Collections", "main"]);
        assert_eq!(
            main.required_dependencies,
            vec!["Main_Data", "LibGone", "blizzard_Collections"],
            "its own folder is left out"
        );
        let mut data = addon("Main_Data", AddonStatus::NotManaged);
        data.folders = vec![folder("Main_Data")];
        data.add_required_dependencies(["Main", "LIBGONE", "LibHere", "LibOdd"]);
        let mut here = addon("LibHere", AddonStatus::NotManaged);
        here.folders = vec![folder("libhere")];
        here.ignored = true;
        let mut scan = AddonScan {
            addons: vec![main, data, here],
            unloadable: vec!["LIBODD".to_owned()],
        };
        scan.refresh_missing_dependencies();
        assert_eq!(scan.addons[0].missing_dependencies, vec!["LibGone"]);
        assert_eq!(scan.addons[1].missing_dependencies, vec!["LIBGONE"]);

        assert!(scan.merge_into("Main_Data", "Main"));
        let merged = &scan.addons[0];
        assert_eq!(
            merged.required_dependencies,
            vec!["LibGone", "blizzard_Collections", "LibHere", "LibOdd"],
            "the merged folders aren't dependencies any more"
        );
        assert_eq!(merged.missing_dependencies, vec!["LibGone"]);
    }

    #[test]
    fn not_for_this_version_is_ignored_unless_the_user_chose_otherwise() {
        let mut scan = AddonScan {
            addons: vec![
                addon("Challenges", AddonStatus::NotForThisVersion),
                addon("Questie", AddonStatus::NotManaged),
                addon("Kept", AddonStatus::NotForThisVersion),
                addon("Elsewhere", AddonStatus::NotManaged),
            ],
            unloadable: vec![],
        };
        let choices = std::collections::HashMap::from([
            ("Kept".to_owned(), false),
            ("Elsewhere".to_owned(), true),
        ]);
        scan.apply_ignore_choices(&choices);
        let ignored: Vec<(&str, bool)> = scan
            .addons
            .iter()
            .map(|a| (a.id.as_str(), a.ignored))
            .collect();
        assert_eq!(
            ignored,
            vec![
                ("Challenges", true),
                ("Questie", false),
                ("Kept", false),
                ("Elsewhere", true)
            ]
        );
    }
}
