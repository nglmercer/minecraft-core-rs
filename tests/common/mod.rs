//! Shared test helpers: fixture loading and fixture-backed clients.
#![allow(clippy::expect_used)] // helpers panic loudly on broken fixtures

use std::sync::Arc;

use minecraft_core::http::MockHttpClient;
use minecraft_core::MinecraftClient;

#[allow(dead_code)] // not every test binary loads fixtures
/// Reads a fixture file from `tests/fixtures`.
pub fn fixture(relative: &str) -> Vec<u8> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(relative);
    std::fs::read(&path).unwrap_or_else(|e| panic!("fixture `{}`: {e}", path.display()))
}

#[allow(dead_code)] // not every test binary builds a client
/// Builds a client backed by `http`, with all built-in providers registered.
pub fn client(http: MockHttpClient) -> MinecraftClient {
    MinecraftClient::builder()
        .http_client(Arc::new(http))
        .build()
        .expect("client with mock transport")
}
