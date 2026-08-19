//! Fixture-driven provider tests. No test in this file touches the network.

#![allow(clippy::expect_used, clippy::unwrap_used)] // tests assert on invariants

mod common;

use common::{client, fixture};
use minecraft_core::http::MockHttpClient;
use minecraft_core::{ArtifactKind, Error, HashAlgorithm};

const MOJANG_MANIFEST: &str = "https://launchermeta.mojang.com/mc/game/version_manifest_v2.json";
const MOJANG_1_21_8: &str = "https://piston-meta.mojang.com/v1/packages/79e36d4b0cb8a0c0d149e2986f74d9b464655c9b/1.21.8.json";
const MOJANG_1_5_2: &str = "https://piston-meta.mojang.com/v1/packages/924a2dcd8bdc31f8e9d36229811c298b3537bbc7/1.5.2.json";

fn vanilla_http() -> MockHttpClient {
    MockHttpClient::new()
        .with_body(MOJANG_MANIFEST, fixture("vanilla/manifest.json"))
        .with_body(MOJANG_1_21_8, fixture("vanilla/1.21.8.json"))
        .with_body(MOJANG_1_5_2, fixture("vanilla/1.5.2-no-server.json"))
}

#[tokio::test]
async fn vanilla_lists_versions_and_resolves_the_server_artifact() -> Result<(), Error> {
    let http = vanilla_http();
    let client = client(http.clone());

    let versions = client.versions("vanilla").await?;
    assert_eq!(
        versions.iter().map(|v| v.to_string()).collect::<Vec<_>>(),
        ["1.5.2", "1.21.8", "26.3-snapshot-9"]
    );

    let build = client.latest_build("vanilla", "1.21.8").await?;
    assert_eq!(build.provider, minecraft_core::ProviderId::VANILLA);
    assert_eq!(build.build_id.as_str(), "1.21.8");
    assert_eq!(build.artifact.name, "minecraft_server.1.21.8.jar");
    assert_eq!(build.artifact.size, Some(57555044));
    assert_eq!(build.artifact.kind, ArtifactKind::Binary);
    let hash = build.artifact.hash.as_ref().expect("sha1 from manifest");
    assert_eq!(hash.algorithm(), HashAlgorithm::Sha1);
    assert_eq!(hash.value(), "6bce4ef400e4efaa63a13d5e6f6b500be969ef81");
    assert_eq!(
        build.published_at.as_deref(),
        Some("2025-07-17T12:04:02+00:00")
    );

    // The manifest is fetched once and cached for the lifetime of the provider.
    let manifest_requests = http
        .requests()
        .iter()
        .filter(|url| *url == MOJANG_MANIFEST)
        .count();
    assert_eq!(manifest_requests, 1);
    Ok(())
}

#[tokio::test]
async fn vanilla_rejects_unknown_versions() {
    let client = client(vanilla_http());
    let error = client.builds("vanilla", "1.99.9").await.unwrap_err();
    assert!(
        matches!(error, Error::UnsupportedVersion { .. }),
        "got {error:?}"
    );
}

#[tokio::test]
async fn vanilla_reports_missing_server_artifacts() {
    let client = client(vanilla_http());
    let error = client.builds("vanilla", "1.5.2").await.unwrap_err();
    assert!(
        matches!(error, Error::InvalidResponse { .. }),
        "got {error:?}"
    );
}

#[tokio::test]
async fn vanilla_reports_malformed_manifests() {
    let http = MockHttpClient::new().with_body(MOJANG_MANIFEST, "{ not json");
    let error = client(http).versions("vanilla").await.unwrap_err();
    assert!(
        matches!(error, Error::InvalidResponse { .. }),
        "got {error:?}"
    );
}

#[tokio::test]
async fn paper_sorts_builds_and_skips_non_server_downloads() -> Result<(), Error> {
    let http = MockHttpClient::new()
        .with_body(
            "https://fill.papermc.io/v3/projects/paper",
            fixture("paper/project.json"),
        )
        .with_body(
            "https://fill.papermc.io/v3/projects/paper/versions/1.21.8/builds",
            fixture("paper/builds-1.21.8.json"),
        );
    let client = client(http);

    // Versions arrive grouped by minor release and are flattened newest first.
    let versions: Vec<String> = client
        .versions("paper")
        .await?
        .iter()
        .map(|v| v.to_string())
        .collect();
    assert_eq!(versions.first().map(String::as_str), Some("1.20.4"));
    assert_eq!(versions.last().map(String::as_str), Some("1.21.11"));
    assert!(versions.contains(&"1.20.6".to_owned()));

    let builds = client.builds("paper", "1.21.8").await?;
    // Build 45 offers only mappings, not a server jar, and is dropped.
    assert_eq!(
        builds
            .iter()
            .map(|b| b.build_id.to_string())
            .collect::<Vec<_>>(),
        ["1", "29", "60"]
    );

    // Upstream returns builds newest-first; the client sorts numeric ids.
    let latest = client.latest_build("paper", "1.21.8").await?;
    assert_eq!(latest.build_id.as_str(), "60");
    assert_eq!(latest.artifact.name, "paper-1.21.8-60.jar");
    assert_eq!(
        latest.artifact.url,
        "https://fill-data.papermc.io/v1/objects/8de7c52c3b02403503d16fac58003f1efef7dd7a0256786843927fa92ee57f1e/paper-1.21.8-60.jar"
    );
    assert_eq!(latest.artifact.size, Some(52_811_717));
    let hash = latest.artifact.hash.as_ref().expect("sha256");
    assert_eq!(hash.algorithm(), HashAlgorithm::Sha256);
    Ok(())
}

#[tokio::test]
async fn paper_family_projects_share_one_implementation() -> Result<(), Error> {
    for project in ["velocity", "folia", "waterfall"] {
        let http = MockHttpClient::new()
            .with_body(
                format!("https://fill.papermc.io/v3/projects/{project}"),
                fixture("paper/project.json"),
            )
            .with_body(
                format!("https://fill.papermc.io/v3/projects/{project}/versions/1.21.8/builds"),
                fixture("paper/builds-1.21.8.json"),
            );
        let client = client(http);
        let latest = client.latest_build(project, "1.21.8").await?;
        assert_eq!(latest.provider.as_str(), project);
        assert_eq!(latest.build_id.as_str(), "60");
    }
    Ok(())
}

#[tokio::test]
async fn paper_maps_404_to_unsupported_version() {
    let http = MockHttpClient::new().with_status(
        "https://fill.papermc.io/v3/projects/paper/versions/9.9.9/builds",
        404,
    );
    let error = client(http).builds("paper", "9.9.9").await.unwrap_err();
    assert!(
        matches!(error, Error::UnsupportedVersion { .. }),
        "got {error:?}"
    );
}

#[tokio::test]
async fn purpur_hydrates_the_md5_of_the_newest_build_only() -> Result<(), Error> {
    let http = MockHttpClient::new()
        .with_body(
            "https://api.purpurmc.org/v2/purpur",
            fixture("purpur/project.json"),
        )
        .with_body(
            "https://api.purpurmc.org/v2/purpur/1.21.8",
            fixture("purpur/1.21.8.json"),
        )
        .with_body(
            "https://api.purpurmc.org/v2/purpur/1.21.8/2497",
            fixture("purpur/1.21.8-2497.json"),
        );
    let client = client(http);

    assert_eq!(client.versions("purpur").await?.len(), 6);

    let builds = client.builds("purpur", "1.21.8").await?;
    assert_eq!(
        builds
            .iter()
            .map(|b| b.build_id.to_string())
            .collect::<Vec<_>>(),
        ["2478", "2479", "2497"]
    );
    assert!(builds[0].artifact.hash.is_none());

    let latest = &builds[2];
    let hash = latest.artifact.hash.as_ref().expect("md5");
    assert_eq!(hash.algorithm(), HashAlgorithm::Md5);
    assert_eq!(
        latest.artifact.url,
        "https://api.purpurmc.org/v2/purpur/1.21.8/2497/download"
    );
    Ok(())
}

#[tokio::test]
async fn fabric_combines_stable_loader_and_installer() -> Result<(), Error> {
    let http = MockHttpClient::new()
        .with_body(
            "https://meta.fabricmc.net/v2/versions/game",
            fixture("fabric/game.json"),
        )
        .with_body(
            "https://meta.fabricmc.net/v2/versions/loader/1.21.8",
            fixture("fabric/loader-1.21.8.json"),
        )
        .with_body(
            "https://meta.fabricmc.net/v2/versions/installer",
            fixture("fabric/installer.json"),
        );
    let client = client(http);

    // Snapshots are not stable and are excluded.
    assert_eq!(
        client
            .versions("fabric")
            .await?
            .iter()
            .map(|v| v.to_string())
            .collect::<Vec<_>>(),
        ["26.1.2", "26.2"]
    );

    let build = client.latest_build("fabric", "1.21.8").await?;
    assert_eq!(build.build_id.as_str(), "0.19.3+1.1.2");
    assert_eq!(
        build.artifact.url,
        "https://meta.fabricmc.net/v2/versions/loader/1.21.8/0.19.3/1.1.2/server/jar"
    );
    assert!(build.artifact.hash.is_none());
    Ok(())
}

#[tokio::test]
async fn fabric_can_include_snapshots() -> Result<(), Error> {
    use std::sync::Arc;

    let http = MockHttpClient::new().with_body(
        "https://meta.fabricmc.net/v2/versions/game",
        fixture("fabric/game.json"),
    );
    let client = minecraft_core::MinecraftClient::builder()
        .http_client(Arc::new(http))
        .provider(Arc::new(
            minecraft_core::providers::FabricProvider::with_snapshots(),
        ))
        .build()?;

    assert_eq!(
        client
            .versions("fabric")
            .await?
            .iter()
            .map(|v| v.to_string())
            .collect::<Vec<_>>(),
        ["26.1.2", "26.2", "26.3-snapshot-9"]
    );
    Ok(())
}

#[tokio::test]
async fn forge_exposes_recommended_and_latest_within_its_supported_range() -> Result<(), Error> {
    let http = MockHttpClient::new().with_body(
        "https://files.minecraftforge.net/net/minecraftforge/forge/promotions_slim.json",
        fixture("forge/promotions_slim.json"),
    );
    let client = client(http);

    let versions: Vec<String> = client
        .versions("forge")
        .await?
        .iter()
        .map(|v| v.to_string())
        .collect();
    assert!(versions.contains(&"1.20.1".to_owned()));
    // 1.7.10 predates the documented support range.
    assert!(!versions.contains(&"1.7.10".to_owned()));

    let builds = client.builds("forge", "1.20.1").await?;
    assert_eq!(
        builds
            .iter()
            .map(|b| b.build_id.to_string())
            .collect::<Vec<_>>(),
        ["47.4.10-recommended", "47.4.22-latest"]
    );
    let latest = client.latest_build("forge", "1.20.1").await?;
    assert_eq!(latest.artifact.kind, ArtifactKind::Installer);
    assert_eq!(
        latest.artifact.url,
        "https://maven.minecraftforge.net/net/minecraftforge/forge/1.20.1-47.4.22/forge-1.20.1-47.4.22-installer.jar"
    );

    let error = client.builds("forge", "1.7.10").await.unwrap_err();
    assert!(
        matches!(error, Error::UnsupportedVersion { .. }),
        "got {error:?}"
    );
    Ok(())
}

#[tokio::test]
async fn mohist_normalizes_builds() -> Result<(), Error> {
    let http = MockHttpClient::new()
        .with_body(
            "https://api.mohistmc.com/project/mohist/versions",
            fixture("mohist/versions.json"),
        )
        .with_body(
            "https://api.mohistmc.com/project/mohist/1.20.1/builds",
            fixture("mohist/builds-1.20.1.json"),
        );
    let client = client(http);

    assert_eq!(client.versions("mohist").await?.len(), 10);

    // Upstream returns builds in no particular order; the client sorts them.
    let builds = client.builds("mohist", "1.20.1").await?;
    assert_eq!(
        builds
            .iter()
            .map(|b| b.build_id.to_string())
            .collect::<Vec<_>>(),
        ["54", "424", "471"]
    );
    let latest = client.latest_build("mohist", "1.20.1").await?;
    assert_eq!(latest.build_id.as_str(), "471");
    assert_eq!(
        latest.artifact.url,
        "https://api.mohistmc.com/project/mohist/1.20.1/builds/471/download"
    );
    assert_eq!(
        latest.artifact.hash.as_ref().map(|h| h.algorithm()),
        Some(HashAlgorithm::Sha256)
    );
    // Build 424 publishes no digest.
    assert!(builds[1].artifact.hash.is_none());
    Ok(())
}

#[tokio::test]
async fn mohist_surfaces_api_failures() {
    let http =
        MockHttpClient::new().with_status("https://api.mohistmc.com/project/mohist/versions", 500);
    let error = client(http).versions("mohist").await.unwrap_err();
    assert!(
        matches!(error, Error::Api { status: 500, .. }),
        "got {error:?}"
    );
}

#[tokio::test]
async fn arclight_parses_real_releases() -> Result<(), Error> {
    let http = MockHttpClient::new().with_body(
        "https://api.github.com/repos/IzzelAliz/Arclight/releases?per_page=100&page=1",
        fixture("arclight/releases-page1.json"),
    );
    let client = client(http);

    // Tags are codenames (`FeudalKings/1.0.1`), so versions come from asset
    // names. Forge is the default flavor, so releases shipping only
    // fabric/neoforge jars contribute nothing.
    let versions: Vec<String> = client
        .versions("arclight")
        .await?
        .iter()
        .map(|v| v.to_string())
        .collect();
    assert_eq!(versions, ["1.19.2", "1.18.2", "1.20.4", "1.20.1", "1.21.1"]);

    let latest = client.latest_build("arclight", "1.21.1").await?;
    assert_eq!(latest.build_id.as_str(), "FeudalKings/1.0.1");
    assert_eq!(
        latest.artifact.name,
        "arclight-forge-1.21.1-1.0.1-8ec9529.jar"
    );
    assert!(latest.artifact.size.is_some_and(|size| size > 0));
    Ok(())
}

#[tokio::test]
async fn arclight_selects_the_requested_loader_flavor() -> Result<(), Error> {
    use minecraft_core::providers::{ArclightFlavor, ArclightProvider};
    use std::sync::Arc;

    for (flavor, expected_asset) in [
        (
            ArclightFlavor::Forge,
            "arclight-forge-1.21.1-1.0.1-8ec9529.jar",
        ),
        (
            ArclightFlavor::NeoForge,
            "arclight-neoforge-1.21.1-1.0.1-8ec9529.jar",
        ),
        (
            ArclightFlavor::Fabric,
            "arclight-fabric-1.21.1-1.0.1-8ec9529.jar",
        ),
    ] {
        let http = MockHttpClient::new().with_body(
            "https://api.github.com/repos/IzzelAliz/Arclight/releases?per_page=100&page=1",
            fixture("arclight/releases-page1.json"),
        );
        let client = minecraft_core::MinecraftClient::builder()
            .http_client(Arc::new(http))
            .provider(Arc::new(ArclightProvider::with_flavor(flavor)))
            .build()?;

        let latest = client.latest_build("arclight", "1.21.1").await?;
        assert_eq!(latest.artifact.name, expected_asset, "flavor {flavor:?}");
    }
    Ok(())
}

#[tokio::test]
async fn arclight_skips_prereleases() -> Result<(), Error> {
    use minecraft_core::providers::{ArclightFlavor, ArclightProvider};
    use std::sync::Arc;

    // `FeudalKings/1.0.0-SNAPSHOT` is the only source of 1.21 fabric builds
    // and is a prerelease, so 1.21 must not appear at all.
    let http = MockHttpClient::new().with_body(
        "https://api.github.com/repos/IzzelAliz/Arclight/releases?per_page=100&page=1",
        fixture("arclight/releases-page1.json"),
    );
    let client = minecraft_core::MinecraftClient::builder()
        .http_client(Arc::new(http))
        .provider(Arc::new(ArclightProvider::with_flavor(
            ArclightFlavor::Fabric,
        )))
        .build()?;

    let versions: Vec<String> = client
        .versions("arclight")
        .await?
        .iter()
        .map(|v| v.to_string())
        .collect();
    assert!(!versions.contains(&"1.21".to_owned()), "got {versions:?}");
    assert!(versions.contains(&"1.21.1".to_owned()));
    Ok(())
}

#[tokio::test]
async fn arclight_reports_github_rate_limiting() {
    let http = MockHttpClient::new().with_status(
        "https://api.github.com/repos/IzzelAliz/Arclight/releases?per_page=100&page=1",
        403,
    );
    let error = client(http).versions("arclight").await.unwrap_err();
    assert!(
        matches!(error, Error::Api { status: 403, .. }),
        "got {error:?}"
    );
}

#[tokio::test]
async fn unknown_providers_are_rejected() {
    let error = client(MockHttpClient::new())
        .versions("magma")
        .await
        .unwrap_err();
    assert!(
        matches!(error, Error::UnknownProvider { .. }),
        "got {error:?}"
    );
}
