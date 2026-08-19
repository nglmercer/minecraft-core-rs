//! The [`Provider`] trait and the context handed to implementations.

use std::sync::Arc;

use async_trait::async_trait;

use crate::error::Result;
use crate::http::HttpClient;
use crate::model::{Build, MinecraftVersion, ProviderId};

/// Everything a provider is allowed to reach for: an HTTP transport.
///
/// Providers must not construct their own transport; that keeps timeouts,
/// user agent and test injection in one place.
#[derive(Debug, Clone)]
pub struct ProviderContext {
    http: Arc<dyn HttpClient>,
}

impl ProviderContext {
    /// Creates a context around `http`.
    pub fn new(http: Arc<dyn HttpClient>) -> Self {
        ProviderContext { http }
    }

    /// The shared HTTP transport.
    pub fn http(&self) -> &dyn HttpClient {
        self.http.as_ref()
    }
}

/// A source of Minecraft server builds.
///
/// Implementations expose only the two primitive operations; ordering,
/// "latest build" selection and downloading are implemented once by
/// [`crate::MinecraftClient`].
#[async_trait]
pub trait Provider: Send + Sync + std::fmt::Debug {
    /// Stable identifier this provider is registered under.
    fn id(&self) -> ProviderId;

    /// All Minecraft versions the provider offers builds for, **ordered
    /// oldest first**.
    ///
    /// Upstream APIs disagree wildly here — some list newest first, some
    /// oldest first, some in no order at all — so implementations normalize.
    /// Callers can therefore always rely on `versions().last()` being the
    /// newest, matching the same convention as [`Provider::builds`].
    async fn versions(&self, ctx: &ProviderContext) -> Result<Vec<MinecraftVersion>>;

    /// All builds for `version`, **ordered oldest first**.
    ///
    /// # Ordering contract
    ///
    /// This is part of the trait's contract, not a hint:
    ///
    /// * When every [`BuildId`] is numeric, the client sorts them ascending
    ///   and the returned order does not matter.
    /// * When build ids are **not** numeric (Forge channels, Fabric
    ///   loader/installer pairs, Arclight tags), the client cannot compare
    ///   them and preserves the order returned here, treating the **last**
    ///   element as the newest.
    ///
    /// An implementation whose upstream returns newest-first must therefore
    /// reverse before returning — [`ArclightProvider`] does exactly this for
    /// the GitHub releases API. Violating the contract makes
    /// [`MinecraftClient::latest_build`] return the oldest build.
    ///
    /// [`BuildId`]: crate::model::BuildId
    /// [`ArclightProvider`]: crate::providers::ArclightProvider
    /// [`MinecraftClient::latest_build`]: crate::MinecraftClient::latest_build
    async fn builds(&self, ctx: &ProviderContext, version: &MinecraftVersion)
        -> Result<Vec<Build>>;
}
