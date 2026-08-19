//! Arclight, published as GitHub releases.
//!
//! Arclight has no dedicated API, so the Minecraft version has to be recovered
//! from release tags and asset file names. All of that parsing lives in pure
//! functions ([`minecraft_version_from_asset`], [`minecraft_version_from_tag`],
//! [`select_server_asset`]) so it can be tested against historical fixtures
//! without any HTTP.
//!
//! Prereleases are test builds and are excluded from both version and build
//! listings.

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

/// Recovers the Minecraft version from a release tag.
///
/// Tags are either `<mc>/<arclight>` or prefixed variants such as
/// `Trials/1.21`, so the first version-shaped component wins.
pub fn minecraft_version_from_tag(tag: &str) -> Option<MinecraftVersion> {
    tag.split(['/', '-'])
        .find(|segment| looks_like_version(segment))
        .and_then(|segment| MinecraftVersion::new(segment).ok())
}

/// Picks the runnable server JAR out of a release's assets.
///
/// Sources, javadoc, API and installer jars are excluded.
pub fn select_server_asset(release: &Release) -> Option<&Asset> {
    release.assets.iter().find(|asset| {
        let name = asset.name.to_ascii_lowercase();
        name.ends_with(".jar")
            && !name.contains("sources")
            && !name.contains("javadoc")
            && !name.contains("-api")
            && !name.contains("installer")
    })
}

/// Arclight provider.
#[derive(Debug, Default)]
pub struct ArclightProvider;

impl ArclightProvider {
    /// Creates the provider.
    pub fn new() -> Self {
        Self
    }

    async fn releases(&self, ctx: &ProviderContext) -> Result<Vec<Release>> {
        let mut all = Vec::new();
        for page in 1..=MAX_PAGES {
            let url = format!("{RELEASES_URL}?per_page={PER_PAGE}&page={page}");
            let releases: Vec<Release> = match get_json(ctx.http(), &url).await {
                Ok(releases) => releases,
                // GitHub answers 403 (or 429) when the anonymous rate limit is
                // exhausted. Surface that instead of pretending there are no
                // releases.
                Err(Error::Api { status, url, body }) if status == 403 || status == 429 => {
                    if all.is_empty() {
                        return Err(Error::Api { status, url, body });
                    }
                    break;
                }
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
        for release in releases.iter().filter(|r| !r.prerelease) {
            let Some(version) = release_version(release) else {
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
            if release_version(release).as_ref() != Some(version) {
                continue;
            }
            let Some(asset) = select_server_asset(release) else {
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
fn release_version(release: &Release) -> Option<MinecraftVersion> {
    select_server_asset(release)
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
            ("1.20.1/1.0.1", Some("1.20.1")),
            ("Trials/1.21", Some("1.21")),
            ("Trials/1.20.1-1.0.0", Some("1.20.1")),
            ("nightly", None),
        ] {
            assert_eq!(
                minecraft_version_from_tag(tag).map(|v| v.to_string()),
                expected.map(str::to_owned),
                "tag `{tag}`"
            );
        }
    }

    #[test]
    fn excludes_source_jars() {
        let release = Release {
            tag_name: "1.20.1/1.0.1".to_owned(),
            published_at: None,
            prerelease: false,
            assets: vec![
                Asset {
                    name: "arclight-1.20.1-1.0.1-sources.jar".to_owned(),
                    browser_download_url: "https://example.invalid/sources.jar".to_owned(),
                    size: None,
                },
                Asset {
                    name: "arclight-1.20.1-1.0.1.jar".to_owned(),
                    browser_download_url: "https://example.invalid/server.jar".to_owned(),
                    size: Some(10),
                },
            ],
        };
        let asset = select_server_asset(&release).map(|a| a.name.as_str());
        assert_eq!(asset, Some("arclight-1.20.1-1.0.1.jar"));
    }
}
