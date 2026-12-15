//! Keep JavaScript handles within a single Workers future. The shared retry
//! loop only needs the status, two response headers and the body.
use super::*;
use futures_util::future::{Either, select};
use worker::{
    AbortController, Date, Delay, Fetch, Request, RequestInit, RequestRedirect, send::SendFuture,
};

#[derive(Debug)]
pub(crate) struct Client {
    user_agent: String,
    timeout: Duration,
}
pub(super) type Response = http::Response<bytes::Bytes>;

pub(crate) fn build(user_agent: String, timeout: Duration) -> Result<Client> {
    Ok(Client {
        user_agent,
        timeout,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Instant(Duration);
impl Instant {
    pub(super) fn now() -> Self {
        Self(Duration::from_millis(Date::now().as_millis()))
    }
    pub(super) fn checked_add(self, delay: Duration) -> Option<Self> {
        self.0.checked_add(delay).map(Self)
    }
}
impl std::ops::Add<Duration> for Instant {
    type Output = Self;
    fn add(self, delay: Duration) -> Self {
        Self(self.0.saturating_add(delay))
    }
}
pub(super) async fn sleep_until(deadline: Instant) {
    let delay = deadline.0.saturating_sub(Instant::now().0);
    SendFuture::new(Delay::from(delay)).await
}
pub(super) fn utc_now() -> chrono::DateTime<chrono::Utc> {
    chrono::DateTime::from_timestamp_millis(Date::now().as_millis() as i64).unwrap()
}
pub(super) async fn bytes(resp: Response) -> Result<bytes::Bytes> {
    Ok(resp.into_body())
}

// Dropping the Rust future alone does not cancel the JavaScript promise.
struct AbortOnDrop(Option<AbortController>);

impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        if let Some(controller) = self.0.take() {
            controller.abort();
        }
    }
}

pub(super) async fn send(
    http: &Client,
    method: &Method,
    url: &Url,
    query: &[(&str, String)],
    cookie: Option<&HeaderValue>,
    body: Option<&bytes::Bytes>,
) -> Result<Response> {
    SendFuture::new(async {
        let controller = AbortController::default();
        let signal = controller.signal();
        let mut guard = AbortOnDrop(Some(controller));
        let fetch = async {
            let mut url = url.clone();
            if !query.is_empty() {
                url.query_pairs_mut()
                    .extend_pairs(query.iter().map(|(k, v)| (*k, v)));
            }
            let mut init = RequestInit::new();
            // Never let Fetch forward a Cookie to a redirect destination.
            init.with_redirect(RequestRedirect::Manual)
                .with_method(match *method {
                    Method::HEAD => worker::Method::Head,
                    Method::POST => worker::Method::Post,
                    _ => worker::Method::Get,
                });
            init.headers.set("User-Agent", &http.user_agent)?;
            if let Some(value) = cookie {
                init.headers.set(
                    "Cookie",
                    value
                        .to_str()
                        .map_err(|_| worker::Error::RustError("invalid cookie".into()))?,
                )?;
            }
            if let Some(data) = body {
                init.headers.set("Content-Type", "application/json")?;
                init.with_body(Some(worker::js_sys::Uint8Array::from(data.as_ref()).into()));
            }
            let request = Request::new_with_init(url.as_str(), &init)?;
            let mut resp = Fetch::Request(request).send_with_signal(&signal).await?;
            let mut out = http::Response::builder().status(resp.status_code());
            for name in ["location", "retry-after"] {
                if let Some(v) = resp.headers().get(name)? {
                    out = out.header(name, v);
                }
            }
            let data = if *method == Method::HEAD || matches!(resp.status_code(), 429 | 503) {
                if let worker::ResponseBody::Stream(stream) = resp.body() {
                    // A rejected cancellation must not mask the retry status.
                    let _ = worker::wasm_bindgen_futures::JsFuture::from(stream.cancel()).await;
                }
                Vec::new()
            } else {
                resp.bytes().await?
            };
            out.body(data.into())
                .map_err(|_| worker::Error::RustError("invalid response".into()))
        };
        match select(std::pin::pin!(fetch), Box::pin(Delay::from(http.timeout))).await {
            Either::Left((result, _)) => {
                guard.0 = None;
                result.map_err(|_| Error::Transport("fetch failed"))
            }
            Either::Right(_) => Err(Error::Transport("request timed out")),
        }
    })
    .await
}
