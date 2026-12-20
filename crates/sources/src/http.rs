//! The HTTP layer shared by all source clients: one client, a neutral User-Agent, per-source
//! pacing, and retries with backoff that honour `Retry-After`. Every error message is redacted.

use std::collections::VecDeque;
use std::sync::Arc;
use std::time::{Duration, Instant};

use reqwest::header::{HeaderMap, HeaderName, HeaderValue, RETRY_AFTER, USER_AGENT};
use reqwest::{Method, StatusCode};
use serde::de::DeserializeOwned;
use tokio::sync::Mutex;

use crate::error::SourceError;
use crate::secret::{Secret, redact};

/// How a client paces and retries its requests to one source.
#[derive(Debug, Clone, Copy)]
pub struct Policy {
    /// At most this many requests start in any [`Policy::window`]. Requests within the limit
    /// go out at once (and can run concurrently); only those beyond it wait.
    pub burst: u32,
    /// The rolling window [`Policy::burst`] applies to.
    pub window: Duration,
    /// Attempts per request (1 = no retries).
    pub max_attempts: u32,
    /// First backoff delay; doubles each retry unless the server sends `Retry-After`.
    pub base_backoff: Duration,
    /// Longest single wait we accept, including a server's `Retry-After`.
    pub max_backoff: Duration,
}

impl Default for Policy {
    fn default() -> Self {
        Self {
            // CurseForge and WoWInterface publish no limits; this stays polite while letting a
            // scan's lookups run together.
            burst: 10,
            window: Duration::from_secs(1),
            max_attempts: 3,
            base_backoff: Duration::from_millis(500),
            max_backoff: Duration::from_secs(30),
        }
    }
}

/// One source's HTTP access. Cheap to clone; clones share pacing.
#[derive(Debug, Clone)]
pub struct Http {
    client: reqwest::Client,
    base_url: String,
    policy: Policy,
    /// Header that carries the key, and the key, when the source needs one.
    auth: Option<(HeaderName, Secret)>,
    /// Written before the key in the auth header (`"Bearer "` for Wago). The key alone is what's
    /// redacted, so a server echoing the bare key can't leak it either.
    auth_prefix: &'static str,
    /// Extra headers sent with every request (such as an API version or `Accept`).
    extra: Vec<(HeaderName, HeaderValue)>,
    /// Start times of recent requests, oldest first (at most `burst`).
    recent: Arc<Mutex<VecDeque<Instant>>>,
}

/// Installs rustls' `ring` crypto provider once. reqwest is built without a default provider
/// (to share the dependency tree with the updater), so one must be installed before the first
/// TLS connection; installing twice is harmless.
// rustls marks `ring::default_provider` deprecated because ring lacks post-quantum key exchange.
// We use it deliberately: it's the provider the Tauri updater installs (one shared crypto stack),
// and the alternative (aws-lc-rs) adds a large C build. Revisit with ADR-0010's follow-up.
#[allow(deprecated)]
pub(crate) fn ensure_crypto_provider() {
    if rustls::crypto::CryptoProvider::get_default().is_none() {
        let _ = rustls::crypto::ring::default_provider().install_default();
    }
}

impl Http {
    /// A client for one source.
    ///
    /// # Errors
    ///
    /// Fails only if the TLS stack can't be initialised.
    pub fn new(
        base_url: impl Into<String>,
        policy: Policy,
        auth: Option<(HeaderName, Secret)>,
    ) -> Result<Self, SourceError> {
        ensure_crypto_provider();
        let mut headers = HeaderMap::new();
        headers.insert(
            USER_AGENT,
            HeaderValue::from_str(&format!(
                "Addonium/{} (+https://addonium.app)",
                env!("CARGO_PKG_VERSION")
            ))
            .map_err(|e| SourceError::Network(e.to_string()))?,
        );
        let base_url = base_url.into().trim_end_matches('/').to_owned();
        let origin = reqwest::Url::parse(&base_url)
            .map_err(|e| SourceError::Network(format!("invalid base URL: {e}")))?;
        let keyless = auth.is_none();
        let client = reqwest::Client::builder()
            .default_headers(headers)
            // Keys travel in custom headers, which reqwest keeps across redirects to other hosts.
            // With a key, only follow redirects within the source's own origin; anything else
            // stops and surfaces as an error, so a key is never sent to a host it wasn't meant
            // for. Without a key (downloads from a source's CDN) HTTPS redirects are followed.
            .redirect(reqwest::redirect::Policy::custom(move |attempt| {
                let target = attempt.url();
                let same_origin = target.scheme() == origin.scheme()
                    && target.host_str() == origin.host_str()
                    && target.port_or_known_default() == origin.port_or_known_default();
                if attempt.previous().len() >= 5 {
                    attempt.error("too many redirects")
                } else if same_origin || (keyless && target.scheme() == "https") {
                    attempt.follow()
                } else {
                    attempt.stop()
                }
            }))
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(30))
            .build()
            .map_err(|e| SourceError::Network(e.to_string()))?;
        Ok(Self {
            client,
            base_url,
            policy,
            auth,
            auth_prefix: "",
            extra: Vec::new(),
            recent: Arc::new(Mutex::new(VecDeque::new())),
        })
    }

    /// Writes `prefix` before the key in the auth header, for schemes like `Bearer <key>`.
    #[must_use]
    pub fn with_auth_prefix(mut self, prefix: &'static str) -> Self {
        self.auth_prefix = prefix;
        self
    }

    /// The key, for downloads from this client's own origin (see
    /// [`DownloadAuth`](crate::download::DownloadAuth)).
    pub(crate) fn download_auth(&self) -> Option<crate::download::DownloadAuth> {
        let (header, key) = self.auth.as_ref()?;
        crate::download::DownloadAuth::new(
            &self.base_url,
            header.clone(),
            Secret::new(format!("{}{}", self.auth_prefix, key.expose())),
        )
    }

    /// Sends `name: value` with every request.
    #[must_use]
    pub fn with_header(mut self, name: &'static str, value: &'static str) -> Self {
        self.extra.push((
            HeaderName::from_static(name),
            HeaderValue::from_static(value),
        ));
        self
    }

    /// Whether `url` is under this client's base URL (and so may be fetched with
    /// [`Http::get_json`] by its path).
    #[must_use]
    pub fn path_of<'a>(&self, url: &'a str) -> Option<&'a str> {
        url.strip_prefix(self.base_url.as_str())
            .filter(|rest| rest.starts_with('/'))
    }

    fn secrets(&self) -> Vec<&Secret> {
        self.auth.iter().map(|(_, s)| s).collect()
    }

    fn clean(&self, text: &str) -> String {
        redact(text, &self.secrets())
    }

    /// Waits only if `burst` requests already started within the last `window` (a rolling
    /// window). Waiters queue on the lock, so they go out in order as slots free up.
    async fn pace(&self) {
        let burst = usize::try_from(self.policy.burst.max(1)).unwrap_or(usize::MAX);
        let window = self.policy.window;
        let mut recent = self.recent.lock().await;
        while recent.front().is_some_and(|t| t.elapsed() >= window) {
            recent.pop_front();
        }
        if recent.len() >= burst
            && let Some(oldest) = recent.pop_front()
        {
            let elapsed = oldest.elapsed();
            if elapsed < window {
                tokio::time::sleep(window - elapsed).await;
            }
        }
        recent.push_back(Instant::now());
    }

    fn backoff(&self, attempt: u32, retry_after: Option<Duration>) -> Duration {
        let exponential = self
            .policy
            .base_backoff
            .saturating_mul(2_u32.saturating_pow(attempt.saturating_sub(1)));
        retry_after
            .unwrap_or(exponential)
            .min(self.policy.max_backoff)
    }

    /// GET `path` and decode JSON.
    ///
    /// # Errors
    ///
    /// See [`SourceError`]; messages never contain the key.
    pub async fn get_json<T: DeserializeOwned>(&self, path: &str) -> Result<T, SourceError> {
        self.send(Method::GET, path, None).await
    }

    /// POST a JSON body to `path` and decode JSON.
    ///
    /// # Errors
    ///
    /// See [`SourceError`]; messages never contain the key.
    pub async fn post_json<T: DeserializeOwned>(
        &self,
        path: &str,
        body: &serde_json::Value,
    ) -> Result<T, SourceError> {
        self.send(Method::POST, path, Some(body)).await
    }

    async fn send<T: DeserializeOwned>(
        &self,
        method: Method,
        path: &str,
        body: Option<&serde_json::Value>,
    ) -> Result<T, SourceError> {
        let url = format!("{}/{}", self.base_url, path.trim_start_matches('/'));
        let mut attempt = 0;
        loop {
            attempt += 1;
            self.pace().await;
            let mut request = self.client.request(method.clone(), &url);
            if let Some((header, key)) = &self.auth {
                request = request.header(
                    header.clone(),
                    format!("{}{}", self.auth_prefix, key.expose()),
                );
            }
            for (name, value) in &self.extra {
                request = request.header(name.clone(), value.clone());
            }
            if let Some(json) = body {
                request = request.json(json);
            }
            let response = match request.send().await {
                Ok(r) => r,
                Err(e)
                    if attempt < self.policy.max_attempts && (e.is_timeout() || e.is_connect()) =>
                {
                    tokio::time::sleep(self.backoff(attempt, None)).await;
                    continue;
                }
                Err(e) => return Err(SourceError::Network(self.clean(&e.to_string()))),
            };
            let status = response.status();
            if status.is_success() {
                let bytes = response
                    .bytes()
                    .await
                    .map_err(|e| SourceError::Network(self.clean(&e.to_string())))?;
                return serde_json::from_slice(&bytes)
                    .map_err(|e| SourceError::Decode(self.clean(&e.to_string())));
            }
            // GitHub answers an exhausted quota with 403 and `X-RateLimit-Remaining: 0`; the
            // quota resets within the hour, too long to wait here.
            if status == StatusCode::FORBIDDEN
                && response
                    .headers()
                    .get("x-ratelimit-remaining")
                    .is_some_and(|v| v.as_bytes() == b"0")
            {
                return Err(SourceError::RateLimited);
            }
            let retryable = status == StatusCode::TOO_MANY_REQUESTS || status.is_server_error();
            if retryable && attempt < self.policy.max_attempts {
                let retry_after = response
                    .headers()
                    .get(RETRY_AFTER)
                    .and_then(|v| v.to_str().ok())
                    .and_then(|v| v.trim().parse::<u64>().ok())
                    .map(Duration::from_secs);
                tokio::time::sleep(self.backoff(attempt, retry_after)).await;
                continue;
            }
            let detail = response.text().await.unwrap_or_default();
            return Err(SourceError::from_status(status, &self.clean(&detail)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wiremock::matchers::{header, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    const KEY: &str = "test-key-0123456789";

    fn fast() -> Policy {
        Policy {
            burst: 1_000,
            window: Duration::from_millis(1),
            max_attempts: 3,
            base_backoff: Duration::from_millis(5),
            max_backoff: Duration::from_millis(50),
        }
    }

    fn client(server: &MockServer, policy: Policy) -> Http {
        Http::new(
            server.uri(),
            policy,
            Some((HeaderName::from_static("x-api-key"), Secret::new(KEY))),
        )
        .expect("client")
    }

    #[tokio::test]
    async fn sends_key_and_user_agent_and_decodes_json() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/v1/thing"))
            .and(header("x-api-key", KEY))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(serde_json::json!({ "ok": true })),
            )
            .mount(&server)
            .await;
        let value: serde_json::Value = client(&server, fast())
            .get_json("/v1/thing")
            .await
            .expect("ok");
        assert_eq!(value["ok"], true);
        let requests = server.received_requests().await.expect("recorded");
        let ua = requests[0]
            .headers
            .get("user-agent")
            .expect("ua")
            .to_str()
            .expect("ascii");
        assert!(ua.starts_with("Addonium/"), "{ua}");
        assert!(!ua.contains('@'), "no personal data in the User-Agent");
    }

    #[tokio::test]
    async fn retries_429_honouring_retry_after_then_succeeds() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .respond_with(ResponseTemplate::new(429).insert_header("Retry-After", "0"))
            .up_to_n_times(1)
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!(1)))
            .mount(&server)
            .await;
        let value: u32 = client(&server, fast())
            .get_json("/x")
            .await
            .expect("ok after retry");
        assert_eq!(value, 1);
        assert_eq!(server.received_requests().await.expect("recorded").len(), 2);
    }

    #[tokio::test]
    async fn gives_up_after_max_attempts_on_server_errors() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .respond_with(ResponseTemplate::new(503))
            .mount(&server)
            .await;
        let err = client(&server, fast())
            .get_json::<u32>("/x")
            .await
            .expect_err("fails");
        assert!(matches!(err, SourceError::Unavailable(503)), "{err:?}");
        assert_eq!(server.received_requests().await.expect("recorded").len(), 3);
    }

    #[tokio::test]
    async fn maps_auth_and_not_found_without_retrying() {
        let server = MockServer::start().await;
        Mock::given(path("/denied"))
            .respond_with(ResponseTemplate::new(403))
            .mount(&server)
            .await;
        Mock::given(path("/missing"))
            .respond_with(ResponseTemplate::new(404))
            .mount(&server)
            .await;
        let http = client(&server, fast());
        assert!(matches!(
            http.get_json::<u32>("/denied").await,
            Err(SourceError::Unauthorized)
        ));
        assert!(matches!(
            http.get_json::<u32>("/missing").await,
            Err(SourceError::NotFound)
        ));
        assert_eq!(server.received_requests().await.expect("recorded").len(), 2);
    }

    #[tokio::test]
    async fn never_leaks_the_key_in_errors() {
        let server = MockServer::start().await;
        // A misbehaving server that echoes the key back in an error body and in bad JSON.
        Mock::given(path("/echo"))
            .respond_with(ResponseTemplate::new(400).set_body_string(format!("invalid key {KEY}")))
            .mount(&server)
            .await;
        Mock::given(path("/badjson"))
            .respond_with(ResponseTemplate::new(200).set_body_string(format!("not json {KEY}")))
            .mount(&server)
            .await;
        let http = client(&server, fast());
        for path in ["/echo", "/badjson"] {
            let err = http.get_json::<u32>(path).await.expect_err("fails");
            assert!(!err.to_string().contains(KEY), "{path}: {err}");
            assert!(!format!("{err:?}").contains(KEY), "{path}: {err:?}");
        }
    }

    #[tokio::test]
    async fn never_follows_a_redirect_to_another_host() {
        let source = MockServer::start().await;
        let elsewhere = MockServer::start().await;
        Mock::given(path("/leak"))
            .respond_with(
                ResponseTemplate::new(302)
                    .insert_header("Location", format!("{}/steal", elsewhere.uri())),
            )
            .mount(&source)
            .await;
        Mock::given(path("/steal"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!(0)))
            .mount(&elsewhere)
            .await;
        let err = client(&source, fast())
            .get_json::<u32>("/leak")
            .await
            .expect_err("redirect refused");
        assert!(
            matches!(err, SourceError::Unexpected { status: 302, .. }),
            "{err:?}"
        );
        assert!(
            elsewhere
                .received_requests()
                .await
                .expect("recorded")
                .is_empty(),
            "the other host must never be contacted, let alone receive the key"
        );
    }

    #[tokio::test]
    async fn an_exhausted_quota_is_rate_limiting_not_a_bad_key() {
        let server = MockServer::start().await;
        Mock::given(path("/quota"))
            .respond_with(ResponseTemplate::new(403).insert_header("x-ratelimit-remaining", "0"))
            .mount(&server)
            .await;
        Mock::given(path("/denied"))
            .respond_with(ResponseTemplate::new(403).insert_header("x-ratelimit-remaining", "41"))
            .mount(&server)
            .await;
        let http = client(&server, fast());
        assert_eq!(
            http.get_json::<u32>("/quota").await,
            Err(SourceError::RateLimited)
        );
        assert_eq!(
            http.get_json::<u32>("/denied").await,
            Err(SourceError::Unauthorized)
        );
    }

    #[tokio::test]
    async fn sends_extra_headers_and_knows_its_own_urls() {
        let server = MockServer::start().await;
        Mock::given(path("/v"))
            .and(header("x-api-version", "2"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!(1)))
            .mount(&server)
            .await;
        let http = client(&server, fast()).with_header("x-api-version", "2");
        assert_eq!(http.get_json::<u32>("/v").await, Ok(1));
        let own = format!("{}/a/b", server.uri());
        assert_eq!(http.path_of(&own), Some("/a/b"));
        assert_eq!(http.path_of("https://elsewhere.example/a/b"), None);
        assert_eq!(http.path_of(&format!("{}evil/a", server.uri())), None);
    }

    #[tokio::test]
    async fn follows_redirects_within_the_same_source() {
        let source = MockServer::start().await;
        Mock::given(path("/old"))
            .respond_with(
                ResponseTemplate::new(301)
                    .insert_header("Location", format!("{}/new", source.uri())),
            )
            .mount(&source)
            .await;
        Mock::given(path("/new"))
            .and(header("x-api-key", KEY))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!(7)))
            .mount(&source)
            .await;
        assert_eq!(
            client(&source, fast())
                .get_json::<u32>("/old")
                .await
                .expect("followed"),
            7
        );
    }

    #[tokio::test]
    async fn bursts_up_to_the_limit_then_waits_for_the_window() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!(0)))
            .mount(&server)
            .await;
        let policy = Policy {
            burst: 3,
            window: Duration::from_millis(300),
            ..fast()
        };
        let http = client(&server, policy);
        let started = Instant::now();
        // Three at once: within the burst, so concurrent and quick.
        let calls = (0..3).map(|_| http.get_json::<u32>("/x"));
        for result in futures_util::future::join_all(calls).await {
            result.expect("ok");
        }
        assert!(
            started.elapsed() < Duration::from_millis(250),
            "the burst went out at once: {:?}",
            started.elapsed()
        );
        // The fourth must wait for the window.
        http.get_json::<u32>("/x").await.expect("ok");
        assert!(
            started.elapsed() >= Duration::from_millis(300),
            "{:?}",
            started.elapsed()
        );
    }
}
