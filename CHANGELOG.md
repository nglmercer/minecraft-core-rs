# Changelog

All notable changes to this project are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and this project
adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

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
