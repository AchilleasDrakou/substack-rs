# substack-client

An async Rust client for Substack's web API. Read profiles, publications,
posts, comments and notes. Sign in with your own session cookie to read your
account's data. Turn on the `write` feature to publish notes, comment and like.

> **Unofficial API, may break.** Substack does not document or support the
> endpoints this crate uses. They can change without notice, and when they do
> this crate breaks until it is updated. Not affiliated with Substack Inc.
> Use it for your own account and for public data, at a gentle pace, and follow
> Substack's terms of service.

## Install

```toml
[dependencies]
substack-client = "0.1"
tokio = { version = "1", features = ["macros", "rt-multi-thread"] }
futures-util = "0.3"   # for StreamExt / TryStreamExt on paginated results
```

The defaults are `rustls` for HTTPS and `brotli` for compressed responses.
Gzip and HTTP/2 are always enabled. To use the system TLS library instead,
set `default-features = false` and `features = ["native-tls", "brotli"]`.
Enable at least one TLS backend.

To publish notes, comment or like:

```toml
substack-client = { version = "0.1", features = ["write"] }
```

## Quick start

```rust,no_run
use futures_util::{StreamExt, TryStreamExt};
use substack_client::{ArchiveQuery, Client, CommentSort};

#[tokio::main]
async fn main() -> substack_client::Result<()> {
    let client = Client::new()?;

    // A profile and its latest notes
    let profile = client.profile("@example").await?;
    println!("{} has {:?} followers", profile.name, profile.follower_count);
    let notes: Vec<_> = client.notes(profile.id).take(5).try_collect().await?;

    // A publication's newest posts. Further pages load as you read the stream.
    let publication = client.publication("example.substack.com")?;
    let posts: Vec<_> = publication.posts(ArchiveQuery::new()).take(20).try_collect().await?;

    // A post and its comments
    let post = publication.post(&posts[0].slug).await?;
    let comments = publication.comments(post.id, CommentSort::Best).await?;
    println!("{}: {} comments, {} notes read", post.title, comments.len(), notes.len());
    Ok(())
}
```

More in [`examples/`](examples):

| Example | Run with |
| --- | --- |
| Newest posts of a publication | `cargo run --example recent_posts -- example 5` |
| A profile and its notes | `cargo run --example profile_notes -- example` |
| A post and its comments | `cargo run --example post_comments -- example some-post-slug` |
| Your own profile and follows | `SUBSTACK_SESSION=... cargo run --example own_account` |
| Publish a note (dry run unless `--yes`) | `cargo run --features write --example publish_note -- "Hello"` |

## What it covers

| Area | Calls |
| --- | --- |
| Profiles | `profile(handle)`, `profile_by_id(id)`, `profile_posts(&profile, query)` |
| Your account (session) | `own_profile()`, `following_ids()`, `following()`, `test_connectivity()` |
| Publications | `publication(addr).posts(query)`, `.search(term)`, `.post(slug)`, `.comments(post_id, sort)` |
| Posts | `post(id)` |
| Notes | `notes(user_id)`, `note(id)` |
| Comments | `comment(id)`, `replies(id)` |
| Writing (`write` feature) | `publish_note(&draft)`, `reply_to_note(id, &draft)`, `like_comment(id)`, `publication.add_comment(post_id, text, parent)`, `publication.like_post(post_id)` |

Calls that list things return a `Paginated<T>`, a `Stream` that fetches the
next page only when you get to it. Use `.take(n)` to stop early. Archives default to 25
posts per request. `ArchiveQuery::page_size` clamps the limit to 1 through 25.

Every entity has an `extra` map with the JSON fields this crate does not model,
so a field Substack adds tomorrow is still reachable today.

## Signing in

Public data needs no sign-in. Your own profile, the accounts you follow,
paid posts you subscribe to, and every write call need your session cookie.

The cookie is your own account's login. With it this crate sees and does what
you could in your browser, nothing more. Only use your own.

To find it:

1. Sign in at [substack.com](https://substack.com) in a desktop browser.
2. Open the developer tools (F12, or Cmd+Option+I on a Mac).
3. Go to **Application → Cookies → https://substack.com** in Chrome or Edge,
   or **Storage → Cookies** in Firefox.
4. Copy the **value** of the cookie named `substack.sid`. It usually starts with `s%3A`.

```rust,no_run
use substack_client::{Client, Session};

async fn whoami() -> substack_client::Result<()> {
    let cookie = std::env::var("SUBSTACK_SESSION").expect("set SUBSTACK_SESSION");
    let client = Client::builder().session(Session::new(cookie)).build()?;
    let me = client.own_profile().await?;
    println!("signed in as @{}", me.handle);
    Ok(())
}
```

Treat the cookie like a password. Keep it in an environment variable or a
secret store, not in code. Signing out of Substack in the browser ends that
session, and you will need to copy a new cookie.

The client sends the cookie only to `substack.com` and `*.substack.com`. For a
publication with its own domain, use its `name.substack.com` address for
calls that need you to be signed in. The cookie never appears in `Debug`
output, error messages or logs.

## Rate limits

The client is deliberately slow by default:

- requests start at least 250 ms apart, across all clones of a client;
- on HTTP 429 or 503 all clones wait for `Retry-After` (or 1 s, 2 s, 4 s…) and the request
  is retried up to 3 times;
- if Substack asks for a wait longer than 2 minutes, it returns
  the original 429 or 503 error at once.

All of this is adjustable:

```rust
use std::time::Duration;
use substack_client::Client;

fn polite_client() -> substack_client::Result<Client> {
    Client::builder()
        .min_delay(Duration::from_secs(1))
        .max_retries(5)
        .max_retry_wait(Duration::from_secs(30))
        .build()
}
```

The crate does nothing to get around captchas or bot detection. If Substack
blocks a request, you get the error.

## Errors

Every call returns `substack_client::Result<T>`. The `Error` variants
distinguish not-found, not-authorized (missing or expired cookie), rate
limited, other HTTP errors, and responses whose shape has changed (`Decode`).
That last one usually means Substack changed its API. Please open an issue.

## Tests

```sh
cargo test --all-features          # unit tests and tests against a local mock server
```

Live tests are ignored by default.

Public, read-only, no account needed:

```sh
cargo test --test e2e_public -- --ignored --test-threads=1 --nocapture
```

They read `noahpinion` by default. Set `SUBSTACK_E2E_PUBLICATION` and
`SUBSTACK_E2E_HANDLE` to point them at another publication and profile.

Your own account, read-only (nothing is posted or liked):

```sh
SUBSTACK_SESSION='s%3A...' SUBSTACK_PUBLICATION=yourletter \
  cargo test --test e2e_authenticated -- --ignored --test-threads=1 --nocapture
```

Without both variables these tests print `skipped` and pass. The write calls
are only ever tested against the mock server.

## License

MIT. See [LICENSE](LICENSE).

## Publisher statistics and Cloudflare Workers

With a signed-in client, call `client.publication("myletter")?.subscriber_stats(7).await?`
for seven days of dashboard data. The headline email count is `stats.total_email`.
Treat a missing value as unavailable. Counts can be single values or series.

For a Rust Worker (Rust 1.91+), disable default features and enable
`cloudflare`. Build for `wasm32-unknown-unknown`. Construct the client inside
the event handler and read the session from a Worker secret. The wasm backend
uses Fetch and Workers timers for pacing, retries and timeouts. Redirects are
returned to the client to keep cookies on the intended host, so use the
publication's Substack subdomain directly. Native builds still use reqwest
and Tokio.
