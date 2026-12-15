use super::*;
pub(crate) use reqwest::{Client, Response};
pub(super) use tokio::time::{Instant, sleep_until};
pub(super) fn utc_now() -> chrono::DateTime<chrono::Utc> {
    std::time::SystemTime::now().into()
}

pub(crate) fn build(user_agent: String, timeout: Duration) -> Result<Client> {
    Ok(reqwest::Client::builder()
        .user_agent(user_agent)
        .timeout(timeout)
        .redirect(reqwest::redirect::Policy::custom(|attempt| {
            if attempt
                .previous()
                .last()
                .is_some_and(|url| url.path().starts_with("/profile/"))
            {
                attempt.stop()
            } else {
                reqwest::redirect::Policy::default().redirect(attempt)
            }
        }))
        .build()?)
}
pub(super) async fn send(
    http: &Client,
    method: &Method,
    url: &Url,
    query: &[(&str, String)],
    cookie: Option<&HeaderValue>,
    body: Option<&bytes::Bytes>,
) -> Result<Response> {
    let mut req = http.request(method.clone(), url.clone()).query(query);
    if let Some(value) = cookie {
        req = req.header(header::COOKIE, value.clone());
    }
    if let Some(b) = body {
        req = req
            .header(header::CONTENT_TYPE, "application/json")
            .body(b.clone());
    }

    Ok(req.send().await?)
}
pub(super) async fn bytes(resp: Response) -> Result<bytes::Bytes> {
    Ok(resp.bytes().await?)
}
