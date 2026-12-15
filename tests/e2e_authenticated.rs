//! Live, read-only tests against your own account.
//!
//! Ignored by default, and they skip (pass without doing anything) unless both
//! variables are set:
//!
//! - `SUBSTACK_SESSION`: the value of your own `substack.sid` cookie
//! - `SUBSTACK_PUBLICATION`: your publication's subdomain, such as `myletter`
//!
//! ```sh
//! SUBSTACK_SESSION='s%3A...' SUBSTACK_PUBLICATION=myletter \
//!   cargo test --test e2e_authenticated -- --ignored --test-threads=1 --nocapture
//! ```
//!
//! Nothing here writes to your account.

use std::time::Duration;

use futures_util::{StreamExt, TryStreamExt};
use substack_client::{ArchiveQuery, Client, Session};

struct Env {
    client: Client,
    publication: String,
}

fn env() -> Option<Env> {
    let session = std::env::var("SUBSTACK_SESSION")
        .ok()
        .filter(|s| !s.trim().is_empty());
    let publication = std::env::var("SUBSTACK_PUBLICATION")
        .ok()
        .filter(|s| !s.trim().is_empty());
    match (session, publication) {
        (Some(session), Some(publication)) => Some(Env {
            client: Client::builder()
                .session(Session::new(session))
                .min_delay(Duration::from_millis(600))
                .build()
                .expect("client"),
            publication,
        }),
        _ => {
            eprintln!("skipped: set SUBSTACK_SESSION and SUBSTACK_PUBLICATION to run");
            None
        }
    }
}

#[tokio::test]
#[ignore = "live network test that needs your session cookie"]
async fn session_is_accepted() {
    let Some(env) = env() else { return };
    assert!(
        env.client.test_connectivity().await.unwrap(),
        "Substack rejected SUBSTACK_SESSION; sign in again and copy a fresh cookie"
    );
}

#[tokio::test]
#[ignore = "live network test that needs your session cookie"]
async fn own_profile() {
    let Some(env) = env() else { return };
    let me = env.client.own_profile().await.unwrap();
    assert!(me.id > 0);
    assert!(!me.handle.is_empty());
    println!(
        "signed in as @{} ({} followers)",
        me.handle,
        me.follower_count.unwrap_or(0)
    );
}

#[tokio::test]
#[ignore = "live network test that needs your session cookie"]
async fn own_publication_posts() {
    let Some(env) = env() else { return };
    let publication = env.client.publication(&env.publication).unwrap();
    let posts: Vec<_> = publication
        .posts(ArchiveQuery::new().page_size(5))
        .take(5)
        .try_collect()
        .await
        .unwrap();
    for p in &posts {
        println!(
            "{}  {}  likes={} comments={}",
            p.post_date
                .map(|d| d.date_naive().to_string())
                .unwrap_or_default(),
            p.title,
            p.reaction_count.unwrap_or(0),
            p.comment_count.unwrap_or(0)
        );
    }
}

#[tokio::test]
#[ignore = "live network test that needs your session cookie"]
async fn following_list() {
    let Some(env) = env() else { return };
    let ids = env.client.following_ids().await.unwrap();
    println!("following {} accounts", ids.len());
    if let Some(first) = ids.first() {
        let profile = env.client.profile_by_id(*first).await;
        println!("first followed account: {:?}", profile.map(|p| p.handle));
    }
}

#[tokio::test]
#[ignore = "live publisher dashboard test"]
async fn own_subscriber_stats() {
    let Some(env) = env() else { return };
    let publication = env.client.publication(&env.publication).unwrap();
    let Ok(stats) = publication.subscriber_stats(7).await else {
        panic!("subscriber stats unavailable")
    };
    println!("{}", stats.total_email.expect("missing totalEmail"));
}
