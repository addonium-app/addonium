//! Installed addons as the UI shows them: logical addons made of one or more folders.

use serde::Serialize;

/// How an addon's TOC `## Interface` relates to the game version.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub enum InterfaceStatus {
    /// The game's interface number is listed.
    Current,
    /// Other interface numbers are listed; the game treats the addon as out of date.
    OutOfDate,
    /// No usable interface information.
    Unknown,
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
}

/// Source project IDs declared in the TOC (strings, so large numbers survive JavaScript).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct SourceIdList {
    pub curseforge: Option<String>,
    pub wago: Option<String>,
    pub wowinterface: Option<String>,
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
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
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
    /// Main folder first, then the rest by name.
    pub folders: Vec<AddonFolder>,
    /// When grouping was ambiguous: the addons this one might belong to.
    pub ambiguous_with: Vec<String>,
}

/// Result of reading one game version's `Interface/AddOns`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct AddonScan {
    /// Logical addons, sorted by title.
    pub addons: Vec<InstalledAddon>,
    /// Folders the game wouldn't load (no TOC named after the folder, or an unreadable one).
    pub unloadable: Vec<String>,
}
