//! `.build.info`: Battle.net's record of the products in an install.
//!
//! Undocumented by Blizzard; the format below is what we observe on real installs. The first
//! line is a header of `Name!TYPE:size` columns separated by `|`; every further non-empty line
//! is one row with the same number of columns.

use thiserror::Error;

/// One product row of `.build.info`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuildInfoRow {
    /// Blizzard product code, for example `wow_classic_era`.
    pub product: String,
    /// Full game version, for example `1.15.9.71313`.
    pub version: String,
    /// The `Active` column is `1`.
    pub active: bool,
    /// Region branch, for example `eu`.
    pub branch: String,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum BuildInfoError {
    #[error(".build.info is empty")]
    Empty,
    #[error(".build.info has no Product column")]
    NoProductColumn,
    #[error(".build.info row {row} has {found} columns; the header has {expected}")]
    ColumnCount {
        row: usize,
        found: usize,
        expected: usize,
    },
}

/// Parses `.build.info` text. Rows without a product code are skipped.
///
/// # Errors
///
/// Fails on an empty file, a header without a `Product` column, or a row whose column count
/// doesn't match the header. Malformed input never panics.
pub fn parse_build_info(text: &str) -> Result<Vec<BuildInfoRow>, BuildInfoError> {
    let mut lines = text
        .trim_start_matches('\u{feff}')
        .lines()
        .map(|l| l.trim_end_matches('\r'))
        .filter(|l| !l.trim().is_empty());
    let header: Vec<&str> = lines
        .next()
        .ok_or(BuildInfoError::Empty)?
        .split('|')
        .map(|col| col.split('!').next().unwrap_or(col).trim())
        .collect();
    let column = |name: &str| header.iter().position(|h| h.eq_ignore_ascii_case(name));
    let product_col = column("Product").ok_or(BuildInfoError::NoProductColumn)?;
    let version_col = column("Version");
    let active_col = column("Active");
    let branch_col = column("Branch");

    let mut rows = Vec::new();
    for (index, line) in lines.enumerate() {
        let fields: Vec<&str> = line.split('|').collect();
        if fields.len() != header.len() {
            return Err(BuildInfoError::ColumnCount {
                row: index + 1,
                found: fields.len(),
                expected: header.len(),
            });
        }
        let get = |col: Option<usize>| col.and_then(|c| fields.get(c)).map_or("", |v| v.trim());
        let product = get(Some(product_col));
        if product.is_empty() {
            continue;
        }
        rows.push(BuildInfoRow {
            product: product.to_owned(),
            version: get(version_col).to_owned(),
            active: get(active_col) == "1",
            branch: get(branch_col).to_owned(),
        });
    }
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEADER: &str =
        "Branch!STRING:0|Active!DEC:1|Build Key!HEX:16|Version!STRING:0|Product!STRING:0";

    #[test]
    fn parses_rows_with_crlf_and_bom() {
        let text = format!(
            "\u{feff}{HEADER}\r\neu|1|00ff|1.15.9.71313|wow_classic_era\r\neu|0|00ff|5.5.4.1|wow_classic\r\n\r\n"
        );
        let rows = parse_build_info(&text).expect("parses");
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].product, "wow_classic_era");
        assert_eq!(rows[0].version, "1.15.9.71313");
        assert!(rows[0].active);
        assert_eq!(rows[0].branch, "eu");
        assert!(!rows[1].active);
    }

    #[test]
    fn skips_rows_without_product() {
        let text = format!("{HEADER}\neu|1|00||\n");
        assert_eq!(parse_build_info(&text), Ok(vec![]));
    }

    #[test]
    fn rejects_empty_and_malformed_input() {
        assert_eq!(parse_build_info(""), Err(BuildInfoError::Empty));
        assert_eq!(parse_build_info("\n \n"), Err(BuildInfoError::Empty));
        assert_eq!(
            parse_build_info("Branch!STRING:0|Version!STRING:0\neu|1.0\n"),
            Err(BuildInfoError::NoProductColumn)
        );
        assert_eq!(
            parse_build_info(&format!("{HEADER}\neu|1|wow\n")),
            Err(BuildInfoError::ColumnCount {
                row: 1,
                found: 3,
                expected: 5
            })
        );
    }

    #[test]
    fn never_panics_on_junk() {
        for junk in [
            "|",
            "!!!|!!!",
            "Product\n",
            "Product!\n|\n",
            "\u{feff}",
            "a|b\nc",
        ] {
            let _ = parse_build_info(junk);
        }
    }
}
