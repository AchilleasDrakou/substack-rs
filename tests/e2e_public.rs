//! Live, read-only tests against public Substack pages.
//!
//! Ignored by default because they need the network and depend on Substack's
//! live data. Run with:
//!
//! ```sh
//! cargo test --test e2e_public -- --ignored --test-threads=1
//! ```
//!
//! Override the targets with `SUBSTACK_E2E_PUBLICATION` (a subdomain or host)
//! and `SUBSTACK_E2E_HANDLE` (a profile handle with notes).

use std::collections::HashSet;
use std::time::Duration;

use futures_util::{StreamExt, TryStreamExt};
use substack_client::{ArchiveQuery, Client, CommentSort, Error};

fn publication_address() -> String {
    std::env::var("SUBSTACK_E2E_PUBLICATION").unwrap_or_else(|_| "noahpinion".into())
}

fn handle() -> String {
    std::env::var("SUBSTACK_E2E_HANDLE").unwrap_or_else(|_| "noahpinion".into())
}

fn client() -> Client {
    Client::builder()
        .min_delay(Duration::from_millis(600))
        .build()
        .expect("client")
}

#[tokio::test]
#[ignore = "live network test"]
async fn archive_pages_are_ordered_and_distinct() {
    let c = client();
    let publication = c.publication(&publication_address()).unwrap();
    let posts: Vec<_> = publication
        .posts(ArchiveQuery::new().page_size(5))
        .take(12)
        .try_collect()
        .await
        .unwrap();
    assert_eq!(posts.len(), 12, "expected three pages of five");

    let ids: HashSet<u64> = posts.iter().map(|p| p.id).collect();
    assert_eq!(ids.len(), posts.len(), "pages overlap");

    let dates: Vec<_> = posts
        .iter()
        .map(|p| p.post_date.expect("post_date"))
        .collect();
    assert!(
        dates.windows(2).all(|w| w[0] >= w[1]),
        "not newest first: {dates:?}"
    );
    for p in &posts {
        assert!(!p.title.is_empty() && !p.slug.is_empty(), "{p:?}");
    }
    println!("newest: {} ({})", posts[0].title, dates[0]);
}

#[tokio::test]
#[ignore = "live network test"]
async fn post_by_slug_matches_post_by_id() {
    let c = client();
    let publication = c.publication(&publication_address()).unwrap();
    let first = publication
        .posts(ArchiveQuery::new().page_size(3))
        .try_next()
        .await
        .unwrap()
        .expect("at least one post");

    let by_slug = publication.post(&first.slug).await.unwrap();
    let by_id = c.post(first.id).await.unwrap();
    assert_eq!(by_slug.id, first.id);
    assert_eq!(by_id.slug, first.slug);
    assert_eq!(
        by_id.publication.as_ref().map(|p| p.id),
        first.publication_id
    );
    assert!(
        by_slug.body_html.is_some(),
        "single-post response should include HTML"
    );
    println!(
        "{} -> {}",
        first.slug,
        by_id.canonical_url.unwrap_or_default()
    );
}

#[tokio::test]
#[ignore = "live network test"]
async fn search_finds_a_known_title() {
    let c = client();
    let publication = c.publication(&publication_address()).unwrap();
    let first = publication
        .posts(ArchiveQuery::new().page_size(1))
        .try_next()
        .await
        .unwrap()
        .expect("a post");
    let word = first
        .title
        .split_whitespace()
        .max_by_key(|w| w.len())
        .unwrap()
        .trim_matches(|c: char| !c.is_alphanumeric())
        .to_owned();
    let hits: Vec<_> = publication
        .search(&word)
        .take(20)
        .try_collect()
        .await
        .unwrap();
    assert!(
        hits.iter().any(|p| p.id == first.id),
        "searching {word:?} did not return {}",
        first.title
    );
}

#[tokio::test]
#[ignore = "live network test"]
async fn profile_by_handle_and_id() {
    let c = client();
    let profile = c.profile(&handle()).await.unwrap();
    assert_eq!(profile.handle, handle());
    assert!(!profile.name.is_empty());
    assert!(profile.follower_count.unwrap_or(0) > 0);
    let again = c.profile_by_id(profile.id).await.unwrap();
    assert_eq!(again.id, profile.id);
    println!(
        "{} (@{}), {:?} followers",
        profile.name, profile.handle, profile.follower_count
    );

    let posts: Vec<_> = c
        .profile_posts(&profile, ArchiveQuery::new().page_size(2))
        .unwrap()
        .take(2)
        .try_collect()
        .await
        .unwrap();
    assert_eq!(posts.len(), 2);
}

#[tokio::test]
#[ignore = "live network test"]
async fn notes_and_single_note() {
    let c = client();
    let profile = c.profile(&handle()).await.unwrap();
    let notes: Vec<_> = c.notes(profile.id).take(15).try_collect().await.unwrap();
    assert!(!notes.is_empty(), "no notes for @{}", profile.handle);
    let ids: HashSet<u64> = notes.iter().map(|n| n.id).collect();
    assert_eq!(ids.len(), notes.len());

    let note = c.note(notes[0].id).await.unwrap();
    assert_eq!(note.id, notes[0].id);
    assert_eq!(note.body, notes[0].body);
    println!("{} notes read; latest {}", notes.len(), note.url());
}

#[tokio::test]
#[ignore = "live network test"]
async fn comments_tree_single_comment_and_replies() {
    let c = client();
    let publication = c.publication(&publication_address()).unwrap();
    let post = publication
        .posts(ArchiveQuery::new().page_size(10))
        .take(10)
        .try_filter(|p| std::future::ready(p.comment_count.unwrap_or(0) > 2))
        .try_next()
        .await
        .unwrap()
        .expect("a recent post with comments");

    let comments = publication
        .comments(post.id, CommentSort::Best)
        .await
        .unwrap();
    assert!(!comments.is_empty());
    assert!(comments.iter().all(|c| c.post_id == Some(post.id)));

    let with_replies = comments
        .iter()
        .find(|c| !c.children.is_empty() && c.body.is_some())
        .unwrap_or(&comments[0]);
    let single = c.comment(with_replies.id).await.unwrap();
    assert_eq!(single.id, with_replies.id);

    let branches: Vec<_> = c
        .replies(with_replies.id)
        .take(5)
        .try_collect()
        .await
        .unwrap();
    if !with_replies.children.is_empty() {
        assert!(
            !branches.is_empty(),
            "comment has children but no reply branches"
        );
    }
    let total: usize = comments.iter().map(|c| c.flatten().len()).sum();
    println!(
        "post {:?}: {} top-level, {} total comments",
        post.title,
        comments.len(),
        total
    );
}

#[tokio::test]
#[ignore = "live network test"]
async fn missing_things_are_not_found() {
    let c = client();
    let err = c
        .profile("this-handle-should-not-exist-9f3k2")
        .await
        .unwrap_err();
    assert!(err.is_not_found(), "{err:?}");
    let publication = c.publication(&publication_address()).unwrap();
    let err = publication
        .post("this-post-should-not-exist-9f3k2")
        .await
        .unwrap_err();
    assert!(err.is_not_found(), "{err:?}");
}

#[tokio::test]
#[ignore = "live network test"]
async fn second_publication_reads() {
    let c = client();
    let publication = c.publication("etnshow.substack.com").unwrap();
    let posts: Vec<_> = publication
        .posts(ArchiveQuery::new().page_size(3))
        .take(3)
        .try_collect()
        .await
        .unwrap();
    assert!(!posts.is_empty());
    println!("etnshow newest: {}", posts[0].title);
}

#[tokio::test]
#[ignore = "live network test"]
async fn account_calls_without_session_fail_cleanly() {
    let c = client();
    assert!(!c.test_connectivity().await.unwrap());
    assert!(matches!(c.own_profile().await, Err(Error::MissingSession)));
}
