//! An async client for Substack's unofficial web API.
//!
//! Read profiles, publications, posts, comments and notes. Sign in with your
//! own session cookie to read your account's data. With the `write` feature,
//! publish notes, comment and like.
//!
//! **Unofficial.** Substack does not publish or support this API. It can
//! change or break at any time.
//!
//! ```no_run
//! use futures_util::{StreamExt, TryStreamExt};
//! use substack_client::{ArchiveQuery, Client};
//!
//! # async fn run() -> substack_client::Result<()> {
//! let client = Client::new()?;
//!
//! let profile = client.profile("example").await?;
//! println!("{} has {:?} followers", profile.name, profile.follower_count);
//!
//! let publication = client.publication("example.substack.com")?;
//! let recent: Vec<_> = publication.posts(ArchiveQuery::new()).take(5).try_collect().await?;
//! # let _ = recent;
//! # Ok(()) }
//! ```
//!
//! Streams fetch further pages only as you consume them. The client spaces
//! requests out (250 ms by default) and waits out HTTP 429 responses, honoring
//! `Retry-After`.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

#[cfg(all(target_arch = "wasm32", not(feature = "cloudflare")))]
compile_error!("enable the cloudflare feature for Workers");
#[cfg(all(
    not(target_arch = "wasm32"),
    not(any(feature = "rustls", feature = "native-tls"))
))]
compile_error!("enable the rustls or native-tls feature for HTTPS");

mod client;
mod error;
pub mod models;
mod pagination;
mod publication;
mod session;
mod transport;
#[cfg(feature = "write")]
mod write;

pub use client::{Client, ClientBuilder};
pub use error::{Error, Result};
pub use models::{Comment, Note, Post, Profile};
pub use pagination::Paginated;
pub use publication::{ArchiveQuery, ArchiveSort, CommentSort, Publication};
pub use session::{DEFAULT_COOKIE_NAME, Session};
#[cfg(feature = "write")]
pub use write::{NoteDraft, Paragraph, ReplyAudience};

// Compile the README examples as doctests.
#[doc = include_str!("../README.md")]
#[cfg(doctest)]
pub struct ReadmeDoctests;
