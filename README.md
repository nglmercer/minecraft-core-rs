# minecraft-core

[![CI](https://github.com/nglmercer/minecraft-core-rs/actions/workflows/ci.yml/badge.svg)](https://github.com/nglmercer/minecraft-core-rs/actions/workflows/ci.yml)

Fetch and download Minecraft server artifacts from the major distributions,
with one normalized model and a safe streaming downloader.

```rust,no_run
use minecraft_core::MinecraftClient;

# async fn run() -> minecraft_core::Result<()> {
let client = MinecraftClient::builder().build()?;

let versions = client.versions("paper").await?;
let build = client.latest_build("paper", "1.21.8").await?;

client.download(&build).to("./server/server.jar").await?;

// Or resolve and download in one step:
client
    .download_latest("paper", "1.21.8")
    .to("./server/server.jar")
    .verify(true)
    .await?;
# Ok(()) }
```

## Provider support matrix

| Provider    | Id          | Source                        | Checksum | Artifact  |
| ----------- | ----------- | ----------------------------- | -------- | --------- |
| Vanilla     | `vanilla`   | Mojang version manifest       | SHA-1    | binary    |
| Paper       | `paper`     | PaperMC Fill v3 API           | SHA-256  | binary    |
| Velocity    | `velocity`  | PaperMC Fill v3 API           | SHA-256  | binary    |
| Folia       | `folia`     | PaperMC Fill v3 API           | SHA-256  | binary    |
| Waterfall   | `waterfall` | PaperMC Fill v3 API           | SHA-256  | binary    |
| Purpur      | `purpur`    | Purpur API                    | MD5 ¹    | binary    |
| Fabric      | `fabric`    | Fabric meta API               | —        | binary ⁴  |
| Forge       | `forge`     | Forge promotions + Maven ²    | —        | installer |
| Mohist      | `mohist`    | `api.mohistmc.com`            | SHA-256 ³ | binary   |
| Arclight    | `arclight`  | GitHub releases               | —        | binary ⁵  |
| Magma       | —           | not implemented (no stable API) |        |           |

1. Purpur only exposes a digest on its per-build detail endpoint, so the MD5 is
   hydrated for the newest build of a version; older builds carry no hash.
2. Forge is supported for Minecraft **1.12+**. Older releases use branch-suffixed
   Maven coordinates and inconsistent artifact names, so they are rejected with
   `Error::UnsupportedVersion` rather than guessing a URL.
3. Mohist advertises `file_sha256` per build when available; older builds have
   none. Its API is occasionally unavailable (HTTP 500), which surfaces as
   `Error::Api`.
4. `FabricProvider` lists stable versions only; use
   `FabricProvider::with_snapshots()` to include snapshots. The TypeScript
   library listed every game version — this is an intentional difference.
5. Arclight ships one JAR per mod loader. The provider defaults to Forge; use
   `ArclightProvider::with_flavor(ArclightFlavor::NeoForge | Fabric)` for the
   others.

## Design

```text
MinecraftClient
├── ProviderRegistry -> VanillaProvider, PaperProvider, ...
├── HttpClient       -> one shared transport (timeouts, user agent, redirects)
└── Downloader       -> streaming, atomic .part writes, checksums
```

Both `versions()` and `builds()` are contractually **oldest first**, so
`versions().last()` and `builds().last()` are always the newest — upstream
APIs disagree on ordering, and each provider normalizes.

Providers implement only `versions()` and `builds()`. Ordering, latest-build
selection and downloading live in the client, so no provider re-implements
them. `builds()` carries an explicit ordering contract: numeric build ids are
sorted by the client, and non-numeric ids **must** be returned oldest first,
because the client treats the last element as the newest. Provider-specific response types stay private to their module; only the
normalized `Build`/`Artifact` types escape.

`ProviderId` is a newtype over `Cow<'static, str>`, not a closed enum, so
third-party providers can be registered:

```rust,no_run
# use std::sync::Arc;
# fn run(my_provider: Arc<dyn minecraft_core::Provider>) -> minecraft_core::Result<()> {
let client = minecraft_core::MinecraftClient::builder()
    .provider(my_provider)
    .build()?;
# Ok(()) }
```

## Downloads

Every download follows the same path:

```text
.server.jar.<unique>.part -> stream -> hash while streaming
  -> verify Content-Length and provider size -> verify digest
  -> atomic rename -> server.jar
```

* The artifact is never buffered in memory.
* A failed or mismatched download leaves no file behind — not even a partial
  one, and not even when the final rename itself fails.
* Temporary names are unique per call, so concurrent downloads to the same
  destination cannot truncate each other; each rename is atomic.
* `Content-Length` and the provider-advertised size are checked independently
  when both exist — a disagreement between them is an integrity signal.
* Reuse of an existing file:

  | `verify` | existing file | new file |
  | -------- | ------------- | -------- |
  | `true` (default) | reused when its digest matches | digest verified |
  | `false` | reused when the advertised size matches | digest not verified |

* `.force(true)` skips reuse entirely.
* Progress is reported through a callback; the library never prints.

## Features

### Timeouts

API calls and artifact downloads are budgeted separately, because one number
cannot serve both: a total request deadline is right for a JSON endpoint and
wrong for a 200 MB jar, which would fail simply for taking longer than the
budget.

| `Timeouts` field | Applies to      | Default                       |
| ---------------- | --------------- | ----------------------------- |
| `connect`        | both            | 10s                           |
| `read`           | both            | 30s, reset by every read      |
| `api_total`      | API calls       | 30s                           |
| `download_total` | artifact bodies | none                          |

`read` is a stall detector, not a transfer limit: a slow-but-progressing
download runs as long as it needs, while a dead connection still fails fast.
`MinecraftClientBuilder::timeout` sets the API budget; `::timeouts` sets all
four.

### Retries

Transient failures (HTTP 429, 5xx and transport errors) are retried with
bounded exponential backoff; 4xx never is. Configure with
`MinecraftClientBuilder::retry`, or pass `RetryPolicy::NONE` to disable.

The retried unit is the whole operation. An API call retries the send *and*
the body read, so a reset partway through a JSON payload is covered. A
download that fails mid-stream is restarted from byte zero into a fresh
temporary file — resuming with range requests is future work. A digest
mismatch is never retried: repeating the transfer cannot change what the
server is serving.

| Feature          | Default | Effect                                        |
| ---------------- | ------- | --------------------------------------------- |
| `reqwest-client` | yes     | Built-in `reqwest`-backed transport            |
| `tracing`        | no      | Enables the optional `tracing` dependency      |

With `reqwest-client` disabled, supply your own transport via
`MinecraftClientBuilder::http_client`.

## Examples

```sh
cargo run --example list_versions -- paper
cargo run --example download_server -- paper 1.21.8 ./server/server.jar

# Live check: resolve the newest build of every provider against real APIs
cargo run --example smoke
cargo run --example smoke -- --strict   # what the scheduled CI job runs
```

## Development

```sh
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test
cargo doc --no-deps
```

No test performs a network request: every provider test is driven by JSON
fixtures in `tests/fixtures/` through `MockHttpClient`. **Those fixtures are
captured verbatim from the live APIs**, trimmed only in the number of entries,
so they reflect real payload shapes rather than idealized ones. `cargo run
--example smoke` is the counterpart that exercises the real endpoints. The normalized output
matrix lives in `tests/fixtures/compatibility.json` and can be regenerated with:

```sh
cargo test --test compatibility -- --ignored bless_matrix
```

MSRV: **1.75**. See [ROADMAP.md](ROADMAP.md) for status and
[AGENTS.md](AGENTS.md) for contribution rules.

## License

MIT
