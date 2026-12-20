//! Downloading release files (ADR-0013).
//!
//! - **No key, ever.** Downloads use their own client, which never carries a source key. Sources
//!   redirect downloads to CDNs on other hosts (CurseForge to its CDN, GitHub to its asset
//!   storage), so HTTPS redirects are followed.
//! - **HTTPS only**, including every redirect.
//! - **Streamed** to a caller-supplied sink, with a byte limit counted as the bytes arrive, not
//!   taken from `Content-Length`.
//! - **URLs stay out of error messages:** some carry per-request tokens (Tukui).
//! - No overall timeout (some addons are gigabytes), but a connection that stalls for
//!   [`STALL`] fails.

use std::time::Duration;

use reqwest::header::{HeaderMap, HeaderValue, USER_AGENT};
use thiserror::Error;

use crate::SourceError;

/// How long a download may go without receiving data.
pub const STALL: Duration = Duration::from_secs(30);

/// Attempts to connect before giving up (no retries once data has arrived).
const ATTEMPTS: u32 = 3;

/// Why a download failed.
#[derive(Debug, Error)]
pub enum DownloadError {
    #[error(transparent)]
    Source(#[from] SourceError),
    #[error("the download is larger than Addonium accepts ({limit} bytes)")]
    TooLarge { limit: u64 },
    #[error("couldn't save the download: {0}")]
    Write(#[source] std::io::Error),
}

/// Downloads release files. Cheap to clone.
#[derive(Debug, Clone)]
pub struct Downloader {
    client: reqwest::Client,
    /// Plain HTTP to loopback addresses, for tests against a local mock server only.
    allow_loopback_http: bool,
}

impl Downloader {
    /// The downloader the app uses: HTTPS only.
    ///
    /// # Errors
    ///
    /// Fails only if the TLS stack can't be initialised.
    pub fn new() -> Result<Self, SourceError> {
        Self::build(false)
    }

    /// Also allows plain HTTP to `127.0.0.1` and `localhost`, for tests against a local mock
    /// server. Never used by the app.
    ///
    /// # Errors
    ///
    /// Fails only if the TLS stack can't be initialised.
    #[doc(hidden)]
    pub fn for_local_tests() -> Result<Self, SourceError> {
        Self::build(true)
    }

    fn build(allow_loopback_http: bool) -> Result<Self, SourceError> {
        crate::http::ensure_crypto_provider();
        let mut headers = HeaderMap::new();
        headers.insert(
            USER_AGENT,
            HeaderValue::from_str(&format!(
                "Addonium/{} (+https://addonium.app)",
                env!("CARGO_PKG_VERSION")
            ))
            .map_err(|e| SourceError::Network(e.to_string()))?,
        );
        let client = reqwest::Client::builder()
            .default_headers(headers)
            .redirect(reqwest::redirect::Policy::custom(move |attempt| {
                if attempt.previous().len() >= 5 {
                    attempt.error("too many redirects")
                } else if allowed(attempt.url(), allow_loopback_http) {
                    attempt.follow()
                } else {
                    attempt.stop()
                }
            }))
            .connect_timeout(Duration::from_secs(10))
            .read_timeout(STALL)
            .build()
            .map_err(|e| SourceError::Network(e.to_string()))?;
        Ok(Self {
            client,
            allow_loopback_http,
        })
    }

    /// Downloads `url`, passing the data to `sink` as it arrives. Returns the number of bytes.
    ///
    /// # Errors
    ///
    /// A refused URL or redirect, an HTTP error, a network failure, more than `limit` bytes, or
    /// `sink` failing. Messages never contain the URL.
    pub async fn fetch(
        &self,
        url: &str,
        limit: u64,
        sink: &mut (dyn FnMut(&[u8]) -> std::io::Result<()> + Send),
    ) -> Result<u64, DownloadError> {
        let parsed = reqwest::Url::parse(url)
            .map_err(|_| SourceError::Network("the download address isn't valid".to_owned()))?;
        if !allowed(&parsed, self.allow_loopback_http) {
            return Err(SourceError::Network("only HTTPS downloads are allowed".to_owned()).into());
        }
        let mut attempt = 0;
        let mut response = loop {
            attempt += 1;
            match self.client.get(parsed.clone()).send().await {
                Ok(r) => break r,
                Err(e) if attempt < ATTEMPTS && (e.is_connect() || e.is_timeout()) => {
                    tokio::time::sleep(Duration::from_millis(500 * u64::from(attempt))).await;
                }
                Err(e) => return Err(network(e).into()),
            }
        };
        let status = response.status();
        if status.is_redirection() {
            return Err(SourceError::Network(
                "the download was redirected to an address that isn't HTTPS".to_owned(),
            )
            .into());
        }
        if !status.is_success() {
            return Err(match status.as_u16() {
                404 | 410 => SourceError::NotFound,
                429 => SourceError::RateLimited,
                code @ 500..=599 => SourceError::Unavailable(code),
                code => SourceError::Unexpected {
                    status: code,
                    detail: String::new(),
                },
            }
            .into());
        }
        if response.content_length().is_some_and(|len| len > limit) {
            return Err(DownloadError::TooLarge { limit });
        }
        let mut total: u64 = 0;
        while let Some(chunk) = response.chunk().await.map_err(network)? {
            total = total.saturating_add(chunk.len() as u64);
            if total > limit {
                return Err(DownloadError::TooLarge { limit });
            }
            sink(&chunk).map_err(DownloadError::Write)?;
        }
        Ok(total)
    }
}

fn allowed(url: &reqwest::Url, allow_loopback_http: bool) -> bool {
    url.scheme() == "https"
        || (allow_loopback_http
            && url.scheme() == "http"
            && matches!(url.host_str(), Some("127.0.0.1" | "localhost")))
}

fn network(e: reqwest::Error) -> SourceError {
    SourceError::Network(e.without_url().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use wiremock::matchers::path;
    use wiremock::{Mock, MockServer, ResponseTemplate};

    async fn get(downloader: &Downloader, url: &str, limit: u64) -> Result<Vec<u8>, DownloadError> {
        let mut out = Vec::new();
        let mut sink = |chunk: &[u8]| {
            out.extend_from_slice(chunk);
            Ok(())
        };
        downloader.fetch(url, limit, &mut sink).await?;
        Ok(out)
    }

    #[tokio::test]
    async fn streams_within_the_limit_and_follows_redirects() {
        let server = MockServer::start().await;
        Mock::given(path("/file.zip"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(vec![7_u8; 5000]))
            .mount(&server)
            .await;
        Mock::given(path("/moved"))
            .respond_with(
                ResponseTemplate::new(302)
                    .insert_header("location", format!("{}/file.zip", server.uri())),
            )
            .mount(&server)
            .await;
        let d = Downloader::for_local_tests().expect("client");
        let url = format!("{}/moved", server.uri());
        assert_eq!(get(&d, &url, 5000).await.expect("ok").len(), 5000);
        assert!(matches!(
            get(&d, &url, 4999).await,
            Err(DownloadError::TooLarge { limit: 4999 })
        ));
    }

    #[tokio::test]
    async fn refuses_plain_http_and_keeps_urls_out_of_errors() {
        let server = MockServer::start().await;
        Mock::given(path("/gone/secret-token"))
            .respond_with(ResponseTemplate::new(404))
            .mount(&server)
            .await;
        let app = Downloader::new().expect("client");
        let err = get(&app, &format!("{}/x.zip", server.uri()), 10)
            .await
            .expect_err("http refused");
        assert!(err.to_string().contains("only HTTPS"), "{err}");
        assert!(get(&app, "file:///etc/hosts", 10).await.is_err());

        let test = Downloader::for_local_tests().expect("client");
        let err = get(&test, &format!("{}/gone/secret-token", server.uri()), 10)
            .await
            .expect_err("404");
        assert!(matches!(err, DownloadError::Source(SourceError::NotFound)));
        let err = get(&test, "http://127.0.0.1:9/secret-token", 10)
            .await
            .expect_err("nothing listening");
        assert!(!err.to_string().contains("secret-token"), "{err}");
    }

    #[tokio::test]
    async fn a_failing_sink_stops_the_download() {
        let server = MockServer::start().await;
        Mock::given(path("/f"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(vec![1_u8; 100]))
            .mount(&server)
            .await;
        let d = Downloader::for_local_tests().expect("client");
        let mut sink = |_: &[u8]| Err(std::io::Error::other("disk full"));
        let err = d
            .fetch(&format!("{}/f", server.uri()), 1000, &mut sink)
            .await
            .expect_err("sink fails");
        assert!(matches!(err, DownloadError::Write(_)));
    }
}
