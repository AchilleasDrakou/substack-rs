//! One publication: its archive, posts and comments.

use serde::Deserialize;
use url::Url;

use crate::client::{Client, join};
use crate::error::{Error, Result};
use crate::models::{Comment, Post};
use crate::pagination::{Page, Paginated, cursor_stream};

/// Order of the post archive.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum ArchiveSort {
    /// Newest first.
    #[default]
    New,
    /// Most popular first.
    Top,
}

impl ArchiveSort {
    fn as_str(self) -> &'static str {
        match self {
            ArchiveSort::New => "new",
            ArchiveSort::Top => "top",
        }
    }
}

/// What to fetch from a publication's archive.
///
/// ```
/// use substack_client::{ArchiveQuery, ArchiveSort};
///
/// let q = ArchiveQuery::new().sort(ArchiveSort::Top).search("energy").page_size(25);
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArchiveQuery {
    sort: ArchiveSort,
    search: Option<String>,
    page_size: u32,
}

impl Default for ArchiveQuery {
    fn default() -> Self {
        ArchiveQuery {
            sort: ArchiveSort::New,
            search: None,
            page_size: 25,
        }
    }
}

impl ArchiveQuery {
    /// Newest posts first, 25 per request.
    pub fn new() -> Self {
        Self::default()
    }

    /// Change the order.
    pub fn sort(mut self, sort: ArchiveSort) -> Self {
        self.sort = sort;
        self
    }

    /// Only posts that match a search term.
    pub fn search(mut self, term: impl Into<String>) -> Self {
        let term = term.into();
        self.search = (!term.trim().is_empty()).then_some(term);
        self
    }

    /// Posts per request, from 1 to 25. This changes how many requests are
    /// made, not how many posts the stream yields.
    pub fn page_size(mut self, size: u32) -> Self {
        self.page_size = size.clamp(1, 25);
        self
    }

    fn to_query(&self, cursor: Option<String>) -> Vec<(&'static str, String)> {
        let mut q = vec![
            ("sort", self.sort.as_str().to_owned()),
            ("limit", self.page_size.to_string()),
        ];
        if let Some(s) = &self.search {
            q.push(("search", s.clone()));
        }
        if let Some(c) = cursor {
            q.push(("cursor", c));
        }
        q
    }
}

/// Order of a post's comments.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum CommentSort {
    /// Substack's default ranking.
    #[default]
    Best,
    /// Newest first.
    Newest,
    /// Oldest first.
    Oldest,
}

impl CommentSort {
    fn as_str(self) -> &'static str {
        match self {
            CommentSort::Best => "best_first",
            CommentSort::Newest => "newest_first",
            CommentSort::Oldest => "oldest_first",
        }
    }
}

/// A handle on one publication, from [`Client::publication`].
#[derive(Debug, Clone)]
pub struct Publication {
    client: Client,
    base: Url,
}

impl Publication {
    pub(crate) fn new(client: Client, address: &str) -> Result<Self> {
        Ok(Publication {
            client,
            base: parse_address(address)?,
        })
    }

    /// Signed-in publisher dashboard statistics for the last `days` days.
    pub async fn subscriber_stats(&self, days: u32) -> Result<crate::models::SubscriberStats> {
        self.client.require_session()?;
        let url = self.api("/api/v1/publication/stats/subscribers")?;
        self.client
            .transport()
            .get(url, &[("range", days.to_string())])
            .await
    }

    /// The publication's base URL.
    pub fn url(&self) -> &Url {
        &self.base
    }

    #[cfg(feature = "write")]
    pub(crate) fn client(&self) -> &Client {
        &self.client
    }

    pub(crate) fn api(&self, path: &str) -> Result<Url> {
        join(&self.base, path)
    }

    /// Posts from the archive. Paid posts are included, but with only their
    /// free preview unless your session has access.
    pub fn posts(&self, query: ArchiveQuery) -> Paginated<Post> {
        let this = self.clone();
        cursor_stream(move |cursor| {
            let this = this.clone();
            let query = query.clone();
            async move {
                let url = this.api("/api/v1/archive")?;
                let page: ArchivePage = this
                    .client
                    .transport()
                    .get(url, &query.to_query(cursor))
                    .await?;
                Ok(Page {
                    items: page.posts,
                    next_cursor: page.next_cursor,
                })
            }
        })
    }

    /// Posts that match a search term, newest first.
    pub fn search(&self, term: &str) -> Paginated<Post> {
        self.posts(ArchiveQuery::new().search(term))
    }

    /// One post by its URL slug (the part after `/p/`).
    pub async fn post(&self, slug: &str) -> Result<Post> {
        let slug = slug.trim().trim_matches('/');
        if slug.is_empty() || slug.contains('/') {
            return Err(Error::NotFound(format!("post `{slug}`")));
        }
        let url = self.api(&format!("/api/v1/posts/{slug}"))?;
        self.client.transport().get(url, &[]).await
    }

    /// Every comment on a post, as a tree: replies are in [`Comment::children`].
    pub async fn comments(&self, post_id: u64, sort: CommentSort) -> Result<Vec<Comment>> {
        #[derive(Deserialize)]
        struct Envelope {
            #[serde(default)]
            comments: Vec<Comment>,
        }
        let url = self.api(&format!("/api/v1/post/{post_id}/comments"))?;
        let query = [
            ("all_comments", "true".to_owned()),
            ("sort", sort.as_str().to_owned()),
        ];
        let env: Envelope = self.client.transport().get(url, &query).await?;
        Ok(env.comments)
    }
}

struct ArchivePage {
    posts: Vec<Post>,
    next_cursor: Option<String>,
}

impl<'de> Deserialize<'de> for ArchivePage {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        use serde::de::{
            MapAccess, SeqAccess, Visitor,
            value::{MapAccessDeserializer, SeqAccessDeserializer},
        };

        struct ArchiveVisitor;
        impl<'de> Visitor<'de> for ArchiveVisitor {
            type Value = ArchivePage;

            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("an archive object or a list of posts")
            }

            fn visit_seq<A: SeqAccess<'de>>(self, seq: A) -> Result<ArchivePage, A::Error> {
                Ok(ArchivePage {
                    posts: Vec::deserialize(SeqAccessDeserializer::new(seq))?,
                    next_cursor: None,
                })
            }

            fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<ArchivePage, A::Error> {
                #[derive(Deserialize)]
                struct CursorPage {
                    posts: Vec<Post>,
                    #[serde(rename = "nextCursor")]
                    next_cursor: Option<String>,
                }
                let page = CursorPage::deserialize(MapAccessDeserializer::new(map))?;
                Ok(ArchivePage {
                    posts: page.posts,
                    next_cursor: page.next_cursor,
                })
            }
        }
        deserializer.deserialize_any(ArchiveVisitor)
    }
}

fn parse_address(address: &str) -> Result<Url> {
    let a = address.trim().trim_end_matches('/');
    let invalid = || Error::InvalidUrl(address.to_owned());
    if a.is_empty() {
        return Err(invalid());
    }
    let full = if a.contains("://") {
        a.to_owned()
    } else if a.contains('.') || a.contains(':') {
        format!("https://{a}")
    } else {
        format!("https://{a}.substack.com")
    };
    let mut url = Url::parse(&full).map_err(|_| invalid())?;
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
        return Err(invalid());
    }
    url.set_path("/");
    url.set_query(None);
    url.set_fragment(None);
    Ok(url)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses() {
        let p = |s| parse_address(s).unwrap().to_string();
        assert_eq!(p("example"), "https://example.substack.com/");
        assert_eq!(p("example.substack.com"), "https://example.substack.com/");
        assert_eq!(p("www.example.com/"), "https://www.example.com/");
        assert_eq!(
            p("https://example.substack.com/p/hello"),
            "https://example.substack.com/"
        );
        assert_eq!(p("http://127.0.0.1:8080"), "http://127.0.0.1:8080/");
        assert!(parse_address("").is_err());
        assert!(parse_address("ftp://example.com").is_err());
    }

    #[test]
    fn archive_query_parameters() {
        assert_eq!(ArchiveQuery::new().page_size(0).page_size, 1);
        let q = ArchiveQuery::new()
            .sort(ArchiveSort::Top)
            .search("rust")
            .page_size(500)
            .to_query(Some("abc".into()));
        assert_eq!(
            q,
            vec![
                ("sort", "top".to_owned()),
                ("limit", "25".to_owned()),
                ("search", "rust".to_owned()),
                ("cursor", "abc".to_owned()),
            ]
        );
        assert_eq!(ArchiveQuery::new().search("  ").search, None);
    }
}
