//! Mohist's native API.

use async_trait::async_trait;
use serde::Deserialize;

use crate::error::{Error, Result};
use crate::http::get_json;
use crate::model::{
    Artifact, ArtifactHash, ArtifactKind, Build, BuildId, HashAlgorithm, MinecraftVersion,
    ProviderId,
};
use crate::providers::{Provider, ProviderContext};

const API_ROOT: &str = "https://mohistmc.com/api/v2/projects/mohist";

#[derive(Debug, Deserialize)]
struct ProjectInfo {
    versions: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct BuildsResponse {
    #[serde(default)]
    builds: Vec<BuildEntry>,
}

#[derive(Debug, Deserialize)]
struct BuildEntry {
    number: u64,
    #[serde(default)]
    url: Option<String>,
    #[serde(default, rename = "fileMd5")]
    file_md5: Option<String>,
    #[serde(default, rename = "createdAt")]
    created_at: Option<i64>,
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
        let info: ProjectInfo = get_json(ctx.http(), API_ROOT).await?;
        info.versions
            .into_iter()
            .map(MinecraftVersion::new)
            .collect()
    }

    async fn builds(
        &self,
        ctx: &ProviderContext,
        version: &MinecraftVersion,
    ) -> Result<Vec<Build>> {
        let url = format!("{API_ROOT}/{version}/builds");
        let response: BuildsResponse = match get_json(ctx.http(), &url).await {
            Ok(response) => response,
            Err(Error::Api { status: 404, .. }) => {
                return Err(Error::UnsupportedVersion {
                    provider: self.id().to_string(),
                    version: version.to_string(),
                })
            }
            Err(other) => return Err(other),
        };

        let mut builds = Vec::with_capacity(response.builds.len());
        for entry in response.builds {
            // Builds without a download URL are unusable; skip rather than
            // fabricate a Maven path.
            let Some(download_url) = entry.url.clone() else {
                continue;
            };
            let hash = match entry.file_md5 {
                Some(value) => Some(ArtifactHash::new(HashAlgorithm::Md5, value)?),
                None => None,
            };
            builds.push(Build {
                provider: self.id(),
                version: version.clone(),
                build_id: BuildId::new(entry.number.to_string())?,
                artifact: Artifact {
                    name: format!("mohist-{version}-{}-server.jar", entry.number),
                    url: download_url,
                    hash,
                    size: None,
                    kind: ArtifactKind::Binary,
                },
                published_at: entry.created_at.map(|t| t.to_string()),
            });
        }
        Ok(builds)
    }
}
