//! Purpur's downloads API.

use async_trait::async_trait;
use serde::Deserialize;

use crate::error::{Error, Result};
use crate::http::get_json;
use crate::model::{
    Artifact, ArtifactHash, ArtifactKind, Build, BuildId, HashAlgorithm, MinecraftVersion,
    ProviderId,
};
use crate::providers::{Provider, ProviderContext};

const API_ROOT: &str = "https://api.purpurmc.org/v2/purpur";

#[derive(Debug, Deserialize)]
struct ProjectInfo {
    versions: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct VersionInfo {
    builds: VersionBuilds,
}

#[derive(Debug, Deserialize)]
struct VersionBuilds {
    #[serde(default)]
    all: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct BuildDetail {
    #[serde(default)]
    md5: Option<String>,
    #[serde(default)]
    timestamp: Option<i64>,
}

/// Purpur provider.
///
/// Purpur only exposes a digest through its per-build detail endpoint. To keep
/// listing a single request, [`Provider::builds`] hydrates the MD5 of the
/// newest build only; older builds are returned without a hash.
#[derive(Debug, Default)]
pub struct PurpurProvider;

impl PurpurProvider {
    /// Creates the provider.
    pub fn new() -> Self {
        Self
    }
}

#[async_trait]
impl Provider for PurpurProvider {
    fn id(&self) -> ProviderId {
        ProviderId::PURPUR
    }

    /// Lists every version, oldest first (which is Purpur's own order).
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
        let url = format!("{API_ROOT}/{version}");
        let info: VersionInfo = match get_json(ctx.http(), &url).await {
            Ok(info) => info,
            Err(Error::Api { status: 404, .. }) => {
                return Err(Error::UnsupportedVersion {
                    provider: self.id().to_string(),
                    version: version.to_string(),
                })
            }
            Err(other) => return Err(other),
        };

        let newest = info.builds.all.last().cloned();
        let mut builds = Vec::with_capacity(info.builds.all.len());
        for id in info.builds.all {
            let is_newest = Some(&id) == newest.as_ref();
            let (hash, published_at) = if is_newest {
                let detail_url = format!("{API_ROOT}/{version}/{id}");
                let detail: BuildDetail = get_json(ctx.http(), &detail_url).await?;
                let hash = match detail.md5 {
                    Some(value) => Some(ArtifactHash::new(HashAlgorithm::Md5, value)?),
                    None => None,
                };
                (hash, detail.timestamp.map(|t| t.to_string()))
            } else {
                (None, None)
            };

            builds.push(Build {
                provider: self.id(),
                version: version.clone(),
                build_id: BuildId::new(id.clone())?,
                artifact: Artifact {
                    name: format!("purpur-{version}-{id}.jar"),
                    url: format!("{API_ROOT}/{version}/{id}/download"),
                    hash,
                    size: None,
                    kind: ArtifactKind::Binary,
                },
                published_at,
            });
        }
        Ok(builds)
    }
}
