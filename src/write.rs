//! Write calls: notes, comments and likes. Enabled by the `write` feature.
//!
//! These act on the signed-in account. Substack does not document them, so
//! treat them as experimental and try them on a test account first.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::client::Client;
use crate::error::{Error, Result};
use crate::models::{Comment, Note};
use crate::publication::Publication;

const HEART: &str = "\u{2764}";

/// A run of text inside a paragraph, with optional formatting.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Span {
    Text {
        text: String,
        bold: bool,
        italic: bool,
    },
    Link {
        text: String,
        href: String,
    },
}

/// One paragraph of a [`NoteDraft`].
///
/// ```
/// # #[cfg(feature = "write")] {
/// use substack_client::Paragraph;
///
/// let p = Paragraph::new()
///     .text("Read ")
///     .bold("today's")
///     .text(" issue: ")
///     .link("here", "https://example.substack.com/p/today");
/// # }
/// ```
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Paragraph {
    spans: Vec<Span>,
}

impl Paragraph {
    /// An empty paragraph.
    pub fn new() -> Self {
        Self::default()
    }

    fn styled(mut self, text: impl Into<String>, bold: bool, italic: bool) -> Self {
        let text = text.into();
        if !text.is_empty() {
            self.spans.push(Span::Text { text, bold, italic });
        }
        self
    }

    /// Plain text.
    pub fn text(self, text: impl Into<String>) -> Self {
        self.styled(text, false, false)
    }

    /// Bold text.
    pub fn bold(self, text: impl Into<String>) -> Self {
        self.styled(text, true, false)
    }

    /// Italic text.
    pub fn italic(self, text: impl Into<String>) -> Self {
        self.styled(text, false, true)
    }

    /// A link.
    pub fn link(mut self, text: impl Into<String>, href: impl Into<String>) -> Self {
        self.spans.push(Span::Link {
            text: text.into(),
            href: href.into(),
        });
        self
    }

    fn is_empty(&self) -> bool {
        self.spans.is_empty()
    }

    fn to_json(&self) -> Value {
        let content: Vec<Value> = self
            .spans
            .iter()
            .map(|span| match span {
                Span::Text { text, bold, italic } => {
                    let mut marks = Vec::new();
                    if *bold {
                        marks.push(json!({ "type": "bold" }));
                    }
                    if *italic {
                        marks.push(json!({ "type": "italic" }));
                    }
                    if marks.is_empty() {
                        json!({ "type": "text", "text": text })
                    } else {
                        json!({ "type": "text", "text": text, "marks": marks })
                    }
                }
                Span::Link { text, href } => json!({
                    "type": "text",
                    "text": text,
                    "marks": [{ "type": "link", "attrs": { "href": href } }],
                }),
            })
            .collect();
        json!({ "type": "paragraph", "content": content })
    }
}

/// Who may reply to a note.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum ReplyAudience {
    /// Anyone.
    #[default]
    Everyone,
    /// Paid subscribers only.
    PaidSubscriber,
}

/// The text of a note, built paragraph by paragraph.
///
/// ```
/// # #[cfg(feature = "write")] {
/// use substack_client::{NoteDraft, Paragraph};
///
/// let draft = NoteDraft::new()
///     .paragraph(Paragraph::new().text("First line."))
///     .paragraph(Paragraph::new().bold("Second").text(" line."));
///
/// // Or from plain text, one paragraph per blank-line-separated block:
/// let quick = NoteDraft::plain("Hello.\n\nAnother paragraph.");
/// # }
/// ```
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NoteDraft {
    paragraphs: Vec<Paragraph>,
    reply_audience: ReplyAudience,
}

impl NoteDraft {
    /// An empty draft.
    pub fn new() -> Self {
        Self::default()
    }

    /// A draft from plain text. Blank lines separate paragraphs.
    pub fn plain(text: &str) -> Self {
        let paragraphs = text
            .split("\n\n")
            .map(str::trim)
            .filter(|p| !p.is_empty())
            .map(|p| Paragraph::new().text(p))
            .collect();
        NoteDraft {
            paragraphs,
            reply_audience: ReplyAudience::default(),
        }
    }

    /// Add a paragraph. Empty paragraphs are skipped.
    pub fn paragraph(mut self, paragraph: Paragraph) -> Self {
        if !paragraph.is_empty() {
            self.paragraphs.push(paragraph);
        }
        self
    }

    /// Limit who may reply.
    pub fn reply_audience(mut self, audience: ReplyAudience) -> Self {
        self.reply_audience = audience;
        self
    }

    /// `true` when there is no text.
    pub fn is_empty(&self) -> bool {
        self.paragraphs.is_empty()
    }

    /// The draft as Substack's rich-text document JSON.
    pub fn to_document(&self) -> Value {
        json!({
            "type": "doc",
            "attrs": { "schemaVersion": "v1" },
            "content": self.paragraphs.iter().map(Paragraph::to_json).collect::<Vec<_>>(),
        })
    }

    fn request_body(&self, parent_id: Option<u64>) -> Value {
        let mut body = json!({
            "bodyJson": self.to_document(),
            "replyMinimumRole": self.reply_audience,
        });
        if let Some(id) = parent_id {
            body["parent_id"] = json!(id);
        }
        body
    }
}

/// The created entity, whether Substack wraps it or not.
#[derive(Deserialize)]
#[serde(untagged)]
enum Created<T> {
    Wrapped { comment: T },
    Plain(T),
}

impl<T> Created<T> {
    fn into_inner(self) -> T {
        match self {
            Created::Wrapped { comment } | Created::Plain(comment) => comment,
        }
    }
}

fn reject_empty(draft: &NoteDraft) -> Result<()> {
    if draft.is_empty() {
        Err(Error::Api {
            status: 0,
            url: String::new(),
            message: "refusing to send an empty note".into(),
        })
    } else {
        Ok(())
    }
}

impl Client {
    /// Publish a note as the signed-in user.
    pub async fn publish_note(&self, draft: &NoteDraft) -> Result<Note> {
        self.require_session()?;
        reject_empty(draft)?;
        let url = self.api("/api/v1/comment/feed")?;
        let created: Created<Note> = self
            .transport()
            .post(url, &draft.request_body(None))
            .await?;
        Ok(created.into_inner())
    }

    /// Reply to a note or a note reply.
    pub async fn reply_to_note(&self, parent_id: u64, draft: &NoteDraft) -> Result<Note> {
        self.require_session()?;
        reject_empty(draft)?;
        let url = self.api("/api/v1/comment/feed")?;
        let created: Created<Note> = self
            .transport()
            .post(url, &draft.request_body(Some(parent_id)))
            .await?;
        Ok(created.into_inner())
    }

    /// Like a note or a comment.
    pub async fn like_comment(&self, comment_id: u64) -> Result<()> {
        self.require_session()?;
        let url = self.api(&format!("/api/v1/comment/{comment_id}/reaction"))?;
        let _: serde::de::IgnoredAny = self
            .transport()
            .post(url, &json!({ "reaction": HEART }))
            .await?;
        Ok(())
    }
}

impl Publication {
    /// Comment on a post, or reply to a comment when `parent_id` is set.
    pub async fn add_comment(
        &self,
        post_id: u64,
        text: &str,
        parent_id: Option<u64>,
    ) -> Result<Comment> {
        self.client().require_session()?;
        if text.trim().is_empty() {
            return Err(Error::Api {
                status: 0,
                url: String::new(),
                message: "refusing to send an empty comment".into(),
            });
        }
        let url = self.api(&format!("/api/v1/post/{post_id}/comment"))?;
        let body = json!({ "body": text, "parent_id": parent_id });
        let created: Created<Comment> = self.client().transport().post(url, &body).await?;
        Ok(created.into_inner())
    }

    /// Like a post.
    pub async fn like_post(&self, post_id: u64) -> Result<()> {
        self.client().require_session()?;
        let url = self.api(&format!("/api/v1/post/{post_id}/reaction"))?;
        let _: serde::de::IgnoredAny = self
            .client()
            .transport()
            .post(url, &json!({ "reaction": HEART }))
            .await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn document_shape() {
        let draft = NoteDraft::new()
            .paragraph(Paragraph::new().text("Hi ").bold("there").italic("!"))
            .paragraph(Paragraph::new())
            .paragraph(Paragraph::new().link("site", "https://example.com"));
        let doc = draft.to_document();
        assert_eq!(doc["type"], "doc");
        assert_eq!(doc["content"].as_array().unwrap().len(), 2);
        assert_eq!(
            doc["content"][0]["content"][0],
            json!({"type": "text", "text": "Hi "})
        );
        assert_eq!(doc["content"][0]["content"][1]["marks"][0]["type"], "bold");
        assert_eq!(
            doc["content"][0]["content"][2]["marks"][0]["type"],
            "italic"
        );
        assert_eq!(
            doc["content"][1]["content"][0]["marks"][0]["attrs"]["href"],
            "https://example.com"
        );
    }

    #[test]
    fn plain_splits_paragraphs() {
        let d = NoteDraft::plain("one\n\n  \n\ntwo\nstill two");
        let doc = d.to_document();
        assert_eq!(doc["content"].as_array().unwrap().len(), 2);
        assert_eq!(doc["content"][1]["content"][0]["text"], "two\nstill two");
    }

    #[test]
    fn request_body_has_parent_only_for_replies() {
        let d = NoteDraft::plain("x").reply_audience(ReplyAudience::PaidSubscriber);
        let top = d.request_body(None);
        assert!(top.get("parent_id").is_none());
        assert_eq!(top["replyMinimumRole"], "paid_subscriber");
        assert_eq!(d.request_body(Some(9))["parent_id"], 9);
    }
}
