//! The client and its builder.

use std::sync::Arc;
use std::time::Duration;

use serde::Deserialize;
use serde_json::Value;
use url::Url;

use crate::error::{Error, Result};
use crate::models::{Comment, Note, Post, Profile, PublicationSummary, ReplyBranch};
use crate::pagination::{Page, Paginated, cursor_stream};
use crate::publication::{ArchiveQuery, Publication};
use crate::session::Session;
use crate::transport::{Pacing, Transport};

const DEFAULT_BASE: &str = "https://substack.com";
const DEFAULT_USER_AGENT: &str = concat!(
    env!("CARGO_PKG_NAME"),
    "/",
    env!("CARGO_PKG_VERSION"),
    " (+",
    env!("CARGO_PKG_REPOSITORY"),
    ")"
);

/// Configures and builds a [`Client`].
///
/// ```
/// use std::time::Duration;
/// use substack_client::Client;
///
/// let client = Client::builder()
///     .min_delay(Duration::from_millis(500))
///     .max_retries(5)
///     .build()?;
/// # Ok::<(), substack_client::Error>(())
/// ```
#[derive(Debug, Clone)]
pub struct ClientBuilder {
    session: Option<Session>,
    user_agent: String,
    timeout: Duration,
    pacing: Pacing,
    base_url: String,
}

impl Default for ClientBuilder {
    fn default() -> Self {
        ClientBuilder {
            session: None,
            user_agent: DEFAULT_USER_AGENT.to_owned(),
            timeout: Duration::from_secs(30),
            pacing: Pacing::default(),
            base_url: DEFAULT_BASE.to_owned(),
        }
    }
}

impl ClientBuilder {
    /// Sign in with your own session cookie. Calls that read your account's
    /// data, and all write calls, need one. See the README for how to find it.
    ///
    /// The cookie is only ever sent to `substack.com` and `*.substack.com`
    /// (plus the host given to [`ClientBuilder::base_url`]). It is never
    /// logged.
    pub fn session(mut self, session: Session) -> Self {
        self.session = Some(session);
        self
    }

    /// Minimum time between the start of two requests. Defaults to 250 ms.
    /// The delay is shared by every clone of the client.
    pub fn min_delay(mut self, delay: Duration) -> Self {
        self.pacing.min_delay = delay;
        self
    }

    /// How many times to retry a request that got HTTP 429 or 503. Defaults to 3.
    pub fn max_retries(mut self, retries: u32) -> Self {
        self.pacing.max_retries = retries;
        self
    }

    /// The longest `Retry-After` the client will wait out. A longer request
    /// from Substack fails at once with the original status. Defaults to 120 s.
    pub fn max_retry_wait(mut self, wait: Duration) -> Self {
        self.pacing.max_retry_wait = wait;
        self
    }

    /// First backoff when Substack sends 429 without `Retry-After`. It doubles
    /// on each retry. Defaults to 1 s.
    pub fn initial_backoff(mut self, backoff: Duration) -> Self {
        self.pacing.initial_backoff = backoff;
        self
    }

    /// Per-request timeout. Defaults to 30 s.
    pub fn timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    /// Replace the `User-Agent` header.
    pub fn user_agent(mut self, user_agent: impl Into<String>) -> Self {
        self.user_agent = user_agent.into();
        self
    }

    /// Send account-wide calls to another host instead of `https://substack.com`.
    /// Meant for tests against a local mock server.
    pub fn base_url(mut self, url: impl Into<String>) -> Self {
        self.base_url = url.into();
        self
    }

    /// Build the client.
    pub fn build(self) -> Result<Client> {
        let base =
            Url::parse(&self.base_url).map_err(|_| Error::InvalidUrl(self.base_url.clone()))?;
        let extra_host = base
            .host_str()
            .map(str::to_ascii_lowercase)
            .filter(|h| h != "substack.com");
        let http = reqwest::Client::builder()
            .user_agent(self.user_agent)
            .timeout(self.timeout)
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
            .build()?;
        let transport = Transport::new(http, self.session, extra_host, self.pacing)?;
        Ok(Client {
            inner: Arc::new(Inner { transport, base }),
        })
    }
}

#[derive(Debug)]
struct Inner {
    transport: Transport,
    base: Url,
}

/// An async client for Substack's web API.
///
/// Cloning is cheap and clones share one connection pool and one request pace.
#[derive(Debug, Clone)]
pub struct Client {
    inner: Arc<Inner>,
}

impl Client {
    /// A client without a session, for public data only.
    pub fn new() -> Result<Self> {
        ClientBuilder::default().build()
    }

    /// Start configuring a client.
    pub fn builder() -> ClientBuilder {
        ClientBuilder::default()
    }

    /// Whether this client was built with a session cookie.
    pub fn is_signed_in(&self) -> bool {
        self.inner.transport.has_session()
    }

    pub(crate) fn transport(&self) -> &Transport {
        &self.inner.transport
    }

    pub(crate) fn api(&self, path: &str) -> Result<Url> {
        join(&self.inner.base, path)
    }

    pub(crate) fn require_session(&self) -> Result<()> {
        if self.is_signed_in() {
            Ok(())
        } else {
            Err(Error::MissingSession)
        }
    }

    /// A handle on one publication.
    ///
    /// `address` may be a subdomain (`"example"`), a host
    /// (`"example.substack.com"`, `"www.example.com"`) or a full URL.
    pub fn publication(&self, address: &str) -> Result<Publication> {
        Publication::new(self.clone(), address)
    }

    /// A profile by handle, with or without the leading `@`.
    pub async fn profile(&self, handle: &str) -> Result<Profile> {
        let handle = handle.trim().trim_start_matches('@');
        if handle.is_empty() || handle.contains('/') {
            return Err(Error::NotFound(format!("profile `{handle}`")));
        }
        let url = self.api(&format!("/api/v1/user/{handle}/public_profile"))?;
        self.transport().get(url, &[]).await
    }

    /// A profile by numeric user id.
    ///
    /// Resolve the handle from the profile redirect, falling back to public
    /// activity when the redirect is missing or has an unfamiliar format.
    pub async fn profile_by_id(&self, user_id: u64) -> Result<Profile> {
        let url = self.api(&format!("/profile/{user_id}"))?;
        if let Some(target) = self.transport().head_location(url).await?
            && let Some(handle) = target.path().trim_end_matches('/').strip_prefix("/@")
            && !handle.is_empty()
            && !handle.contains('/')
        {
            return self.profile(handle).await;
        }
        #[derive(Deserialize)]
        struct Feed {
            #[serde(default)]
            items: Vec<FeedItem>,
        }
        let url = self.api(&format!("/api/v1/reader/feed/profile/{user_id}"))?;
        let page: Feed = self.transport().get(url, &[]).await?;
        let handle = page
            .items
            .iter()
            .find_map(|item| item.handle_for(user_id))
            .ok_or_else(|| Error::NotFound(format!("profile for user {user_id}")))?;
        self.profile(&handle).await
    }

    /// The posts of a profile's main publication, newest first.
    pub fn profile_posts(&self, profile: &Profile, query: ArchiveQuery) -> Result<Paginated<Post>> {
        let publication = profile
            .primary_publication
            .as_ref()
            .ok_or_else(|| Error::NotFound(format!("publication of @{}", profile.handle)))?;
        let address = publication_address(publication)
            .ok_or_else(|| Error::NotFound(format!("address of publication {}", publication.id)))?;
        Ok(self.publication(&address)?.posts(query))
    }

    /// A post by numeric id, on any publication.
    pub async fn post(&self, post_id: u64) -> Result<Post> {
        #[derive(Deserialize)]
        struct Envelope {
            post: Post,
            #[serde(default)]
            publication: Option<PublicationSummary>,
        }
        let url = self.api(&format!("/api/v1/posts/by-id/{post_id}"))?;
        let env: Envelope = self.transport().get(url, &[]).await?;
        let mut post = env.post;
        if post.publication.is_none() {
            post.publication = env.publication;
        }
        Ok(post)
    }

    /// A note by id.
    pub async fn note(&self, note_id: u64) -> Result<Note> {
        let item: ReaderItem<Note> = self.reader_comment(note_id).await?;
        Ok(item.comment)
    }

    /// A single comment by id, on a post or in a note thread.
    pub async fn comment(&self, comment_id: u64) -> Result<Comment> {
        let item: ReaderItem<Comment> = self.reader_comment(comment_id).await?;
        Ok(item.comment)
    }

    async fn reader_comment<T: for<'de> Deserialize<'de>>(&self, id: u64) -> Result<ReaderItem<T>> {
        #[derive(Deserialize)]
        struct Envelope<T> {
            item: ReaderItem<T>,
        }
        let url = self.api(&format!("/api/v1/reader/comment/{id}"))?;
        let env: Envelope<T> = self.transport().get(url, &[]).await?;
        Ok(env.item)
    }

    /// Replies to a note or comment, one branch per direct reply.
    pub fn replies(&self, comment_id: u64) -> Paginated<ReplyBranch> {
        let client = self.clone();
        cursor_stream(move |cursor| {
            let client = client.clone();
            async move {
                #[derive(Deserialize)]
                struct Envelope {
                    #[serde(default, rename = "commentBranches")]
                    branches: Vec<ReplyBranch>,
                    #[serde(default, rename = "nextCursor")]
                    next_cursor: Option<String>,
                }
                let url = client.api(&format!("/api/v1/reader/comment/{comment_id}/replies"))?;
                let query: Vec<(&str, String)> =
                    cursor.into_iter().map(|c| ("cursor", c)).collect();
                let env: Envelope = client.transport().get(url, &query).await?;
                Ok(Page {
                    items: env.branches,
                    next_cursor: env.next_cursor,
                })
            }
        })
    }

    /// A user's notes, newest first.
    pub fn notes(&self, user_id: u64) -> Paginated<Note> {
        use futures_util::{StreamExt, TryStreamExt};

        let client = self.clone();
        // Advance the cursor using the raw page, even if every item is a post.
        cursor_stream(move |cursor| {
            let client = client.clone();
            async move { client.notes_page(user_id, cursor).await }
        })
        .try_filter_map(|item| std::future::ready(Ok(item.comment)))
        .boxed()
    }

    async fn notes_page(&self, user_id: u64, cursor: Option<String>) -> Result<Page<NoteItem>> {
        #[derive(Deserialize)]
        struct Envelope {
            #[serde(default)]
            items: Vec<NoteItem>,
            #[serde(default, rename = "nextCursor")]
            next_cursor: Option<String>,
        }
        let url = self.api(&format!("/api/v1/reader/feed/profile/{user_id}"))?;
        let mut query = vec![("types", "note".to_owned())];
        if let Some(cursor) = cursor {
            query.push(("cursor", cursor));
        }
        let env: Envelope = self.transport().get(url, &query).await?;
        Ok(Page {
            items: env.items,
            next_cursor: env.next_cursor,
        })
    }

    /// The signed-in user's own profile. Needs a session.
    pub async fn own_profile(&self) -> Result<Profile> {
        self.require_session()?;
        let url = self.api("/api/v1/user/profile/self")?;
        let raw: Value = self.transport().get(url.clone(), &[]).await?;
        let handle = raw
            .get("handle")
            .or_else(|| raw.get("slug"))
            .and_then(Value::as_str)
            .filter(|h| !h.is_empty());
        match handle {
            Some(h) => self.profile(h).await,
            None => serde_json::from_value(raw).map_err(|source| Error::Decode {
                url: url.to_string(),
                source,
            }),
        }
    }

    /// Check that Substack accepts the session. Returns `Ok(false)` when there
    /// is no session or Substack rejects it; other failures are errors.
    pub async fn test_connectivity(&self) -> Result<bool> {
        if !self.is_signed_in() {
            return Ok(false);
        }
        let url = self.api("/api/v1/user/profile/self")?;
        match self
            .transport()
            .get::<serde::de::IgnoredAny>(url, &[])
            .await
        {
            Ok(_) => Ok(true),
            Err(Error::Unauthorized { .. }) => Ok(false),
            Err(e) => Err(e),
        }
    }

    /// User ids of the people the signed-in user follows. Needs a session.
    pub async fn following_ids(&self) -> Result<Vec<u64>> {
        self.require_session()?;
        let url = self.api("/api/v1/feed/following")?;
        let raw: Value = self.transport().get(url, &[]).await?;
        Ok(parse_id_list(&raw))
    }

    /// Profiles of the people the signed-in user follows, fetched one at a
    /// time as you consume the stream. Needs a session.
    pub fn following(&self) -> Paginated<Profile> {
        use futures_util::{StreamExt, TryStreamExt, stream};
        let client = self.clone();
        stream::once(async move {
            let ids = client.following_ids().await?;
            let profiles = stream::iter(ids).then(move |id| {
                let client = client.clone();
                async move { client.profile_by_id(id).await }
            });
            Ok::<_, Error>(profiles)
        })
        .try_flatten()
        .boxed()
    }
}

/// Address to reach a publication summary at, preferring the Substack subdomain.
pub(crate) fn publication_address(p: &PublicationSummary) -> Option<String> {
    p.substack_url().or_else(|| {
        p.custom_domain
            .as_deref()
            .filter(|d| !d.is_empty())
            .map(|d| format!("https://{d}"))
    })
}

pub(crate) fn join(base: &Url, path: &str) -> Result<Url> {
    base.join(path)
        .map_err(|_| Error::InvalidUrl(format!("{base}{path}")))
}

/// Accept `[1, 2]`, `[{"id": 1}]`, `[{"user_id": 1}]` or any of those under a
/// wrapping key.
fn parse_id_list(raw: &Value) -> Vec<u64> {
    let list = match raw {
        Value::Array(a) => a.as_slice(),
        Value::Object(o) => o
            .values()
            .find_map(|v| v.as_array().map(Vec::as_slice))
            .unwrap_or(&[]),
        _ => &[],
    };
    list.iter()
        .filter_map(|v| {
            v.as_u64()
                .or_else(|| v.get("id").and_then(Value::as_u64))
                .or_else(|| v.get("user_id").and_then(Value::as_u64))
        })
        .collect()
}

#[derive(Debug, Deserialize)]
struct ReaderItem<T> {
    comment: T,
}

#[derive(Debug, Deserialize)]
struct NoteItem {
    comment: Option<Note>,
}

#[derive(Debug, Deserialize)]
struct FeedItem {
    #[serde(default)]
    context: Option<FeedContext>,
    #[serde(default)]
    comment: Option<FeedAuthor>,
}

#[derive(Debug, Deserialize)]
struct FeedAuthor {
    user_id: Option<u64>,
    handle: Option<String>,
}

#[derive(Debug, Deserialize)]
struct FeedContext {
    #[serde(default)]
    users: Vec<FeedUser>,
}

#[derive(Debug, Deserialize)]
struct FeedUser {
    id: u64,
    #[serde(default)]
    handle: Option<String>,
}

impl FeedItem {
    fn handle_for(&self, user_id: u64) -> Option<String> {
        let from_context = self.context.as_ref().and_then(|c| {
            c.users
                .iter()
                .find(|u| u.id == user_id)
                .and_then(|u| u.handle.clone())
        });
        from_context
            .or_else(|| {
                self.comment
                    .as_ref()
                    .filter(|n| n.user_id == Some(user_id))
                    .and_then(|n| n.handle.clone())
            })
            .filter(|h| !h.is_empty())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn id_lists_in_several_shapes() {
        assert_eq!(parse_id_list(&json!([1, 2, 3])), vec![1, 2, 3]);
        assert_eq!(
            parse_id_list(&json!([{"id": 4}, {"user_id": 5}])),
            vec![4, 5]
        );
        assert_eq!(parse_id_list(&json!({"users": [6]})), vec![6]);
        assert!(parse_id_list(&json!(null)).is_empty());
    }

    #[test]
    fn user_agent_names_the_crate() {
        assert!(DEFAULT_USER_AGENT.starts_with("substack-client/"));
    }
}
