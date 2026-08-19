//! Streaming digest helpers.

use md5::Md5;
use sha1::Sha1;
use sha2::{Digest, Sha256};

use crate::error::{Error, Result};
use crate::model::{ArtifactHash, HashAlgorithm};

/// Incremental hasher for one of the supported [`HashAlgorithm`]s.
#[derive(Debug)]
pub struct Hasher {
    algorithm: HashAlgorithm,
    state: State,
}

#[derive(Debug)]
enum State {
    Sha1(Sha1),
    Sha256(Sha256),
    Md5(Md5),
}

impl Hasher {
    /// Creates a hasher for `algorithm`.
    pub fn new(algorithm: HashAlgorithm) -> Self {
        let state = match algorithm {
            HashAlgorithm::Sha1 => State::Sha1(Sha1::new()),
            HashAlgorithm::Sha256 => State::Sha256(Sha256::new()),
            HashAlgorithm::Md5 => State::Md5(Md5::new()),
        };
        Hasher { algorithm, state }
    }

    /// Feeds more bytes into the digest.
    pub fn update(&mut self, bytes: &[u8]) {
        match &mut self.state {
            State::Sha1(h) => h.update(bytes),
            State::Sha256(h) => h.update(bytes),
            State::Md5(h) => h.update(bytes),
        }
    }

    /// Consumes the hasher and returns the digest.
    pub fn finish(self) -> ArtifactHash {
        let value = match self.state {
            State::Sha1(h) => hex::encode(h.finalize()),
            State::Sha256(h) => hex::encode(h.finalize()),
            State::Md5(h) => hex::encode(h.finalize()),
        };
        ArtifactHash::new(self.algorithm, value)
            .unwrap_or_else(|_| unreachable!("a computed digest always matches its algorithm"))
    }
}

/// Hashes an existing file without loading it into memory.
pub async fn hash_file(path: &std::path::Path, algorithm: HashAlgorithm) -> Result<ArtifactHash> {
    use tokio::io::AsyncReadExt;

    let mut file = tokio::fs::File::open(path)
        .await
        .map_err(|e| Error::io(path.display(), e))?;
    let mut hasher = Hasher::new(algorithm);
    let mut buffer = vec![0u8; 64 * 1024];
    loop {
        let read = file
            .read(&mut buffer)
            .await
            .map_err(|e| Error::io(path.display(), e))?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(hasher.finish())
}

/// Compares two digests of the same algorithm, case-insensitively.
pub fn matches(expected: &ArtifactHash, actual: &ArtifactHash) -> bool {
    expected.algorithm() == actual.algorithm()
        && expected.value().eq_ignore_ascii_case(actual.value())
}
