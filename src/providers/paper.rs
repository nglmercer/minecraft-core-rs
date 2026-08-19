//! PaperMC's Fill v3 API, shared by Paper, Velocity, Folia and Waterfall.
//!
//! The old `api.papermc.io/v2` service was sunset (it answers HTTP 410) and
//! replaced by `fill.papermc.io/v3`, which differs in three ways this module
//! has to handle:
//!
//! * versions are grouped by minor release instead of returned as a flat list,
//! * downloads are keyed `server:default` and expose `checksums.sha256`,
//!   `size` and a ready-made `url`, so no URL has to be constructed,
//! * builds are returned newest-first.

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

const API_ROOT: &str = "https://fill.papermc.io/v3/projects";

/// Download key holding the runnable server/proxy JAR.
const SERVER_DOWNLOAD: &str = "server:default";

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
    /// Version groups (`"1.21"`) mapped to their versions, newest first.
    versions: HashMap<String, Vec<String>>,
}

#[derive(Debug, Deserialize)]
struct BuildEntry {
    id: u64,
    #[serde(default)]
    time: Option<String>,
    #[serde(default)]
    downloads: HashMap<String, DownloadEntry>,
}

#[derive(Debug, Deserialize)]
struct DownloadEntry {
    name: String,
    url: String,
    #[serde(default)]
    size: Option<u64>,
    #[serde(default)]
    checksums: Checksums,
}

#[derive(Debug, Default, Deserialize)]
struct Checksums {
    #[serde(default)]
    sha256: Option<String>,
}

/// Provider backed by the PaperMC Fill API.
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

/// Orders version groups oldest-first, so the flattened list has a defined
/// order regardless of the map iteration order.
///
/// Groups are dotted numbers (`1.21`, `26.2`) and sort numerically; anything
/// unparseable sorts last in lexical order so it still has a defined position.
fn group_key(group: &str) -> (Vec<u64>, String) {
    let numeric: Option<Vec<u64>> = group.split('.').map(|part| part.parse().ok()).collect();
    match numeric {
        Some(parts) => (parts, String::new()),
        None => (vec![u64::MAX], group.to_owned()),
    }
}

#[async_trait]
impl Provider for PaperProvider {
    fn id(&self) -> ProviderId {
        self.project.provider_id()
    }

    /// Lists every version of the project, oldest first.
    async fn versions(&self, ctx: &ProviderContext) -> Result<Vec<MinecraftVersion>> {
        let url = format!("{API_ROOT}/{}", self.project.slug());
        let info: ProjectInfo = get_json(ctx.http(), &url).await?;

        // Groups arrive as an unordered map and each group lists its versions
        // newest first. Sorting groups oldest-first and reversing within each
        // group yields the oldest-first list the trait requires.
        let mut groups: Vec<(String, Vec<String>)> = info.versions.into_iter().collect();
        groups.sort_by_key(|(group, _)| group_key(group));

        let mut versions = Vec::new();
        for (_, group_versions) in groups {
            for version in group_versions.into_iter().rev() {
                versions.push(MinecraftVersion::new(version)?);
            }
        }
        Ok(versions)
    }

    async fn builds(
        &self,
        ctx: &ProviderContext,
        version: &MinecraftVersion,
    ) -> Result<Vec<Build>> {
        let slug = self.project.slug();
        let url = format!("{API_ROOT}/{slug}/versions/{version}/builds");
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

        let mut builds = Vec::with_capacity(entries.len());
        for entry in entries {
            // Other keys (mappings, context jars) are not runnable servers.
            let Some(download) = entry.downloads.get(SERVER_DOWNLOAD) else {
                continue;
            };
            let hash = match &download.checksums.sha256 {
                Some(value) => Some(ArtifactHash::new(HashAlgorithm::Sha256, value.clone())?),
                None => None,
            };
            builds.push(Build {
                provider: self.id(),
                version: version.clone(),
                build_id: BuildId::new(entry.id.to_string())?,
                artifact: Artifact {
                    name: download.name.clone(),
                    url: download.url.clone(),
                    hash,
                    size: download.size,
                    kind: ArtifactKind::Binary,
                },
                published_at: entry.time.clone(),
            });
        }
        Ok(builds)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_groups_sort_numerically() {
        let mut groups = vec!["1.9", "1.21", "26.2", "1.20", "weird"];
        groups.sort_by_key(|g| group_key(g));
        assert_eq!(groups, ["1.9", "1.20", "1.21", "26.2", "weird"]);
    }
}
