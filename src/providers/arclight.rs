//! Arclight, published as GitHub releases.
//!
//! Arclight has no dedicated API, so the Minecraft version has to be recovered
//! from release tags and asset file names. All of that parsing lives in pure
//! functions ([`minecraft_version_from_asset`], [`minecraft_version_from_tag`],
//! [`select_server_asset`]) so it can be tested against historical fixtures
//! without any HTTP.
//!
//! Prereleases are test builds and are excluded from both version and build
//! listings. Each release ships one JAR per mod loader, so the provider is
//! parameterised by [`ArclightFlavor`] (Forge by default).

use async_trait::async_trait;
use serde::Deserialize;

use crate::error::{Error, Result};
use crate::http::get_json;
use crate::model::{Artifact, ArtifactKind, Build, BuildId, MinecraftVersion, ProviderId};
use crate::providers::{Provider, ProviderContext};

const RELEASES_URL: &str = "https://api.github.com/repos/IzzelAliz/Arclight/releases";
/// GitHub caps `per_page` at 100.
const PER_PAGE: usize = 100;
/// Upper bound on pagination so a misbehaving API cannot loop forever.
const MAX_PAGES: usize = 5;

/// A GitHub release.
#[derive(Debug, Clone, Deserialize)]
pub struct Release {
    /// Git tag, e.g. `1.20.1/1.0.1` or `Trials/1.21`.
    pub tag_name: String,
    /// Publication timestamp (RFC 3339).
    #[serde(default)]
    pub published_at: Option<String>,
    /// Whether the release is a prerelease.
    #[serde(default)]
    pub prerelease: bool,
    /// Attached files.
    #[serde(default)]
    pub assets: Vec<Asset>,
}

/// A file attached to a [`Release`].
#[derive(Debug, Clone, Deserialize)]
pub struct Asset {
    /// File name.
    pub name: String,
    /// Direct download URL.
    pub browser_download_url: String,
    /// Size in bytes.
    #[serde(default)]
    pub size: Option<u64>,
}

/// Whether `text` looks like a Minecraft release version (`1.20`, `1.20.1`).
fn looks_like_version(text: &str) -> bool {
    let parts: Vec<&str> = text.split('.').collect();
    (2..=3).contains(&parts.len())
        && parts
            .iter()
            .all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()))
        && parts[0] == "1"
}

/// Recovers the Minecraft version from an Arclight asset file name.
///
/// Handles both `arclight-1.20.1-1.0.1.jar` and the newer
/// `arclight-forge-1.20.1-1.0.2.jar` layout.
pub fn minecraft_version_from_asset(name: &str) -> Option<MinecraftVersion> {
    let stem = name.strip_suffix(".jar").unwrap_or(name);
    stem.split('-')
        .find(|segment| looks_like_version(segment))
        .and_then(|segment| MinecraftVersion::new(segment).ok())
}

/// Recovers the Minecraft version from a release tag, when the tag carries one.
///
/// Real tags take the form `<codename>/<arclight version>` — `Trials/1.0.6`,
/// `FeudalKings/1.0.1`, `horn/1.0.5` — with a minority using the Minecraft
/// version as the codename (`1.18/1.0.12`). Only the **first** component is
/// considered: the second is Arclight's own version and is itself
/// version-shaped, so scanning the whole tag would happily report `1.0.6` as a
/// Minecraft version. Asset names remain the primary source.
pub fn minecraft_version_from_tag(tag: &str) -> Option<MinecraftVersion> {
    let head = tag.split('/').next()?;
    if !looks_like_version(head) {
        return None;
    }
    MinecraftVersion::new(head).ok()
}

/// The mod loader an Arclight build embeds.
///
/// Releases ship one JAR per loader (`arclight-forge-…`, `arclight-fabric-…`,
/// `arclight-neoforge-…`), so a provider has to pick one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ArclightFlavor {
    /// Minecraft Forge (the default, and Arclight's original target).
    #[default]
    Forge,
    /// NeoForge.
    NeoForge,
    /// Fabric.
    Fabric,
}

impl ArclightFlavor {
    /// The infix used in asset file names.
    fn infix(self) -> &'static str {
        match self {
            ArclightFlavor::Forge => "-forge-",
            ArclightFlavor::NeoForge => "-neoforge-",
            ArclightFlavor::Fabric => "-fabric-",
        }
    }
}

/// Picks the runnable server JAR for `flavor` out of a release's assets.
///
/// Sources, javadoc, API and installer jars are excluded. Returns `None` when
/// the release does not ship that loader — not every release ships all three.
pub fn select_server_asset(release: &Release, flavor: ArclightFlavor) -> Option<&Asset> {
    release.assets.iter().find(|asset| {
        let name = asset.name.to_ascii_lowercase();
        name.ends_with(".jar")
            && name.contains(flavor.infix())
            // `-neoforge-` also contains `-forge-`'s letters but not its
            // leading hyphen boundary, so `contains` is unambiguous here.
            && !(flavor == ArclightFlavor::Forge && name.contains("-neoforge-"))
            && !name.contains("sources")
            && !name.contains("javadoc")
            && !name.contains("-api-")
            && !name.contains("installer")
    })
}

/// Arclight provider.
#[derive(Debug, Default)]
pub struct ArclightProvider {
    flavor: ArclightFlavor,
}

impl ArclightProvider {
    /// Creates the provider for the default (Forge) flavor.
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates the provider for a specific loader flavor.
    pub fn with_flavor(flavor: ArclightFlavor) -> Self {
        ArclightProvider { flavor }
    }

    async fn releases(&self, ctx: &ProviderContext) -> Result<Vec<Release>> {
        let mut all = Vec::new();
        for page in 1..=MAX_PAGES {
            let url = format!("{RELEASES_URL}?per_page={PER_PAGE}&page={page}");
            let releases: Vec<Release> = match get_json(ctx.http(), &url).await {
                Ok(releases) => releases,
                // GitHub answers 403 (or 429) when the anonymous rate limit is
                // exhausted. Always surface that: returning the pages we did
                // get would silently hide releases, which downstream turns
                // into a false `UnsupportedVersion` for older versions.
                Err(error @ Error::Api { status: 403, .. })
                | Err(error @ Error::Api { status: 429, .. }) => return Err(error),
                Err(Error::Api { status: 404, .. }) => break,
                Err(other) => return Err(other),
            };
            let exhausted = releases.len() < PER_PAGE;
            all.extend(releases);
            if exhausted {
                break;
            }
        }
        Ok(all)
    }
}

#[async_trait]
impl Provider for ArclightProvider {
    fn id(&self) -> ProviderId {
        ProviderId::ARCLIGHT
    }

    async fn versions(&self, ctx: &ProviderContext) -> Result<Vec<MinecraftVersion>> {
        let releases = self.releases(ctx).await?;
        let mut versions = Vec::new();
        // GitHub returns newest first; the trait contract is oldest first.
        for release in releases.iter().rev().filter(|r| !r.prerelease) {
            let Some(version) = release_version(release, self.flavor) else {
                continue;
            };
            if !versions.contains(&version) {
                versions.push(version);
            }
        }
        Ok(versions)
    }

    async fn builds(
        &self,
        ctx: &ProviderContext,
        version: &MinecraftVersion,
    ) -> Result<Vec<Build>> {
        let releases = self.releases(ctx).await?;
        let mut builds = Vec::new();
        for release in releases.iter().filter(|r| !r.prerelease) {
            if release_version(release, self.flavor).as_ref() != Some(version) {
                continue;
            }
            let Some(asset) = select_server_asset(release, self.flavor) else {
                continue;
            };
            builds.push(Build {
                provider: self.id(),
                version: version.clone(),
                build_id: BuildId::new(release.tag_name.clone())?,
                artifact: Artifact {
                    name: asset.name.clone(),
                    url: asset.browser_download_url.clone(),
                    // GitHub release assets carry no digest.
                    hash: None,
                    size: asset.size,
                    kind: ArtifactKind::Binary,
                },
                published_at: release.published_at.clone(),
            });
        }

        // GitHub returns releases newest-first; the client treats the last
        // build as the newest, so flip the order here.
        builds.reverse();

        if builds.is_empty() {
            return Err(Error::UnsupportedVersion {
                provider: self.id().to_string(),
                version: version.to_string(),
            });
        }
        Ok(builds)
    }
}

/// The Minecraft version a release targets: asset name first, tag as fallback.
///
/// Tags are usually codenames, so the asset name is what actually carries the
/// version in practice.
fn release_version(release: &Release, flavor: ArclightFlavor) -> Option<MinecraftVersion> {
    select_server_asset(release, flavor)
        .and_then(|asset| minecraft_version_from_asset(&asset.name))
        .or_else(|| minecraft_version_from_tag(&release.tag_name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_asset_names() {
        for (name, expected) in [
            ("arclight-1.20.1-1.0.1.jar", Some("1.20.1")),
            ("arclight-forge-1.20.1-1.0.2.jar", Some("1.20.1")),
            ("arclight-fabric-1.21-1.0.3.jar", Some("1.21")),
            // Real names carry a trailing commit hash.
            ("arclight-forge-1.21.1-1.0.1-8ec9529.jar", Some("1.21.1")),
            ("arclight-fabric-1.21-1.0.0-SNAPSHOT.jar", Some("1.21")),
            ("arclight-1.20.1-1.0.1-sources.jar", Some("1.20.1")),
            ("README.md", None),
        ] {
            assert_eq!(
                minecraft_version_from_asset(name).map(|v| v.to_string()),
                expected.map(str::to_owned),
                "asset `{name}`"
            );
        }
    }

    #[test]
    fn parses_tags() {
        for (tag, expected) in [
            // Version-shaped codename: usable.
            ("1.18/1.0.12", Some("1.18")),
            ("1.20.1/1.0.1", Some("1.20.1")),
            // Real codename tags carry no Minecraft version. The trailing
            // component is Arclight's own version and must not be mistaken
            // for one.
            ("Trials/1.0.6", None),
            ("FeudalKings/1.0.1", None),
            ("horn/1.0.5", None),
            ("nightly", None),
        ] {
            assert_eq!(
                minecraft_version_from_tag(tag).map(|v| v.to_string()),
                expected.map(str::to_owned),
                "tag `{tag}`"
            );
        }
    }

    fn release_with(names: &[&str]) -> Release {
        Release {
            tag_name: "Whisper/1.0.4".to_owned(),
            published_at: None,
            prerelease: false,
            assets: names
                .iter()
                .map(|name| Asset {
                    name: (*name).to_owned(),
                    browser_download_url: format!("https://example.invalid/{name}"),
                    size: Some(10),
                })
                .collect(),
        }
    }

    #[test]
    fn excludes_source_jars() {
        let release = release_with(&[
            "arclight-forge-1.20.4-1.0.4-sources.jar",
            "arclight-forge-1.20.4-1.0.4.jar",
        ]);
        assert_eq!(
            select_server_asset(&release, ArclightFlavor::Forge).map(|a| a.name.as_str()),
            Some("arclight-forge-1.20.4-1.0.4.jar")
        );
    }

    #[test]
    fn forge_does_not_match_neoforge() {
        let release = release_with(&[
            "arclight-fabric-1.20.4-1.0.4.jar",
            "arclight-neoforge-1.20.4-1.0.4.jar",
            "arclight-forge-1.20.4-1.0.4.jar",
        ]);
        for (flavor, expected) in [
            (ArclightFlavor::Forge, "arclight-forge-1.20.4-1.0.4.jar"),
            (
                ArclightFlavor::NeoForge,
                "arclight-neoforge-1.20.4-1.0.4.jar",
            ),
            (ArclightFlavor::Fabric, "arclight-fabric-1.20.4-1.0.4.jar"),
        ] {
            assert_eq!(
                select_server_asset(&release, flavor).map(|a| a.name.as_str()),
                Some(expected),
                "flavor {flavor:?}"
            );
        }
    }

    #[test]
    fn missing_flavor_yields_nothing() {
        let release = release_with(&["arclight-fabric-1.21-1.0.0.jar"]);
        assert!(select_server_asset(&release, ArclightFlavor::Forge).is_none());
    }
}
