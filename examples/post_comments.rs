//! Fetch a post by slug and print its top comments.
//!
//! cargo run --example post_comments -- noahpinion some-post-slug

use substack_client::{Client, CommentSort};

#[tokio::main]
async fn main() -> substack_client::Result<()> {
    let mut args = std::env::args().skip(1);
    let (Some(address), Some(slug)) = (args.next(), args.next()) else {
        eprintln!("usage: post_comments <publication> <post-slug>");
        std::process::exit(2);
    };

    let client = Client::new()?;
    let publication = client.publication(&address)?;
    let post = publication.post(&slug).await?;
    println!(
        "{}: {} comments",
        post.title,
        post.comment_count.unwrap_or(0)
    );

    let comments = publication.comments(post.id, CommentSort::Best).await?;
    for comment in comments.iter().take(5) {
        let body = comment.body.as_deref().unwrap_or("[deleted]");
        let preview: String = body.chars().take(120).collect();
        println!(
            "\n{} ({} replies):\n  {preview}",
            comment.name.as_deref().unwrap_or("?"),
            comment.flatten().len() - 1
        );
    }
    Ok(())
}
