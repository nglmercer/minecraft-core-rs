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

### Changed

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
