//! `.flavor.info`: the product code of one game-version folder.
//!
//! Undocumented by Blizzard; observed format: a header line `Product Flavor!STRING:0`, then a
//! line with the product code (for example `wow_classic_era`). Same `|`-separated layout as
//! `.build.info`. Not every folder has one: an observed retail leftover folder didn't.

/// Returns the product code, or `None` if the file doesn't contain one.
#[must_use]
pub fn parse_flavor_info(text: &str) -> Option<String> {
    let mut lines = text
        .trim_start_matches('\u{feff}')
        .lines()
        .map(|l| l.trim_end_matches('\r'))
        .filter(|l| !l.trim().is_empty());
    let header = lines.next()?;
    let column = header.split('|').position(|h| {
        h.split('!')
            .next()
            .unwrap_or(h)
            .trim()
            .eq_ignore_ascii_case("Product Flavor")
    })?;
    let value = lines.next()?.split('|').nth(column)?.trim();
    (!value.is_empty()).then(|| value.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_product_code() {
        assert_eq!(
            parse_flavor_info("Product Flavor!STRING:0\nwow_classic_era\n").as_deref(),
            Some("wow_classic_era")
        );
        assert_eq!(
            parse_flavor_info("\u{feff}Product Flavor!STRING:0\r\nwowf\r\n").as_deref(),
            Some("wowf")
        );
    }

    #[test]
    fn handles_missing_or_odd_content() {
        assert_eq!(parse_flavor_info(""), None);
        assert_eq!(parse_flavor_info("Product Flavor!STRING:0\n"), None);
        assert_eq!(parse_flavor_info("Something Else!STRING:0\nwow\n"), None);
        assert_eq!(parse_flavor_info("Product Flavor!STRING:0\n   \n"), None);
    }
}
