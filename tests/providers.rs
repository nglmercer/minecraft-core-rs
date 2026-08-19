//! Fixture-driven provider tests. No test in this file touches the network.

#![allow(clippy::expect_used, clippy::unwrap_used)] // tests assert on invariants

mod common;

use common::{client, fixture};
use minecraft_core::http::MockHttpClient;
use minecraft_core::{ArtifactKind, Error, HashAlgorithm};

const MOJANG_MANIFEST: &str = "https://launchermeta.mojang.com/mc/game/version_manifest_v2.json";
const MOJANG_1_21_8: &str = "https://piston-meta.mojang.com/v1/packages/abc/1.21.8.json";
const MOJANG_1_5_2: &str = "https://piston-meta.mojang.com/v1/packages/ghi/1.5.2.json";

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
        ["1.21.8", "24w14a", "1.5.2"]
    );

    let build = client.latest_build("vanilla", "1.21.8").await?;
    assert_eq!(build.provider, minecraft_core::ProviderId::VANILLA);
    assert_eq!(build.build_id.as_str(), "1.21.8");
    assert_eq!(build.artifact.name, "minecraft_server.1.21.8.jar");
    assert_eq!(build.artifact.size, Some(56_789_012));
    assert_eq!(build.artifact.kind, ArtifactKind::Binary);
    let hash = build.artifact.hash.as_ref().expect("sha1 from manifest");
    assert_eq!(hash.algorithm, HashAlgorithm::Sha1);
    assert_eq!(hash.value, "0123456789abcdef0123456789abcdef01234567");
    assert_eq!(
        build.published_at.as_deref(),
        Some("2025-07-17T10:00:00+00:00")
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
async fn paper_sorts_builds_and_skips_entries_without_an_application() -> Result<(), Error> {
    let http = MockHttpClient::new()
        .with_body(
            "https://api.papermc.io/v2/projects/paper",
            fixture("paper/project.json"),
        )
        .with_body(
            "https://api.papermc.io/v2/projects/paper/versions/1.21.8/builds",
            fixture("paper/builds-1.21.8.json"),
        );
    let client = client(http);

    assert_eq!(
        client
            .versions("paper")
            .await?
            .iter()
            .map(|v| v.to_string())
            .collect::<Vec<_>>(),
        ["1.21.7", "1.21.8"]
    );

    let builds = client.builds("paper", "1.21.8").await?;
    // Build 11 has no `application` download and is dropped; 10 sorts before 12.
    assert_eq!(
        builds
            .iter()
            .map(|b| b.build_id.to_string())
            .collect::<Vec<_>>(),
        ["10", "12"]
    );

    let latest = client.latest_build("paper", "1.21.8").await?;
    assert_eq!(latest.build_id.as_str(), "12");
    assert_eq!(latest.artifact.name, "paper-1.21.8-12.jar");
    assert_eq!(
        latest.artifact.url,
        "https://api.papermc.io/v2/projects/paper/versions/1.21.8/builds/12/downloads/paper-1.21.8-12.jar"
    );
    let hash = latest.artifact.hash.as_ref().expect("sha256");
    assert_eq!(hash.algorithm, HashAlgorithm::Sha256);
    Ok(())
}

#[tokio::test]
async fn paper_family_projects_share_one_implementation() -> Result<(), Error> {
    for project in ["velocity", "folia", "waterfall"] {
        let http = MockHttpClient::new()
            .with_body(
                format!("https://api.papermc.io/v2/projects/{project}"),
                fixture("paper/project.json"),
            )
            .with_body(
                format!("https://api.papermc.io/v2/projects/{project}/versions/1.21.8/builds"),
                fixture("paper/builds-1.21.8.json"),
            );
        let client = client(http);
        let latest = client.latest_build(project, "1.21.8").await?;
        assert_eq!(latest.provider.as_str(), project);
        assert!(latest
            .artifact
            .url
            .contains(&format!("projects/{project}/")));
    }
    Ok(())
}

#[tokio::test]
async fn paper_maps_404_to_unsupported_version() {
    let http = MockHttpClient::new().with_status(
        "https://api.papermc.io/v2/projects/paper/versions/9.9.9/builds",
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
            "https://api.purpurmc.org/v2/purpur/1.21.8/2419",
            fixture("purpur/1.21.8-2419.json"),
        );
    let client = client(http);

    assert_eq!(client.versions("purpur").await?.len(), 2);

    let builds = client.builds("purpur", "1.21.8").await?;
    assert_eq!(
        builds
            .iter()
            .map(|b| b.build_id.to_string())
            .collect::<Vec<_>>(),
        ["2417", "2418", "2419"]
    );
    assert!(builds[0].artifact.hash.is_none());

    let latest = &builds[2];
    let hash = latest.artifact.hash.as_ref().expect("md5");
    assert_eq!(hash.algorithm, HashAlgorithm::Md5);
    assert_eq!(
        latest.artifact.url,
        "https://api.purpurmc.org/v2/purpur/1.21.8/2419/download"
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
        ["1.21.8", "1.21.7"]
    );

    let build = client.latest_build("fabric", "1.21.8").await?;
    assert_eq!(build.build_id.as_str(), "0.16.14+1.0.3");
    assert_eq!(
        build.artifact.url,
        "https://meta.fabricmc.net/v2/versions/loader/1.21.8/0.16.14/1.0.3/server/jar"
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
        ["1.21.8", "24w14a", "1.21.7"]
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
        ["47.3.0-recommended", "47.4.0-latest"]
    );
    let latest = client.latest_build("forge", "1.20.1").await?;
    assert_eq!(latest.artifact.kind, ArtifactKind::Installer);
    assert_eq!(
        latest.artifact.url,
        "https://maven.minecraftforge.net/net/minecraftforge/forge/1.20.1-47.4.0/forge-1.20.1-47.4.0-installer.jar"
    );

    let error = client.builds("forge", "1.7.10").await.unwrap_err();
    assert!(
        matches!(error, Error::UnsupportedVersion { .. }),
        "got {error:?}"
    );
    Ok(())
}

#[tokio::test]
async fn mohist_normalizes_builds_and_skips_entries_without_a_url() -> Result<(), Error> {
    let http = MockHttpClient::new()
        .with_body(
            "https://mohistmc.com/api/v2/projects/mohist",
            fixture("mohist/project.json"),
        )
        .with_body(
            "https://mohistmc.com/api/v2/projects/mohist/1.20.1/builds",
            fixture("mohist/builds-1.20.1.json"),
        );
    let client = client(http);

    assert_eq!(client.versions("mohist").await?.len(), 2);
    let builds = client.builds("mohist", "1.20.1").await?;
    assert_eq!(
        builds
            .iter()
            .map(|b| b.build_id.to_string())
            .collect::<Vec<_>>(),
        ["730", "731"]
    );
    assert_eq!(
        builds[0].artifact.hash.as_ref().map(|h| h.algorithm),
        Some(HashAlgorithm::Md5)
    );
    assert!(builds[1].artifact.hash.is_none());
    Ok(())
}

#[tokio::test]
async fn mohist_surfaces_api_failures() {
    let http =
        MockHttpClient::new().with_status("https://mohistmc.com/api/v2/projects/mohist", 500);
    let error = client(http).versions("mohist").await.unwrap_err();
    assert!(
        matches!(error, Error::Api { status: 500, .. }),
        "got {error:?}"
    );
}

#[tokio::test]
async fn arclight_parses_releases_and_skips_prereleases() -> Result<(), Error> {
    let http = MockHttpClient::new().with_body(
        "https://api.github.com/repos/IzzelAliz/Arclight/releases?per_page=100&page=1",
        fixture("arclight/releases-page1.json"),
    );
    let client = client(http);

    let versions: Vec<String> = client
        .versions("arclight")
        .await?
        .iter()
        .map(|v| v.to_string())
        .collect();
    // `Trials/1.21` is a prerelease, `nightly` has no assets.
    assert_eq!(versions, ["1.20.1"]);

    let builds = client.builds("arclight", "1.20.1").await?;
    assert_eq!(
        builds
            .iter()
            .map(|b| b.build_id.to_string())
            .collect::<Vec<_>>(),
        ["1.20.1/1.0.2", "1.20.1/1.0.3"]
    );
    // The newest release sorts last, matching `latest_build`.
    assert_eq!(builds[1].artifact.size, Some(54_321));
    assert_eq!(
        builds[1].artifact.url,
        "https://example.invalid/arclight-forge-1.20.1-1.0.3.jar"
    );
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
