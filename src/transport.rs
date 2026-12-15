//! HTTP plumbing: pacing, retries on 429/503, status mapping and cookie handling.

use std::sync::Mutex;
use std::time::Duration;

use reqwest::header::{self, HeaderMap, HeaderValue};
use reqwest::{Method, StatusCode};
#[cfg(feature = "write")]
use serde::Serialize;
use serde::de::DeserializeOwned;
use tokio::time::Instant;
use url::Url;

use crate::error::{Error, Result};
use crate::session::Session;

/// Tuning for how politely the client talks to Substack.
#[derive(Debug, Clone)]
pub(crate) struct Pacing {
    pub min_delay: Duration,
    pub max_retries: u32,
    pub max_retry_wait: Duration,
    pub initial_backoff: Duration,
}

impl Default for Pacing {
    fn default() -> Self {
        Pacing {
            min_delay: Duration::from_millis(250),
            max_retries: 3,
            max_retry_wait: Duration::from_secs(120),
            initial_backoff: Duration::from_secs(1),
        }
    }
}

#[derive(Debug)]
pub(crate) struct Transport {
    http: reqwest::Client,
    cookie: Option<HeaderValue>,
    /// Hosts other than `substack.com` and its subdomains that may receive the cookie.
    extra_trusted_host: Option<String>,
    pacing: Pacing,
    next_slot: Mutex<Option<Instant>>,
}

impl Transport {
    pub(crate) fn new(
        http: reqwest::Client,
        session: Option<Session>,
        extra_trusted_host: Option<String>,
        pacing: Pacing,
    ) -> Result<Self> {
        let cookie = session
            .map(|session| {
                let mut value = HeaderValue::from_str(&session.header_value()).map_err(|_| {
                    Error::InvalidUrl("session cookie has invalid characters".into())
                })?;
                value.set_sensitive(true);
                Ok::<_, Error>(value)
            })
            .transpose()?;
        Ok(Transport {
            http,
            cookie,
            extra_trusted_host,
            pacing,
            next_slot: Mutex::new(None),
        })
    }

    pub(crate) fn has_session(&self) -> bool {
        self.cookie.is_some()
    }

    pub(crate) async fn get<T: DeserializeOwned>(
        &self,
        url: Url,
        query: &[(&str, String)],
    ) -> Result<T> {
        let response = self.send(Method::GET, &url, query, None).await?;
        decode(response, &url).await
    }

    #[cfg(feature = "write")]
    pub(crate) async fn post<T: DeserializeOwned, B: Serialize + ?Sized>(
        &self,
        url: Url,
        body: &B,
    ) -> Result<T> {
        let body = serde_json::to_vec(body).map_err(Error::Encode)?;
        let response = self
            .send(Method::POST, &url, &[], Some(body.into()))
            .await?;
        decode(response, &url).await
    }

    /// Wait until this request's turn so calls are spaced by `min_delay`.
    async fn wait_for_slot(&self) {
        let delay = self.pacing.min_delay;
        if delay.is_zero() {
            return;
        }
        let start = {
            let mut next = self.next_slot.lock().unwrap_or_else(|e| e.into_inner());
            let now = Instant::now();
            let start = match *next {
                Some(t) if t > now => t,
                _ => now,
            };
            *next = Some(start + delay);
            start
        };
        tokio::time::sleep_until(start).await;
    }

    fn cookie_allowed(&self, url: &Url) -> bool {
        let Some(host) = url.host_str() else {
            return false;
        };
        host == "substack.com"
            || host.ends_with(".substack.com")
            || self.extra_trusted_host.as_deref() == Some(host)
    }

    async fn send(
        &self,
        method: Method,
        url: &Url,
        query: &[(&str, String)],
        body: Option<bytes::Bytes>,
    ) -> Result<reqwest::Response> {
        let cookie = self.cookie.as_ref().filter(|_| self.cookie_allowed(url));
        let mut attempt = 0u32;
        loop {
            self.wait_for_slot().await;
            let mut req = self.http.request(method.clone(), url.clone()).query(query);
            if let Some(value) = cookie {
                req = req.header(header::COOKIE, value.clone());
            }
            if let Some(b) = &body {
                req = req
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(b.clone());
            }
            tracing::debug!(method = %method, url = %display_url(url), attempt, "substack request");
            let resp = req.send().await?;
            let status = resp.status();

            if status == StatusCode::TOO_MANY_REQUESTS || status == StatusCode::SERVICE_UNAVAILABLE
            {
                let retry_after = parse_retry_after(resp.headers());
                if attempt >= self.pacing.max_retries {
                    return Err(if status == StatusCode::TOO_MANY_REQUESTS {
                        Error::RateLimited { retry_after }
                    } else {
                        Error::Api {
                            status: status.as_u16(),
                            url: display_url(url),
                            message: "service unavailable".into(),
                        }
                    });
                }
                let backoff = self.pacing.initial_backoff * 2u32.saturating_pow(attempt);
                let wait = retry_after.unwrap_or(backoff);
                if wait > self.pacing.max_retry_wait {
                    return Err(Error::RateLimited { retry_after });
                }
                tracing::warn!(url = %display_url(url), ?wait, status = status.as_u16(), "backing off before retry");
                tokio::time::sleep(wait).await;
                attempt += 1;
                continue;
            }

            return Ok(resp);
        }
    }
}

async fn decode<T: DeserializeOwned>(resp: reqwest::Response, url: &Url) -> Result<T> {
    let status = resp.status();
    let bytes = resp.bytes().await?;
    if !status.is_success() {
        return Err(map_status(status, display_url(url), &bytes));
    }
    // Some write endpoints answer with an empty body; read that as `null`.
    let body: &[u8] = if bytes.iter().all(u8::is_ascii_whitespace) {
        b"null"
    } else {
        &bytes
    };
    serde_json::from_slice(body).map_err(|source| Error::Decode {
        url: display_url(url),
        source,
    })
}

/// URL without its query string, safe to put in errors and logs.
fn display_url(url: &Url) -> String {
    url[..url::Position::AfterPath].to_owned()
}

fn map_status(status: StatusCode, url: String, body: &[u8]) -> Error {
    match status {
        StatusCode::NOT_FOUND => Error::NotFound(url),
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => Error::Unauthorized {
            status: status.as_u16(),
            url,
        },
        _ => Error::Api {
            status: status.as_u16(),
            url,
            message: error_message(body),
        },
    }
}

/// Pull a human-readable message out of the error bodies Substack sends.
fn error_message(body: &[u8]) -> String {
    let parsed: Option<serde_json::Value> = serde_json::from_slice(body).ok();
    let from_json = parsed.as_ref().and_then(|v| {
        v.get("error")
            .and_then(|e| e.as_str())
            .or_else(|| v.pointer("/errors/0/msg").and_then(|e| e.as_str()))
            .or_else(|| v.get("message").and_then(|e| e.as_str()))
            .map(str::to_owned)
    });
    let msg = from_json.unwrap_or_else(|| String::from_utf8_lossy(body).into_owned());
    let msg = msg.trim();
    if msg.chars().count() > 300 {
        let cut: String = msg.chars().take(300).collect();
        format!("{cut}…")
    } else {
        msg.to_owned()
    }
}

/// `Retry-After` as either delta-seconds or an HTTP date.
fn parse_retry_after(headers: &HeaderMap) -> Option<Duration> {
    let raw = headers.get(header::RETRY_AFTER)?.to_str().ok()?.trim();
    if let Ok(secs) = raw.parse::<u64>() {
        return Some(Duration::from_secs(secs));
    }
    let when = chrono::DateTime::parse_from_rfc2822(raw).ok()?;
    let delta = when.with_timezone(&chrono::Utc)
        - chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now());
    Some(delta.to_std().unwrap_or(Duration::ZERO))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn headers(v: &str) -> HeaderMap {
        let mut h = HeaderMap::new();
        h.insert(header::RETRY_AFTER, HeaderValue::from_str(v).unwrap());
        h
    }

    #[test]
    fn retry_after_seconds() {
        assert_eq!(
            parse_retry_after(&headers("7")),
            Some(Duration::from_secs(7))
        );
    }

    #[test]
    fn retry_after_date_in_the_past_is_zero() {
        assert_eq!(
            parse_retry_after(&headers("Wed, 21 Oct 2015 07:28:00 GMT")),
            Some(Duration::ZERO)
        );
    }

    #[test]
    fn retry_after_garbage_is_ignored() {
        assert_eq!(parse_retry_after(&headers("soon")), None);
    }

    #[test]
    fn error_message_variants() {
        assert_eq!(
            error_message(br#"{"error":"profile not found"}"#),
            "profile not found"
        );
        assert_eq!(
            error_message(br#"{"errors":[{"msg":"Invalid value"}]}"#),
            "Invalid value"
        );
        assert_eq!(error_message(b"Not authorized"), "Not authorized");
    }

    #[test]
    fn display_url_drops_query() {
        let u = Url::parse("https://example.substack.com/api/v1/archive?cursor=abc").unwrap();
        assert_eq!(
            display_url(&u),
            "https://example.substack.com/api/v1/archive"
        );
    }

    #[test]
    fn cookie_only_goes_to_substack_hosts() {
        let t = Transport::new(
            reqwest::Client::new(),
            Some(Session::new("x")),
            None,
            Pacing::default(),
        )
        .unwrap();
        let ok = |s: &str| t.cookie_allowed(&Url::parse(s).unwrap());
        assert!(ok("https://substack.com/api/v1/x"));
        assert!(ok("https://news.substack.com/api/v1/x"));
        assert!(!ok("https://www.example.com/api/v1/x"));
        assert!(!ok("https://substack.com.evil.example/api"));
        assert!(!ok("https://notsubstack.com/api"));
    }
}
