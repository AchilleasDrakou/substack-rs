//! Show a profile and its latest notes.
//!
//! cargo run --example profile_notes -- noahpinion

use futures_util::{StreamExt, TryStreamExt};
use substack_client::Client;

#[tokio::main]
async fn main() -> substack_client::Result<()> {
    let handle = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "etnshow".to_owned());
    let client = Client::new()?;

    let profile = client.profile(&handle).await?;
    println!(
        "{} (@{}), {} followers",
        profile.name,
        profile.handle,
        profile.follower_count.unwrap_or(0)
    );
    if let Some(publication) = &profile.primary_publication {
        println!("Writes {}", publication.name.as_deref().unwrap_or("?"));
    }

    let notes: Vec<_> = client.notes(profile.id).take(3).try_collect().await?;
    for note in notes {
        let preview: String = note.body.chars().take(100).collect();
        println!("\n{}\n  {preview}", note.url());
    }
    Ok(())
}
