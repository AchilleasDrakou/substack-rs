use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use super::{Extra, null_as_default};

/// A comment on a post, or a reply in a note thread.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Comment {
    /// Numeric comment id.
    pub id: u64,
    /// Post the comment belongs to. `None` for replies to notes.
    #[serde(default)]
    pub post_id: Option<u64>,
    /// Publication of that post.
    #[serde(default)]
    pub publication_id: Option<u64>,
    /// Author's user id. Missing on deleted comments.
    #[serde(default)]
    pub user_id: Option<u64>,
    /// Author's display name.
    #[serde(default)]
    pub name: Option<String>,
    /// Author's handle.
    #[serde(default)]
    pub handle: Option<String>,
    /// Plain-text body. `None` when the comment was deleted.
    #[serde(default)]
    pub body: Option<String>,
    /// Rich-text body as a document tree.
    #[serde(default)]
    pub body_json: Option<serde_json::Value>,
    /// When it was written.
    #[serde(default)]
    pub date: Option<DateTime<Utc>>,
    /// When it was last edited.
    #[serde(default)]
    pub edited_at: Option<DateTime<Utc>>,
    /// Likes.
    #[serde(default)]
    pub reaction_count: Option<u64>,
    /// Restacks.
    #[serde(default)]
    pub restacks: Option<u64>,
    /// Number of direct replies.
    #[serde(default)]
    pub children_count: Option<u64>,
    /// Whether the comment was deleted.
    #[serde(default)]
    pub deleted: Option<bool>,
    /// Replies, when the endpoint returns the thread as a tree.
    #[serde(default, deserialize_with = "null_as_default")]
    pub children: Vec<Comment>,
    /// Everything else Substack returned.
    #[serde(flatten)]
    pub extra: Extra,
}

impl Comment {
    /// This comment and every reply below it, depth first.
    pub fn flatten(&self) -> Vec<&Comment> {
        fn collect<'a>(comment: &'a Comment, out: &mut Vec<&'a Comment>) {
            out.push(comment);
            for child in &comment.children {
                collect(child, out);
            }
        }

        let mut out = Vec::with_capacity(1 + self.children.len());
        collect(self, &mut out);
        out
    }
}

/// One direct reply to a comment or note, with the replies below it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReplyBranch {
    /// The direct reply.
    pub comment: Comment,
    /// Replies further down this branch.
    #[serde(
        default,
        rename = "descendantComments",
        deserialize_with = "null_as_default"
    )]
    pub descendants: Vec<Comment>,
}
