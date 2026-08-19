//! Error types for the crate.

/// Convenient result alias used throughout the crate.
pub type Result<T> = std::result::Result<T, Error>;

/// All errors produced by this crate.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// No provider is registered under the requested identifier.
    #[error("unknown provider `{provider}`")]
    UnknownProvider {
        /// Requested provider identifier.
        provider: String,
    },

    /// The provider does not offer builds for the requested Minecraft version.
    #[error("provider `{provider}` does not support version `{version}`")]
    UnsupportedVersion {
        /// Provider identifier.
        provider: String,
        /// Requested Minecraft version.
        version: String,
    },

    /// The requested build could not be found.
    #[error("build `{build}` not found for provider `{provider}` version `{version}`")]
    BuildNotFound {
        /// Provider identifier.
        provider: String,
        /// Minecraft version.
        version: String,
        /// Requested build identifier.
        build: String,
    },

    /// Transport-level failure while talking to an upstream API.
    #[error("http error for `{url}`: {message}")]
    Http {
        /// Requested URL.
        url: String,
        /// Underlying transport message.
        message: String,
    },

    /// The upstream API answered with a non-success status code.
    #[error("api error for `{url}`: status {status}")]
    Api {
        /// Requested URL.
        url: String,
        /// HTTP status code.
        status: u16,
        /// Response body, truncated.
        body: String,
    },

    /// The upstream response could not be interpreted.
    #[error("invalid response from `{url}`: {message}")]
    InvalidResponse {
        /// Requested URL.
        url: String,
        /// What was wrong with the payload.
        message: String,
    },

    /// A value did not satisfy the invariants of its domain type.
    #[error("invalid `{kind}`: {message}")]
    Invalid {
        /// Domain type name.
        kind: &'static str,
        /// Why the value was rejected.
        message: String,
    },

    /// Filesystem failure.
    #[error("io error at `{path}`: {source}")]
    Io {
        /// Path involved in the operation.
        path: String,
        /// Underlying error.
        #[source]
        source: std::io::Error,
    },

    /// The downloaded bytes did not match the advertised digest.
    #[error("hash mismatch ({algorithm}): expected `{expected}`, got `{actual}`")]
    HashMismatch {
        /// Digest algorithm used for the comparison.
        algorithm: crate::model::HashAlgorithm,
        /// Digest advertised by the provider.
        expected: String,
        /// Digest computed locally.
        actual: String,
    },

    /// The number of bytes received did not match `Content-Length`.
    #[error("size mismatch: expected {expected} bytes, got {actual}")]
    SizeMismatch {
        /// Advertised byte count.
        expected: u64,
        /// Byte count actually received.
        actual: u64,
    },
}

impl Error {
    pub(crate) fn io(path: impl std::fmt::Display, source: std::io::Error) -> Self {
        Error::Io {
            path: path.to_string(),
            source,
        }
    }

    pub(crate) fn invalid_response(url: impl Into<String>, message: impl Into<String>) -> Self {
        Error::InvalidResponse {
            url: url.into(),
            message: message.into(),
        }
    }
}
