//! Project logos for search results (#253). The UI's Content Security Policy loads no remote
//! images, so logos come through here and reach it as `data:` URLs.
//!
//! - **HTTPS only**, through the keyless [`Downloader`]: no key is ever sent for a logo.
//! - **Small:** at most [`LIMIT`] bytes, counted as they arrive.
//! - **Raster images only:** PNG, JPEG or WebP, told by their first bytes, not by what the server
//!   says. Anything else (SVG, which can carry scripts, HTML, or a mislabelled file) is refused.
//! - Kept in memory by the caller for the session only, never on disk (ADR-0010).

use base64::Engine as _;
use thiserror::Error;

use crate::download::{DownloadError, Downloader};
use crate::model::https_url;

/// The largest logo Addonium accepts.
pub const LIMIT: u64 = 256 * 1024;

/// Why a logo couldn't be shown.
#[derive(Debug, Error)]
pub enum LogoError {
    #[error("only HTTPS logos are loaded")]
    NotHttps,
    #[error(transparent)]
    Download(#[from] DownloadError),
    #[error("the logo isn't a PNG, JPEG or WebP image")]
    NotAnImage,
}

/// An image type a logo may have.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Png,
    Jpeg,
    Webp,
}

impl Kind {
    /// The type the bytes start with, if it's one of ours.
    fn sniff(bytes: &[u8]) -> Option<Self> {
        if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            Some(Self::Png)
        } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
            Some(Self::Jpeg)
        } else if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
            Some(Self::Webp)
        } else {
            None
        }
    }

    const fn mime(self) -> &'static str {
        match self {
            Self::Png => "image/png",
            Self::Jpeg => "image/jpeg",
            Self::Webp => "image/webp",
        }
    }
}

/// The image's bytes as a `data:` URL, if they're a PNG, JPEG or WebP image.
fn data_url(bytes: &[u8]) -> Result<String, LogoError> {
    let kind = Kind::sniff(bytes).ok_or(LogoError::NotAnImage)?;
    Ok(format!(
        "data:{};base64,{}",
        kind.mime(),
        base64::engine::general_purpose::STANDARD.encode(bytes)
    ))
}

/// Downloads a logo and returns it as a `data:` URL the UI can show.
///
/// # Errors
///
/// A URL that isn't HTTPS, a failed or oversized download, or bytes that aren't a PNG, JPEG or
/// WebP image. Messages never contain the URL.
pub async fn fetch(downloader: &Downloader, url: &str) -> Result<String, LogoError> {
    let url = https_url(Some(url)).ok_or(LogoError::NotHttps)?;
    fetch_any(downloader, &url).await
}

/// [`fetch`] without its own HTTPS check, which the downloader also makes; tests use it to reach
/// a local mock server.
async fn fetch_any(downloader: &Downloader, url: &str) -> Result<String, LogoError> {
    let mut bytes = Vec::new();
    let mut sink = |chunk: &[u8]| {
        bytes.extend_from_slice(chunk);
        Ok(())
    };
    downloader.fetch(url, LIMIT, &mut sink).await?;
    data_url(&bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use wiremock::matchers::path;
    use wiremock::{Mock, MockServer, ResponseTemplate};

    const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR";

    #[test]
    fn tells_images_by_their_first_bytes() {
        assert_eq!(Kind::sniff(PNG), Some(Kind::Png));
        assert_eq!(Kind::sniff(&[0xFF, 0xD8, 0xFF, 0xE0]), Some(Kind::Jpeg));
        assert_eq!(Kind::sniff(b"RIFF\x10\0\0\0WEBPVP8 "), Some(Kind::Webp));
        for not_ours in [
            &b"<svg xmlns='http://www.w3.org/2000/svg'><script/></svg>"[..],
            b"<!DOCTYPE html>",
            b"GIF89a",
            b"RIFF\x10\0\0\0WAVE",
            b"",
        ] {
            assert_eq!(Kind::sniff(not_ours), None);
        }
        assert_eq!(
            data_url(PNG).expect("png"),
            "data:image/png;base64,iVBORw0KGgoAAAANSUhEUg=="
        );
        assert!(matches!(data_url(b"<svg/>"), Err(LogoError::NotAnImage)));
    }

    #[tokio::test]
    async fn refuses_anything_but_https() {
        let downloader = Downloader::new().expect("downloader");
        for url in [
            "http://example.invalid/a.png",
            "file:///etc/hosts",
            "data:image/png;base64,AA==",
        ] {
            assert!(
                matches!(fetch(&downloader, url).await, Err(LogoError::NotHttps)),
                "{url}"
            );
        }
    }

    #[tokio::test]
    async fn returns_small_images_and_refuses_the_rest() {
        let server = MockServer::start().await;
        Mock::given(path("/logo.png"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(PNG))
            .mount(&server)
            .await;
        // Labelled as a PNG, but it's markup.
        Mock::given(path("/fake.png"))
            .respond_with(
                ResponseTemplate::new(200)
                    .insert_header("content-type", "image/png")
                    .set_body_string("<svg onload='alert(1)'/>"),
            )
            .mount(&server)
            .await;
        let mut big = PNG.to_vec();
        big.resize(usize::try_from(LIMIT).expect("limit") + 1, 0);
        Mock::given(path("/big.png"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(big))
            .mount(&server)
            .await;
        let downloader = Downloader::for_local_tests().expect("downloader");
        let url = |p: &str| format!("{}/{p}", server.uri());
        assert!(
            fetch_any(&downloader, &url("logo.png"))
                .await
                .expect("logo")
                .starts_with("data:image/png;base64,")
        );
        assert!(matches!(
            fetch_any(&downloader, &url("fake.png")).await,
            Err(LogoError::NotAnImage)
        ));
        assert!(matches!(
            fetch_any(&downloader, &url("big.png")).await,
            Err(LogoError::Download(DownloadError::TooLarge { .. }))
        ));
    }
}
