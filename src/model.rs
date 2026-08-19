//! Normalized domain types shared by every provider.

use std::borrow::Cow;
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};

/// Identifier of a server distribution provider (`paper`, `vanilla`, ...).
///
/// Deliberately not an enum: third-party providers can be registered with
/// their own identifiers.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Deserialize)]
#[serde(try_from = "String")]
pub struct ProviderId(Cow<'static, str>);

impl TryFrom<String> for ProviderId {
    type Error = Error;

    fn try_from(value: String) -> Result<Self> {
        ProviderId::new(value)
    }
}

impl Serialize for ProviderId {
    fn serialize<S: serde::Serializer>(
        &self,
        serializer: S,
    ) -> std::result::Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

/// The one character rule behind both [`ProviderId`] constructors.
///
/// Kept as a free `const fn` over bytes so `from_static` (a `const fn`) and
/// `new` (a runtime fn) literally call the same code.
const fn is_id_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'.' || byte == b'-' || byte == b'_'
}

impl ProviderId {
    /// PaperMC's `paper` project.
    pub const PAPER: ProviderId = ProviderId::from_static("paper");
    /// PaperMC's `velocity` proxy project.
    pub const VELOCITY: ProviderId = ProviderId::from_static("velocity");
    /// PaperMC's `folia` project.
    pub const FOLIA: ProviderId = ProviderId::from_static("folia");
    /// PaperMC's `waterfall` proxy project.
    pub const WATERFALL: ProviderId = ProviderId::from_static("waterfall");
    /// Purpur.
    pub const PURPUR: ProviderId = ProviderId::from_static("purpur");
    /// Mojang vanilla servers.
    pub const VANILLA: ProviderId = ProviderId::from_static("vanilla");
    /// Fabric loader based servers.
    pub const FABRIC: ProviderId = ProviderId::from_static("fabric");
    /// Minecraft Forge.
    pub const FORGE: ProviderId = ProviderId::from_static("forge");
    /// Mohist.
    pub const MOHIST: ProviderId = ProviderId::from_static("mohist");
    /// Arclight.
    pub const ARCLIGHT: ProviderId = ProviderId::from_static("arclight");

    /// Human-readable description of the identifier contract, used in both
    /// the panic message of [`ProviderId::from_static`] and the error of
    /// [`ProviderId::new`].
    const CONTRACT: &'static str = "a ProviderId must be a non-empty ASCII slug of [a-zA-Z0-9._-]";

    /// Creates an identifier from a `'static` string without allocating.
    ///
    /// # Panics
    ///
    /// Panics unless `id` is a valid slug — see [`ProviderId::new`] for the
    /// exact rule, which both constructors share. In a `const` context — the
    /// intended use, as in the associated constants above — a violation is a
    /// compile-time error rather than a panic.
    pub const fn from_static(id: &'static str) -> Self {
        // `const fn` cannot call the iterator-based check used by `new`, so
        // the identical rule is expressed as a `while` loop over the bytes.
        // Because the rule is pure ASCII, byte-wise and char-wise validation
        // cannot diverge.
        let bytes = id.as_bytes();
        assert!(!bytes.is_empty(), "ProviderId must not be empty");
        let mut index = 0;
        while index < bytes.len() {
            assert!(is_id_byte(bytes[index]), "invalid character in ProviderId");
            index += 1;
        }
        ProviderId(Cow::Borrowed(id))
    }

    /// Creates an identifier from an owned string.
    ///
    /// An identifier is a non-empty ASCII slug: every byte must be an ASCII
    /// letter, an ASCII digit, `.`, `-` or `_`. That rule is deliberately
    /// narrow and purely ASCII so that [`ProviderId::from_static`] can enforce
    /// exactly the same invariant in `const` context — there is no input one
    /// constructor accepts and the other rejects.
    ///
    /// Returns [`Error::Invalid`] for anything else, including non-ASCII
    /// whitespace such as `\u{00A0}`.
    pub fn new(id: impl Into<String>) -> Result<Self> {
        let id = id.into();
        if id.is_empty() || !id.as_bytes().iter().copied().all(is_id_byte) {
            return Err(Error::Invalid {
                kind: "ProviderId",
                message: format!("`{id}`: {}", ProviderId::CONTRACT),
            });
        }
        Ok(ProviderId(Cow::Owned(id)))
    }

    /// Borrows the identifier as a string slice.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for ProviderId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl PartialEq<str> for ProviderId {
    fn eq(&self, other: &str) -> bool {
        self.0 == other
    }
}

/// A Minecraft game version such as `1.21.8`.
///
/// Real version ids are not always tidy: Mojang's manifest contains entries
/// like `1.14.2 Pre-Release 4`, `24w14a` and `3D Shareware v1.34`, so internal
/// spaces are allowed. What is rejected is anything that would be unsafe to
/// interpolate into a URL path or that indicates a parsing mistake: empty or
/// blank values, leading/trailing whitespace, control characters, and the URL
/// delimiters `/`, `?` and `#`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Deserialize)]
#[serde(try_from = "String")]
pub struct MinecraftVersion(String);

impl TryFrom<String> for MinecraftVersion {
    type Error = Error;

    fn try_from(value: String) -> Result<Self> {
        MinecraftVersion::new(value)
    }
}

impl Serialize for MinecraftVersion {
    fn serialize<S: serde::Serializer>(
        &self,
        serializer: S,
    ) -> std::result::Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl MinecraftVersion {
    /// Creates a version, rejecting values that are blank, padded with
    /// whitespace, or unsafe to place in a URL path.
    pub fn new(version: impl Into<String>) -> Result<Self> {
        let version = version.into();
        let invalid = version.trim().is_empty()
            || version.trim() != version
            || version.chars().any(|c| c.is_control())
            || version.contains(['/', '?', '#']);
        if invalid {
            return Err(Error::Invalid {
                kind: "MinecraftVersion",
                message: format!(
                    "`{version}` must be non-blank, unpadded and free of control \
                     characters and the URL delimiters `/`, `?`, `#`"
                ),
            });
        }
        Ok(MinecraftVersion(version))
    }

    /// Borrows the version as a string slice.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Numeric components of the version, used for ordering.
    ///
    /// `1.21.8` yields `[1, 21, 8]`. Non-numeric versions (snapshots such as
    /// `24w14a`) yield an empty vector.
    pub fn numeric_parts(&self) -> Vec<u64> {
        let mut parts = Vec::new();
        for segment in self.0.split('.') {
            match segment.parse::<u64>() {
                Ok(value) => parts.push(value),
                Err(_) => return Vec::new(),
            }
        }
        parts
    }
}

impl fmt::Display for MinecraftVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Provider-specific build identifier (a build number, a loader version, ...).
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Deserialize)]
#[serde(try_from = "String")]
pub struct BuildId(String);

impl TryFrom<String> for BuildId {
    type Error = Error;

    fn try_from(value: String) -> Result<Self> {
        BuildId::new(value)
    }
}

impl Serialize for BuildId {
    fn serialize<S: serde::Serializer>(
        &self,
        serializer: S,
    ) -> std::result::Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl BuildId {
    /// Creates a build identifier, rejecting empty values.
    pub fn new(id: impl Into<String>) -> Result<Self> {
        let id = id.into();
        if id.trim().is_empty() {
            return Err(Error::Invalid {
                kind: "BuildId",
                message: "must be non-empty".to_owned(),
            });
        }
        Ok(BuildId(id))
    }

    /// Borrows the identifier as a string slice.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Parses the identifier as a build number, when it is numeric.
    pub fn as_number(&self) -> Option<u64> {
        self.0.parse().ok()
    }
}

impl fmt::Display for BuildId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Digest algorithm advertised by a provider.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HashAlgorithm {
    /// SHA-1 (Mojang).
    Sha1,
    /// SHA-256 (PaperMC).
    Sha256,
    /// MD5.
    Md5,
}

impl fmt::Display for HashAlgorithm {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            HashAlgorithm::Sha1 => "sha1",
            HashAlgorithm::Sha256 => "sha256",
            HashAlgorithm::Md5 => "md5",
        })
    }
}

/// A digest together with the algorithm that produced it.
///
/// Construct one with [`ArtifactHash::new`], which validates the digest's
/// shape; read it back with [`ArtifactHash::algorithm`] and
/// [`ArtifactHash::value`].
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "RawArtifactHash")]
pub struct ArtifactHash {
    algorithm: HashAlgorithm,
    value: String,
}

impl ArtifactHash {
    /// The algorithm that produced the digest.
    pub fn algorithm(&self) -> HashAlgorithm {
        self.algorithm
    }

    /// The digest, as lowercase hexadecimal.
    pub fn value(&self) -> &str {
        &self.value
    }

    /// Creates a hash, normalizing the digest to lowercase hex.
    ///
    /// This is the only way to build an `ArtifactHash`: the fields are private
    /// so a digest that does not match its algorithm cannot be constructed.
    ///
    /// Returns [`Error::Invalid`] when the value is not hexadecimal or has the
    /// wrong length for `algorithm`.
    pub fn new(algorithm: HashAlgorithm, value: impl Into<String>) -> Result<Self> {
        let value = value.into().trim().to_ascii_lowercase();
        let expected_len = match algorithm {
            HashAlgorithm::Sha1 => 40,
            HashAlgorithm::Sha256 => 64,
            HashAlgorithm::Md5 => 32,
        };
        if value.len() != expected_len || !value.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err(Error::Invalid {
                kind: "ArtifactHash",
                message: format!("`{value}` is not a valid {algorithm} digest"),
            });
        }
        Ok(ArtifactHash { algorithm, value })
    }
}

/// Wire form of [`ArtifactHash`], routed through the validating constructor so
/// deserialization cannot produce a digest the constructor would reject.
#[derive(Deserialize)]
struct RawArtifactHash {
    algorithm: HashAlgorithm,
    value: String,
}

impl TryFrom<RawArtifactHash> for ArtifactHash {
    type Error = Error;

    fn try_from(raw: RawArtifactHash) -> Result<Self> {
        ArtifactHash::new(raw.algorithm, raw.value)
    }
}

impl fmt::Display for ArtifactHash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}", self.algorithm, self.value)
    }
}

/// What the downloadable artifact actually is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ArtifactKind {
    /// A runnable server JAR.
    Binary,
    /// An installer that must be executed to produce a server.
    Installer,
}

/// A downloadable file belonging to a build.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Artifact {
    /// Suggested file name, e.g. `paper-1.21.8-12.jar`.
    pub name: String,
    /// Absolute download URL.
    pub url: String,
    /// Digest advertised by the provider, when available.
    pub hash: Option<ArtifactHash>,
    /// Size in bytes, when advertised.
    pub size: Option<u64>,
    /// Artifact kind.
    pub kind: ArtifactKind,
}

/// A normalized build: one provider, one Minecraft version, one artifact.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Build {
    /// Provider that produced the build.
    pub provider: ProviderId,
    /// Minecraft version the build targets.
    pub version: MinecraftVersion,
    /// Provider-specific build identifier.
    pub build_id: BuildId,
    /// Downloadable artifact.
    pub artifact: Artifact,
    /// Publication timestamp exactly as the provider reports it, when
    /// available.
    ///
    /// The representation is **provider-defined and not normalized**: Mojang,
    /// PaperMC and GitHub report RFC 3339, while Purpur and Mohist report
    /// epoch milliseconds rendered as a decimal string. Do not parse this
    /// without checking which provider produced the build. A typed timestamp
    /// is planned before 1.0.
    pub published_at: Option<String>,
}

/// Options controlling [`crate::Downloader`] behavior.
#[derive(Debug, Clone)]
pub struct DownloadOptions {
    /// Re-download even if a valid file already exists.
    pub force: bool,
    /// Verify the advertised digest after downloading.
    pub verify: bool,
}

impl Default for DownloadOptions {
    fn default() -> Self {
        DownloadOptions {
            force: false,
            verify: true,
        }
    }
}

/// Outcome of a download request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DownloadResult {
    /// Final path of the artifact.
    pub path: std::path::PathBuf,
    /// Size on disk in bytes.
    pub size: u64,
    /// Digest computed locally, when a digest was advertised or requested.
    pub hash: Option<ArtifactHash>,
    /// `true` when an existing valid file was reused instead of downloading.
    pub reused: bool,
}

#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used)] // tests assert on invariants

    use super::*;

    /// Every input the two constructors are asked about, so the agreement
    /// test below cannot drift out of sync with the individual cases.
    const ID_CASES: &[(&str, bool)] = &[
        ("acme", true),
        ("paper-1", true),
        ("a.b_c-D9", true),
        ("", false),
        ("two words", false),
        ("tab\there", false),
        ("null\0byte", false),
        ("del\u{7f}", false),
        // Non-ASCII whitespace: the case `from_static` used to wave through.
        ("foo\u{00A0}bar", false),
        ("ogham\u{1680}space", false),
        ("caf\u{e9}", false),
        ("slash/es", false),
        ("colon:s", false),
    ];

    #[test]
    fn both_constructors_enforce_the_identical_invariant() {
        for &(id, valid) in ID_CASES {
            assert_eq!(
                ProviderId::new(id).is_ok(),
                valid,
                "ProviderId::new({id:?}) disagrees with the contract"
            );
            // `from_static` needs a `'static` str; the cases are all literals
            // reachable through the slice, so leaking is unnecessary.
            let statically = std::panic::catch_unwind(|| ProviderId::from_static(id)).is_ok();
            assert_eq!(
                statically, valid,
                "ProviderId::from_static({id:?}) disagrees with ProviderId::new"
            );
        }
    }

    #[test]
    fn provider_ids_are_open() -> Result<()> {
        assert_eq!(ProviderId::PAPER.as_str(), "paper");
        assert_eq!(ProviderId::from_static("acme").as_str(), "acme");
        assert_eq!(ProviderId::new("acme")?.as_str(), "acme");
        Ok(())
    }

    #[test]
    fn versions_validate_and_expose_numeric_parts() -> Result<()> {
        assert_eq!(
            MinecraftVersion::new("1.21.8")?.numeric_parts(),
            vec![1, 21, 8]
        );
        assert_eq!(MinecraftVersion::new("1.21")?.numeric_parts(), vec![1, 21]);
        // Snapshots are not numeric and must not pretend to be ordered.
        assert!(MinecraftVersion::new("24w14a")?.numeric_parts().is_empty());

        // Mojang really does publish these.
        assert!(MinecraftVersion::new("1.14.2 Pre-Release 4").is_ok());
        assert!(MinecraftVersion::new("3D Shareware v1.34").is_ok());

        for rejected in ["", "   ", " 1.21.8", "1.21.8 ", "1.21/8", "a?b", "a#b"] {
            assert!(
                MinecraftVersion::new(rejected).is_err(),
                "`{rejected}` must be rejected"
            );
        }
        Ok(())
    }

    #[test]
    fn build_ids_reject_blanks_and_parse_numbers() -> Result<()> {
        assert_eq!(BuildId::new("12")?.as_number(), Some(12));
        assert_eq!(BuildId::new("1.20.1/1.0.1")?.as_number(), None);
        assert!(BuildId::new("  ").is_err());
        Ok(())
    }

    #[test]
    fn hashes_are_validated_and_normalized() -> Result<()> {
        let hash = ArtifactHash::new(
            HashAlgorithm::Sha1,
            "0123456789ABCDEF0123456789abcdef01234567",
        )?;
        assert_eq!(hash.value(), "0123456789abcdef0123456789abcdef01234567");
        assert_eq!(hash.to_string(), format!("sha1:{}", hash.value()));

        // Wrong length for the algorithm.
        assert!(ArtifactHash::new(HashAlgorithm::Sha256, "abc").is_err());
        // Not hexadecimal.
        assert!(ArtifactHash::new(HashAlgorithm::Md5, "z".repeat(32)).is_err());
        Ok(())
    }

    #[test]
    fn serde_cannot_bypass_domain_invariants() {
        assert!(serde_json::from_str::<ProviderId>("\"two words\"").is_err());
        assert!(serde_json::from_str::<ProviderId>("\"\"").is_err());
        assert!(serde_json::from_str::<MinecraftVersion>("\"\"").is_err());
        assert!(serde_json::from_str::<MinecraftVersion>("\"a/b\"").is_err());
        assert!(serde_json::from_str::<BuildId>("\"   \"").is_err());
        assert!(
            serde_json::from_str::<ArtifactHash>(r#"{"algorithm":"sha1","value":"nothex"}"#)
                .is_err()
        );

        // Valid values still round-trip.
        let id: ProviderId = serde_json::from_str("\"paper\"").expect("valid id");
        assert_eq!(id, ProviderId::PAPER);
        let hash: ArtifactHash = serde_json::from_str(
            r#"{"algorithm":"sha1","value":"0123456789ABCDEF0123456789abcdef01234567"}"#,
        )
        .expect("valid hash");
        assert_eq!(hash.value(), "0123456789abcdef0123456789abcdef01234567");
    }

    #[test]
    fn download_options_verify_by_default() {
        let options = DownloadOptions::default();
        assert!(options.verify);
        assert!(!options.force);
    }
}
