//! Streaming, atomic artifact downloads.
//!
//! ```text
//! .server.jar.<unique>.part -> stream -> hash while streaming -> verify length
//!   -> verify digest -> atomic rename -> server.jar
//! ```
//!
//! The artifact is never held in memory, a failed download never leaves a
//! usable file behind, and the destination is only replaced once every check
//! has passed.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use futures_util::StreamExt;
use tokio::io::AsyncWriteExt;

use crate::error::{Error, Result};
use crate::hash::{self, Hasher};
use crate::http::HttpClient;
use crate::model::{Artifact, DownloadOptions, DownloadResult};

/// Progress reported while an artifact is being written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Progress {
    /// Bytes written so far.
    pub downloaded: u64,
    /// Total bytes, when the server advertised `Content-Length`.
    pub total: Option<u64>,
}

/// Callback invoked as bytes arrive.
pub type ProgressCallback = Arc<dyn Fn(Progress) + Send + Sync>;

/// Downloads artifacts to disk.
#[derive(Clone)]
pub struct Downloader {
    http: Arc<dyn HttpClient>,
    on_progress: Option<ProgressCallback>,
}

impl std::fmt::Debug for Downloader {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Downloader")
            .field("has_progress_callback", &self.on_progress.is_some())
            .finish()
    }
}

impl Downloader {
    /// Creates a downloader using `http` as transport.
    pub fn new(http: Arc<dyn HttpClient>) -> Self {
        Downloader {
            http,
            on_progress: None,
        }
    }

    /// Installs a progress callback.
    pub fn with_progress(mut self, callback: ProgressCallback) -> Self {
        self.on_progress = Some(callback);
        self
    }

    /// Downloads `artifact` to `path`, honouring `options`.
    ///
    /// Reuse of an existing file follows exactly these rules, so that
    /// `verify` means the same thing whether or not the destination exists:
    ///
    /// | `verify` | existing file                                   | new file        |
    /// | -------- | ----------------------------------------------- | --------------- |
    /// | `true`   | reused when its digest matches, else re-downloaded | digest verified |
    /// | `false`  | reused when the advertised size matches, else re-downloaded | digest not verified |
    ///
    /// [`DownloadOptions::force`] skips reuse entirely.
    pub async fn download(
        &self,
        artifact: &Artifact,
        path: &Path,
        options: &DownloadOptions,
    ) -> Result<DownloadResult> {
        if !options.force {
            if let Some(result) = self.try_reuse(artifact, path, options).await? {
                return Ok(result);
            }
        }

        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                tokio::fs::create_dir_all(parent)
                    .await
                    .map_err(|e| Error::io(parent.display(), e))?;
            }
        }

        let part_path = part_path(path);
        let result = self.stream_to_part(artifact, &part_path, options).await;
        let (written, digest) = match result {
            Ok(values) => values,
            Err(error) => {
                // Never leave a partial file behind.
                let _ = tokio::fs::remove_file(&part_path).await;
                return Err(error);
            }
        };

        if let Err(error) = tokio::fs::rename(&part_path, path).await {
            // The bytes are verified but could not be published. Clean up, so
            // the "a failed download leaves no file behind" guarantee holds
            // for rename failures too (cross-device moves, permissions, a
            // destination replaced by a directory).
            let _ = tokio::fs::remove_file(&part_path).await;
            return Err(Error::io(path.display(), error));
        }

        Ok(DownloadResult {
            path: path.to_path_buf(),
            size: written,
            hash: digest,
            reused: false,
        })
    }

    async fn try_reuse(
        &self,
        artifact: &Artifact,
        path: &Path,
        options: &DownloadOptions,
    ) -> Result<Option<DownloadResult>> {
        let metadata = match tokio::fs::metadata(path).await {
            Ok(metadata) => metadata,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(Error::io(path.display(), e)),
        };
        if !metadata.is_file() {
            return Ok(None);
        }

        // With verification off the caller has asked us not to hash, so size is
        // the only evidence we may use.
        let expected_hash = artifact.hash.as_ref().filter(|_| options.verify);

        match expected_hash {
            Some(expected) => {
                let actual = hash::hash_file(path, expected.algorithm()).await?;
                if hash::matches(expected, &actual) {
                    Ok(Some(DownloadResult {
                        path: path.to_path_buf(),
                        size: metadata.len(),
                        hash: Some(actual),
                        reused: true,
                    }))
                } else {
                    Ok(None)
                }
            }
            None => match artifact.size {
                // Without a usable digest, a matching advertised size is the
                // only evidence available that the file is complete.
                Some(size) if size == metadata.len() => Ok(Some(DownloadResult {
                    path: path.to_path_buf(),
                    size,
                    hash: None,
                    reused: true,
                })),
                Some(_) => Ok(None),
                None => Ok(None),
            },
        }
    }

    async fn stream_to_part(
        &self,
        artifact: &Artifact,
        part_path: &Path,
        options: &DownloadOptions,
    ) -> Result<(u64, Option<crate::model::ArtifactHash>)> {
        let mut response = self.http.get_stream(&artifact.url).await?;
        let response_len = response.content_length;
        let expected_len = response_len.or(artifact.size);

        let mut file = tokio::fs::File::create(part_path)
            .await
            .map_err(|e| Error::io(part_path.display(), e))?;
        let mut hasher = artifact
            .hash
            .as_ref()
            .filter(|_| options.verify)
            .map(|expected| Hasher::new(expected.algorithm()));
        let mut written: u64 = 0;

        while let Some(chunk) = response.body.next().await {
            let chunk = chunk?;
            if let Some(hasher) = hasher.as_mut() {
                hasher.update(&chunk);
            }
            file.write_all(&chunk)
                .await
                .map_err(|e| Error::io(part_path.display(), e))?;
            written += chunk.len() as u64;
            if let Some(callback) = &self.on_progress {
                callback(Progress {
                    downloaded: written,
                    total: expected_len,
                });
            }
        }
        file.flush()
            .await
            .map_err(|e| Error::io(part_path.display(), e))?;
        file.sync_all()
            .await
            .map_err(|e| Error::io(part_path.display(), e))?;
        drop(file);

        // Check the transport's Content-Length and the provider's advertised
        // size independently: a disagreement between the two is itself an
        // integrity signal, so neither is allowed to mask the other.
        for expected in [response_len, artifact.size].into_iter().flatten() {
            if expected != written {
                return Err(Error::SizeMismatch {
                    expected,
                    actual: written,
                });
            }
        }

        let digest = match (hasher, &artifact.hash) {
            (Some(hasher), Some(expected)) => {
                let actual = hasher.finish();
                if !hash::matches(expected, &actual) {
                    return Err(Error::HashMismatch {
                        algorithm: expected.algorithm(),
                        expected: expected.value().to_owned(),
                        actual: actual.value().to_owned(),
                    });
                }
                Some(actual)
            }
            _ => None,
        };

        Ok((written, digest))
    }
}

/// Verifies that `path` matches the digest advertised by `artifact`.
///
/// Returns `Ok(false)` when the artifact advertises no digest.
pub async fn verify_file(artifact: &Artifact, path: &Path) -> Result<bool> {
    let Some(expected) = &artifact.hash else {
        return Ok(false);
    };
    let actual = hash::hash_file(path, expected.algorithm()).await?;
    Ok(hash::matches(expected, &actual))
}

/// Builds a unique temporary sibling of `path`.
///
/// The suffix is unique per process and per call, so two concurrent downloads
/// to the same destination cannot truncate each other's temporary file. They
/// still race on the final rename, but each rename is atomic and publishes a
/// fully verified file.
fn part_path(path: &Path) -> PathBuf {
    static COUNTER: AtomicU64 = AtomicU64::new(0);

    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_nanos() as u64)
        .unwrap_or(0);
    let unique = format!(
        "{:x}-{:x}-{:x}",
        std::process::id(),
        nanos,
        COUNTER.fetch_add(1, Ordering::Relaxed)
    );

    let mut name = std::ffi::OsString::from(".");
    name.push(path.file_name().unwrap_or_default());
    name.push(format!(".{unique}.part"));
    path.with_file_name(name)
}
