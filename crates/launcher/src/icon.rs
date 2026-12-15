//! Game icons, read from the installed game's own app bundle (read-only, hard rule 2).
//!
//! We never ship Blizzard artwork: the icon is read locally from the user's install, the same way
//! Finder or the Dock shows it. macOS bundles name their icon in `Info.plist`
//! (`CFBundleIconFile`, a `.icns` file under `Contents/Resources`); observed on real WoW bundles.

use std::fs::File;
use std::io::BufReader;
use std::path::Path;

use icns::{IconFamily, IconType};

/// Returns the bundle's icon as PNG bytes, at the size closest to `size` pixels (preferring
/// larger), or `None` if the bundle has no readable icon.
#[must_use]
pub fn app_icon_png(app: &Path, size: u32) -> Option<Vec<u8>> {
    let contents = app.join("Contents");
    let info = plist::Value::from_file(contents.join("Info.plist")).ok()?;
    let name = info.as_dictionary()?.get("CFBundleIconFile")?.as_string()?;
    // The name comes from a file on disk: never let it point outside Resources.
    if name.is_empty() || name.contains('/') || name.contains("..") {
        return None;
    }
    let file_name = if name.ends_with(".icns") {
        name.to_owned()
    } else {
        format!("{name}.icns")
    };
    let family = IconFamily::read(BufReader::new(
        File::open(contents.join("Resources").join(file_name)).ok()?,
    ))
    .ok()?;
    png_for_size(&family, size)
}

/// Picks the icon variant closest to `size` (the smallest at least as large, else the largest)
/// and encodes it as PNG. Variants the decoder can't handle (for example JPEG 2000) are skipped.
fn png_for_size(family: &IconFamily, size: u32) -> Option<Vec<u8>> {
    let mut types: Vec<IconType> = family.available_icons();
    types.sort_by_key(|t| {
        let w = t.pixel_width();
        if w >= size { (0, w) } else { (1, u32::MAX - w) }
    });
    types.into_iter().find_map(|t| {
        let image = family.get_icon_with_type(t).ok()?;
        let mut png = Vec::new();
        image.write_png(&mut png).ok()?;
        Some(png)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use icns::{Image, PixelFormat};
    use std::fs;

    const PNG_MAGIC: &[u8] = b"\x89PNG\r\n\x1a\n";

    /// Writes a minimal app bundle whose icon file has 32 px and 256 px variants.
    fn bundle(dir: &Path, icon_file_value: &str) -> std::path::PathBuf {
        let app = dir.join("Game.app");
        fs::create_dir_all(app.join("Contents/Resources")).expect("mkdir");
        fs::write(
            app.join("Contents/Info.plist"),
            format!(
                r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict><key>CFBundleIconFile</key><string>{icon_file_value}</string></dict></plist>"#
            ),
        )
        .expect("plist");
        let mut family = IconFamily::new();
        for size in [32, 256] {
            let image = Image::new(PixelFormat::RGBA, size, size);
            family.add_icon(&image).expect("add icon");
        }
        family
            .write(File::create(app.join("Contents/Resources/game.icns")).expect("create"))
            .expect("write icns");
        app
    }

    fn png_width(png: &[u8]) -> u32 {
        u32::from_be_bytes(png[16..20].try_into().expect("ihdr width"))
    }

    #[test]
    fn reads_the_icon_named_in_info_plist() {
        let tmp = tempfile::tempdir().expect("tempdir");
        for value in ["game.icns", "game"] {
            let app = bundle(tmp.path(), value);
            let png = app_icon_png(&app, 256).expect("icon");
            assert!(png.starts_with(PNG_MAGIC));
            assert_eq!(png_width(&png), 256);
        }
    }

    #[test]
    fn prefers_the_closest_larger_size() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let app = bundle(tmp.path(), "game.icns");
        assert_eq!(png_width(&app_icon_png(&app, 100).expect("icon")), 256);
        assert_eq!(png_width(&app_icon_png(&app, 16).expect("icon")), 32);
        assert_eq!(png_width(&app_icon_png(&app, 1024).expect("icon")), 256);
    }

    #[test]
    fn refuses_names_that_escape_the_bundle() {
        let tmp = tempfile::tempdir().expect("tempdir");
        for value in ["../game.icns", "sub/game.icns", ""] {
            let app = bundle(tmp.path(), value);
            assert_eq!(app_icon_png(&app, 256), None, "{value:?}");
        }
    }

    #[test]
    fn missing_pieces_give_none() {
        let tmp = tempfile::tempdir().expect("tempdir");
        assert_eq!(app_icon_png(&tmp.path().join("Nope.app"), 256), None);
        let app = bundle(tmp.path(), "missing.icns");
        assert_eq!(app_icon_png(&app, 256), None);
    }
}
