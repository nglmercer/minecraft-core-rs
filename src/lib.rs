//! Fetch and download Minecraft server artifacts.
//!
//! ```no_run
//! # async fn run() -> minecraft_core::Result<()> {
//! use minecraft_core::MinecraftClient;
//!
//! let client = MinecraftClient::builder().build()?;
//!
//! let versions = client.versions("paper").await?;
//! let build = client.latest_build("paper", "1.21.8").await?;
//!
//! client
//!     .download(&build)
//!     .to("./server/server.jar")
//!     .await?;
//! # Ok(()) }
//! ```
//!
//! # Architecture
//!
//! ```text
//! MinecraftClient
//! ├── ProviderRegistry -> VanillaProvider, PaperProvider, ...
//! ├── HttpClient       -> one shared transport
//! └── Downloader       -> streaming, atomic writes, checksums
//! ```
//!
//! Providers only implement [`Provider::versions`] and [`Provider::builds`];
//! ordering, "latest build" selection and downloading are implemented once by
//! the client. Everything a provider returns is normalized into
//! [`Build`]/[`Artifact`], so provider-specific response shapes never escape
//! their module.
//!
//! [`Provider::versions`]: providers::Provider::versions
//! [`Provider::builds`]: providers::Provider::builds

#![forbid(unsafe_code)]
#![deny(missing_docs)]

pub mod download;
pub mod error;
pub mod hash;
pub mod http;
pub mod model;
pub mod providers;

mod client;

pub use client::{DownloadRequest, MinecraftClient, MinecraftClientBuilder, DEFAULT_TIMEOUT};
pub use download::{Downloader, Progress};
pub use error::{Error, Result};
pub use http::{RetryPolicy, Timeouts};
pub use model::{
    Artifact, ArtifactHash, ArtifactKind, Build, BuildId, DownloadOptions, DownloadResult,
    HashAlgorithm, MinecraftVersion, ProviderId,
};
pub use providers::{Provider, ProviderContext, ProviderRegistry};
