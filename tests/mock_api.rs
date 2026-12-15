//! The client against a local mock server serving recorded, anonymised JSON.

use std::time::{Duration, Instant};

use futures_util::{StreamExt, TryStreamExt};
use substack_client::models::Audience;
use substack_client::{ArchiveQuery, ArchiveSort, Client, CommentSort, Error, Session};
use wiremock::matchers::{
    header, header_exists, method, path, query_param, query_param_is_missing,
};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn fixture(name: &str) -> String {
    let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"))
}

fn json(name: &str) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_raw(fixture(name), "application/json")
}

fn client(server: &MockServer) -> Client {
    Client::builder()
        .base_url(server.uri())
        .min_delay(Duration::ZERO)
        .initial_backoff(Duration::from_millis(5))
        .build()
        .unwrap()
}

fn signed_in(server: &MockServer) -> Client {
    Client::builder()
        .base_url(server.uri())
        .min_delay(Duration::ZERO)
        .session(Session::new("test-session-value"))
        .build()
        .unwrap()
}

#[tokio::test]
async fn archive_streams_across_cursor_pages() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v1/archive"))
        .and(query_param("sort", "new"))
        .and(query_param("limit", "25"))
        .and(query_param_is_missing("cursor"))
        .respond_with(json("archive_page1.json"))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/v1/archive"))
        .and(query_param("cursor", "cursor-page-2"))
        .respond_with(json("archive_page2.json"))
        .expect(1)
        .mount(&server)
        .await;

    let publication = client(&server).publication(&server.uri()).unwrap();
    let posts: Vec<_> = publication
        .posts(ArchiveQuery::new())
        .try_collect()
        .await
        .unwrap();

    assert_eq!(
        posts.iter().map(|p| p.id).collect::<Vec<_>>(),
        vec![5001, 5002, 5003]
    );
    let first = &posts[0];
    assert_eq!(first.title, "Weekly Notes: Gardens");
    assert_eq!(first.audience, Some(Audience::Everyone));
    assert_eq!(first.bylines[0].handle.as_deref(), Some("samplewriter"));
    assert_eq!(first.tags[0].name.as_deref(), Some("Gardening"));
    assert_eq!(first.reaction_count, Some(42));
    assert_eq!(
        first.post_date.unwrap().to_rfc3339(),
        "2026-03-02T09:00:00+00:00"
    );
    assert!(first.extra.contains_key("some_future_field"));
    assert!(first.is_free());
    assert_eq!(posts[1].audience, Some(Audience::OnlyPaid));
    assert!(
        posts[1].bylines.is_empty(),
        "null bylines become an empty list"
    );
    assert!(!posts[1].is_free());
    assert_eq!(posts[2].audience, Some(Audience::Unknown));
    assert_eq!(posts[2].kind.as_deref(), Some("podcast"));
}

#[tokio::test]
async fn archive_take_stops_after_first_page() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v1/archive"))
        .respond_with(json("archive_page1.json"))
        .expect(1)
        .mount(&server)
        .await;
    let publication = client(&server).publication(&server.uri()).unwrap();
    let two: Vec<_> = publication
        .posts(ArchiveQuery::new())
        .take(2)
        .try_collect()
        .await
        .unwrap();
    assert_eq!(two.len(), 2);
}

#[tokio::test]
async fn archive_search_and_sort_are_sent() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v1/archive"))
        .and(query_param("sort", "top"))
        .and(query_param("search", "seeds"))
        .and(query_param("limit", "3"))
        .respond_with(json("archive_page2.json"))
        .expect(1)
        .mount(&server)
        .await;
    let publication = client(&server).publication(&server.uri()).unwrap();
    let q = ArchiveQuery::new()
        .sort(ArchiveSort::Top)
        .search("seeds")
        .page_size(3);
    let posts: Vec<_> = publication.posts(q).try_collect().await.unwrap();
    assert_eq!(posts.len(), 1);
}

#[tokio::test]
async fn archive_accepts_legacy_bare_list() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v1/archive"))
        .respond_with(json("archive_legacy.json"))
        .expect(1)
        .mount(&server)
        .await;
    let publication = client(&server).publication(&server.uri()).unwrap();
    let posts: Vec<_> = publication
        .posts(ArchiveQuery::new())
        .try_collect()
        .await
        .unwrap();
    assert_eq!(posts.len(), 1);
    assert_eq!(posts[0].slug, "old-format-post");
}

#[tokio::test]
async fn post_by_slug() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v1/posts/weekly-notes-gardens"))
        .respond_with(json("post_by_slug.json"))
        .mount(&server)
        .await;
    let publication = client(&server).publication(&server.uri()).unwrap();
    let post = publication.post("/weekly-notes-gardens/").await.unwrap();
    assert_eq!(post.id, 5001);
    assert!(post.body_html.unwrap().contains("tomatoes"));
    assert!(post.updated_at.is_some());
    assert!(publication.post("a/b").await.unwrap_err().is_not_found());
}

#[tokio::test]
async fn post_by_id_carries_its_publication() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v1/posts/by-id/5001"))
        .respond_with(json("post_by_id.json"))
        .mount(&server)
        .await;
    let post = client(&server).post(5001).await.unwrap();
    let publication = post.publication.unwrap();
    assert_eq!(publication.name.as_deref(), Some("Example Gazette"));
    assert_eq!(
        publication.substack_url().as_deref(),
        Some("https://example.substack.com")
    );
}

#[tokio::test]
async fn profile_by_handle_and_by_id() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v1/user/samplewriter/public_profile"))
        .respond_with(json("profile.json"))
        .expect(2)
        .mount(&server)
        .await;
    Mock::given(method("HEAD"))
        .and(path("/profile/2001"))
        .respond_with(ResponseTemplate::new(301).insert_header("Location", "/@samplewriter"))
        .expect(1)
        .mount(&server)
        .await;

    let c = client(&server);
    let p = c.profile("@samplewriter").await.unwrap();
    assert_eq!(p.id, 2001);
    assert_eq!(p.follower_count, Some(1234));
    assert_eq!(p.publications[0].role.as_deref(), Some("admin"));
    assert_eq!(
        p.primary_publication
            .as_ref()
            .unwrap()
            .custom_domain
            .as_deref(),
        Some("www.example.test")
    );

    let by_id = c.profile_by_id(2001).await.unwrap();
    assert_eq!(by_id.handle, "samplewriter");
}

#[tokio::test]
async fn profile_lookup_falls_back_to_author_fields_only() {
    let server = MockServer::start().await;
    Mock::given(method("HEAD"))
        .and(path("/profile/2001"))
        .respond_with(ResponseTemplate::new(302).insert_header("Location", "/other"))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/v1/reader/feed/profile/2001"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "items":[{"comment":{"user_id":2001,"handle":"samplewriter"}}]
        })))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(path("/api/v1/user/samplewriter/public_profile"))
        .respond_with(json("profile.json"))
        .expect(1)
        .mount(&server)
        .await;
    assert_eq!(client(&server).profile_by_id(2001).await.unwrap().id, 2001);
}

#[tokio::test]
async fn following_resolves_quiet_accounts_lazily() {
    let server = MockServer::start().await;
    Mock::given(path("/api/v1/feed/following"))
        .respond_with(ResponseTemplate::new(200).set_body_json([2001, 2002]))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("HEAD"))
        .and(path("/profile/2001"))
        .respond_with(ResponseTemplate::new(301).insert_header(
            "Location",
            "https://substack.com/@samplewriter?source=profile",
        ))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(path("/api/v1/user/samplewriter/public_profile"))
        .respond_with(json("profile.json"))
        .expect(1)
        .mount(&server)
        .await;
    let profiles: Vec<_> = signed_in(&server)
        .following()
        .take(1)
        .try_collect()
        .await
        .unwrap();
    assert_eq!(profiles[0].id, 2001);
    assert_eq!(server.received_requests().await.unwrap().len(), 3);
}

#[tokio::test]
async fn profile_by_id_without_activity_is_not_found() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v1/reader/feed/profile/4242"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_raw(r#"{"items":[],"nextCursor":null}"#, "application/json"),
        )
        .mount(&server)
        .await;
    let err = client(&server).profile_by_id(4242).await.unwrap_err();
    assert!(err.is_not_found(), "{err}");
}

#[tokio::test]
async fn notes_continue_past_a_page_of_posts() {
    let server = MockServer::start().await;
    Mock::given(path("/api/v1/reader/feed/profile/2001"))
        .and(query_param_is_missing("cursor"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "items": [{"type":"post"}], "nextCursor":"more"
        })))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(path("/api/v1/reader/feed/profile/2001"))
        .and(query_param("cursor", "more"))
        .respond_with(json("feed_notes_page2.json"))
        .expect(1)
        .mount(&server)
        .await;
    let notes: Vec<_> = client(&server).notes(2001).try_collect().await.unwrap();
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0].id, 7002);
}

#[tokio::test]
async fn connectivity_only_checks_the_session_once() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v1/user/profile/self"))
        .respond_with(json("own_profile_self.json"))
        .expect(1)
        .mount(&server)
        .await;
    assert!(signed_in(&server).test_connectivity().await.unwrap());
    assert_eq!(server.received_requests().await.unwrap().len(), 1);
}

#[tokio::test]
async fn notes_stream_skips_posts_and_follows_cursor() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v1/reader/feed/profile/2001"))
        .and(query_param("types", "note"))
        .and(query_param_is_missing("cursor"))
        .respond_with(json("feed_notes_page1.json"))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/v1/reader/feed/profile/2001"))
        .and(query_param("cursor", "notes-cursor-2"))
        .respond_with(json("feed_notes_page2.json"))
        .expect(1)
        .mount(&server)
        .await;

    let notes: Vec<_> = client(&server).notes(2001).try_collect().await.unwrap();
    assert_eq!(
        notes.iter().map(|n| n.id).collect::<Vec<_>>(),
        vec![7001, 7002]
    );
    assert_eq!(notes[0].body, "First seedlings are up.");
    assert_eq!(
        notes[0].url(),
        "https://substack.com/@samplewriter/note/c-7001"
    );
    assert!(notes[1].attachments.is_empty());
}

#[tokio::test]
async fn note_comment_and_replies() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v1/reader/comment/7001"))
        .respond_with(json("reader_comment.json"))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/v1/reader/comment/7001/replies"))
        .and(query_param_is_missing("cursor"))
        .respond_with(json("replies_page1.json"))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/v1/reader/comment/7001/replies"))
        .and(query_param("cursor", "replies-cursor-2"))
        .respond_with(json("replies_page2.json"))
        .mount(&server)
        .await;

    let c = client(&server);
    let note = c.note(7001).await.unwrap();
    assert_eq!(note.children_count, Some(2));
    let comment = c.comment(7001).await.unwrap();
    assert_eq!(comment.post_id, None);
    assert_eq!(comment.body.as_deref(), Some("First seedlings are up."));

    let branches: Vec<_> = c.replies(7001).try_collect().await.unwrap();
    assert_eq!(branches.len(), 2);
    assert_eq!(branches[0].comment.handle.as_deref(), Some("readerone"));
    assert_eq!(branches[0].descendants[0].id, 7102);
    assert!(branches[1].descendants.is_empty());
}

#[tokio::test]
async fn post_comments_as_tree() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v1/post/5001/comments"))
        .and(query_param("all_comments", "true"))
        .and(query_param("sort", "newest_first"))
        .respond_with(json("post_comments.json"))
        .mount(&server)
        .await;
    let publication = client(&server).publication(&server.uri()).unwrap();
    let comments = publication
        .comments(5001, CommentSort::Newest)
        .await
        .unwrap();
    assert_eq!(comments.len(), 2);
    let ids: Vec<u64> = comments[0].flatten().iter().map(|c| c.id).collect();
    assert_eq!(ids, vec![8001, 8002, 8003]);
    assert_eq!(comments[1].deleted, Some(true));
    assert!(comments[1].body.is_none());
    assert!(comments[1].children.is_empty());
}

#[tokio::test]
async fn status_codes_map_to_errors() {
    let server = MockServer::start().await;
    Mock::given(path("/api/v1/user/missing/public_profile"))
        .respond_with(
            ResponseTemplate::new(404)
                .set_body_raw(r#"{"error":"profile not found"}"#, "application/json"),
        )
        .mount(&server)
        .await;
    Mock::given(path("/api/v1/posts/by-id/1"))
        .respond_with(ResponseTemplate::new(403).set_body_string("Not authorized"))
        .mount(&server)
        .await;
    Mock::given(path("/api/v1/posts/by-id/2"))
        .respond_with(ResponseTemplate::new(400).set_body_raw(
            r#"{"errors":[{"param":"offset","msg":"Invalid value"}]}"#,
            "application/json",
        ))
        .mount(&server)
        .await;
    Mock::given(path("/api/v1/posts/by-id/3"))
        .respond_with(ResponseTemplate::new(200).set_body_raw("<html>not json</html>", "text/html"))
        .mount(&server)
        .await;

    let c = client(&server);
    assert!(c.profile("missing").await.unwrap_err().is_not_found());
    match c.post(1).await.unwrap_err() {
        Error::Unauthorized { status, .. } => assert_eq!(status, 403),
        e => panic!("unexpected {e:?}"),
    }
    match c.post(2).await.unwrap_err() {
        Error::Api {
            status, message, ..
        } => {
            assert_eq!(status, 400);
            assert_eq!(message, "Invalid value");
        }
        e => panic!("unexpected {e:?}"),
    }
    assert!(matches!(c.post(3).await.unwrap_err(), Error::Decode { .. }));
}

#[tokio::test]
async fn retries_after_429_then_succeeds() {
    let server = MockServer::start().await;
    Mock::given(path("/api/v1/posts/by-id/5001"))
        .respond_with(ResponseTemplate::new(429).insert_header("Retry-After", "0"))
        .up_to_n_times(2)
        .with_priority(1)
        .mount(&server)
        .await;
    Mock::given(path("/api/v1/posts/by-id/5001"))
        .respond_with(json("post_by_id.json"))
        .with_priority(2)
        .mount(&server)
        .await;
    let post = client(&server).post(5001).await.unwrap();
    assert_eq!(post.id, 5001);
    assert_eq!(server.received_requests().await.unwrap().len(), 3);
}

#[tokio::test]
async fn gives_up_after_max_retries() {
    let server = MockServer::start().await;
    Mock::given(path("/api/v1/posts/by-id/5001"))
        .respond_with(ResponseTemplate::new(429))
        .mount(&server)
        .await;
    let c = Client::builder()
        .base_url(server.uri())
        .min_delay(Duration::ZERO)
        .initial_backoff(Duration::from_millis(1))
        .max_retries(2)
        .build()
        .unwrap();
    let err = c.post(5001).await.unwrap_err();
    assert!(matches!(err, Error::RateLimited { .. }), "{err:?}");
    assert_eq!(err.status(), Some(429));
    assert_eq!(server.received_requests().await.unwrap().len(), 3);
}

#[tokio::test]
async fn long_retry_after_fails_fast() {
    let server = MockServer::start().await;
    Mock::given(path("/api/v1/posts/by-id/5001"))
        .respond_with(ResponseTemplate::new(429).insert_header("Retry-After", "3600"))
        .mount(&server)
        .await;
    let started = Instant::now();
    let err = client(&server).post(5001).await.unwrap_err();
    match err {
        Error::RateLimited { retry_after } => {
            assert_eq!(retry_after, Some(Duration::from_secs(3600)))
        }
        e => panic!("unexpected {e:?}"),
    }
    assert!(started.elapsed() < Duration::from_secs(5));
}

#[tokio::test]
async fn requests_are_spaced_by_min_delay() {
    let server = MockServer::start().await;
    Mock::given(path("/api/v1/posts/by-id/5001"))
        .respond_with(json("post_by_id.json"))
        .mount(&server)
        .await;
    let c = Client::builder()
        .base_url(server.uri())
        .min_delay(Duration::from_millis(150))
        .build()
        .unwrap();
    let started = Instant::now();
    for _ in 0..3 {
        c.post(5001).await.unwrap();
    }
    assert!(
        started.elapsed() >= Duration::from_millis(300),
        "{:?}",
        started.elapsed()
    );
}

#[tokio::test]
async fn account_calls_need_a_session() {
    let server = MockServer::start().await;
    let c = client(&server);
    assert!(!c.is_signed_in());
    assert!(matches!(
        c.own_profile().await.unwrap_err(),
        Error::MissingSession
    ));
    assert!(matches!(
        c.following_ids().await.unwrap_err(),
        Error::MissingSession
    ));
    assert!(!c.test_connectivity().await.unwrap());
    assert!(server.received_requests().await.unwrap().is_empty());
}

#[tokio::test]
async fn anonymous_requests_send_no_cookie() {
    let server = MockServer::start().await;
    Mock::given(path("/api/v1/posts/by-id/5001"))
        .respond_with(json("post_by_id.json"))
        .mount(&server)
        .await;
    client(&server).post(5001).await.unwrap();
    let reqs = server.received_requests().await.unwrap();
    assert!(reqs[0].headers.get("cookie").is_none());
    let ua = reqs[0].headers.get("user-agent").unwrap().to_str().unwrap();
    assert!(ua.starts_with("substack-client/"), "{ua}");
}

#[tokio::test]
async fn own_profile_sends_cookie_and_resolves_handle() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v1/user/profile/self"))
        .and(header("cookie", "substack.sid=test-session-value"))
        .respond_with(json("own_profile_self.json"))
        .expect(2)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/v1/user/samplewriter/public_profile"))
        .and(header_exists("cookie"))
        .respond_with(json("profile.json"))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/v1/feed/following"))
        .and(header("cookie", "substack.sid=test-session-value"))
        .respond_with(json("following.json"))
        .mount(&server)
        .await;

    let c = signed_in(&server);
    let me = c.own_profile().await.unwrap();
    assert_eq!(me.handle, "samplewriter");
    assert_eq!(me.follower_count, Some(1234));
    assert!(c.test_connectivity().await.unwrap());
    assert_eq!(c.following_ids().await.unwrap(), vec![2002, 2003]);
}

#[tokio::test]
async fn rejected_session_reports_not_connected() {
    let server = MockServer::start().await;
    Mock::given(path("/api/v1/user/profile/self"))
        .respond_with(ResponseTemplate::new(401).set_body_raw(
            r#"{"errors":[{"msg":"Please sign in"}]}"#,
            "application/json",
        ))
        .mount(&server)
        .await;
    assert!(!signed_in(&server).test_connectivity().await.unwrap());
}

#[tokio::test]
async fn errors_never_contain_the_session() {
    let server = MockServer::start().await;
    Mock::given(path("/api/v1/user/profile/self"))
        .respond_with(ResponseTemplate::new(500).set_body_string("boom"))
        .mount(&server)
        .await;
    let c = signed_in(&server);
    let err = c.own_profile().await.unwrap_err();
    let shown = format!("{err} {err:?} {c:?}");
    assert!(!shown.contains("test-session-value"), "{shown}");
}

#[cfg(feature = "write")]
mod write {
    use super::*;
    use substack_client::{NoteDraft, Paragraph};
    use wiremock::matchers::body_partial_json;

    #[tokio::test]
    async fn writes_need_a_session() {
        let server = MockServer::start().await;
        let c = client(&server);
        let draft = NoteDraft::plain("hi");
        assert!(matches!(
            c.publish_note(&draft).await.unwrap_err(),
            Error::MissingSession
        ));
        assert!(matches!(
            c.like_comment(1).await.unwrap_err(),
            Error::MissingSession
        ));
        let p = c.publication(&server.uri()).unwrap();
        assert!(matches!(
            p.like_post(1).await.unwrap_err(),
            Error::MissingSession
        ));
        assert!(server.received_requests().await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn empty_note_is_not_sent() {
        let server = MockServer::start().await;
        let c = signed_in(&server);
        assert!(c.publish_note(&NoteDraft::new()).await.is_err());
        assert!(server.received_requests().await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn publish_note_and_reply() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/api/v1/comment/feed"))
            .and(header("content-type", "application/json"))
            .and(header("cookie", "substack.sid=test-session-value"))
            .and(body_partial_json(serde_json::json!({
                "bodyJson": { "type": "doc", "content": [ { "type": "paragraph" } ] },
                "replyMinimumRole": "everyone"
            })))
            .respond_with(json("created_note.json"))
            .expect(2)
            .mount(&server)
            .await;
        let c = signed_in(&server);
        let draft = NoteDraft::new().paragraph(Paragraph::new().text("Hello from a test."));
        let note = c.publish_note(&draft).await.unwrap();
        assert_eq!(note.id, 7900);

        c.reply_to_note(7001, &draft).await.unwrap();
        let reqs = server.received_requests().await.unwrap();
        let body: serde_json::Value = serde_json::from_slice(&reqs[1].body).unwrap();
        assert_eq!(body["parent_id"], 7001);
    }

    #[tokio::test]
    async fn comment_and_likes() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/api/v1/post/5001/comment"))
            .and(body_partial_json(
                serde_json::json!({ "body": "Nice post." }),
            ))
            .respond_with(ResponseTemplate::new(200).set_body_raw(
                format!(r#"{{"comment":{}}}"#, fixture("created_comment.json")),
                "application/json",
            ))
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path("/api/v1/post/5001/reaction"))
            .respond_with(ResponseTemplate::new(200))
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path("/api/v1/comment/8001/reaction"))
            .respond_with(ResponseTemplate::new(200).set_body_raw("{}", "application/json"))
            .mount(&server)
            .await;

        let c = signed_in(&server);
        let p = c.publication(&server.uri()).unwrap();
        let comment = p.add_comment(5001, "Nice post.", None).await.unwrap();
        assert_eq!(comment.id, 8900);
        p.like_post(5001).await.unwrap();
        c.like_comment(8001).await.unwrap();
    }
}

#[tokio::test]
async fn retry_after_defers_concurrent_requests() {
    use std::sync::{Arc, Mutex};

    let server = MockServer::start().await;
    let starts = Arc::new(Mutex::new(Vec::new()));
    let log = starts.clone();
    let success = json("post_by_id.json");
    Mock::given(path("/api/v1/posts/by-id/5001"))
        .respond_with(move |_: &wiremock::Request| {
            let mut times = log.lock().unwrap();
            times.push(Instant::now());
            if times.len() == 1 {
                ResponseTemplate::new(429).insert_header("Retry-After", "1")
            } else {
                success.clone()
            }
        })
        .expect(5)
        .mount(&server)
        .await;
    let client = Client::builder()
        .base_url(server.uri())
        .min_delay(Duration::from_millis(60))
        .build()
        .unwrap();
    let (a, b, c, d) = tokio::join!(
        client.post(5001),
        client.post(5001),
        client.post(5001),
        client.post(5001)
    );
    for result in [a, b, c, d] {
        result.unwrap();
    }
    let times = starts.lock().unwrap();
    let early = times[1..]
        .iter()
        .filter(|t| t.duration_since(times[0]) < Duration::from_secs(1))
        .count();
    assert_eq!(early, 0);
}

#[tokio::test]
async fn excessive_retry_after_preserves_service_unavailable() {
    let server = MockServer::start().await;
    Mock::given(path("/api/v1/posts/by-id/5001"))
        .respond_with(ResponseTemplate::new(503).insert_header("Retry-After", "3600"))
        .expect(1)
        .mount(&server)
        .await;
    let error = client(&server).post(5001).await.unwrap_err();
    assert_eq!(error.status(), Some(503));
}

#[tokio::test]
async fn subscriber_stats_require_session_and_keep_missing_counts_distinct() {
    use substack_client::models::SubscriberCounts;
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v1/publication/stats/subscribers"))
        .and(query_param("range", "7"))
        .and(header("cookie", "substack.sid=test-session-value"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "totalEmail":1344, "subscribers":[1,null,3], "comp_subscribers":0, "newField":true
        })))
        .expect(1)
        .mount(&server)
        .await;
    assert!(matches!(
        client(&server)
            .publication(&server.uri())
            .unwrap()
            .subscriber_stats(7)
            .await,
        Err(Error::MissingSession)
    ));
    let stats = signed_in(&server)
        .publication(&server.uri())
        .unwrap()
        .subscriber_stats(7)
        .await
        .unwrap();
    assert_eq!(stats.total_email, Some(1344));
    assert_eq!(stats.comp_subscribers, Some(SubscriberCounts::Count(0)));
    assert_eq!(
        stats.subscribers,
        Some(SubscriberCounts::Series(vec![Some(1), None, Some(3)]))
    );
    assert_eq!(stats.gift_subscribers, None);
    assert_eq!(stats.extra["newField"], true);
}

#[test]
fn dashboard_accepts_only_unsigned_decimal_strings_as_counts() {
    use substack_client::models::{SubscriberCounts, SubscriberStats};
    let stats: SubscriberStats = serde_json::from_value(serde_json::json!({
        "totalEmail":"1343", "subscribers":["42",null,3], "founding_subscribers":"0"
    }))
    .unwrap();
    assert_eq!(stats.total_email, Some(1343));
    assert_eq!(
        stats.subscribers,
        Some(SubscriberCounts::Series(vec![Some(42), None, Some(3)]))
    );
    assert_eq!(stats.founding_subscribers, Some(SubscriberCounts::Count(0)));
    for invalid in ["", "-1", "+1", "1.1", " 1", "1e3", "18446744073709551616"] {
        assert!(
            serde_json::from_value::<SubscriberStats>(serde_json::json!({"totalEmail":invalid}))
                .is_err()
        );
    }
    assert_eq!(
        serde_json::from_str::<SubscriberStats>("{}")
            .unwrap()
            .total_email,
        None
    );
}
