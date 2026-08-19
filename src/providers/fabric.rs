//! Fabric server launchers.
//!
//! A Fabric "build" is not a single upstream number: it is the combination of
//! a loader version and an installer version, both selected from the Fabric
//! meta API. That pair is modelled explicitly by [`FabricBuildId`].

use std::fmt;
use std::str::FromStr;

use async_trait::async_trait;
use serde::Deserialize;

use crate::error::{Error, Result};
use crate::http::get_json;
use crate::model::{Artifact, ArtifactKind, Build, BuildId, MinecraftVersion, ProviderId};
use crate::providers::{Provider, ProviderContext};

const META_ROOT: &str = "https://meta.fabricmc.net/v2/versions";

/// The loader/installer pair identifying a Fabric build.
///
/// Its string form — used as the normalized [`BuildId`] — is
/// `<loader>+<installer>`, e.g. `0.16.9+1.0.1`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FabricBuildId {
    /// Fabric loader version.
    pub loader: String,
    /// Fabric installer version.
    pub installer: String,
}

impl fmt::Display for FabricBuildId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}+{}", self.loader, self.installer)
    }
}

impl FromStr for FabricBuildId {
    type Err = Error;

    fn from_str(s: &str) -> Result<Self> {
        let (loader, installer) = s.split_once('+').ok_or_else(|| Error::Invalid {
            kind: "FabricBuildId",
            message: format!("`{s}` is not `<loader>+<installer>`"),
        })?;
        if loader.is_empty() || installer.is_empty() {
            return Err(Error::Invalid {
                kind: "FabricBuildId",
                message: format!("`{s}` has an empty component"),
            });
        }
        Ok(FabricBuildId {
            loader: loader.to_owned(),
            installer: installer.to_owned(),
        })
    }
}

#[derive(Debug, Deserialize)]
struct GameVersion {
    version: String,
    #[serde(default)]
    stable: bool,
}

#[derive(Debug, Deserialize)]
struct LoaderEntry {
    loader: LoaderVersion,
}

#[derive(Debug, Deserialize)]
struct LoaderVersion {
    version: String,
    #[serde(default)]
    stable: bool,
}

#[derive(Debug, Deserialize)]
struct InstallerVersion {
    version: String,
    #[serde(default)]
    stable: bool,
}

/// Fabric provider.
///
/// # Snapshot versions
///
/// By default [`Provider::versions`] lists only versions Fabric marks
/// `stable`, i.e. releases. This is a deliberate difference from the
/// TypeScript library, which returned every game version including snapshots:
/// a default API that offers `24w14a` alongside `1.21.8` is more surprising
/// than useful. Snapshots can still be listed with
/// [`FabricProvider::with_snapshots`], and [`Provider::builds`] always works
/// for any version Fabric has a loader for, snapshot or not.
#[derive(Debug, Default)]
pub struct FabricProvider {
    include_snapshots: bool,
}

impl FabricProvider {
    /// Creates the provider, listing stable game versions only.
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates the provider, listing snapshots as well as releases.
    pub fn with_snapshots() -> Self {
        FabricProvider {
            include_snapshots: true,
        }
    }
}

/// Picks the newest stable entry, falling back to the first entry.
///
/// The Fabric meta API returns newest-first, so "first stable" is "newest
/// stable".
fn select_stable<T>(entries: &[T], stable: impl Fn(&T) -> bool) -> Option<&T> {
    entries
        .iter()
        .find(|e| stable(e))
        .or_else(|| entries.first())
}

#[async_trait]
impl Provider for FabricProvider {
    fn id(&self) -> ProviderId {
        ProviderId::FABRIC
    }

    async fn versions(&self, ctx: &ProviderContext) -> Result<Vec<MinecraftVersion>> {
        let url = format!("{META_ROOT}/game");
        let games: Vec<GameVersion> = get_json(ctx.http(), &url).await?;
        // Fabric meta lists newest first; the trait contract is oldest first.
        games
            .into_iter()
            .rev()
            .filter(|g| self.include_snapshots || g.stable)
            .map(|g| MinecraftVersion::new(g.version))
            .collect()
    }

    async fn builds(
        &self,
        ctx: &ProviderContext,
        version: &MinecraftVersion,
    ) -> Result<Vec<Build>> {
        let loader_url = format!("{META_ROOT}/loader/{version}");
        let loaders: Vec<LoaderEntry> = match get_json(ctx.http(), &loader_url).await {
            Ok(loaders) => loaders,
            Err(Error::Api { status: 404, .. }) => {
                return Err(Error::UnsupportedVersion {
                    provider: self.id().to_string(),
                    version: version.to_string(),
                })
            }
            Err(other) => return Err(other),
        };
        if loaders.is_empty() {
            return Err(Error::UnsupportedVersion {
                provider: self.id().to_string(),
                version: version.to_string(),
            });
        }

        let installer_url = format!("{META_ROOT}/installer");
        let installers: Vec<InstallerVersion> = get_json(ctx.http(), &installer_url).await?;
        let installer = select_stable(&installers, |i| i.stable).ok_or_else(|| {
            Error::invalid_response(installer_url.clone(), "no installer versions")
        })?;

        let loader = select_stable(&loaders, |l| l.loader.stable)
            .ok_or_else(|| Error::invalid_response(loader_url.clone(), "no loader versions"))?;

        let build_id = FabricBuildId {
            loader: loader.loader.version.clone(),
            installer: installer.version.clone(),
        };

        Ok(vec![Build {
            provider: self.id(),
            version: version.clone(),
            build_id: BuildId::new(build_id.to_string())?,
            artifact: Artifact {
                name: format!(
                    "fabric-server-mc.{version}-loader.{}-launcher.{}.jar",
                    build_id.loader, build_id.installer
                ),
                url: format!(
                    "{META_ROOT}/loader/{version}/{}/{}/server/jar",
                    build_id.loader, build_id.installer
                ),
                // Fabric meta does not advertise a digest for the launcher.
                hash: None,
                size: None,
                kind: ArtifactKind::Binary,
            },
            published_at: None,
        }])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_id_roundtrips() -> Result<()> {
        let id: FabricBuildId = "0.16.9+1.0.1".parse()?;
        assert_eq!(id.loader, "0.16.9");
        assert_eq!(id.installer, "1.0.1");
        assert_eq!(id.to_string(), "0.16.9+1.0.1");
        Ok(())
    }

    #[test]
    fn build_id_rejects_garbage() {
        assert!("0.16.9".parse::<FabricBuildId>().is_err());
        assert!("+1.0.1".parse::<FabricBuildId>().is_err());
    }
}
