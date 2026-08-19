//! HTTP abstraction shared by every provider.
//!
//! Providers never build their own transport: they receive an
//! [`HttpClient`] through [`crate::providers::ProviderContext`]. Tests inject a
//! fixture-backed client so no unit test touches the network.

use std::collections::HashMap;
use std::pin::Pin;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use futures_util::Stream;
use serde::de::DeserializeOwned;

use crate::error::{Error, Result};

/// Bounded retry policy for transient upstream failures.
///
/// Applies to HTTP 429 and 5xx responses and to transport errors — never to
/// 4xx, which will not become successful by being repeated. Delays grow
/// exponentially from [`RetryPolicy::initial_backoff`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RetryPolicy {
    /// Number of retries after the first attempt. Zero disables retrying.
    pub max_retries: u32,
    /// Delay before the first retry; doubled for each subsequent one.
    pub initial_backoff: std::time::Duration,
    /// Upper bound on any single delay.
    pub max_backoff: std::time::Duration,
}

impl Default for RetryPolicy {
    /// Three retries, backing off 250ms, 500ms, 1s.
    fn default() -> Self {
        RetryPolicy {
            max_retries: 3,
            initial_backoff: std::time::Duration::from_millis(250),
            max_backoff: std::time::Duration::from_secs(5),
        }
    }
}

impl RetryPolicy {
    /// A policy that never retries.
    pub const NONE: RetryPolicy = RetryPolicy {
        max_retries: 0,
        initial_backoff: std::time::Duration::ZERO,
        max_backoff: std::time::Duration::ZERO,
    };

    /// The delay before retry number `attempt` (zero-based).
    pub fn backoff(&self, attempt: u32) -> std::time::Duration {
        let factor = 2u32.saturating_pow(attempt);
        self.initial_backoff
            .saturating_mul(factor)
            .min(self.max_backoff)
    }
}

/// Whether an error is worth retrying: transport failures and 429/5xx.
pub fn is_transient(error: &Error) -> bool {
    match error {
        Error::Http { .. } => true,
        Error::Api { status, .. } => *status == 429 || *status >= 500,
        _ => false,
    }
}

/// Runs `operation`, retrying transient failures according to `policy`.
///
/// Retries only errors [`is_transient`] accepts, sleeps
/// [`RetryPolicy::backoff`] between attempts, and returns the last error once
/// the budget is exhausted.
pub async fn retry_transient<T, F, Fut>(policy: RetryPolicy, mut operation: F) -> Result<T>
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = Result<T>>,
{
    let mut attempt = 0;
    loop {
        match operation().await {
            Ok(value) => return Ok(value),
            Err(error) => {
                if attempt >= policy.max_retries || !is_transient(&error) {
                    return Err(error);
                }
                tokio::time::sleep(policy.backoff(attempt)).await;
                attempt += 1;
            }
        }
    }
}

/// Default user agent sent by the built-in client.
pub const DEFAULT_USER_AGENT: &str = concat!("minecraft-core-rs/", env!("CARGO_PKG_VERSION"));

/// A stream of response body chunks.
pub type ByteStream = Pin<Box<dyn Stream<Item = Result<Vec<u8>>> + Send>>;

/// A streaming HTTP response.
pub struct HttpResponse {
    /// Value of `Content-Length`, when the server advertised one.
    pub content_length: Option<u64>,
    /// Body chunks.
    pub body: ByteStream,
}

impl std::fmt::Debug for HttpResponse {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HttpResponse")
            .field("content_length", &self.content_length)
            .finish_non_exhaustive()
    }
}

/// Transport used to talk to provider APIs and download artifacts.
#[async_trait]
pub trait HttpClient: Send + Sync + std::fmt::Debug {
    /// Performs a GET and buffers the whole body. Used for API payloads only.
    async fn get_bytes(&self, url: &str) -> Result<Vec<u8>>;

    /// Performs a GET and returns the body as a stream. Used for artifacts.
    async fn get_stream(&self, url: &str) -> Result<HttpResponse>;
}

/// Decodes a JSON payload fetched with [`HttpClient::get_bytes`].
pub async fn get_json<T: DeserializeOwned>(http: &dyn HttpClient, url: &str) -> Result<T> {
    let bytes = http.get_bytes(url).await?;
    serde_json::from_slice(&bytes)
        .map_err(|e| Error::invalid_response(url, format!("malformed JSON: {e}")))
}

/// Either a canned body or the status code to answer with.
type MockOutcome = std::result::Result<Vec<u8>, u16>;

/// In-memory transport used by tests: URLs are mapped to canned bodies.
#[derive(Debug, Default, Clone)]
pub struct MockHttpClient {
    responses: Arc<Mutex<HashMap<String, MockOutcome>>>,
    requests: Arc<Mutex<Vec<String>>>,
}

impl MockHttpClient {
    /// Creates an empty mock client.
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers a successful body for `url`.
    pub fn with_body(self, url: impl Into<String>, body: impl Into<Vec<u8>>) -> Self {
        if let Ok(mut map) = self.responses.lock() {
            map.insert(url.into(), Ok(body.into()));
        }
        self
    }

    /// Registers an error status for `url`.
    pub fn with_status(self, url: impl Into<String>, status: u16) -> Self {
        if let Ok(mut map) = self.responses.lock() {
            map.insert(url.into(), Err(status));
        }
        self
    }

    /// URLs requested so far, in order.
    pub fn requests(&self) -> Vec<String> {
        self.requests.lock().map(|r| r.clone()).unwrap_or_default()
    }

    fn lookup(&self, url: &str) -> Result<Vec<u8>> {
        if let Ok(mut log) = self.requests.lock() {
            log.push(url.to_owned());
        }
        let map = self.responses.lock().map_err(|_| Error::Http {
            url: url.to_owned(),
            message: "mock client poisoned".to_owned(),
        })?;
        match map.get(url) {
            Some(Ok(body)) => Ok(body.clone()),
            Some(Err(status)) => Err(Error::Api {
                url: url.to_owned(),
                status: *status,
                body: String::new(),
            }),
            None => Err(Error::Api {
                url: url.to_owned(),
                status: 404,
                body: "no mock registered".to_owned(),
            }),
        }
    }
}

#[async_trait]
impl HttpClient for MockHttpClient {
    async fn get_bytes(&self, url: &str) -> Result<Vec<u8>> {
        self.lookup(url)
    }

    async fn get_stream(&self, url: &str) -> Result<HttpResponse> {
        let body = self.lookup(url)?;
        let len = body.len() as u64;
        let chunks: Vec<Result<Vec<u8>>> = body.chunks(4096).map(|c| Ok(c.to_vec())).collect();
        Ok(HttpResponse {
            content_length: Some(len),
            body: Box::pin(futures_util::stream::iter(chunks)),
        })
    }
}

#[cfg(feature = "reqwest-client")]
pub use reqwest_client::ReqwestClient;

#[cfg(feature = "reqwest-client")]
mod reqwest_client {
    use super::*;
    use futures_util::StreamExt;
    use std::time::Duration;

    /// [`HttpClient`] backed by `reqwest`.
    #[derive(Debug, Clone)]
    pub struct ReqwestClient {
        inner: reqwest::Client,
        retry: RetryPolicy,
    }

    impl ReqwestClient {
        /// Builds a client with `timeout`, `user_agent` and the default
        /// [`RetryPolicy`].
        pub fn new(timeout: Duration, user_agent: &str) -> Result<Self> {
            Self::with_retry(timeout, user_agent, RetryPolicy::default())
        }

        /// Builds a client with an explicit retry policy.
        pub fn with_retry(timeout: Duration, user_agent: &str, retry: RetryPolicy) -> Result<Self> {
            let inner = reqwest::Client::builder()
                .timeout(timeout)
                .user_agent(user_agent)
                .redirect(reqwest::redirect::Policy::limited(10))
                .build()
                .map_err(|e| Error::Http {
                    url: String::new(),
                    message: e.to_string(),
                })?;
            Ok(ReqwestClient { inner, retry })
        }

        /// Sends a GET, retrying transient failures per the retry policy.
        ///
        /// Retries happen before any response body is consumed, so this is
        /// safe for streaming downloads as well as for API calls.
        async fn send(&self, url: &str) -> Result<reqwest::Response> {
            retry_transient(self.retry, || self.send_once(url)).await
        }

        async fn send_once(&self, url: &str) -> Result<reqwest::Response> {
            let response = self.inner.get(url).send().await.map_err(|e| Error::Http {
                url: url.to_owned(),
                message: e.to_string(),
            })?;
            let status = response.status();
            if !status.is_success() {
                let body = response.text().await.unwrap_or_default();
                return Err(Error::Api {
                    url: url.to_owned(),
                    status: status.as_u16(),
                    body: body.chars().take(512).collect(),
                });
            }
            Ok(response)
        }
    }

    #[async_trait]
    impl HttpClient for ReqwestClient {
        async fn get_bytes(&self, url: &str) -> Result<Vec<u8>> {
            let response = self.send(url).await?;
            let bytes = response.bytes().await.map_err(|e| Error::Http {
                url: url.to_owned(),
                message: e.to_string(),
            })?;
            Ok(bytes.to_vec())
        }

        async fn get_stream(&self, url: &str) -> Result<HttpResponse> {
            let response = self.send(url).await?;
            let content_length = response.content_length();
            let url = url.to_owned();
            let body = response.bytes_stream().map(move |chunk| {
                chunk.map(|b| b.to_vec()).map_err(|e| Error::Http {
                    url: url.clone(),
                    message: e.to_string(),
                })
            });
            Ok(HttpResponse {
                content_length,
                body: Box::pin(body),
            })
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)] // tests assert on error paths

    use super::*;

    #[test]
    fn only_transient_failures_are_retried() {
        assert!(is_transient(&Error::Http {
            url: "u".into(),
            message: "reset".into()
        }));
        for status in [429, 500, 502, 503] {
            assert!(is_transient(&Error::Api {
                url: "u".into(),
                status,
                body: String::new()
            }));
        }
        // 4xx will not become successful by being repeated.
        for status in [400, 401, 403, 404, 410] {
            assert!(!is_transient(&Error::Api {
                url: "u".into(),
                status,
                body: String::new()
            }));
        }
        assert!(!is_transient(&Error::UnknownProvider {
            provider: "x".into()
        }));
    }

    /// A policy with the same retry budget but no real waiting.
    fn fast(max_retries: u32) -> RetryPolicy {
        RetryPolicy {
            max_retries,
            initial_backoff: std::time::Duration::ZERO,
            max_backoff: std::time::Duration::ZERO,
        }
    }

    #[tokio::test]
    async fn retries_transient_failures_then_succeeds() -> Result<()> {
        let attempts = std::sync::atomic::AtomicU32::new(0);
        let value = retry_transient(fast(3), || async {
            let n = attempts.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            if n < 2 {
                Err(Error::Api {
                    url: "u".into(),
                    status: 503,
                    body: String::new(),
                })
            } else {
                Ok(n)
            }
        })
        .await?;

        assert_eq!(value, 2);
        assert_eq!(attempts.load(std::sync::atomic::Ordering::SeqCst), 3);
        Ok(())
    }

    #[tokio::test]
    async fn gives_up_after_the_budget_and_never_retries_4xx() {
        let attempts = std::sync::atomic::AtomicU32::new(0);
        let error = retry_transient::<(), _, _>(fast(2), || async {
            attempts.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Err(Error::Api {
                url: "u".into(),
                status: 500,
                body: String::new(),
            })
        })
        .await
        .unwrap_err();
        assert!(matches!(error, Error::Api { status: 500, .. }));
        // One initial attempt plus two retries.
        assert_eq!(attempts.load(std::sync::atomic::Ordering::SeqCst), 3);

        let attempts = std::sync::atomic::AtomicU32::new(0);
        let _ = retry_transient::<(), _, _>(fast(5), || async {
            attempts.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Err(Error::Api {
                url: "u".into(),
                status: 404,
                body: String::new(),
            })
        })
        .await;
        assert_eq!(attempts.load(std::sync::atomic::Ordering::SeqCst), 1);
    }

    #[test]
    fn backoff_grows_and_is_capped() {
        let policy = RetryPolicy {
            max_retries: 5,
            initial_backoff: std::time::Duration::from_millis(100),
            max_backoff: std::time::Duration::from_millis(400),
        };
        let delays: Vec<u128> = (0..5).map(|n| policy.backoff(n).as_millis()).collect();
        assert_eq!(delays, [100, 200, 400, 400, 400]);
        assert_eq!(RetryPolicy::NONE.max_retries, 0);
    }
}
