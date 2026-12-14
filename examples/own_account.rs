//! Read your own profile and the people you follow.
//!
//! SUBSTACK_SESSION=... cargo run --example own_account

use futures_util::{StreamExt, TryStreamExt};
use substack_client::{Client, Session};

#[tokio::main]
async fn main() -> substack_client::Result<()> {
    let Ok(cookie) = std::env::var("SUBSTACK_SESSION") else {
        eprintln!("Set SUBSTACK_SESSION to your own substack.sid cookie value.");
        std::process::exit(2);
    };
    let client = Client::builder().session(Session::new(cookie)).build()?;

    if !client.test_connectivity().await? {
        eprintln!("Substack did not accept the session cookie.");
        std::process::exit(1);
    }

    let me = client.own_profile().await?;
    println!("Signed in as {} (@{})", me.name, me.handle);

    let following: Vec<_> = client.following().take(10).try_collect().await?;
    println!("Following (first {}):", following.len());
    for profile in following {
        println!("  @{}", profile.handle);
    }
    Ok(())
}
