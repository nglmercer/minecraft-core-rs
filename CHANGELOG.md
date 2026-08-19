# Changelog

All notable changes to this project are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and this project
adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Fixed

* **Paper family migrated to the Fill v3 API.** `api.papermc.io/v2` was sunset
  and answers HTTP 410, which broke Paper, Velocity, Folia and Waterfall
  entirely. They now use `fill.papermc.io/v3`, which also supplies artifact
  size and a ready-made download URL.
* **Mohist migrated to `api.mohistmc.com/project/mohist`.** The old
  `mohistmc.com/api/v2` host no longer responds. Digests are SHA-256, not MD5.
* **Arclight rewritten against the real release layout.** Tags are codenames
  (`FeudalKings/1.0.1`), not versions, and the old tag parser mistook
  Arclight's own version for a Minecraft version. Releases ship one JAR per
  mod loader, now selectable via `ArclightProvider::with_flavor`.
* `MinecraftVersion` accepts real Mojang ids containing spaces
  (`1.14.2 Pre-Release 4`), which previously made the vanilla provider fail
  outright. Blank, padded, control-character and URL-delimiter values are still
  rejected.
* All test fixtures are now captured verbatim from the live APIs.

* A download whose final rename fails now removes its temporary file, so the
  no-partial-files guarantee also covers publish failures.

### Added

* `RetryPolicy` with bounded exponential backoff for HTTP 429, 5xx and
  transport errors, wired into the built-in transport and configurable via
  `MinecraftClientBuilder::retry`. 4xx responses are never retried.
* `LICENSE` (MIT), plus `readme`/`documentation` metadata and an `exclude`
  list so the design doc and CI wiring stay out of the published crate.
* `smoke --strict`, which fails on any broken endpoint but tolerates (and
  reports) versions upstream advertises with no builds. A scheduled workflow
  runs it daily to catch upstream drift.

### Changed

* `ArtifactHash` fields are private behind `algorithm()` and `value()`, and
  `ProviderId::from_static` enforces the same rule as `ProviderId::new`, so
  the validating constructors can no longer be bypassed.
* `Provider::versions` is contractually oldest-first, like `Provider::builds`;
  every provider normalizes upstream's order.
* Added the `smoke` example, which resolves the newest build of every provider
  against the real APIs.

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
