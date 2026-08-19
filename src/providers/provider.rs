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

    /// All Minecraft versions the provider offers builds for.
    async fn versions(&self, ctx: &ProviderContext) -> Result<Vec<MinecraftVersion>>;

    /// All builds for `version`, in provider order.
    ///
    /// The client sorts the result, so implementations need not.
    async fn builds(&self, ctx: &ProviderContext, version: &MinecraftVersion)
        -> Result<Vec<Build>>;
}
