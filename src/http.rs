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
    }

    impl ReqwestClient {
        /// Builds a client with `timeout` and `user_agent`.
        pub fn new(timeout: Duration, user_agent: &str) -> Result<Self> {
            let inner = reqwest::Client::builder()
                .timeout(timeout)
                .user_agent(user_agent)
                .redirect(reqwest::redirect::Policy::limited(10))
                .build()
                .map_err(|e| Error::Http {
                    url: String::new(),
                    message: e.to_string(),
                })?;
            Ok(ReqwestClient { inner })
        }

        async fn send(&self, url: &str) -> Result<reqwest::Response> {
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
