//! The public entry point: [`MinecraftClient`].

use std::future::{Future, IntoFuture};
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use crate::download::{Downloader, ProgressCallback};
use crate::error::{Error, Result};
use crate::http::{HttpClient, RetryPolicy, Timeouts};
use crate::model::{Build, DownloadOptions, DownloadResult, MinecraftVersion, ProviderId};
use crate::providers::{Provider, ProviderContext, ProviderRegistry};

/// Default deadline for a buffered API request.
///
/// This bounds provider API calls only. Artifact downloads are bounded by
/// [`Timeouts::connect`] and [`Timeouts::read`] instead, so a large jar is
/// never failed for taking a long time while it is making steady progress.
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(30);

/// High-level client: provider lookup, build listing and downloads.
#[derive(Debug, Clone)]
pub struct MinecraftClient {
    registry: ProviderRegistry,
    context: ProviderContext,
    downloader: Downloader,
}

impl MinecraftClient {
    /// Starts building a client.
    pub fn builder() -> MinecraftClientBuilder {
        MinecraftClientBuilder::default()
    }

    /// Identifiers of every registered provider.
    pub fn providers(&self) -> Vec<ProviderId> {
        self.registry.ids()
    }

    /// Looks up a registered provider.
    pub fn provider(&self, provider: &str) -> Result<Arc<dyn Provider>> {
        self.registry.get(provider)
    }

    /// Lists the Minecraft versions offered by `provider`.
    pub async fn versions(&self, provider: &str) -> Result<Vec<MinecraftVersion>> {
        self.registry.get(provider)?.versions(&self.context).await
    }

    /// Lists the builds of `version`, ordered oldest first.
    ///
    /// Ordering rule: numeric build identifiers sort ascending; non-numeric
    /// identifiers keep the order the provider returned them in and sort after
    /// numeric ones. This is applied once here so providers never re-implement
    /// it, and it is why [`Provider::builds`] is contractually required to
    /// return builds oldest first.
    ///
    /// [`Provider::builds`]: crate::providers::Provider::builds
    pub async fn builds(&self, provider: &str, version: &str) -> Result<Vec<Build>> {
        let version = MinecraftVersion::new(version)?;
        let mut builds = self
            .registry
            .get(provider)?
            .builds(&self.context, &version)
            .await?;
        sort_builds(&mut builds);
        Ok(builds)
    }

    /// Fetches one specific build.
    pub async fn build(&self, provider: &str, version: &str, build_id: &str) -> Result<Build> {
        let builds = self.builds(provider, version).await?;
        builds
            .into_iter()
            .find(|build| build.build_id.as_str() == build_id)
            .ok_or_else(|| Error::BuildNotFound {
                provider: provider.to_owned(),
                version: version.to_owned(),
                build: build_id.to_owned(),
            })
    }

    /// Fetches the newest build of `version`.
    ///
    /// "Newest" is the last element of [`Self::builds`]: the highest numeric
    /// build id, or — for providers with non-numeric ids — the last build the
    /// provider returned, per the [`Provider::builds`] ordering contract.
    ///
    /// [`Provider::builds`]: crate::providers::Provider::builds
    pub async fn latest_build(&self, provider: &str, version: &str) -> Result<Build> {
        let builds = self.builds(provider, version).await?;
        builds
            .into_iter()
            .next_back()
            .ok_or_else(|| Error::UnsupportedVersion {
                provider: provider.to_owned(),
                version: version.to_owned(),
            })
    }

    /// Downloads an already-resolved build.
    ///
    /// ```no_run
    /// # async fn run() -> minecraft_core::Result<()> {
    /// let client = minecraft_core::MinecraftClient::builder().build()?;
    /// let build = client.latest_build("paper", "1.21.8").await?;
    /// client.download(&build).to("./server/server.jar").await?;
    /// # Ok(()) }
    /// ```
    pub fn download<'a>(&'a self, build: &'a Build) -> DownloadRequest<'a> {
        DownloadRequest {
            client: self,
            source: Source::Resolved(build),
            path: None,
            options: DownloadOptions::default(),
        }
    }

    /// Resolves the newest build of `version` and downloads it.
    pub fn download_latest<'a>(
        &'a self,
        provider: &'a str,
        version: &'a str,
    ) -> DownloadRequest<'a> {
        DownloadRequest {
            client: self,
            source: Source::Latest { provider, version },
            path: None,
            options: DownloadOptions::default(),
        }
    }

    async fn run_download(
        &self,
        source: Source<'_>,
        path: Option<PathBuf>,
        options: DownloadOptions,
    ) -> Result<DownloadResult> {
        let resolved;
        let build = match source {
            Source::Resolved(build) => build,
            Source::Latest { provider, version } => {
                resolved = self.latest_build(provider, version).await?;
                &resolved
            }
        };
        let path = path.unwrap_or_else(|| PathBuf::from(&build.artifact.name));
        self.downloader
            .download(&build.artifact, &path, &options)
            .await
    }
}

fn sort_builds(builds: &mut [Build]) {
    let keys: Vec<(u8, u64, usize)> = builds
        .iter()
        .enumerate()
        .map(|(index, build)| match build.build_id.as_number() {
            Some(number) => (0, number, index),
            None => (1, 0, index),
        })
        .collect();
    let mut order: Vec<usize> = (0..builds.len()).collect();
    order.sort_by_key(|&i| keys[i]);
    apply_permutation(builds, &order);
}

fn apply_permutation(builds: &mut [Build], order: &[usize]) {
    let mut sorted: Vec<Option<Build>> = builds.iter().cloned().map(Some).collect();
    for (target, &source) in order.iter().enumerate() {
        if let Some(build) = sorted[source].take() {
            builds[target] = build;
        }
    }
}

enum Source<'a> {
    Resolved(&'a Build),
    Latest { provider: &'a str, version: &'a str },
}

/// A pending download, configured with the builder methods and then awaited.
pub struct DownloadRequest<'a> {
    client: &'a MinecraftClient,
    source: Source<'a>,
    path: Option<PathBuf>,
    options: DownloadOptions,
}

impl<'a> DownloadRequest<'a> {
    /// Sets the destination path. Defaults to the artifact name in the current
    /// directory.
    pub fn to(mut self, path: impl AsRef<Path>) -> Self {
        self.path = Some(path.as_ref().to_path_buf());
        self
    }

    /// Enables or disables digest verification (enabled by default).
    pub fn verify(mut self, verify: bool) -> Self {
        self.options.verify = verify;
        self
    }

    /// Re-downloads even when a valid file already exists.
    pub fn force(mut self, force: bool) -> Self {
        self.options.force = force;
        self
    }
}

impl<'a> IntoFuture for DownloadRequest<'a> {
    type Output = Result<DownloadResult>;
    type IntoFuture = Pin<Box<dyn Future<Output = Self::Output> + Send + 'a>>;

    fn into_future(self) -> Self::IntoFuture {
        Box::pin(async move {
            self.client
                .run_download(self.source, self.path, self.options)
                .await
        })
    }
}

/// Builder for [`MinecraftClient`].
#[derive(Default)]
pub struct MinecraftClientBuilder {
    http: Option<Arc<dyn HttpClient>>,
    registry: Option<ProviderRegistry>,
    timeouts: Option<Timeouts>,
    user_agent: Option<String>,
    retry: Option<RetryPolicy>,
    on_progress: Option<ProgressCallback>,
}

impl std::fmt::Debug for MinecraftClientBuilder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MinecraftClientBuilder")
            .field("timeouts", &self.timeouts)
            .field("user_agent", &self.user_agent)
            .field("retry", &self.retry)
            .finish_non_exhaustive()
    }
}

impl MinecraftClientBuilder {
    /// Uses a custom transport. Required when the `reqwest-client` feature is
    /// disabled; also how tests inject fixtures.
    pub fn http_client(mut self, http: Arc<dyn HttpClient>) -> Self {
        self.http = Some(http);
        self
    }

    /// Replaces the provider registry (defaults to every built-in provider).
    pub fn registry(mut self, registry: ProviderRegistry) -> Self {
        self.registry = Some(registry);
        self
    }

    /// Registers an extra provider on top of the current registry.
    pub fn provider(mut self, provider: Arc<dyn Provider>) -> Self {
        self.registry
            .get_or_insert_with(ProviderRegistry::with_builtins)
            .register(provider);
        self
    }

    /// Total deadline for a single provider **API** request.
    ///
    /// This deliberately does not cap artifact downloads: a 200 MB jar that
    /// keeps arriving is healthy no matter how long it takes. Use
    /// [`Self::timeouts`] to bound downloads or to tune the connect and stall
    /// budgets independently.
    pub fn timeout(mut self, timeout: Duration) -> Self {
        self.timeouts = Some(Timeouts::from_api_timeout(timeout));
        self
    }

    /// Full timeout budget for the built-in transport, overriding
    /// [`Self::timeout`].
    pub fn timeouts(mut self, timeouts: Timeouts) -> Self {
        self.timeouts = Some(timeouts);
        self
    }

    /// Retry policy for the built-in transport. Defaults to
    /// [`RetryPolicy::default`]; pass [`RetryPolicy::NONE`] to disable.
    pub fn retry(mut self, retry: RetryPolicy) -> Self {
        self.retry = Some(retry);
        self
    }

    /// User agent for the built-in transport.
    pub fn user_agent(mut self, user_agent: impl Into<String>) -> Self {
        self.user_agent = Some(user_agent.into());
        self
    }

    /// Installs a download progress callback.
    pub fn on_progress(mut self, callback: ProgressCallback) -> Self {
        self.on_progress = Some(callback);
        self
    }

    /// Builds the client.
    ///
    /// Fails when no transport was supplied and the `reqwest-client` feature
    /// is disabled, or when the built-in transport cannot be constructed.
    pub fn build(self) -> Result<MinecraftClient> {
        let retry = self.retry.unwrap_or_default();
        let http = match self.http {
            Some(http) => http,
            None => default_http(
                self.timeouts.unwrap_or_default(),
                self.user_agent
                    .as_deref()
                    .unwrap_or(crate::http::DEFAULT_USER_AGENT),
                retry,
            )?,
        };
        // The downloader retries whole downloads under the same policy the
        // transport uses for single requests: a stream that dies mid-jar is
        // not something `HttpClient` can retry on the caller's behalf.
        let mut downloader = Downloader::new(Arc::clone(&http)).with_retry(retry);
        if let Some(callback) = self.on_progress {
            downloader = downloader.with_progress(callback);
        }
        Ok(MinecraftClient {
            registry: self
                .registry
                .unwrap_or_else(ProviderRegistry::with_builtins),
            context: ProviderContext::new(http),
            downloader,
        })
    }
}

#[cfg(feature = "reqwest-client")]
fn default_http(
    timeouts: Timeouts,
    user_agent: &str,
    retry: RetryPolicy,
) -> Result<Arc<dyn HttpClient>> {
    Ok(Arc::new(crate::http::ReqwestClient::with_retry(
        timeouts, user_agent, retry,
    )?))
}

#[cfg(not(feature = "reqwest-client"))]
fn default_http(
    _timeouts: Timeouts,
    _user_agent: &str,
    _retry: RetryPolicy,
) -> Result<Arc<dyn HttpClient>> {
    Err(Error::Invalid {
        kind: "MinecraftClient",
        message: "no HTTP client: enable the `reqwest-client` feature or call \
                  `http_client(..)`"
            .to_owned(),
    })
}
