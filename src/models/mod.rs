//! Typed views of the JSON Substack returns.
//!
//! Substack's web API is unofficial and adds or removes fields often. Every
//! entity therefore keeps the fields this crate does not model in `extra`, so
//! you can still reach them without waiting for a new release.

mod comment;
mod note;
mod post;
mod profile;
mod publication;

pub use comment::{Comment, ReplyBranch};
pub use note::Note;
pub use post::{Audience, Byline, Post, PostTag};
pub use profile::{Profile, PublicationRole};
pub use publication::{PublicationSummary, SubscriberCounts, SubscriberStats};

/// Fields present in the JSON but not modelled as struct fields.
pub type Extra = serde_json::Map<String, serde_json::Value>;

/// Deserialize `null` as the type's default value.
pub(crate) fn null_as_default<'de, D, T>(d: D) -> Result<T, D::Error>
where
    D: serde::Deserializer<'de>,
    T: serde::Deserialize<'de> + Default,
{
    use serde::Deserialize;
    Ok(Option::<T>::deserialize(d)?.unwrap_or_default())
}
