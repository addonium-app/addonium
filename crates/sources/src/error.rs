//! Errors from source clients. Messages are already redacted when constructed (see `http.rs`).

use reqwest::StatusCode;
use thiserror::Error;

#[derive(Debug, Clone, Error, PartialEq, Eq)]
pub enum SourceError {
    #[error("the source rejected the API key")]
    Unauthorized,
    #[error("not found at the source")]
    NotFound,
    #[error("the source is rate-limiting requests; try again later")]
    RateLimited,
    #[error("the source is unavailable (HTTP {0})")]
    Unavailable(u16),
    #[error("unexpected response from the source (HTTP {status}): {detail}")]
    Unexpected { status: u16, detail: String },
    #[error("network error: {0}")]
    Network(String),
    #[error("couldn't read the source's response: {0}")]
    Decode(String),
}

impl SourceError {
    /// Maps a non-success status. `detail` must already be redacted; it's shortened here.
    #[must_use]
    pub fn from_status(status: StatusCode, detail: &str) -> Self {
        match status.as_u16() {
            401 | 403 => Self::Unauthorized,
            404 => Self::NotFound,
            429 => Self::RateLimited,
            code @ 500..=599 => Self::Unavailable(code),
            code => Self::Unexpected {
                status: code,
                detail: detail.chars().take(200).collect(),
            },
        }
    }
}
