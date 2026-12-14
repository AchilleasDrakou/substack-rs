//! Print the newest posts of a publication.
//!
//! cargo run --example recent_posts -- noahpinion 5

use futures_util::{StreamExt, TryStreamExt};
use substack_client::{ArchiveQuery, Client};

#[tokio::main]
async fn main() -> substack_client::Result<()> {
    let mut args = std::env::args().skip(1);
    let address = args.next().unwrap_or_else(|| "etnshow".to_owned());
    let count: usize = args.next().and_then(|n| n.parse().ok()).unwrap_or(5);

    let client = Client::new()?;
    let publication = client.publication(&address)?;
    let posts: Vec<_> = publication
        .posts(ArchiveQuery::new())
        .take(count)
        .try_collect()
        .await?;

    for post in posts {
        let date = post
            .post_date
            .map(|d| d.format("%Y-%m-%d").to_string())
            .unwrap_or_default();
        println!(
            "{date}  {}  ({} likes)",
            post.title,
            post.reaction_count.unwrap_or(0)
        );
    }
    Ok(())
}
