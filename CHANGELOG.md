# Changelog

All notable changes to this crate are listed here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow
[Semantic Versioning](https://semver.org/).

## [Unreleased]

## [0.1.0] - 2026-12-14

### Added

- `Client` and `ClientBuilder`: an async client with a shared request pace
  (250 ms by default), retries on HTTP 429 and 503 that honor `Retry-After`,
  and a configurable timeout and user agent.
- `Session`: sign in with your own `substack.sid` cookie. The cookie is sent
  only to `substack.com` hosts and never appears in `Debug` output, errors or
  logs.
- Profiles: by handle, by user id, your own profile, and the accounts you follow.
- Publications: the post archive as a stream (newest or top, with search), a
  post by slug, and every comment on a post as a tree.
- Posts by numeric id, with their publication.
- Notes: a user's notes as a stream, and a single note by id.
- Comments by id, and the replies under a comment or note as a stream.
- `test_connectivity` to check that Substack accepts a session.
- `write` feature (off by default): publish notes with a paragraph builder,
  reply to notes, comment on posts, and like posts, notes and comments.
- Typed errors, with `extra` maps on every entity that keep the fields this
  crate does not model.
