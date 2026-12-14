//! Cursor-based paging turned into a `Stream`.

use std::future::Future;
use std::pin::Pin;

use futures_core::Stream;
use futures_util::{StreamExt, TryStreamExt, stream};

use crate::error::{Error, Result};

/// A stream of items that fetches further pages as you consume it.
///
/// Use [`futures_util::StreamExt`] or [`futures_util::TryStreamExt`] to work
/// with it: `.take(20)` stops after twenty items without fetching more pages
/// than needed, and `.try_collect::<Vec<_>>()` gathers everything.
pub type Paginated<T> = Pin<Box<dyn Stream<Item = Result<T>> + Send>>;

/// One page of results and the cursor for the next one.
#[derive(Debug)]
pub(crate) struct Page<T> {
    pub items: Vec<T>,
    pub next_cursor: Option<String>,
}

/// Build a stream that calls `fetch` with `None` first, then with each
/// `next_cursor`, until a page comes back empty or without a cursor.
pub(crate) fn cursor_stream<T, F, Fut>(fetch: F) -> Paginated<T>
where
    T: Send + 'static,
    F: FnMut(Option<String>) -> Fut + Send + 'static,
    Fut: Future<Output = Result<Page<T>>> + Send + 'static,
{
    let start: Option<Option<String>> = Some(None);
    stream::try_unfold((fetch, start), |(mut fetch, cursor)| async move {
        let Some(cursor) = cursor else {
            return Ok::<_, Error>(None);
        };
        let page = fetch(cursor.clone()).await?;
        let next = match page.next_cursor {
            Some(c) if !c.is_empty() && !page.items.is_empty() && Some(&c) != cursor.as_ref() => {
                Some(Some(c))
            }
            _ => None,
        };
        let items = stream::iter(page.items.into_iter().map(Ok));
        Ok(Some((items, (fetch, next))))
    })
    .try_flatten()
    .boxed()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    #[tokio::test]
    async fn walks_pages_until_cursor_runs_out() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let log = seen.clone();
        let s = cursor_stream(move |cursor: Option<String>| {
            log.lock().unwrap().push(cursor.clone());
            async move {
                Ok(match cursor.as_deref() {
                    None => Page {
                        items: vec![1, 2],
                        next_cursor: Some("b".into()),
                    },
                    Some("b") => Page {
                        items: vec![3],
                        next_cursor: Some("c".into()),
                    },
                    _ => Page {
                        items: vec![],
                        next_cursor: Some("d".into()),
                    },
                })
            }
        });
        let all: Vec<i32> = s.try_collect().await.unwrap();
        assert_eq!(all, vec![1, 2, 3]);
        assert_eq!(
            *seen.lock().unwrap(),
            vec![None, Some("b".to_string()), Some("c".to_string())]
        );
    }

    #[tokio::test]
    async fn take_does_not_fetch_extra_pages() {
        let calls = Arc::new(Mutex::new(0));
        let n = calls.clone();
        let s = cursor_stream(move |_cursor: Option<String>| {
            *n.lock().unwrap() += 1;
            async {
                Ok(Page {
                    items: vec![1, 2, 3],
                    next_cursor: Some("again".into()),
                })
            }
        });
        let first: Vec<i32> = s.take(2).try_collect().await.unwrap();
        assert_eq!(first, vec![1, 2]);
        assert_eq!(*calls.lock().unwrap(), 1);
    }

    #[tokio::test]
    async fn repeated_cursor_stops_instead_of_looping() {
        let s = cursor_stream(move |_cursor: Option<String>| async {
            Ok(Page {
                items: vec![1],
                next_cursor: Some("same".into()),
            })
        });
        let all: Vec<i32> = s.try_collect().await.unwrap();
        assert_eq!(all, vec![1, 1]);
    }

    #[tokio::test]
    async fn errors_end_the_stream() {
        let s = cursor_stream(move |_cursor: Option<String>| async {
            Err::<Page<i32>, _>(Error::NotFound("x".into()))
        });
        let out: Vec<_> = s.collect().await;
        assert_eq!(out.len(), 1);
        assert!(out[0].as_ref().unwrap_err().is_not_found());
    }
}
