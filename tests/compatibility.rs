//! Normalized-build parity matrix.
//!
//! For every provider, `provider + version` must yield exactly the normalized
//! fields recorded in `tests/fixtures/compatibility.json`: provider, Minecraft
//! version, build id, artifact name, URL, checksum + algorithm, artifact kind
//! and size. Any change to normalization has to be an explicit fixture edit.

#![allow(clippy::expect_used, clippy::unwrap_used)] // tests assert on invariants

mod common;

use std::sync::Arc;

use async_trait::async_trait;
use common::{client, fixture};
use minecraft_core::http::MockHttpClient;
use minecraft_core::model::{Artifact, ArtifactKind, Build, BuildId, MinecraftVersion, ProviderId};
use minecraft_core::providers::{Provider, ProviderContext};
use minecraft_core::{Error, MinecraftClient, ProviderRegistry};

/// The Paper fixture is reused for every Paper-family project: the API shape
/// is identical, only the project slug in the URL differs.
fn all_providers_http() -> MockHttpClient {
    MockHttpClient::new()
        .with_body(
            "https://launchermeta.mojang.com/mc/game/version_manifest_v2.json",
            fixture("vanilla/manifest.json"),
        )
        .with_body(
            "https://piston-meta.mojang.com/v1/packages/79e36d4b0cb8a0c0d149e2986f74d9b464655c9b/1.21.8.json",
            fixture("vanilla/1.21.8.json"),
        )
        .with_body(
            "https://fill.papermc.io/v3/projects/paper/versions/1.21.8/builds",
            fixture("paper/builds-1.21.8.json"),
        )
        .with_body(
            "https://fill.papermc.io/v3/projects/velocity/versions/1.21.8/builds",
            fixture("paper/builds-1.21.8.json"),
        )
        .with_body(
            "https://fill.papermc.io/v3/projects/folia/versions/1.21.8/builds",
            fixture("paper/builds-1.21.8.json"),
        )
        .with_body(
            "https://fill.papermc.io/v3/projects/waterfall/versions/1.21.8/builds",
            fixture("paper/builds-1.21.8.json"),
        )
        .with_body(
            "https://api.purpurmc.org/v2/purpur/1.21.8",
            fixture("purpur/1.21.8.json"),
        )
        .with_body(
            "https://api.purpurmc.org/v2/purpur/1.21.8/2497",
            fixture("purpur/1.21.8-2497.json"),
        )
        .with_body(
            "https://meta.fabricmc.net/v2/versions/loader/1.21.8",
            fixture("fabric/loader-1.21.8.json"),
        )
        .with_body(
            "https://meta.fabricmc.net/v2/versions/installer",
            fixture("fabric/installer.json"),
        )
        .with_body(
            "https://files.minecraftforge.net/net/minecraftforge/forge/promotions_slim.json",
            fixture("forge/promotions_slim.json"),
        )
        .with_body(
            "https://api.mohistmc.com/project/mohist/1.20.1/builds",
            fixture("mohist/builds-1.20.1.json"),
        )
        .with_body(
            "https://api.github.com/repos/IzzelAliz/Arclight/releases?per_page=100&page=1",
            fixture("arclight/releases-page1.json"),
        )
}

fn normalize(build: &Build) -> serde_json::Value {
    serde_json::json!({
        "provider": build.provider.as_str(),
        "version": build.version.as_str(),
        "build_id": build.build_id.as_str(),
        "artifact_name": build.artifact.name,
        "url": build.artifact.url,
        "checksum": build.artifact.hash.as_ref().map(|h| h.value().to_owned()),
        "checksum_algorithm": build.artifact.hash.as_ref().map(|h| h.algorithm().to_string()),
        "kind": match build.artifact.kind {
            ArtifactKind::Binary => "binary",
            ArtifactKind::Installer => "installer",
        },
        "size": build.artifact.size,
    })
}

#[tokio::test]
async fn latest_builds_match_the_recorded_matrix() -> Result<(), Error> {
    let client = client(all_providers_http());
    let expected: serde_json::Value =
        serde_json::from_slice(&fixture("compatibility.json")).expect("matrix fixture");
    let cases = expected.as_array().expect("matrix is an array");

    for case in cases {
        let provider = case["provider"].as_str().expect("provider");
        let version = case["version"].as_str().expect("version");
        let build = client.latest_build(provider, version).await?;
        assert_eq!(
            normalize(&build),
            *case,
            "normalized build for `{provider}` {version} changed"
        );
    }
    assert_eq!(cases.len(), 10, "every registered provider is covered");
    Ok(())
}

/// A third-party provider, to prove [`ProviderId`] is not a closed enum.
#[derive(Debug)]
struct CustomProvider;

#[async_trait]
impl Provider for CustomProvider {
    fn id(&self) -> ProviderId {
        ProviderId::from_static("acme")
    }

    async fn versions(&self, _ctx: &ProviderContext) -> Result<Vec<MinecraftVersion>, Error> {
        Ok(vec![MinecraftVersion::new("1.21.8")?])
    }

    async fn builds(
        &self,
        _ctx: &ProviderContext,
        version: &MinecraftVersion,
    ) -> Result<Vec<Build>, Error> {
        Ok(vec![Build {
            provider: self.id(),
            version: version.clone(),
            build_id: BuildId::new("1")?,
            artifact: Artifact {
                name: "acme.jar".to_owned(),
                url: "https://example.invalid/acme.jar".to_owned(),
                hash: None,
                size: None,
                kind: ArtifactKind::Binary,
            },
            published_at: None,
        }])
    }
}

#[tokio::test]
async fn custom_providers_can_be_registered() -> Result<(), Error> {
    let client = MinecraftClient::builder()
        .http_client(Arc::new(MockHttpClient::new()))
        .provider(Arc::new(CustomProvider))
        .build()?;

    assert!(client.providers().iter().any(|id| id.as_str() == "acme"));
    let build = client.latest_build("acme", "1.21.8").await?;
    assert_eq!(build.artifact.name, "acme.jar");
    Ok(())
}

/// A provider with non-numeric build ids that honours the ordering contract
/// documented on `Provider::builds` (oldest first).
#[derive(Debug)]
struct TaggedProvider {
    /// Returned as-is by `builds()`.
    tags: Vec<&'static str>,
}

#[async_trait]
impl Provider for TaggedProvider {
    fn id(&self) -> ProviderId {
        ProviderId::from_static("tagged")
    }

    async fn versions(&self, _ctx: &ProviderContext) -> Result<Vec<MinecraftVersion>, Error> {
        Ok(vec![MinecraftVersion::new("1.21.8")?])
    }

    async fn builds(
        &self,
        _ctx: &ProviderContext,
        version: &MinecraftVersion,
    ) -> Result<Vec<Build>, Error> {
        self.tags
            .iter()
            .map(|tag| {
                Ok(Build {
                    provider: self.id(),
                    version: version.clone(),
                    build_id: BuildId::new(*tag)?,
                    artifact: Artifact {
                        name: format!("tagged-{tag}.jar"),
                        url: format!("https://example.invalid/{tag}.jar"),
                        hash: None,
                        size: None,
                        kind: ArtifactKind::Binary,
                    },
                    published_at: None,
                })
            })
            .collect()
    }
}

async fn latest_tag(tags: Vec<&'static str>) -> Result<String, Error> {
    let client = MinecraftClient::builder()
        .http_client(Arc::new(MockHttpClient::new()))
        .provider(Arc::new(TaggedProvider { tags }))
        .build()?;
    Ok(client
        .latest_build("tagged", "1.21.8")
        .await?
        .build_id
        .to_string())
}

#[tokio::test]
async fn non_numeric_build_ids_follow_the_documented_ordering_contract() -> Result<(), Error> {
    // Contract honoured (oldest first): the last build is the newest.
    assert_eq!(latest_tag(vec!["v1", "v2", "v3"]).await?, "v3");
    // A single build is unambiguous.
    assert_eq!(latest_tag(vec!["only"]).await?, "only");
    // Contract violated (newest first): `latest_build` returns the provider's
    // last element, which is why `Provider::builds` requires oldest-first.
    // This asserts the documented consequence, not desirable behaviour.
    assert_eq!(latest_tag(vec!["v3", "v2", "v1"]).await?, "v1");
    Ok(())
}

#[tokio::test]
async fn numeric_build_ids_are_sorted_regardless_of_provider_order() -> Result<(), Error> {
    // Numeric ids are ordered by the client, so provider order is irrelevant.
    assert_eq!(latest_tag(vec!["30", "10", "20"]).await?, "30");
    Ok(())
}

#[tokio::test]
async fn an_empty_registry_knows_no_providers() -> Result<(), Error> {
    let client = MinecraftClient::builder()
        .http_client(Arc::new(MockHttpClient::new()))
        .registry(ProviderRegistry::empty())
        .build()?;

    assert!(client.providers().is_empty());
    assert!(matches!(
        client.versions("paper").await.unwrap_err(),
        Error::UnknownProvider { .. }
    ));
    Ok(())
}

#[tokio::test]
async fn builtin_registry_covers_the_documented_provider_matrix() -> Result<(), Error> {
    let client = client(MockHttpClient::new());
    let ids: Vec<String> = client.providers().iter().map(|id| id.to_string()).collect();
    assert_eq!(
        ids,
        [
            "arclight",
            "fabric",
            "folia",
            "forge",
            "mohist",
            "paper",
            "purpur",
            "vanilla",
            "velocity",
            "waterfall"
        ]
    );
    Ok(())
}

/// Regenerates `tests/fixtures/compatibility.json`. Run with
/// `MINECRAFT_CORE_BLESS=1 cargo test --test compatibility -- --ignored`.
#[tokio::test]
#[ignore = "regenerates the matrix fixture"]
async fn bless_matrix() -> Result<(), Error> {
    let client = client(all_providers_http());
    let cases = [
        ("vanilla", "1.21.8"),
        ("paper", "1.21.8"),
        ("velocity", "1.21.8"),
        ("folia", "1.21.8"),
        ("waterfall", "1.21.8"),
        ("purpur", "1.21.8"),
        ("fabric", "1.21.8"),
        ("forge", "1.20.1"),
        ("mohist", "1.20.1"),
        ("arclight", "1.20.1"),
    ];
    let mut matrix = Vec::new();
    for (provider, version) in cases {
        matrix.push(normalize(&client.latest_build(provider, version).await?));
    }
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/compatibility.json");
    let json = serde_json::to_string_pretty(&matrix).expect("serialize matrix");
    std::fs::write(path, format!("{json}\n")).expect("write matrix");
    Ok(())
}
