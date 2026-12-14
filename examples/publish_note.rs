//! Publish a note from your account. Needs the `write` feature.
//!
//! SUBSTACK_SESSION=... cargo run --features write --example publish_note -- --yes "Hello from Rust"
//!
//! Without `--yes` it only prints the document it would send.

use substack_client::{Client, NoteDraft, Session};

#[tokio::main]
async fn main() -> substack_client::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let confirmed = args.iter().any(|a| a == "--yes");
    let text = args
        .iter()
        .filter(|a| a.as_str() != "--yes")
        .cloned()
        .collect::<Vec<_>>()
        .join(" ");
    if text.trim().is_empty() {
        eprintln!("usage: publish_note [--yes] <text>");
        std::process::exit(2);
    }

    let draft = NoteDraft::plain(&text);
    if !confirmed {
        println!("Dry run. Would send:\n{:#}", draft.to_document());
        println!("Add --yes to publish.");
        return Ok(());
    }

    let cookie = std::env::var("SUBSTACK_SESSION").expect("set SUBSTACK_SESSION");
    let client = Client::builder().session(Session::new(cookie)).build()?;
    let note = client.publish_note(&draft).await?;
    println!("Published {}", note.url());
    Ok(())
}
