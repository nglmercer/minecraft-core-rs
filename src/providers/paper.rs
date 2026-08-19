//! PaperMC's downloads API, shared by Paper, Velocity, Folia and Waterfall.

use std::collections::HashMap;

use async_trait::async_trait;
use serde::Deserialize;

use crate::error::{Error, Result};
use crate::http::get_json;
use crate::model::{
    Artifact, ArtifactHash, ArtifactKind, Build, BuildId, HashAlgorithm, MinecraftVersion,
    ProviderId,
};
use crate::providers::{Provider, ProviderContext};

const API_ROOT: &str = "https://api.papermc.io/v2/projects";

/// A project hosted on the PaperMC downloads API.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaperProject {
    /// The Paper server.
    Paper,
    /// The Velocity proxy.
    Velocity,
    /// The Folia regionised server.
    Folia,
    /// The Waterfall proxy (legacy).
    Waterfall,
}

impl PaperProject {
    /// The project slug used in API paths.
    pub fn slug(self) -> &'static str {
        match self {
            PaperProject::Paper => "paper",
            PaperProject::Velocity => "velocity",
            PaperProject::Folia => "folia",
            PaperProject::Waterfall => "waterfall",
        }
    }

    fn provider_id(self) -> ProviderId {
        match self {
            PaperProject::Paper => ProviderId::PAPER,
            PaperProject::Velocity => ProviderId::VELOCITY,
            PaperProject::Folia => ProviderId::FOLIA,
            PaperProject::Waterfall => ProviderId::WATERFALL,
        }
    }
}

#[derive(Debug, Deserialize)]
struct ProjectInfo {
    versions: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct BuildsResponse {
    builds: Vec<BuildEntry>,
}

#[derive(Debug, Deserialize)]
struct BuildEntry {
    build: u64,
    #[serde(default)]
    time: Option<String>,
    #[serde(default)]
    downloads: HashMap<String, DownloadEntry>,
}

#[derive(Debug, Deserialize)]
struct DownloadEntry {
    name: String,
    sha256: Option<String>,
}

/// Provider backed by the PaperMC downloads API.
#[derive(Debug)]
pub struct PaperProvider {
    project: PaperProject,
}

impl PaperProvider {
    /// Creates a provider for `project`.
    pub fn new(project: PaperProject) -> Self {
        PaperProvider { project }
    }
}

#[async_trait]
impl Provider for PaperProvider {
    fn id(&self) -> ProviderId {
        self.project.provider_id()
    }

    async fn versions(&self, ctx: &ProviderContext) -> Result<Vec<MinecraftVersion>> {
        let url = format!("{API_ROOT}/{}", self.project.slug());
        let info: ProjectInfo = get_json(ctx.http(), &url).await?;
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
        let slug = self.project.slug();
        let url = format!("{API_ROOT}/{slug}/versions/{version}/builds");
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
            // `application` is the runnable server/proxy JAR; other keys are
            // context-specific extras we do not expose.
            let Some(download) = entry.downloads.get("application") else {
                continue;
            };
            let hash = match &download.sha256 {
                Some(value) => Some(ArtifactHash::new(HashAlgorithm::Sha256, value.clone())?),
                None => None,
            };
            builds.push(Build {
                provider: self.id(),
                version: version.clone(),
                build_id: BuildId::new(entry.build.to_string())?,
                artifact: Artifact {
                    name: download.name.clone(),
                    url: format!(
                        "{API_ROOT}/{slug}/versions/{version}/builds/{}/downloads/{}",
                        entry.build, download.name
                    ),
                    hash,
                    size: None,
                    kind: ArtifactKind::Binary,
                },
                published_at: entry.time.clone(),
            });
        }
        Ok(builds)
    }
}
