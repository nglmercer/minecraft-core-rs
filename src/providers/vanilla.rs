//! Mojang's official server JARs.
//!
//! Flow: version manifest -> per-version metadata -> `downloads.server`.

use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use serde::Deserialize;

use crate::error::{Error, Result};
use crate::http::get_json;
use crate::model::{
    Artifact, ArtifactHash, ArtifactKind, Build, BuildId, HashAlgorithm, MinecraftVersion,
    ProviderId,
};
use crate::providers::{Provider, ProviderContext};

const MANIFEST_URL: &str = "https://launchermeta.mojang.com/mc/game/version_manifest_v2.json";

#[derive(Debug, Deserialize)]
struct Manifest {
    versions: Vec<ManifestEntry>,
}

#[derive(Debug, Clone, Deserialize)]
struct ManifestEntry {
    id: String,
    url: String,
    #[serde(default)]
    #[serde(rename = "releaseTime")]
    release_time: Option<String>,
}

#[derive(Debug, Deserialize)]
struct VersionMeta {
    downloads: VersionDownloads,
}

#[derive(Debug, Deserialize)]
struct VersionDownloads {
    server: Option<ServerDownload>,
}

#[derive(Debug, Deserialize)]
struct ServerDownload {
    sha1: String,
    size: u64,
    url: String,
}

/// Vanilla (Mojang) provider.
///
/// The version manifest is fetched once per provider instance and cached.
#[derive(Debug, Default)]
pub struct VanillaProvider {
    cache: Mutex<Option<Arc<Vec<ManifestEntry>>>>,
}

impl VanillaProvider {
    /// Creates the provider with an empty manifest cache.
    pub fn new() -> Self {
        Self::default()
    }

    fn cached(&self) -> Option<Arc<Vec<ManifestEntry>>> {
        self.cache.lock().ok().and_then(|c| c.clone())
    }

    async fn manifest(&self, ctx: &ProviderContext) -> Result<Arc<Vec<ManifestEntry>>> {
        if let Some(cached) = self.cached() {
            return Ok(cached);
        }
        let manifest: Manifest = get_json(ctx.http(), MANIFEST_URL).await?;
        let entries = Arc::new(manifest.versions);
        if let Ok(mut cache) = self.cache.lock() {
            *cache = Some(Arc::clone(&entries));
        }
        Ok(entries)
    }
}

#[async_trait]
impl Provider for VanillaProvider {
    fn id(&self) -> ProviderId {
        ProviderId::VANILLA
    }

    async fn versions(&self, ctx: &ProviderContext) -> Result<Vec<MinecraftVersion>> {
        let manifest = self.manifest(ctx).await?;
        // Mojang lists newest first; the trait contract is oldest first.
        manifest
            .iter()
            .rev()
            .map(|entry| MinecraftVersion::new(entry.id.clone()))
            .collect()
    }

    async fn builds(
        &self,
        ctx: &ProviderContext,
        version: &MinecraftVersion,
    ) -> Result<Vec<Build>> {
        let manifest = self.manifest(ctx).await?;
        let entry = manifest
            .iter()
            .find(|entry| entry.id == version.as_str())
            .ok_or_else(|| Error::UnsupportedVersion {
                provider: self.id().to_string(),
                version: version.to_string(),
            })?;

        let meta: VersionMeta = get_json(ctx.http(), &entry.url).await?;
        let server = meta.downloads.server.ok_or_else(|| {
            Error::invalid_response(
                entry.url.clone(),
                format!("version `{version}` has no server download"),
            )
        })?;

        let artifact = Artifact {
            name: format!("minecraft_server.{version}.jar"),
            url: server.url,
            hash: Some(ArtifactHash::new(HashAlgorithm::Sha1, server.sha1)?),
            size: Some(server.size),
            kind: ArtifactKind::Binary,
        };

        Ok(vec![Build {
            provider: self.id(),
            version: version.clone(),
            build_id: BuildId::new(version.as_str())?,
            artifact,
            published_at: entry.release_time.clone(),
        }])
    }
}
