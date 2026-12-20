//! Downloading release files (ADR-0013).
//!
//! - **No key, unless the source's own site requires one.** Most downloads are public, served
//!   from CDNs on other hosts (CurseForge's CDN, GitHub's asset storage). Wago's download links
//!   are on its API host and need the user's key. A [`DownloadAuth`] carries that key, and it's
//!   sent only to the source's own origin.
//! - **Redirects are followed one hop at a time** (at most five), so a key never travels to
//!   another host when a source redirects to a CDN.
//! - **HTTPS only**, including every redirect.
//! - **Streamed** to a caller-supplied sink, with a byte limit counted as the bytes arrive, not
//!   taken from `Content-Length`.
//! - **URLs stay out of error messages:** some carry per-request tokens (Tukui).
//! - No overall timeout (some addons are gigabytes), but a connection that stalls for
//!   [`STALL`] fails.

use std::time::Duration;

use reqwest::header::{HeaderMap, HeaderName, HeaderValue, LOCATION, USER_AGENT};
use thiserror::Error;

use crate::{Secret, SourceError};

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

/// Redirects followed per download.
const MAX_HOPS: usize = 5;

/// A source key for downloads from the source's own site, sent to that origin only.
#[derive(Debug, Clone)]
pub struct DownloadAuth {
    origin: reqwest::Url,
    header: HeaderName,
    /// The full header value (with any `Bearer ` prefix). Redacted in debug output.
    value: Secret,
}

impl DownloadAuth {
    pub(crate) fn new(origin: &str, header: HeaderName, value: Secret) -> Option<Self> {
        Some(Self {
            origin: reqwest::Url::parse(origin).ok()?,
            header,
            value,
        })
    }

    fn applies_to(&self, url: &reqwest::Url) -> bool {
        url.scheme() == self.origin.scheme()
            && url.host_str() == self.origin.host_str()
            && url.port_or_known_default() == self.origin.port_or_known_default()
    }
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
            // Redirects are followed in `fetch_with`, one hop at a time, deciding per hop
            // whether the key may go along.
            .redirect(reqwest::redirect::Policy::none())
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
        self.fetch_with(url, None, limit, sink).await
    }

    /// [`Downloader::fetch`], sending `auth`'s key to its origin (and nowhere else).
    ///
    /// # Errors
    ///
    /// As [`Downloader::fetch`]. Messages never contain the URL or the key.
    pub async fn fetch_with(
        &self,
        url: &str,
        auth: Option<&DownloadAuth>,
        limit: u64,
        sink: &mut (dyn FnMut(&[u8]) -> std::io::Result<()> + Send),
    ) -> Result<u64, DownloadError> {
        let mut target = reqwest::Url::parse(url)
            .map_err(|_| SourceError::Network("the download address isn't valid".to_owned()))?;
        let mut hops = 0;
        let mut response = loop {
            if !allowed(&target, self.allow_loopback_http) {
                return Err(SourceError::Network(if hops == 0 {
                    "only HTTPS downloads are allowed".to_owned()
                } else {
                    "the download was redirected to an address that isn't HTTPS".to_owned()
                })
                .into());
            }
            let response = self
                .get(&target, auth.filter(|a| a.applies_to(&target)))
                .await?;
            if !response.status().is_redirection() {
                break response;
            }
            hops += 1;
            if hops > MAX_HOPS {
                return Err(
                    SourceError::Network("the download redirected too often".to_owned()).into(),
                );
            }
            target = response
                .headers()
                .get(LOCATION)
                .and_then(|l| l.to_str().ok())
                .and_then(|l| target.join(l).ok())
                .ok_or_else(|| {
                    SourceError::Network("the download was redirected nowhere".to_owned())
                })?;
        };
        let status = response.status();
        if !status.is_success() {
            let sent_key = auth.is_some_and(|a| a.applies_to(&target));
            return Err(match status.as_u16() {
                401 | 403 if sent_key => SourceError::Unauthorized,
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

impl Downloader {
    /// One request, retried when connecting fails.
    async fn get(
        &self,
        url: &reqwest::Url,
        auth: Option<&DownloadAuth>,
    ) -> Result<reqwest::Response, SourceError> {
        let mut attempt = 0;
        loop {
            attempt += 1;
            let mut request = self.client.get(url.clone());
            if let Some(auth) = auth {
                request = request.header(auth.header.clone(), auth.value.expose());
            }
            match request.send().await {
                Ok(r) => return Ok(r),
                Err(e) if attempt < ATTEMPTS && (e.is_connect() || e.is_timeout()) => {
                    tokio::time::sleep(Duration::from_millis(500 * u64::from(attempt))).await;
                }
                Err(e) => return Err(network(e)),
            }
        }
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

    /// Wago's shape: the download link on the source's host needs the key, then redirects to a
    /// CDN on another origin, which must not receive it.
    #[tokio::test]
    async fn sends_the_key_to_the_source_origin_only() {
        use wiremock::matchers::{header, header_exists};
        let source = MockServer::start().await;
        let cdn = MockServer::start().await;
        Mock::given(path("/dl"))
            .and(header("authorization", "Bearer k3y"))
            .respond_with(
                ResponseTemplate::new(302)
                    .insert_header("location", format!("{}/f.zip", cdn.uri())),
            )
            .mount(&source)
            .await;
        Mock::given(path("/dl"))
            .respond_with(ResponseTemplate::new(401))
            .mount(&source)
            .await;
        Mock::given(path("/f.zip"))
            .and(header_exists("authorization"))
            .respond_with(ResponseTemplate::new(500))
            .with_priority(1)
            .mount(&cdn)
            .await;
        Mock::given(path("/f.zip"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(vec![1_u8; 10]))
            .mount(&cdn)
            .await;
        let d = Downloader::for_local_tests().expect("client");
        let url = format!("{}/dl", source.uri());
        let fetch = |auth: Option<DownloadAuth>| {
            let d = d.clone();
            let url = url.clone();
            async move {
                let mut n = 0;
                let mut sink = |chunk: &[u8]| {
                    n += chunk.len();
                    Ok(())
                };
                d.fetch_with(&url, auth.as_ref(), 100, &mut sink)
                    .await
                    .map(|_| n)
            }
        };
        let auth = |key: &str| {
            DownloadAuth::new(
                &source.uri(),
                reqwest::header::AUTHORIZATION,
                Secret::new(format!("Bearer {key}")),
            )
        };
        assert_eq!(fetch(auth("k3y")).await.expect("downloaded"), 10);
        // A wrong key is reported as such, without the key.
        let err = fetch(auth("wrong")).await.expect_err("refused").to_string();
        assert!(err.contains("rejected the API key"), "{err}");
        assert!(!err.contains("wrong"), "{err}");
        // A key for another origin isn't sent, and the refusal isn't blamed on a key.
        let other = DownloadAuth::new(
            &cdn.uri(),
            reqwest::header::AUTHORIZATION,
            Secret::new("Bearer k3y"),
        );
        let err = fetch(other).await.expect_err("refused").to_string();
        assert!(err.contains("401"), "{err}");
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
