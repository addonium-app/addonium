//! A parsed TOC file: `## Key: Value` metadata plus the list of files the addon loads.
//!
//! Parsed as data, never executed (hard rule 1). Lines starting `##` are metadata, other `#`
//! lines are comments, and the remaining non-empty lines are files to load.

use thiserror::Error;

use crate::decode::{TextEncoding, decode};
use crate::escapes::strip_escapes;

/// Upper bound on TOC size. Most TOCs are tiny, but some addons generate huge ones on purpose:
/// QuestieDB ships 13–57 MB TOCs that act as a data store (observed 2026-12-15). The cap is
/// about 4x the largest seen, as a guard against absurd input.
pub const MAX_TOC_BYTES: usize = 256 * 1024 * 1024;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum TocError {
    #[error("TOC file is {0} bytes; the limit is {MAX_TOC_BYTES}")]
    TooLarge(usize),
}

/// Project IDs an author declared for the addon sources (used for matching in M2).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SourceIds {
    pub curseforge: Option<u64>,
    pub wago: Option<String>,
    pub wowinterface: Option<u64>,
    /// `X-Tukui-ProjectID`: Tukui's IDs are negative (ElvUI is `-2`).
    pub tukui: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Toc {
    /// Metadata in file order, keys as written.
    fields: Vec<(String, String)>,
    /// Files to load, in order (may include `[Family]`-style conditional tokens).
    pub files: Vec<String>,
    pub encoding: TextEncoding,
}

/// Parses TOC bytes. Decoding never fails (see [`decode`]); only oversized input is rejected.
///
/// # Errors
///
/// [`TocError::TooLarge`] if `bytes` exceeds [`MAX_TOC_BYTES`].
pub fn parse_toc(bytes: &[u8]) -> Result<Toc, TocError> {
    if bytes.len() > MAX_TOC_BYTES {
        return Err(TocError::TooLarge(bytes.len()));
    }
    let (text, encoding) = decode(bytes);
    let mut fields = Vec::new();
    let mut files = Vec::new();
    for raw in text.lines() {
        let line = raw.trim();
        if let Some(meta) = line.strip_prefix("##") {
            if let Some((key, value)) = meta.split_once(':') {
                let key = key.trim();
                if !key.is_empty() {
                    fields.push((key.to_owned(), value.trim().to_owned()));
                }
            }
        } else if !line.is_empty() && !line.starts_with('#') {
            files.push(line.to_owned());
        }
    }
    Ok(Toc {
        fields,
        files,
        encoding,
    })
}

/// Splits a comma-separated list, trimming entries and dropping empty ones.
fn list(value: Option<&str>) -> Vec<String> {
    value
        .map(|v| {
            v.split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

impl Toc {
    /// The first value of `key` (case-insensitive), as written.
    #[must_use]
    pub fn get(&self, key: &str) -> Option<&str> {
        self.fields
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(key))
            .map(|(_, v)| v.as_str())
    }

    /// All metadata in file order.
    pub fn fields(&self) -> impl Iterator<Item = (&str, &str)> {
        self.fields.iter().map(|(k, v)| (k.as_str(), v.as_str()))
    }

    fn localized(&self, key: &str, locale: Option<&str>) -> Option<String> {
        locale
            .and_then(|l| self.get(&format!("{key}-{l}")))
            .or_else(|| self.get(key))
            .map(strip_escapes)
            .filter(|s| !s.is_empty())
    }

    /// Display title (escape codes stripped), in `locale` (for example `deDE`) when available.
    #[must_use]
    pub fn title(&self, locale: Option<&str>) -> Option<String> {
        self.localized("Title", locale)
    }

    /// Display notes (escape codes stripped), in `locale` when available.
    #[must_use]
    pub fn notes(&self, locale: Option<&str>) -> Option<String> {
        self.localized("Notes", locale)
    }

    #[must_use]
    pub fn version(&self) -> Option<&str> {
        self.get("Version").filter(|v| !v.is_empty())
    }

    #[must_use]
    pub fn author(&self) -> Option<String> {
        self.get("Author")
            .map(strip_escapes)
            .filter(|s| !s.is_empty())
    }

    /// `## Interface` versions (for example `11508`). Entries that aren't numbers are skipped;
    /// see [`Toc::invalid_interfaces`].
    #[must_use]
    pub fn interfaces(&self) -> Vec<u32> {
        list(self.get("Interface"))
            .iter()
            .filter_map(|v| v.parse().ok())
            .collect()
    }

    /// `## Interface` entries that couldn't be read as numbers.
    #[must_use]
    pub fn invalid_interfaces(&self) -> Vec<String> {
        list(self.get("Interface"))
            .into_iter()
            .filter(|v| v.parse::<u32>().is_err())
            .collect()
    }

    /// Required dependencies: `## Dependencies` and `## RequiredDeps`, merged, without duplicates.
    #[must_use]
    pub fn dependencies(&self) -> Vec<String> {
        let mut deps = list(self.get("Dependencies"));
        for d in list(self.get("RequiredDeps")) {
            if !deps.iter().any(|x| x.eq_ignore_ascii_case(&d)) {
                deps.push(d);
            }
        }
        deps
    }

    #[must_use]
    pub fn optional_dependencies(&self) -> Vec<String> {
        list(self.get("OptionalDeps"))
    }

    #[must_use]
    pub fn saved_variables(&self) -> Vec<String> {
        list(self.get("SavedVariables"))
    }

    #[must_use]
    pub fn saved_variables_per_character(&self) -> Vec<String> {
        list(self.get("SavedVariablesPerCharacter"))
    }

    /// Source project IDs. Values that don't parse are treated as absent.
    #[must_use]
    pub fn source_ids(&self) -> SourceIds {
        SourceIds {
            curseforge: self.get("X-Curse-Project-ID").and_then(|v| v.parse().ok()),
            wago: self
                .get("X-Wago-ID")
                .filter(|v| !v.is_empty() && v.chars().all(char::is_alphanumeric))
                .map(str::to_owned),
            wowinterface: self.get("X-WoWI-ID").and_then(|v| v.parse().ok()),
            tukui: self.get("X-Tukui-ProjectID").and_then(|v| v.parse().ok()),
        }
    }

    /// Grouping hint: the addon this folder belongs to (`## X-Part-Of`, else `## Group`).
    #[must_use]
    pub fn part_of(&self) -> Option<&str> {
        self.get("X-Part-Of")
            .or_else(|| self.get("Group"))
            .filter(|v| !v.is_empty())
    }

    /// `## AllowLoadGameType` values, lower-cased (for example `vanilla`, `mainline`).
    #[must_use]
    pub fn allow_load_game_types(&self) -> Vec<String> {
        list(self.get("AllowLoadGameType"))
            .into_iter()
            .map(|v| v.to_ascii_lowercase())
            .collect()
    }

    #[must_use]
    pub fn load_on_demand(&self) -> bool {
        self.get("LoadOnDemand").is_some_and(|v| v.trim() == "1")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    macro_rules! fixture {
        ($name:literal) => {
            parse_toc(include_bytes!(concat!("../../../fixtures/toc/", $name))).expect("parses")
        };
    }

    #[test]
    fn basic_fields_and_files() {
        let toc = fixture!("basic.toc");
        assert_eq!(toc.encoding, TextEncoding::Utf8);
        assert_eq!(toc.title(None).as_deref(), Some("Example Addon"));
        assert_eq!(toc.version(), Some("1.2.3"));
        assert_eq!(toc.author().as_deref(), Some("Jane Doe"));
        assert_eq!(toc.interfaces(), vec![11508]);
        assert_eq!(toc.saved_variables(), vec!["ExampleAddonDB"]);
        assert_eq!(
            toc.files,
            vec!["Libs\\LibStub.lua", "Core.lua", "Options.xml"]
        );
    }

    #[test]
    fn crlf_and_bom() {
        let toc = fixture!("crlf-bom.toc");
        assert_eq!(toc.encoding, TextEncoding::Utf8Bom);
        assert_eq!(toc.title(None).as_deref(), Some("Crlf Addon"));
        assert_eq!(toc.interfaces(), vec![50503]);
        assert_eq!(toc.files, vec!["Main.lua"]);
    }

    #[test]
    fn interface_lists_with_odd_spacing() {
        assert_eq!(
            fixture!("interface-list.toc").interfaces(),
            vec![11508, 50503, 110207, 38000]
        );
    }

    #[test]
    fn escapes_and_locales() {
        let toc = fixture!("escapes-locales.toc");
        assert_eq!(toc.title(None).as_deref(), Some("Fancy Addon"));
        assert_eq!(toc.title(Some("deDE")).as_deref(), Some("Schickes Addon"));
        assert_eq!(toc.title(Some("frFR")).as_deref(), Some("Fancy Addon"));
        assert_eq!(toc.notes(None).as_deref(), Some("Shows |pipes| literally"));
        assert_eq!(toc.notes(Some("deDE")).as_deref(), Some("Zeigt Dinge"));
    }

    #[test]
    fn other_encodings() {
        let cp = fixture!("windows-1252.toc");
        assert_eq!(cp.encoding, TextEncoding::Windows1252);
        assert_eq!(cp.title(None).as_deref(), Some("Café Addon"));
        assert_eq!(cp.author().as_deref(), Some("Renée"));
        let wide = fixture!("utf16le.toc");
        assert_eq!(wide.encoding, TextEncoding::Utf16Le);
        assert_eq!(wide.title(None).as_deref(), Some("Wide Addon"));
        assert_eq!(wide.interfaces(), vec![11508]);
    }

    #[test]
    fn dependencies_ids_and_hints() {
        let toc = fixture!("deps-ids.toc");
        assert_eq!(toc.interfaces(), vec![11508], "no space after ## and colon");
        assert_eq!(
            toc.dependencies(),
            vec!["CoreAddon", "LibThing", "OtherCore"]
        );
        assert_eq!(
            toc.optional_dependencies(),
            vec!["Ace3", "LibSharedMedia-3.0"]
        );
        assert_eq!(toc.saved_variables_per_character(), vec!["ModuleCharDB"]);
        assert_eq!(
            toc.source_ids(),
            SourceIds {
                curseforge: Some(123_456),
                wago: Some("aB3dEf6G".to_owned()),
                wowinterface: Some(98765),
                tukui: None,
            }
        );
        assert_eq!(toc.part_of(), Some("CoreAddon"));
        assert_eq!(toc.allow_load_game_types(), vec!["vanilla", "classic"]);
        assert!(toc.load_on_demand());
        assert_eq!(toc.get("x-custom-field"), Some("kept as-is"));
    }

    #[test]
    fn malformed_input_degrades_gracefully() {
        let toc = fixture!("malformed.toc");
        assert_eq!(toc.interfaces(), vec![11508]);
        assert_eq!(toc.invalid_interfaces(), vec!["abc", "99999999999"]);
        assert_eq!(toc.title(None).as_deref(), Some("First title wins"));
        assert_eq!(toc.source_ids(), SourceIds::default());
        let empty = fixture!("empty.toc");
        assert_eq!(empty.fields().count(), 0);
        assert!(empty.files.is_empty());
    }

    /// Regression: real TOCs over the original 1 MiB cap (QuestieDB's generated data TOCs).
    #[test]
    fn accepts_large_generated_tocs() {
        let mut big = b"## Interface: 11508\n## Title: Big Data\n".to_vec();
        while big.len() <= 2 * 1024 * 1024 {
            big.extend_from_slice(b"## X-Data-Entry: 1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16\n");
        }
        let toc = parse_toc(&big).expect("parses");
        assert_eq!(toc.title(None).as_deref(), Some("Big Data"));
        assert_eq!(toc.interfaces(), vec![11508]);
    }

    #[test]
    fn rejects_oversized_input() {
        assert_eq!(
            parse_toc(&vec![b'#'; MAX_TOC_BYTES + 1]),
            Err(TocError::TooLarge(MAX_TOC_BYTES + 1))
        );
    }

    #[test]
    fn never_panics_on_junk() {
        let junk: [&[u8]; 8] = [
            b"##",
            b"##:",
            b"## :x",
            b"\xFF\xFE\x00",
            b"\xFE\xFF\x00\x41\x00",
            b"\xEF\xBB",
            b"|||c|T|A",
            b"\x00\x01\x02\x80\xFF",
        ];
        for bytes in junk {
            let toc = parse_toc(bytes).expect("parses");
            let _ = (
                toc.title(None),
                toc.interfaces(),
                toc.source_ids(),
                toc.dependencies(),
            );
        }
    }
}
