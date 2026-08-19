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
| Paper       | `paper`     | PaperMC downloads API         | SHA-256  | binary    |
| Velocity    | `velocity`  | PaperMC downloads API         | SHA-256  | binary    |
| Folia       | `folia`     | PaperMC downloads API         | SHA-256  | binary    |
| Waterfall   | `waterfall` | PaperMC downloads API         | SHA-256  | binary    |
| Purpur      | `purpur`    | Purpur API                    | MD5 ¹    | binary    |
| Fabric      | `fabric`    | Fabric meta API               | —        | binary    |
| Forge       | `forge`     | Forge promotions + Maven ²    | —        | installer |
| Mohist      | `mohist`    | Mohist API                    | MD5 ³    | binary    |
| Arclight    | `arclight`  | GitHub releases               | —        | binary    |
| Magma       | —           | not implemented (no stable API) |        |           |

1. Purpur only exposes a digest on its per-build detail endpoint, so the MD5 is
   hydrated for the newest build of a version; older builds carry no hash.
2. Forge is supported for Minecraft **1.12+**. Older releases use branch-suffixed
   Maven coordinates and inconsistent artifact names, so they are rejected with
   `Error::UnsupportedVersion` rather than guessing a URL.
3. Mohist advertises `fileMd5` per build when available.

## Design

```text
MinecraftClient
├── ProviderRegistry -> VanillaProvider, PaperProvider, ...
├── HttpClient       -> one shared transport (timeout, user agent, redirects)
└── Downloader       -> streaming, atomic .part writes, checksums
```

Providers implement only `versions()` and `builds()`. Ordering, latest-build
selection and downloading live in the client, so no provider re-implements
them. Provider-specific response types stay private to their module; only the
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
server.jar.part -> stream -> hash while streaming -> verify Content-Length
  -> verify digest -> atomic rename -> server.jar
```

* The artifact is never buffered in memory.
* A failed or mismatched download leaves no file behind — not even a partial one.
* An existing file that matches the advertised digest (or size, when no digest
  is published) is reused unless `.force(true)` is set.
* Progress is reported through a callback; the library never prints.

## Features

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
```

## Development

```sh
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test
cargo doc --no-deps
```

No test performs a network request: every provider test is driven by JSON
fixtures in `tests/fixtures/` through `MockHttpClient`. The normalized output
matrix lives in `tests/fixtures/compatibility.json` and can be regenerated with:

```sh
cargo test --test compatibility -- --ignored bless_matrix
```

MSRV: **1.75**. See [ROADMAP.md](ROADMAP.md) for status and
[AGENTS.md](AGENTS.md) for contribution rules.

## License

MIT
