use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use super::{Extra, PublicationSummary, null_as_default};

/// A person's role on a publication they write for.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PublicationRole {
    /// `admin`, `contributor` and so on.
    #[serde(default)]
    pub role: Option<String>,
    /// Whether this is the person's main publication.
    #[serde(default)]
    pub is_primary: Option<bool>,
    /// The publication itself.
    #[serde(default)]
    pub publication: Option<PublicationSummary>,
}

/// A Substack user profile, as shown at `substack.com/@handle`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Profile {
    /// Numeric user id.
    pub id: u64,
    /// Display name.
    #[serde(default, deserialize_with = "null_as_default")]
    pub name: String,
    /// Handle, without the `@`.
    #[serde(default, deserialize_with = "null_as_default")]
    pub handle: String,
    /// Short bio.
    #[serde(default)]
    pub bio: Option<String>,
    /// Avatar URL.
    #[serde(default)]
    pub photo_url: Option<String>,
    /// When the profile was set up.
    #[serde(default)]
    pub profile_set_up_at: Option<DateTime<Utc>>,
    /// Number of followers.
    #[serde(default, rename = "followerCount")]
    pub follower_count: Option<u64>,
    /// Subscriber count as Substack displays it, such as `"Hundreds of paid subscribers"`.
    #[serde(default, rename = "subscriberCountString")]
    pub subscriber_count_text: Option<String>,
    /// The publication this person mainly writes.
    #[serde(default, rename = "primaryPublication")]
    pub primary_publication: Option<PublicationSummary>,
    /// Every publication this person has a role on.
    #[serde(
        default,
        rename = "publicationUsers",
        deserialize_with = "null_as_default"
    )]
    pub publications: Vec<PublicationRole>,
    /// Everything else Substack returned.
    #[serde(flatten)]
    pub extra: Extra,
}
