//! Mohist's API.
//!
//! `mohistmc.com/api/v2` no longer responds; the service now lives at
//! `api.mohistmc.com/project/{project}/...`, which is what the official
//! download page uses. Builds expose a SHA-256 digest and a download endpoint
//! that redirects to the artifact.

use async_trait::async_trait;
use serde::Deserialize;

use crate::error::{Error, Result};
use crate::http::get_json;
use crate::model::{
    Artifact, ArtifactHash, ArtifactKind, Build, BuildId, HashAlgorithm, MinecraftVersion,
    ProviderId,
};
use crate::providers::{Provider, ProviderContext};

const API_ROOT: &str = "https://api.mohistmc.com/project/mohist";

#[derive(Debug, Deserialize)]
struct VersionEntry {
    name: String,
}

#[derive(Debug, Deserialize)]
struct BuildEntry {
    id: u64,
    #[serde(default)]
    file_sha256: Option<String>,
    #[serde(default)]
    build_date: Option<String>,
}

/// Mohist provider.
#[derive(Debug, Default)]
pub struct MohistProvider;

impl MohistProvider {
    /// Creates the provider.
    pub fn new() -> Self {
        Self
    }
}

#[async_trait]
impl Provider for MohistProvider {
    fn id(&self) -> ProviderId {
        ProviderId::MOHIST
    }

    async fn versions(&self, ctx: &ProviderContext) -> Result<Vec<MinecraftVersion>> {
        let url = format!("{API_ROOT}/versions");
        let entries: Vec<VersionEntry> = get_json(ctx.http(), &url).await?;
        let mut versions: Vec<MinecraftVersion> = entries
            .into_iter()
            .map(|entry| MinecraftVersion::new(entry.name))
            .collect::<Result<_>>()?;
        // Mohist returns versions in no particular order.
        versions.sort_by_key(|version| version.numeric_parts());
        Ok(versions)
    }

    async fn builds(
        &self,
        ctx: &ProviderContext,
        version: &MinecraftVersion,
    ) -> Result<Vec<Build>> {
        let url = format!("{API_ROOT}/{version}/builds");
        let entries: Vec<BuildEntry> = match get_json(ctx.http(), &url).await {
            Ok(entries) => entries,
            Err(Error::Api { status: 404, .. }) => {
                return Err(Error::UnsupportedVersion {
                    provider: self.id().to_string(),
                    version: version.to_string(),
                })
            }
            Err(other) => return Err(other),
        };

        if entries.is_empty() {
            return Err(Error::UnsupportedVersion {
                provider: self.id().to_string(),
                version: version.to_string(),
            });
        }

        let mut builds = Vec::with_capacity(entries.len());
        for entry in entries {
            let hash = match entry.file_sha256 {
                Some(value) => Some(ArtifactHash::new(HashAlgorithm::Sha256, value)?),
                None => None,
            };
            builds.push(Build {
                provider: self.id(),
                version: version.clone(),
                build_id: BuildId::new(entry.id.to_string())?,
                artifact: Artifact {
                    name: format!("mohist-{version}-{}-server.jar", entry.id),
                    url: format!("{API_ROOT}/{version}/builds/{}/download", entry.id),
                    hash,
                    size: None,
                    kind: ArtifactKind::Binary,
                },
                published_at: entry.build_date,
            });
        }
        Ok(builds)
    }
}
