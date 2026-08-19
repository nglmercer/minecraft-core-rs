//! Download-engine behavior: reuse, force, verification, atomicity, progress.

#![allow(clippy::expect_used, clippy::unwrap_used)] // tests assert on invariants

mod common;

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use common::client;
use minecraft_core::download::{verify_file, Downloader};
use minecraft_core::http::MockHttpClient;
use minecraft_core::model::{
    Artifact, ArtifactHash, ArtifactKind, Build, BuildId, DownloadOptions, HashAlgorithm,
    MinecraftVersion, ProviderId,
};
use minecraft_core::{Error, Progress};

const URL: &str = "https://example.invalid/server.jar";
const BODY: &[u8] = b"pretend this is a server jar";
/// sha256 of BODY.
const BODY_SHA256: &str = "0b3d0e2b5d7e2c9d9ea4b7a5c0f5e6d5a6f5cf6b52a37f26e0e6a37e00d5f34e";

fn temp_dir(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("minecraft-core-tests/{name}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    dir
}

fn artifact(hash: Option<ArtifactHash>, size: Option<u64>) -> Artifact {
    Artifact {
        name: "server.jar".to_owned(),
        url: URL.to_owned(),
        hash,
        size,
        kind: ArtifactKind::Binary,
    }
}

fn sha256_of(bytes: &[u8]) -> ArtifactHash {
    let mut hasher = minecraft_core::hash::Hasher::new(HashAlgorithm::Sha256);
    hasher.update(bytes);
    hasher.finish()
}

fn downloader() -> Downloader {
    Downloader::new(Arc::new(MockHttpClient::new().with_body(URL, BODY)))
}

#[tokio::test]
async fn downloads_and_verifies() -> Result<(), Error> {
    let dir = temp_dir("downloads-and-verifies");
    let path = dir.join("nested/server.jar");
    let expected = sha256_of(BODY);

    let result = downloader()
        .download(
            &artifact(Some(expected.clone()), None),
            &path,
            &DownloadOptions::default(),
        )
        .await?;

    assert!(!result.reused);
    assert_eq!(result.size, BODY.len() as u64);
    assert_eq!(result.hash, Some(expected));
    assert_eq!(std::fs::read(&path).expect("written file"), BODY);
    // The intermediate `.part` file is gone.
    assert!(no_partial_files(&dir.join("nested")));
    Ok(())
}

#[tokio::test]
async fn reuses_an_existing_valid_file() -> Result<(), Error> {
    let dir = temp_dir("reuses-existing");
    let path = dir.join("server.jar");
    std::fs::write(&path, BODY).expect("seed file");

    let http = MockHttpClient::new().with_body(URL, BODY);
    let downloader = Downloader::new(Arc::new(http.clone()));
    let result = downloader
        .download(
            &artifact(Some(sha256_of(BODY)), None),
            &path,
            &DownloadOptions::default(),
        )
        .await?;

    assert!(result.reused);
    assert!(http.requests().is_empty(), "no download was performed");
    Ok(())
}

#[tokio::test]
async fn force_redownloads_even_when_valid() -> Result<(), Error> {
    let dir = temp_dir("force-redownload");
    let path = dir.join("server.jar");
    std::fs::write(&path, BODY).expect("seed file");

    let http = MockHttpClient::new().with_body(URL, BODY);
    let result = Downloader::new(Arc::new(http.clone()))
        .download(
            &artifact(Some(sha256_of(BODY)), None),
            &path,
            &DownloadOptions {
                force: true,
                verify: true,
            },
        )
        .await?;

    assert!(!result.reused);
    assert_eq!(http.requests(), vec![URL.to_owned()]);
    Ok(())
}

#[tokio::test]
async fn stale_files_are_replaced() -> Result<(), Error> {
    let dir = temp_dir("stale-replaced");
    let path = dir.join("server.jar");
    std::fs::write(&path, b"old contents").expect("seed file");

    let result = downloader()
        .download(
            &artifact(Some(sha256_of(BODY)), None),
            &path,
            &DownloadOptions::default(),
        )
        .await?;

    assert!(!result.reused);
    assert_eq!(std::fs::read(&path).expect("file"), BODY);
    Ok(())
}

#[tokio::test]
async fn a_hash_mismatch_fails_and_leaves_no_file() {
    let dir = temp_dir("hash-mismatch");
    let path = dir.join("server.jar");
    let wrong = ArtifactHash::new(HashAlgorithm::Sha256, BODY_SHA256).expect("valid digest");

    let error = downloader()
        .download(
            &artifact(Some(wrong), None),
            &path,
            &DownloadOptions::default(),
        )
        .await
        .unwrap_err();

    assert!(matches!(error, Error::HashMismatch { .. }), "got {error:?}");
    assert!(!path.exists(), "destination must not be created");
    assert!(no_partial_files(&dir), "partial file removed");
}

/// No `.part` file (under any unique name) is left in `dir`.
fn no_partial_files(dir: &std::path::Path) -> bool {
    std::fs::read_dir(dir)
        .expect("read temp dir")
        .filter_map(|entry| entry.ok())
        .all(|entry| !entry.file_name().to_string_lossy().ends_with(".part"))
}

#[tokio::test]
async fn provider_size_and_content_length_are_both_checked() {
    let dir = temp_dir("advertised-size");
    let path = dir.join("server.jar");

    // Content-Length matches the body but the provider advertised something
    // else: the disagreement is itself an integrity signal and must fail.
    let error = downloader()
        .download(
            &artifact(None, Some(9_999)),
            &path,
            &DownloadOptions::default(),
        )
        .await
        .unwrap_err();

    assert!(matches!(error, Error::SizeMismatch { .. }), "got {error:?}");
    assert!(!path.exists());
    assert!(no_partial_files(&dir));
}

#[tokio::test]
async fn agreeing_sizes_pass() -> Result<(), Error> {
    let dir = temp_dir("agreeing-size");
    let path = dir.join("server.jar");

    let result = downloader()
        .download(
            &artifact(None, Some(BODY.len() as u64)),
            &path,
            &DownloadOptions::default(),
        )
        .await?;

    assert_eq!(result.size, BODY.len() as u64);
    Ok(())
}

#[tokio::test]
async fn verify_false_reuses_on_size_and_never_hashes() -> Result<(), Error> {
    let dir = temp_dir("verify-false-existing");
    let options = DownloadOptions {
        force: false,
        verify: false,
    };

    // Size matches -> reused without hashing, even though the file's contents
    // do not match the advertised digest.
    let matching = dir.join("matching.jar");
    std::fs::write(&matching, BODY).expect("seed file");
    let http = MockHttpClient::new().with_body(URL, BODY);
    let result = Downloader::new(Arc::new(http.clone()))
        .download(
            &artifact(Some(sha256_of(b"something else")), Some(BODY.len() as u64)),
            &matching,
            &options,
        )
        .await?;
    assert!(result.reused);
    assert!(result.hash.is_none(), "verify=false must not hash");
    assert!(http.requests().is_empty());

    // Size disagrees -> re-downloaded rather than trusted.
    let stale = dir.join("stale.jar");
    std::fs::write(&stale, b"short").expect("seed file");
    let result = downloader()
        .download(
            &artifact(Some(sha256_of(BODY)), Some(BODY.len() as u64)),
            &stale,
            &options,
        )
        .await?;
    assert!(!result.reused);
    assert_eq!(std::fs::read(&stale).expect("file"), BODY);

    // No advertised size and no verification -> nothing to trust, re-download.
    let unknown = dir.join("unknown.jar");
    std::fs::write(&unknown, BODY).expect("seed file");
    let http = MockHttpClient::new().with_body(URL, BODY);
    let result = Downloader::new(Arc::new(http.clone()))
        .download(&artifact(Some(sha256_of(BODY)), None), &unknown, &options)
        .await?;
    assert!(!result.reused);
    assert_eq!(http.requests(), vec![URL.to_owned()]);
    Ok(())
}

#[tokio::test]
async fn concurrent_downloads_to_one_destination_do_not_collide() -> Result<(), Error> {
    let dir = temp_dir("concurrent");
    let path = dir.join("server.jar");
    let expected = sha256_of(BODY);

    let tasks: Vec<_> = (0..8)
        .map(|_| {
            let downloader = downloader();
            let path = path.clone();
            let expected = expected.clone();
            tokio::spawn(async move {
                downloader
                    .download(
                        &artifact(Some(expected), None),
                        &path,
                        &DownloadOptions {
                            force: true,
                            verify: true,
                        },
                    )
                    .await
            })
        })
        .collect();

    for task in tasks {
        let result = task.await.expect("task panicked")?;
        assert_eq!(result.size, BODY.len() as u64);
    }

    assert_eq!(std::fs::read(&path).expect("file"), BODY);
    assert!(
        no_partial_files(&dir),
        "every temporary file was cleaned up"
    );
    Ok(())
}

/// Transport that advertises a `Content-Length` longer than the body it sends.
#[derive(Debug)]
struct TruncatingClient;

#[async_trait::async_trait]
impl minecraft_core::http::HttpClient for TruncatingClient {
    async fn get_bytes(&self, _url: &str) -> Result<Vec<u8>, Error> {
        Ok(BODY.to_vec())
    }

    async fn get_stream(&self, _url: &str) -> Result<minecraft_core::http::HttpResponse, Error> {
        let chunks: Vec<Result<Vec<u8>, Error>> = vec![Ok(BODY.to_vec())];
        Ok(minecraft_core::http::HttpResponse {
            content_length: Some(BODY.len() as u64 + 10),
            body: Box::pin(futures_util::stream::iter(chunks)),
        })
    }
}

#[tokio::test]
async fn a_truncated_response_fails_and_leaves_no_file() {
    let dir = temp_dir("size-mismatch");
    let path = dir.join("server.jar");

    let error = Downloader::new(Arc::new(TruncatingClient))
        .download(&artifact(None, None), &path, &DownloadOptions::default())
        .await
        .unwrap_err();

    assert!(matches!(error, Error::SizeMismatch { .. }), "got {error:?}");
    assert!(!path.exists());
    assert!(no_partial_files(&dir));
}

#[tokio::test]
async fn verification_can_be_disabled() -> Result<(), Error> {
    let dir = temp_dir("verify-disabled");
    let path = dir.join("server.jar");
    let wrong = ArtifactHash::new(HashAlgorithm::Sha256, BODY_SHA256).expect("valid digest");

    let result = downloader()
        .download(
            &artifact(Some(wrong), None),
            &path,
            &DownloadOptions {
                force: true,
                verify: false,
            },
        )
        .await?;

    assert!(result.hash.is_none());
    assert!(path.exists());
    Ok(())
}

#[tokio::test]
async fn verify_file_checks_an_existing_file() -> Result<(), Error> {
    let dir = temp_dir("verify-file");
    let path = dir.join("server.jar");
    std::fs::write(&path, BODY).expect("seed file");

    assert!(verify_file(&artifact(Some(sha256_of(BODY)), None), &path).await?);
    assert!(
        !verify_file(&artifact(Some(sha256_of(b"other")), None), &path).await?,
        "different content must not verify"
    );
    // No digest advertised -> nothing to verify.
    assert!(!verify_file(&artifact(None, None), &path).await?);
    Ok(())
}

#[tokio::test]
async fn reports_progress() -> Result<(), Error> {
    let dir = temp_dir("progress");
    let path = dir.join("server.jar");
    let seen = Arc::new(AtomicU64::new(0));
    let sink = Arc::clone(&seen);

    Downloader::new(Arc::new(MockHttpClient::new().with_body(URL, BODY)))
        .with_progress(Arc::new(move |progress: Progress| {
            sink.store(progress.downloaded, Ordering::SeqCst);
        }))
        .download(&artifact(None, None), &path, &DownloadOptions::default())
        .await?;

    assert_eq!(seen.load(Ordering::SeqCst), BODY.len() as u64);
    Ok(())
}

#[tokio::test]
async fn client_downloads_a_resolved_build() -> Result<(), Error> {
    let dir = temp_dir("client-download");
    let path = dir.join("server.jar");
    let build = Build {
        provider: ProviderId::PAPER,
        version: MinecraftVersion::new("1.21.8")?,
        build_id: BuildId::new("12")?,
        artifact: artifact(Some(sha256_of(BODY)), None),
        published_at: None,
    };

    let client = client(MockHttpClient::new().with_body(URL, BODY));
    let result = client.download(&build).to(&path).await?;

    assert_eq!(result.path, path);
    assert_eq!(result.size, BODY.len() as u64);
    Ok(())
}

#[tokio::test]
async fn a_failed_rename_also_cleans_up() {
    let dir = temp_dir("rename-failure");
    // A directory occupies the destination path, so the final rename of the
    // verified `.part` file cannot succeed.
    let path = dir.join("server.jar");
    std::fs::create_dir(&path).expect("occupy destination");

    let error = downloader()
        .download(
            &artifact(Some(sha256_of(BODY)), None),
            &path,
            &DownloadOptions {
                force: true,
                verify: true,
            },
        )
        .await
        .unwrap_err();

    assert!(matches!(error, Error::Io { .. }), "got {error:?}");
    assert!(
        no_partial_files(&dir),
        "a verified but unpublishable download must not leave a .part file"
    );
}

#[tokio::test]
async fn transport_errors_are_surfaced() {
    let dir = temp_dir("transport-error");
    let path = dir.join("server.jar");
    let downloader = Downloader::new(Arc::new(MockHttpClient::new().with_status(URL, 503)));

    let error = downloader
        .download(&artifact(None, None), &path, &DownloadOptions::default())
        .await
        .unwrap_err();

    assert!(
        matches!(error, Error::Api { status: 503, .. }),
        "got {error:?}"
    );
    assert!(!path.exists());
}
