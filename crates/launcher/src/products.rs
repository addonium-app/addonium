//! Blizzard product codes for World of Warcraft game versions.
//!
//! Blizzard doesn't document these. Codes marked *observed* were seen in `.build.info` /
//! `.flavor.info` on a real install (2026-12-15). The others are widely reported by the
//! community but **unverified** here. Unknown codes are kept and shown as-is, never guessed.

struct Product {
    code: &'static str,
    label: &'static str,
    folder: &'static str,
}

/// Display order: retail first, then classic lines, then test realms.
const PRODUCTS: &[Product] = &[
    // unverified
    Product {
        code: "wow",
        label: "Retail",
        folder: "_retail_",
    },
    // unverified
    Product {
        code: "wow_classic",
        label: "Classic",
        folder: "_classic_",
    },
    // observed
    Product {
        code: "wow_classic_era",
        label: "Classic Era",
        folder: "_classic_era_",
    },
    // unverified
    Product {
        code: "wow_anniversary",
        label: "Anniversary",
        folder: "_anniversary_",
    },
    // observed
    Product {
        code: "wowf",
        label: "Forever",
        folder: "_forever_",
    },
    // unverified
    Product {
        code: "wowt",
        label: "Retail PTR",
        folder: "_ptr_",
    },
    // unverified
    Product {
        code: "wowxptr",
        label: "Retail Experimental PTR",
        folder: "_xptr_",
    },
    // unverified
    Product {
        code: "wow_beta",
        label: "Retail Beta",
        folder: "_beta_",
    },
    // unverified
    Product {
        code: "wow_classic_ptr",
        label: "Classic PTR",
        folder: "_classic_ptr_",
    },
    // observed
    Product {
        code: "wow_classic_beta",
        label: "Classic Beta",
        folder: "_classic_beta_",
    },
    // unverified
    Product {
        code: "wow_classic_era_ptr",
        label: "Classic Era PTR",
        folder: "_classic_era_ptr_",
    },
];

/// Human-readable name for a product code.
#[must_use]
pub fn product_label(code: &str) -> Option<&'static str> {
    PRODUCTS.iter().find(|p| p.code == code).map(|p| p.label)
}

/// The product code Battle.net conventionally uses for a game-version folder name.
#[must_use]
pub fn product_for_folder(folder: &str) -> Option<&'static str> {
    PRODUCTS.iter().find(|p| p.folder == folder).map(|p| p.code)
}

/// Sort key: known products in table order, unknown ones after.
#[must_use]
pub fn product_rank(code: Option<&str>) -> usize {
    code.and_then(|c| PRODUCTS.iter().position(|p| p.code == c))
        .unwrap_or(PRODUCTS.len())
}

/// A readable label from a folder name, for unknown products: `_classic_beta_` → "Classic Beta".
#[must_use]
pub fn label_from_folder(folder: &str) -> String {
    folder
        .split('_')
        .filter(|w| !w.is_empty())
        .map(|w| {
            let mut chars = w.chars();
            chars.next().map_or_else(String::new, |first| {
                first.to_uppercase().chain(chars).collect::<String>()
            })
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_products_have_labels_and_folders() {
        assert_eq!(product_label("wow_classic_era"), Some("Classic Era"));
        assert_eq!(product_label("wowf"), Some("Forever"));
        assert_eq!(product_for_folder("_retail_"), Some("wow"));
        assert_eq!(product_label("wow_unknown"), None);
        assert_eq!(product_for_folder("_camelot_"), None);
    }

    #[test]
    fn folder_labels_and_ranks() {
        assert_eq!(label_from_folder("_classic_beta_"), "Classic Beta");
        assert_eq!(label_from_folder("_camelot_"), "Camelot");
        assert_eq!(label_from_folder("__"), "");
        assert!(product_rank(Some("wow")) < product_rank(Some("wow_classic_era")));
        assert_eq!(product_rank(Some("nope")), product_rank(None));
    }
}
