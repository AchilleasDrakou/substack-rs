use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use super::{Extra, null_as_default};

/// A Substack note: a short post in the Notes feed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Note {
    /// Numeric note id.
    pub id: u64,
    /// Author's user id.
    #[serde(default)]
    pub user_id: Option<u64>,
    /// Author's display name.
    #[serde(default)]
    pub name: Option<String>,
    /// Author's handle.
    #[serde(default)]
    pub handle: Option<String>,
    /// Plain-text body.
    #[serde(default, deserialize_with = "null_as_default")]
    pub body: String,
    /// Rich-text body as a document tree.
    #[serde(default)]
    pub body_json: Option<serde_json::Value>,
    /// When it was posted.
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
    /// Direct replies.
    #[serde(default)]
    pub children_count: Option<u64>,
    /// Post this note quotes or links, if any.
    #[serde(default)]
    pub post_id: Option<u64>,
    /// Attached images, links or posts, as Substack sends them.
    #[serde(default, deserialize_with = "null_as_default")]
    pub attachments: Vec<serde_json::Value>,
    /// Everything else Substack returned.
    #[serde(flatten)]
    pub extra: Extra,
}

impl Note {
    /// Public web address of the note.
    pub fn url(&self) -> String {
        match &self.handle {
            Some(h) if !h.is_empty() => format!("https://substack.com/@{h}/note/c-{}", self.id),
            _ => format!("https://substack.com/note/c-{}", self.id),
        }
    }
}
