//! Reading facts from a macOS app bundle's `Info.plist` (read-only).

use std::path::Path;

/// The bundle's `CFBundleShortVersionString` (for example `1.60.1`).
#[must_use]
pub fn app_short_version(app: &Path) -> Option<String> {
    let info = plist::Value::from_file(app.join("Contents").join("Info.plist")).ok()?;
    info.as_dictionary()?
        .get("CFBundleShortVersionString")?
        .as_string()
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn reads_the_short_version() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let app = tmp.path().join("Game.app");
        fs::create_dir_all(app.join("Contents")).expect("mkdir");
        fs::write(
            app.join("Contents/Info.plist"),
            r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict><key>CFBundleShortVersionString</key><string>1.60.1</string></dict></plist>"#,
        )
        .expect("write");
        assert_eq!(app_short_version(&app).as_deref(), Some("1.60.1"));
        assert_eq!(app_short_version(&tmp.path().join("Missing.app")), None);
    }
}
