//! Which TOC file a game client loads, and whether the addon is meant for it.
//!
//! WoW looks for `<Folder>_<Suffix>.toc` (or `<Folder>-<Suffix>.toc`) for its own client
//! family first, then falls back to `<Folder>.toc`. Blizzard doesn't publish the suffix lists, so
//! the table below is evidence-based: each family notes what was **observed** on a real install
//! (2026-12-15: which `## Interface` numbers each suffix's TOCs declare) and what is
//! **unverified** (community knowledge). The family is chosen from the game's own version, not
//! its product code: an observed "classic beta" was in fact a Forever (1.60) client.

use crate::toc::Toc;

/// A group of game clients that load the same TOC suffixes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClientFamily {
    /// Classic Era, 1.13–1.15. Observed: `_Vanilla`, `_Classic` TOCs declare 115xx.
    Vanilla,
    /// WoW Forever, 1.60. Observed: `_Forever` and `_Camelot` TOCs both declare 160xx
    /// ("Camelot" appears to be an earlier codename).
    Forever,
    /// Burning Crusade Classic / Anniversary, 2.x. Observed `_TBC` → 205xx; `BCC` unverified.
    Tbc,
    /// Wrath Classic and Titan Reforged, 3.x. Observed `_Wrath` → 304xx and 380xx; `WOTLKC`
    /// unverified.
    Wrath,
    /// Cataclysm Classic, 4.x. Observed `_Cata` → 404xx.
    Cata,
    /// Mists of Pandaria Classic, 5.x. Observed `_Mists` → 505xx.
    Mists,
    /// Retail, 10.0 and later. `_Mainline` unverified (no retail client installed).
    Retail,
}

impl ClientFamily {
    /// The family for a game interface number (for example `11509`).
    #[must_use]
    pub fn for_interface(interface: u32) -> Option<Self> {
        match interface {
            16_000..=16_999 => Some(Self::Forever),
            10_000..=19_999 => Some(Self::Vanilla),
            20_000..=29_999 => Some(Self::Tbc),
            30_000..=39_999 => Some(Self::Wrath),
            40_000..=49_999 => Some(Self::Cata),
            50_000..=59_999 => Some(Self::Mists),
            100_000.. => Some(Self::Retail),
            _ => None,
        }
    }

    /// TOC suffixes this family looks for, in priority order (before the plain TOC).
    #[must_use]
    pub fn suffixes(self) -> &'static [&'static str] {
        match self {
            Self::Vanilla => &["Vanilla", "Classic"],
            Self::Forever => &["Forever", "Camelot"],
            Self::Tbc => &["TBC", "BCC", "Classic"],
            Self::Wrath => &["Wrath", "WOTLKC", "Classic"],
            Self::Cata => &["Cata", "Classic"],
            Self::Mists => &["Mists", "Classic"],
            Self::Retail => &["Mainline"],
        }
    }

    /// `## AllowLoadGameType` values that permit this family. Observed values on a real install:
    /// `standard` (retail's normal mode), `tbc`, `wrath`, `titan`, `cata`, `mists`, `classic`.
    /// `None` means we don't know the family's game type, so we don't judge.
    fn game_types(self) -> Option<&'static [&'static str]> {
        match self {
            Self::Vanilla => Some(&["vanilla", "classic"]),
            Self::Forever => None,
            Self::Tbc => Some(&["tbc", "classic"]),
            Self::Wrath => Some(&["wrath", "titan", "classic"]),
            Self::Cata => Some(&["cata", "classic"]),
            Self::Mists => Some(&["mists", "classic"]),
            Self::Retail => Some(&["standard", "mainline"]),
        }
    }

    /// Game types for choosing among a TOC's per-line conditions (#245). Like the
    /// `AllowLoadGameType` check, plus Forever as `camelot`: ElvUI 16.04 marks its Forever line
    /// `[AllowLoadGameType camelot][ExcludeLoadGameType standard, classic]`. That's the only
    /// observed use, so whole-TOC `AllowLoadGameType` still isn't judged on Forever.
    #[must_use]
    pub(crate) fn line_game_types(self) -> &'static [&'static str] {
        self.game_types().unwrap_or(&["camelot"])
    }
}

/// The interface number for a game version: `1.15.9.71313` → `11509`, `12.0.7` → `120007`.
#[must_use]
pub fn interface_from_version(version: &str) -> Option<u32> {
    let mut parts = version.split('.').map(str::parse::<u32>);
    let (major, minor, patch) = (
        parts.next()?.ok()?,
        parts.next()?.ok()?,
        parts.next()?.ok()?,
    );
    if minor > 99 || patch > 99 {
        return None;
    }
    major.checked_mul(10_000)?.checked_add(minor * 100 + patch)
}

/// The TOC file a client would load from a folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TocChoice {
    /// File name, for example `Questie_Vanilla.toc`.
    pub file: String,
    /// The suffix that matched, or `None` for the plain `<Folder>.toc`.
    pub suffix: Option<String>,
}

/// Picks the TOC a client of `family` loads from `folder`, given the file names in it.
/// TOC names must match the folder name (WoW ignores others); matching is case-insensitive and
/// accepts both `_` and `-` before the suffix. Unknown family: only the plain TOC counts.
#[must_use]
pub fn choose_toc(
    folder: &str,
    files: &[String],
    family: Option<ClientFamily>,
) -> Option<TocChoice> {
    let find = |wanted: &str| {
        files
            .iter()
            .find(|f| f.eq_ignore_ascii_case(wanted))
            .cloned()
    };
    for suffix in family.map_or(&[][..], ClientFamily::suffixes) {
        for sep in ['_', '-'] {
            if let Some(file) = find(&format!("{folder}{sep}{suffix}.toc")) {
                return Some(TocChoice {
                    file,
                    suffix: Some((*suffix).to_owned()),
                });
            }
        }
    }
    find(&format!("{folder}.toc")).map(|file| TocChoice { file, suffix: None })
}

/// How a TOC's `## Interface` relates to the game's interface number.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Compatibility {
    /// The game's interface number is listed.
    Current,
    /// Interfaces for this game version's family are listed, but not the game's own (an older
    /// or newer patch), so the game treats the addon as out of date.
    OutOfDate,
    /// Only other game versions' interfaces are listed: the folder isn't meant for this game
    /// version at all (DBM modules for Retail and MoP on a Forever install, for example). The
    /// game treats it as out of date too, but there's nothing to update.
    OtherVersions,
    /// No usable interface on either side.
    Unknown,
}

#[must_use]
pub fn compatibility(toc: &Toc, game_interface: Option<u32>) -> Compatibility {
    let listed = toc.interfaces();
    match game_interface {
        Some(i) if listed.contains(&i) => Compatibility::Current,
        Some(i) if !listed.is_empty() => {
            let game = family_of(i);
            // With an unknown game family the two can't be told apart: keep the game's view.
            if game.is_none() || listed.iter().any(|l| family_of(*l) == game) {
                Compatibility::OutOfDate
            } else {
                Compatibility::OtherVersions
            }
        }
        _ => Compatibility::Unknown,
    }
}

/// The client family of an interface number. Retail interfaces from 6.x to 9.x have no Classic
/// client, so they count as (old) Retail.
fn family_of(interface: u32) -> Option<ClientFamily> {
    ClientFamily::for_interface(interface).or_else(|| {
        (60_000..100_000)
            .contains(&interface)
            .then_some(ClientFamily::Retail)
    })
}

/// Whether `## AllowLoadGameType` permits this family: `None` when the TOC doesn't restrict it
/// or the family's game type is unknown.
#[must_use]
pub fn load_allowed(toc: &Toc, family: Option<ClientFamily>) -> Option<bool> {
    let allowed = toc.allow_load_game_types();
    if allowed.is_empty() {
        return None;
    }
    let types = family?.game_types()?;
    Some(allowed.iter().any(|a| types.contains(&a.as_str())))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::toc::parse_toc;

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn versions_to_interfaces_and_families() {
        assert_eq!(interface_from_version("1.15.9.71313"), Some(11_509));
        assert_eq!(interface_from_version("1.60.1"), Some(16_001));
        assert_eq!(interface_from_version("5.5.4.1"), Some(50_504));
        assert_eq!(interface_from_version("12.0.7.65000"), Some(120_007));
        assert_eq!(interface_from_version("1.15"), None);
        assert_eq!(interface_from_version("x.y.z"), None);
        assert_eq!(interface_from_version("1.100.1"), None);
        assert_eq!(
            ClientFamily::for_interface(11_509),
            Some(ClientFamily::Vanilla)
        );
        assert_eq!(
            ClientFamily::for_interface(16_001),
            Some(ClientFamily::Forever)
        );
        assert_eq!(
            ClientFamily::for_interface(38_002),
            Some(ClientFamily::Wrath)
        );
        assert_eq!(
            ClientFamily::for_interface(120_007),
            Some(ClientFamily::Retail)
        );
        assert_eq!(ClientFamily::for_interface(70_000), None);
    }

    #[test]
    fn picks_the_family_suffix_then_falls_back() {
        let files = names(&[
            "Questie.toc",
            "Questie_Vanilla.toc",
            "Questie-Wrath.toc",
            "Questie_Forever.toc",
        ]);
        let pick = |f| choose_toc("Questie", &files, f).map(|c| c.file);
        assert_eq!(
            pick(Some(ClientFamily::Vanilla)).as_deref(),
            Some("Questie_Vanilla.toc")
        );
        assert_eq!(
            pick(Some(ClientFamily::Wrath)).as_deref(),
            Some("Questie-Wrath.toc")
        );
        assert_eq!(
            pick(Some(ClientFamily::Forever)).as_deref(),
            Some("Questie_Forever.toc")
        );
        assert_eq!(
            pick(Some(ClientFamily::Mists)).as_deref(),
            Some("Questie.toc")
        );
        assert_eq!(pick(None).as_deref(), Some("Questie.toc"));
    }

    #[test]
    fn secondary_suffixes_and_case_insensitivity() {
        let files = names(&["addon_classic.toc", "ADDON_CAMELOT.TOC"]);
        assert_eq!(
            choose_toc("Addon", &files, Some(ClientFamily::Vanilla)),
            Some(TocChoice {
                file: "addon_classic.toc".to_owned(),
                suffix: Some("Classic".to_owned())
            })
        );
        assert_eq!(
            choose_toc("Addon", &files, Some(ClientFamily::Forever)).map(|c| c.suffix),
            Some(Some("Camelot".to_owned()))
        );
        assert_eq!(
            choose_toc("Addon", &files, Some(ClientFamily::Retail)),
            None
        );
    }

    #[test]
    fn ignores_tocs_not_named_after_the_folder() {
        let files = names(&["Other.toc", "Other_Vanilla.toc"]);
        assert_eq!(
            choose_toc("Addon", &files, Some(ClientFamily::Vanilla)),
            None
        );
    }

    #[test]
    fn interface_compatibility() {
        let toc = parse_toc(b"## Interface: 11508, 11509\n").expect("parses");
        assert_eq!(compatibility(&toc, Some(11_509)), Compatibility::Current);
        assert_eq!(compatibility(&toc, Some(11_510)), Compatibility::OutOfDate);
        assert_eq!(compatibility(&toc, None), Compatibility::Unknown);

        // DBM-Challenges as shipped to every game version: MoP Classic and Retail only.
        let other = parse_toc(b"## Interface: 50504, 120107, 120200\n").expect("toc");
        assert_eq!(
            compatibility(&other, Some(16_001)),
            Compatibility::OtherVersions,
            "on Forever"
        );
        assert_eq!(
            compatibility(&other, Some(11_509)),
            Compatibility::OtherVersions,
            "on Era"
        );
        assert_eq!(
            compatibility(&other, Some(120_201)),
            Compatibility::OutOfDate,
            "newer Retail"
        );
        assert_eq!(
            compatibility(&other, Some(50_505)),
            Compatibility::OutOfDate,
            "newer MoP"
        );
        // Old 9.x interfaces count as Retail: out of date on today's Retail, not "other".
        let old = parse_toc(b"## Interface: 90205\n").expect("toc");
        assert_eq!(compatibility(&old, Some(120_200)), Compatibility::OutOfDate);
        assert_eq!(
            compatibility(&old, Some(16_001)),
            Compatibility::OtherVersions
        );
        let none = parse_toc(b"## Title: x\n").expect("parses");
        assert_eq!(compatibility(&none, Some(11_509)), Compatibility::Unknown);
    }

    #[test]
    fn allow_load_game_type() {
        let mists = parse_toc(b"## AllowLoadGameType: mists, standard\n").expect("parses");
        assert_eq!(load_allowed(&mists, Some(ClientFamily::Mists)), Some(true));
        assert_eq!(load_allowed(&mists, Some(ClientFamily::Retail)), Some(true));
        assert_eq!(
            load_allowed(&mists, Some(ClientFamily::Vanilla)),
            Some(false)
        );
        assert_eq!(
            load_allowed(&mists, Some(ClientFamily::Forever)),
            None,
            "unknown game type"
        );
        let classic = parse_toc(b"## AllowLoadGameType: classic\n").expect("parses");
        assert_eq!(load_allowed(&classic, Some(ClientFamily::Cata)), Some(true));
        let open = parse_toc(b"## Title: x\n").expect("parses");
        assert_eq!(load_allowed(&open, Some(ClientFamily::Vanilla)), None);
    }
}
