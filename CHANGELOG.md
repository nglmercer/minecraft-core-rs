# Changelog

All notable changes to this project are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and this project
adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Fixed

* CI now runs on the default branch (renamed `master` -> `main`).
* Serde deserialization is routed through the validating constructors of
  `ProviderId`, `MinecraftVersion`, `BuildId` and `ArtifactHash`, so domain
  invariants can no longer be bypassed.
* `verify(false)` behaves consistently for existing and new destinations:
  existing files are reused on advertised size and never hashed.
* Temporary download files use a unique per-call name, so concurrent downloads
  to the same destination cannot truncate each other.
* The provider-advertised artifact size and HTTP `Content-Length` are now
  verified independently instead of `Content-Length` masking a disagreement.
* Arclight returns the rate-limit error instead of partial release data when
  GitHub throttles pagination after the first page.

### Changed

* `Provider::builds` documents an explicit ordering contract for non-numeric
  build ids (oldest first), covered by custom-provider tests.
* `Build::published_at` documents itself as provider-defined rather than
  RFC 3339.
* `FabricProvider::with_snapshots()` opts into listing snapshot versions.

## [0.1.0]

Initial release.

### Added

* `MinecraftClient` with builder, provider registry and custom provider
  registration.
* Normalized domain model: `ProviderId`, `MinecraftVersion`, `BuildId`,
  `Artifact`, `ArtifactHash`, `ArtifactKind`, `Build`.
* Shared `HttpClient` abstraction with a `reqwest` implementation and a
  fixture-driven `MockHttpClient`.
* Providers: Vanilla, Paper, Velocity, Folia, Waterfall, Purpur, Fabric,
  Forge (Minecraft 1.12+), Mohist, Arclight.
* Streaming downloader with atomic `.part` writes, SHA-1/SHA-256/MD5
  verification, existing-file reuse, force overwrite and progress callbacks.
* Fixture-backed test suite and a normalized-output compatibility matrix.
