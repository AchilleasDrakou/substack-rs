//! Error type returned by every fallible call in this crate.

use std::time::Duration;

/// Convenience alias for `Result<T, substack_client::Error>`.
pub type Result<T, E = Error> = std::result::Result<T, E>;

/// Everything that can go wrong when talking to Substack.
///
/// Error messages never contain the session cookie.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// The request could not be sent or the connection failed.
    #[error("HTTP transport error: {0}")]
    #[cfg(not(target_arch = "wasm32"))]
    Transport(#[from] reqwest::Error),

    /// A Workers request failed or timed out.
    #[cfg(target_arch = "wasm32")]
    #[error("HTTP transport error: {0}")]
    Transport(&'static str),

    /// The requested resource does not exist (HTTP 404).
    #[error("not found: {0}")]
    NotFound(String),

    /// Substack refused the request (HTTP 401 or 403). The session cookie is
    /// missing, expired, or does not grant access to this resource.
    #[error("not authorized (HTTP {status}) for {url}")]
    Unauthorized {
        /// The HTTP status code, 401 or 403.
        status: u16,
        /// The request URL, without query string.
        url: String,
    },

    /// Substack kept answering 429 Too Many Requests after all retries.
    #[error("rate limited by Substack (retry after {retry_after:?})")]
    RateLimited {
        /// The delay Substack asked for in its last `Retry-After` header.
        retry_after: Option<Duration>,
    },

    /// Any other unsuccessful HTTP status.
    #[error("Substack returned HTTP {status} for {url}: {message}")]
    Api {
        /// The HTTP status code.
        status: u16,
        /// The request URL, without query string.
        url: String,
        /// The error message from the response body, if one could be found.
        message: String,
    },

    /// A write request could not be encoded as JSON.
    #[cfg(feature = "write")]
    #[error("could not encode request body: {0}")]
    Encode(#[source] serde_json::Error),

    /// The response body was not the JSON shape this crate expected. Substack's
    /// web API is unofficial and can change without notice.
    #[error("unexpected response from {url}: {source}")]
    Decode {
        /// The request URL, without query string.
        url: String,
        /// The underlying JSON error.
        #[source]
        source: serde_json::Error,
    },

    /// A publication or base URL could not be parsed.
    #[error("invalid URL `{0}`")]
    InvalidUrl(String),

    /// The call needs a signed-in session, but the client was built without one.
    #[error("this call needs a session cookie; set one with ClientBuilder::session")]
    MissingSession,
}

impl Error {
    /// The HTTP status code behind this error, when there is one.
    pub fn status(&self) -> Option<u16> {
        match self {
            Error::NotFound(_) => Some(404),
            Error::Unauthorized { status, .. } | Error::Api { status, .. } => Some(*status),
            Error::RateLimited { .. } => Some(429),
            #[cfg(not(target_arch = "wasm32"))]
            Error::Transport(e) => e.status().map(|s| s.as_u16()),
            _ => None,
        }
    }

    /// `true` for a 404.
    pub fn is_not_found(&self) -> bool {
        matches!(self, Error::NotFound(_))
    }
}
