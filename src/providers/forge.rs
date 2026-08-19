//! Minecraft Forge installers.
//!
//! # Supported range
//!
//! Only Minecraft **1.12 and newer** is supported. From 1.12 onwards the Maven
//! coordinate is exactly `<mc>-<forge>` and the installer is named
//! `forge-<mc>-<forge>-installer.jar`. Older releases use branch suffixes
//! (`1.7.10-10.13.4.1614-1.7.10`) and inconsistent artifact names; rather than
//! guessing a URL, older versions are rejected with
//! [`Error::UnsupportedVersion`].
//!
//! Forge publishes only two builds per version — `recommended` and `latest` —
//! so those are the two build identifiers this provider can return.

use std::collections::BTreeMap;

use async_trait::async_trait;
use serde::Deserialize;

use crate::error::{Error, Result};
use crate::http::get_json;
use crate::model::{Artifact, ArtifactKind, Build, BuildId, MinecraftVersion, ProviderId};
use crate::providers::{Provider, ProviderContext};

const PROMOTIONS_URL: &str =
    "https://files.minecraftforge.net/net/minecraftforge/forge/promotions_slim.json";
const MAVEN_ROOT: &str = "https://maven.minecraftforge.net/net/minecraftforge/forge";

/// Oldest Minecraft version this provider will construct URLs for.
const MIN_SUPPORTED: (u64, u64) = (1, 12);

#[derive(Debug, Deserialize)]
struct Promotions {
    /// Keys look like `1.20.1-latest` / `1.20.1-recommended`.
    promos: BTreeMap<String, String>,
}

/// Forge provider.
#[derive(Debug, Default)]
pub struct ForgeProvider;

impl ForgeProvider {
    /// Creates the provider.
    pub fn new() -> Self {
        Self
    }
}

/// Splits a promotion key such as `1.20.1-recommended` into its parts.
fn split_promo_key(key: &str) -> Option<(&str, &str)> {
    let (version, channel) = key.rsplit_once('-')?;
    if version.is_empty() || !matches!(channel, "latest" | "recommended") {
        return None;
    }
    Some((version, channel))
}

/// Whether the provider will build a URL for `version`.
fn is_supported(version: &MinecraftVersion) -> bool {
    let parts = version.numeric_parts();
    match parts.as_slice() {
        [major, minor, ..] => (*major, *minor) >= MIN_SUPPORTED,
        _ => false,
    }
}

#[async_trait]
impl Provider for ForgeProvider {
    fn id(&self) -> ProviderId {
        ProviderId::FORGE
    }

    async fn versions(&self, ctx: &ProviderContext) -> Result<Vec<MinecraftVersion>> {
        let promotions: Promotions = get_json(ctx.http(), PROMOTIONS_URL).await?;
        let mut versions: Vec<MinecraftVersion> = Vec::new();
        for key in promotions.promos.keys() {
            let Some((version, _)) = split_promo_key(key) else {
                continue;
            };
            let version = MinecraftVersion::new(version)?;
            if is_supported(&version) && !versions.contains(&version) {
                versions.push(version);
            }
        }
        // The promotions map is keyed by string, so `1.10` sorts before `1.9`
        // lexically. Order numerically instead, oldest first.
        versions.sort_by_key(|version| version.numeric_parts());
        Ok(versions)
    }

    async fn builds(
        &self,
        ctx: &ProviderContext,
        version: &MinecraftVersion,
    ) -> Result<Vec<Build>> {
        if !is_supported(version) {
            return Err(Error::UnsupportedVersion {
                provider: self.id().to_string(),
                version: version.to_string(),
            });
        }

        let promotions: Promotions = get_json(ctx.http(), PROMOTIONS_URL).await?;
        let mut builds = Vec::new();
        // `recommended` first so that `latest` wins ties in client ordering.
        for channel in ["recommended", "latest"] {
            let Some(forge_version) = promotions.promos.get(&format!("{version}-{channel}")) else {
                continue;
            };
            let coordinate = format!("{version}-{forge_version}");
            let name = format!("forge-{coordinate}-installer.jar");
            builds.push(Build {
                provider: self.id(),
                version: version.clone(),
                build_id: BuildId::new(format!("{forge_version}-{channel}"))?,
                artifact: Artifact {
                    url: format!("{MAVEN_ROOT}/{coordinate}/{name}"),
                    name,
                    // Forge publishes `.sha1` sidecar files rather than
                    // digests in the promotions payload.
                    hash: None,
                    size: None,
                    kind: ArtifactKind::Installer,
                },
                published_at: None,
            });
        }

        if builds.is_empty() {
            return Err(Error::UnsupportedVersion {
                provider: self.id().to_string(),
                version: version.to_string(),
            });
        }
        Ok(builds)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_promo_keys() {
        assert_eq!(split_promo_key("1.20.1-latest"), Some(("1.20.1", "latest")));
        assert_eq!(
            split_promo_key("1.7.10-recommended"),
            Some(("1.7.10", "recommended"))
        );
        assert_eq!(split_promo_key("1.20.1-beta"), None);
        assert_eq!(split_promo_key("nonsense"), None);
    }

    #[test]
    fn version_range_is_explicit() -> Result<()> {
        assert!(is_supported(&MinecraftVersion::new("1.20.1")?));
        assert!(is_supported(&MinecraftVersion::new("1.12")?));
        assert!(!is_supported(&MinecraftVersion::new("1.7.10")?));
        assert!(!is_supported(&MinecraftVersion::new("24w14a")?));
        Ok(())
    }
}
