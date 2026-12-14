use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use super::{Extra, PublicationSummary, null_as_default};

/// Who can read a post in full.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum Audience {
    /// Free for everyone.
    Everyone,
    /// Paid subscribers only.
    OnlyPaid,
    /// Founding members only.
    Founding,
    /// Free subscribers (signed-in readers) only.
    OnlyFree,
    /// A value this crate does not know yet.
    #[serde(other)]
    Unknown,
}

/// An author credited on a post.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Byline {
    /// User id.
    pub id: u64,
    /// Display name.
    #[serde(default)]
    pub name: Option<String>,
    /// Profile handle (`substack.com/@handle`).
    #[serde(default)]
    pub handle: Option<String>,
    /// Avatar URL.
    #[serde(default)]
    pub photo_url: Option<String>,
    /// Short bio.
    #[serde(default)]
    pub bio: Option<String>,
}

/// A tag attached to a post.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PostTag {
    /// Tag id. Substack uses UUID strings here.
    #[serde(default)]
    pub id: Option<serde_json::Value>,
    /// Tag name.
    #[serde(default)]
    pub name: Option<String>,
    /// URL slug.
    #[serde(default)]
    pub slug: Option<String>,
}

/// A newsletter post, podcast episode, video or thread.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Post {
    /// Numeric post id.
    pub id: u64,
    /// Id of the publication the post belongs to.
    #[serde(default)]
    pub publication_id: Option<u64>,
    /// Headline.
    #[serde(default, deserialize_with = "null_as_default")]
    pub title: String,
    /// Subheadline.
    #[serde(default)]
    pub subtitle: Option<String>,
    /// URL slug, as in `/p/<slug>`.
    #[serde(default, deserialize_with = "null_as_default")]
    pub slug: String,
    /// Kind of post: `newsletter`, `podcast`, `thread`, `video` and so on.
    #[serde(default, rename = "type")]
    pub kind: Option<String>,
    /// When the post was published.
    #[serde(default)]
    pub post_date: Option<DateTime<Utc>>,
    /// Last edit time. Only present on single-post responses.
    #[serde(default)]
    pub updated_at: Option<DateTime<Utc>>,
    /// Who can read it.
    #[serde(default)]
    pub audience: Option<Audience>,
    /// Public web address.
    #[serde(default)]
    pub canonical_url: Option<String>,
    /// Summary used for previews.
    #[serde(default)]
    pub description: Option<String>,
    /// Opening text, cut short.
    #[serde(default)]
    pub truncated_body_text: Option<String>,
    /// Full HTML body. Paywalled posts only include the free preview unless the
    /// session belongs to a paying subscriber.
    #[serde(default)]
    pub body_html: Option<String>,
    /// Cover image URL.
    #[serde(default)]
    pub cover_image: Option<String>,
    /// Number of words.
    #[serde(default)]
    pub wordcount: Option<u64>,
    /// Total likes.
    #[serde(default)]
    pub reaction_count: Option<u64>,
    /// Top-level comment count.
    #[serde(default)]
    pub comment_count: Option<u64>,
    /// Comment count including replies.
    #[serde(default)]
    pub child_comment_count: Option<u64>,
    /// Restack count.
    #[serde(default)]
    pub restacks: Option<u64>,
    /// Credited authors.
    #[serde(
        default,
        rename = "publishedBylines",
        deserialize_with = "null_as_default"
    )]
    pub bylines: Vec<Byline>,
    /// Tags.
    #[serde(default, rename = "postTags", deserialize_with = "null_as_default")]
    pub tags: Vec<PostTag>,
    /// The publication, when the endpoint includes it (only `post by id` does).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub publication: Option<PublicationSummary>,
    /// Everything else Substack returned.
    #[serde(flatten)]
    pub extra: Extra,
}

impl Post {
    /// `true` when anyone can read the whole post.
    pub fn is_free(&self) -> bool {
        matches!(self.audience, Some(Audience::Everyone) | None)
    }
}
