# Roadmap

Status of the Rust implementation. Checked items have passing tests and satisfy
their acceptance criteria (`cargo fmt --check`, `cargo clippy --all-targets
--all-features -- -D warnings`, `cargo test`).

## M1 — Foundation

* [x] Crate bootstrap, `rustfmt.toml`, strict Clippy (`unwrap_used`,
  `expect_used`, `missing_docs`), CI on Linux/Windows/macOS.
* [x] MSRV policy: **1.75**, checked in CI.
* [x] Crate-level docs and module conventions.
* [x] Structured error type (`error::Error`) covering unknown provider,
  unsupported version, build not found, HTTP, API, invalid response, IO, hash
  mismatch and size mismatch.

## M2 — Domain model

* [x] `ProviderId` (open newtype, not an enum), `MinecraftVersion`, `BuildId`.
* [x] `Artifact`, `ArtifactHash`, `ArtifactKind`, `Build`.
* [x] `DownloadOptions`, `DownloadResult`.
* [x] Validating constructors, unit tests.
* [x] Serde routed through the validating constructors, so deserialization
  cannot produce a value the constructor would reject.
* [x] Invariants cannot be bypassed by construction either: `ArtifactHash`
  fields are private behind `algorithm()`/`value()`, and `ProviderId` is a
  pure-ASCII slug (`[a-zA-Z0-9._-]+`) so `from_static` and `new` enforce the
  *identical* rule — the byte-wise `const` check and the runtime check cannot
  diverge, and a table-driven test asserts they agree input by input.

## M3 — Provider architecture and HTTP

* [x] `Provider` trait limited to `versions()` / `builds()`.
* [x] `ProviderContext`, `ProviderRegistry`, custom provider registration.
* [x] `MinecraftClient`: `versions`, `builds`, `build`, `latest_build`.
* [x] One deterministic ordering rule (numeric build ids ascending;
  non-numeric ids keep provider order and sort last) — replaces each provider
  inventing its own "latest".
* [x] Shared HTTP layer: user agent, redirect limit, status validation, JSON
  decoding helpers, `MockHttpClient` for tests.
* [x] API and download timeouts are separate (`Timeouts`): `connect` +
  `read` (a stall detector, reset by every read) apply to both, a total
  deadline applies to buffered API calls only, and downloads have none by
  default — a healthy 200 MB jar is never failed for taking a while.
* [x] Ordering contract for non-numeric build ids specified on
  `Provider::builds` and covered by custom-provider tests.
* [x] Bounded retry with exponential backoff for 429/5xx and transport errors
  (`RetryPolicy`, `MinecraftClientBuilder::retry`); 4xx is never retried.
  The retried unit is the *whole* operation, not just the send: API calls
  retry send + body read together, and a download that dies mid-stream is
  restarted from byte zero by `Downloader` (range/resume is still M8).

## M4 — Providers

* [x] Vanilla (manifest caching, SHA-1, size).
* [x] Paper family: `paper`, `velocity`, `folia`, `waterfall` from one
  implementation on the Fill v3 API, SHA-256, size, explicit sorting.
* [x] Purpur — see TODO below on per-build digests.
* [x] Fabric, with the loader/installer pair modelled as `FabricBuildId`
  (`<loader>+<installer>`) instead of pretending the loader version is a build.
  Lists stable versions by default; `FabricProvider::with_snapshots()` opts in
  to snapshots (a deliberate difference from the TypeScript library).
* [x] Forge, restricted to Minecraft 1.12+ with the range documented in the
  module and README rather than silently constructing URLs.
* [x] Mohist on `api.mohistmc.com`, SHA-256 where published.
* [x] Arclight: per-loader flavor selection (Forge default), codename-tag
  handling, rate limiting is always an error, never partial results.
* [x] Arclight: pure tag/asset parsers (`minecraft_version_from_asset`,
  `minecraft_version_from_tag`, `select_server_asset`), prerelease exclusion,
  pagination and GitHub rate-limit reporting.
* [ ] Magma — intentionally out of 0.1: no stable source or API.

## M5 — Download engine

* [x] Streaming download, never buffering the artifact in memory.
* [x] Atomic `.part` write plus rename; partial files cleaned up on failure.
* [x] SHA-1 / SHA-256 / MD5 verification while streaming.
* [x] Existing-file reuse, `force` overwrite, `verify_file`.
* [x] `Content-Length` **and** provider-advertised size verified
  independently; a disagreement between them fails the download.
* [x] Unique per-call `.part` names, so concurrent downloads to one
  destination cannot truncate each other.
* [x] `verify(false)` has the same meaning for existing and new files
  (size-based reuse, never hashing).
* [x] A failed final rename also removes the temporary file, so "a failed
  download leaves no file behind" holds for publish failures too.
* [x] Progress callback; no printing from library code.

## M6 — Live verification

* [x] Every fixture captured verbatim from the live upstream API.
* [x] `cargo run --example smoke` resolves the newest build of all ten
  providers against real endpoints.
* [x] End-to-end download verified against a real 52 MB Paper artifact
  (digest matched; second run reused the file).
* [x] Scheduled upstream-drift check (`.github/workflows/drift.yml`) running
  `cargo run --example smoke -- --strict` daily. Strict asserts exactly:
  every provider endpoint must work, and at least one of the newest
  `MAX_WALK_BACK` advertised versions must have a build.

## M6b — Parity

* [x] Normalized-output matrix over every provider in
  `tests/fixtures/compatibility.json`, regenerated with
  `cargo test --test compatibility -- --ignored bless_matrix`.

## M7 — Release quality

* [x] README with provider support matrix, examples, crates.io metadata,
  changelog, contribution rules (`AGENTS.md`).
* [x] CI runs on the default branch (`main`).
* [x] `#![deny(missing_docs)]`.
* [x] `cargo package` inspected: `plan.md`, `.github/` and `.gitignore`
  excluded, `LICENSE` added, and the packaged crate builds and passes its
  whole suite standalone (63 KiB compressed).
* [x] Release workflow (`.github/workflows/release.yml`): tag-driven, re-runs
  the suite on all three OSes, checks the tag against the manifest version and
  `cargo publish --dry-run`s before uploading.
* [x] `rust-version` corrected to 1.88 — the floor reqwest's transitive `icu_*`
  crates actually impose. The declared 1.75 never built; CI's MSRV job was red
  and the crate would have failed for anyone honouring the old floor. A second
  job keeps checking the no-default-features core on 1.75.
* [ ] Publish 0.1.0.

## M8 — Next

* [ ] Response caching across client instances.
* [ ] `tracing` instrumentation behind the existing feature flag.
* [ ] Cancellation-safe downloads with resume (`Range` requests).
* [ ] Magma, once an API exists.

## TODOs / known ambiguities

* **Purpur digests.** The list endpoint (`/v2/purpur/{version}`) returns build
  ids only; MD5 lives on `/v2/purpur/{version}/{build}`. To keep listing to a
  single request, only the newest build's digest is hydrated. Fixtures:
  `tests/fixtures/purpur/1.21.8.json`, `1.21.8-2419.json`.
* **Purpur timestamps.** `timestamp` is epoch milliseconds, not RFC 3339, and
  is currently passed through as a decimal string in `published_at`. Decide on
  a typed timestamp before 1.0.
* **Mohist advertises versions with no builds.** `1.21.4` and `1.21.1` are
  listed by `/versions` but `/builds` returns `[]`, which surfaces as
  `UnsupportedVersion`. The strict smoke mode walks back past such versions and
  reports them rather than failing.
* **Mohist API stability.** `api.mohistmc.com` intermittently answers HTTP 500
  and its endpoints are undocumented (they were recovered from the official
  download page's JavaScript). Fields are modelled leniently; the
  `builds-1.20.1.json` fixture includes a build with no digest.
* **Upstream drift is the main risk to this crate.** The Paper v2 sunset broke
  four providers silently as far as the fixture suite was concerned, because
  fixtures cannot detect an endpoint disappearing. The scheduled `smoke` job in
  M6 is the mitigation.
* **Forge digests.** Forge publishes `.sha1` sidecar files rather than digests
  in `promotions_slim.json`, so Forge builds carry no hash. Fetching sidecars
  is a candidate for M8.
* **Fabric digests.** The Fabric meta server generates the launcher on demand
  and advertises no digest, so Fabric downloads are verified by length only.
* **`published_at` typing.** Providers return whatever upstream gives
  (RFC 3339 for Mojang/Paper/GitHub, epoch millis for Purpur/Mohist), and the
  field documents itself as provider-defined rather than RFC 3339. A typed
  timestamp is deliberately deferred to avoid a `chrono`/`time` dependency in
  0.1, and would also give non-numeric build ids a real ordering key instead of
  relying on the `Provider::builds` ordering contract.
