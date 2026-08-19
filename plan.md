Yes. After inspecting `nglmercer/minecraft-core`, I’d **build a new Rust crate using the TypeScript project as the behavioral specification**, rather than translate it line-for-line.

The existing project is already nicely bounded: a manager, provider strategies, a filesystem adapter, shared build/download types, and tests.  Its public API is basically `MinecraftServerManager`, types, `CoreStrategy`, `PaperStrategy`, and filesystem adapters.

## Recommended target

Something like:

```text
minecraft-core-rs/
├── Cargo.toml
├── README.md
├── ROADMAP.md
├── AGENTS.md
├── src/
│   ├── lib.rs
│   ├── client.rs
│   ├── error.rs
│   ├── model.rs
│   ├── download.rs
│   ├── hash.rs
│   └── providers/
│       ├── mod.rs
│       ├── provider.rs
│       ├── paper.rs
│       ├── purpur.rs
│       ├── vanilla.rs
│       ├── fabric.rs
│       ├── forge.rs
│       ├── mohist.rs
│       ├── arclight.rs
│       └── magma.rs
├── tests/
│   ├── fixtures/
│   ├── providers/
│   ├── download.rs
│   └── compatibility.rs
└── examples/
    ├── list_versions.rs
    └── download_server.rs
```

I would **not port `FileSystemAdapter` directly**. It's useful in TS because the library targets Node/Bun/possibly other JS environments.  In Rust, `Path`/`PathBuf` plus `tokio::fs` gives you a much cleaner base. Introduce a storage abstraction later only if an actual use case requires it.

# LLM roadmap

## Phase 0 — Freeze the existing behavior

**Goal:** make the TS repository the specification before Rust implementation starts.

Tasks:

* [ ] Inventory every currently supported provider.
* [ ] Inventory every public TS type and method.
* [ ] Record behavior of `getVersions`.
* [ ] Record behavior of `getBuilds`.
* [ ] Record behavior of `getLatestBuild`.
* [ ] Record `downloadServer` behavior.
* [ ] Record hash verification behavior.
* [ ] Record existing-file / `forceDownload` behavior.
* [ ] Create representative JSON fixtures for provider APIs.
* [ ] Create compatibility fixtures containing expected normalized `UnifiedBuild` results.
* [ ] Document known questionable behavior rather than blindly preserving it.

Current provider set is Paper, Purpur, Mohist, Arclight, Vanilla, Fabric, Forge, plus Paper-backed Velocity/Folia/Waterfall; Magma exists in the type list but isn't registered.

### Acceptance criteria

```text
- No Rust implementation yet.
- Every TS public operation has a documented expected result.
- Every provider has at least one fixture.
- Weird legacy behavior is marked PRESERVE or FIX.
```

---

# Phase 1 — Rust crate foundation

**Goal:** compile an intentionally boring, high-quality Rust library.

Dependencies I'd expect conceptually:

```text
tokio
reqwest
serde
serde_json
thiserror

sha1
sha2
md-5

tracing           optional
async-trait       if using dyn Provider
```

Tasks:

* [ ] `cargo new --lib`
* [ ] Configure `rustfmt`.
* [ ] Configure strict Clippy.
* [ ] Add CI.
* [ ] Add `cargo test`.
* [ ] Add `cargo clippy --all-targets --all-features`.
* [ ] Add `cargo fmt --check`.
* [ ] Set MSRV policy.
* [ ] Add crate docs.
* [ ] Establish error conventions.
* [ ] Establish module naming conventions.

### LLM rule

Do not implement providers during this phase.

### Acceptance criteria

```bash
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test
cargo doc --no-deps
```

All pass.

---

# Phase 2 — Domain model

Replace TS's fairly loose string model with proper Rust types.

The TS currently represents core names as a string union and build IDs/versions as strings.

I would design roughly:

```rust
pub struct MinecraftVersion(String);

pub struct BuildId(String);

pub enum HashAlgorithm {
    Sha1,
    Sha256,
    Md5,
}

pub enum ArtifactKind {
    Binary,
    Installer,
    Path,
}

pub struct Artifact {
    pub name: String,
    pub url: Url,
    pub hash: Option<ArtifactHash>,
    pub size: Option<u64>,
    pub kind: ArtifactKind,
}

pub struct Build {
    pub provider: ProviderId,
    pub version: MinecraftVersion,
    pub build_id: BuildId,
    pub artifact: Artifact,
    pub published_at: Option<DateTime<Utc>>,
}
```

### Important design decision

Don't make:

```rust
enum ProviderId {
    Paper,
    Purpur,
    ...
}
```

the *only* possible provider identity if you want third-party provider plugins eventually.

Consider:

```rust
pub struct ProviderId(Cow<'static, str>);
```

with constants:

```rust
ProviderId::PAPER
ProviderId::PURPUR
ProviderId::VANILLA
```

That gives you built-ins without preventing future custom providers.

### Tasks

* [ ] Provider ID type.
* [ ] Minecraft version type.
* [ ] Build ID type.
* [ ] Artifact.
* [ ] Artifact hash.
* [ ] Artifact kind.
* [ ] Build.
* [ ] Download options.
* [ ] Download result.
* [ ] Validation constructors.
* [ ] Serde support where useful.
* [ ] Unit tests.

---

# Phase 3 — Provider architecture

The TS interface currently requires:

```text
getVersions
getBuilds
getLatestBuild
getDownloadUrl
```

I'd simplify that.

```rust
#[async_trait]
pub trait Provider: Send + Sync {
    fn id(&self) -> ProviderId;

    async fn versions(
        &self,
        ctx: &ProviderContext,
    ) -> Result<Vec<MinecraftVersion>>;

    async fn builds(
        &self,
        ctx: &ProviderContext,
        version: &MinecraftVersion,
    ) -> Result<Vec<Build>>;
}
```

Then **the library**, not individual providers, implements:

```rust
latest_build()
download()
find_build()
```

That eliminates duplicated provider logic.

### Why

Today almost every TS strategy implements `getLatestBuild` by calling `getBuilds` and picking something. Paper even assumes the last API item is newest.

Rust should define one deterministic rule.

### Tasks

* [ ] `Provider` trait.
* [ ] `ProviderContext`.
* [ ] provider registry.
* [ ] `MinecraftClient`.
* [ ] `versions(provider)`.
* [ ] `builds(provider, version)`.
* [ ] `build(provider, version, id)`.
* [ ] `latest_build(provider, version)`.
* [ ] custom provider registration.
* [ ] mock provider tests.

---

# Phase 4 — HTTP and error layer

Don't let every provider create ad-hoc network behavior.

Create one shared HTTP client.

```rust
pub struct MinecraftClientBuilder {
    timeout: Duration,
    user_agent: String,
    retries: RetryPolicy,
    ...
}
```

Errors should be structured:

```rust
pub enum Error {
    UnknownProvider { provider: String },
    UnsupportedVersion { provider: String, version: String },
    BuildNotFound { ... },
    Http { ... },
    Api { ... },
    InvalidResponse { ... },
    Io { ... },
    HashMismatch { expected: String, actual: String },
}
```

### Tasks

* [ ] HTTP abstraction.
* [ ] timeouts.
* [ ] redirect handling.
* [ ] user agent.
* [ ] response status validation.
* [ ] JSON decoding helpers.
* [ ] typed errors.
* [ ] fixture-backed HTTP tests.
* [ ] optionally retry transient 429/5xx.
* [ ] never silently swallow malformed responses.

---

# Phase 5 — Providers, easiest first

Don't tell an LLM "implement every provider."

Give it one provider per task/PR.

### 5A — Vanilla

Do this first.

The existing implementation already follows Mojang's version manifest → version metadata → server artifact flow and caches the manifest.

Tasks:

* [ ] manifest models.
* [ ] list versions.
* [ ] resolve server artifact.
* [ ] SHA-1 metadata.
* [ ] size.
* [ ] caching.
* [ ] fixture tests.

**Exit gate:** complete provider without live internet in normal tests.

---

## 5B — Paper family

Implement one generic PaperMC provider supporting project IDs:

```text
paper
velocity
folia
waterfall
```

The TS manager already reuses one `PaperStrategy` instance type for those four projects.

Tasks:

* [ ] Paper project metadata.
* [ ] builds.
* [ ] SHA-256.
* [ ] project parameter.
* [ ] explicit sorting.
* [ ] Paper.
* [ ] Velocity.
* [ ] Folia.
* [ ] Waterfall.
* [ ] fixtures for all four.

---

## 5C — Purpur

* [ ] versions.
* [ ] builds.
* [ ] latest build.
* [ ] checksum support.
* [ ] fixtures.
* [ ] error fixtures.

---

## 5D — Fabric

This needs a rethink instead of a literal port.

The TS code currently combines:

```text
Minecraft version
+ latest stable loader
+ latest stable installer
```

and calls the loader version the build ID.

In Rust, model that explicitly:

```rust
pub struct FabricBuildId {
    loader: String,
    installer: String,
}
```

or encode both into the normalized build ID.

Tasks:

* [ ] game versions.
* [ ] loader versions.
* [ ] installers.
* [ ] stable selection rule.
* [ ] server launcher URL.
* [ ] compatibility checking.
* [ ] fixtures.

---

# Phase 6 — Difficult providers

## 6A — Forge

The existing implementation only reads `latest`/`recommended` promotions and assumes modern installer naming. It explicitly notes older Forge may differ.

So don't claim Forge is complete until this is resolved.

Tasks:

* [ ] determine supported Forge version range.
* [ ] promotions parsing.
* [ ] latest/recommended semantics.
* [ ] Maven coordinates.
* [ ] installer artifacts.
* [ ] legacy artifact behavior.
* [ ] verify artifact existence.
* [ ] fixture tests across old + modern MC versions.

### Gate

Have explicit:

```text
Supported Forge:
1.x.y → ...
```

rather than silently constructing URLs.

---

## 6B — Mohist

* [ ] native Mohist API.
* [ ] versions.
* [ ] builds.
* [ ] artifact normalization.
* [ ] hashes if exposed.
* [ ] fixtures.
* [ ] API failure cases.

---

## 6C — Arclight

Treat this as its own mini-project.

The current TS implementation has considerable logic for extracting Minecraft versions from release tags and JAR names, including special `Trials/...` tags.

Move parsing into **pure functions**:

```rust
fn minecraft_version_from_asset(name: &str) -> Option<MinecraftVersion>;

fn minecraft_version_from_tag(tag: &str) -> Option<MinecraftVersion>;

fn select_server_asset(release: &Release) -> Option<&Asset>;
```

Then hammer those with fixtures.

Tasks:

* [ ] GitHub release model.
* [ ] tag parser.
* [ ] filename parser.
* [ ] source-JAR exclusion.
* [ ] release selection.
* [ ] build ordering.
* [ ] pagination.
* [ ] GitHub API rate-limit handling.
* [ ] ugly historical fixtures.

---

## 6D — Magma

Keep this **out of v0.1** unless there's a stable source/API.

The TS project itself labels Magma as planned.

---

# Phase 7 — Download engine

This is where Rust can be substantially better than the TS library.

Today the manager:

1. checks whether the file exists,
2. verifies an existing hash when possible,
3. streams the download,
4. calculates the resulting file hash,
5. deletes the file on a checksum mismatch.

Keep those semantics but improve safety.

### Required implementation

```text
server.jar.part
      ↓
stream response
      ↓
hash while streaming
      ↓
verify content-length if known
      ↓
verify expected digest
      ↓
atomic rename
      ↓
server.jar
```

### Tasks

* [ ] streaming download.
* [ ] don't load JAR into RAM.
* [ ] atomic `.part` writes.
* [ ] SHA-1.
* [ ] SHA-256.
* [ ] MD5 for providers that require it.
* [ ] existing-file verification.
* [ ] force overwrite.
* [ ] cleanup failed partial files.
* [ ] content-length verification.
* [ ] filesystem error handling.
* [ ] cancellation safety.
* [ ] progress callback/events.
* [ ] no `println!` inside library code.
* [ ] optional `tracing`.

The existing tests already establish useful semantics around existing files, forced downloads, hash mismatches, `verifyFile`, and file information.

Port those behaviors as compatibility tests.

---

# Phase 8 — Compatibility milestone

At this point create the important milestone:

## `v0.1: TypeScript parity`

For every supported TS provider:

```text
input:
provider + version

TS output:
NormalizedBuild

Rust output:
NormalizedBuild
```

Compare:

* [ ] provider.
* [ ] Minecraft version.
* [ ] build ID.
* [ ] artifact filename.
* [ ] download URL.
* [ ] checksum.
* [ ] checksum algorithm.
* [ ] artifact type.
* [ ] size when available.

It's okay for timestamps or ordering to intentionally differ if the Rust behavior is documented as more correct.

---

# Phase 9 — Rust-native API

Once parity works, stop thinking like TypeScript.

The API I'd target is approximately:

```rust
let client = MinecraftClient::builder()
    .build()?;

let versions = client
    .versions("paper")
    .await?;

let build = client
    .latest_build("paper", "1.21.8")
    .await?;

let result = client
    .download(&build)
    .to("./server/server.jar")
    .await?;
```

And:

```rust
let result = client
    .download_latest("paper", "1.21.8")
    .to("./server/server.jar")
    .verify(true)
    .await?;
```

---

# Phase 10 — Public release quality

Tasks:

* [ ] README.
* [ ] examples.
* [ ] docs.rs documentation.
* [ ] `#![deny(missing_docs)]` eventually.
* [ ] changelog.
* [ ] SemVer policy.
* [ ] contribution guide.
* [ ] provider support matrix.
* [ ] supported Rust version.
* [ ] Linux CI.
* [ ] Windows CI.
* [ ] macOS CI.
* [ ] cargo fmt.
* [ ] Clippy.
* [ ] tests.
* [ ] doc tests.
* [ ] crates.io metadata.
* [ ] release workflow.

---

# LLM task protocol

This part matters a lot if Codex/Claude/etc. will actually implement it.

Put this in `AGENTS.md` conceptually:

```text
# Implementation rules

1. Work on exactly one roadmap task at a time.

2. Before coding:
   - read ROADMAP.md
   - read relevant TypeScript source
   - read existing Rust module
   - read relevant fixtures/tests

3. Do not change unrelated modules.

4. Never make a provider depend on a live network call in unit tests.

5. Provider API payloads must be represented by fixture JSON.

6. Never use unwrap()/expect() in library paths unless an invariant has
   been proven and documented.

7. Do not use String for a concept if an existing domain type represents it.

8. Provider-specific response structures remain private to that provider.

9. Only normalized types may escape provider modules.

10. All new functionality requires tests.

11. Before finishing run:
    cargo fmt --check
    cargo clippy --all-targets --all-features -- -D warnings
    cargo test

12. Do not mark a roadmap checkbox complete unless its acceptance criteria pass.

13. If an upstream API behavior is unclear:
    - add a TODO to ROADMAP.md
    - add a fixture demonstrating the ambiguity
    - do not guess silently.

14. No drive-by refactors.

15. One provider or subsystem per PR.
```

# Issue template for the LLM

For each task, give the model this structure:

```text
TASK: Implement Vanilla provider

OBJECTIVE
Implement the Vanilla Minecraft server provider.

SOURCE OF TRUTH
- legacy/src/strategies/VanillaStrategy.ts
- tests/fixtures/vanilla/*.json
- ROADMAP.md Phase 5A

IN SCOPE
- deserialize Mojang manifest
- return versions
- resolve version metadata
- construct normalized Build
- expose SHA-1 and artifact size

OUT OF SCOPE
- download implementation
- Paper provider
- caching framework refactors
- CLI

REQUIREMENTS
- no live HTTP in unit tests
- no unwrap in public/library paths
- use shared domain models
- typed errors
- provider internals stay private

TESTS
- stable release
- snapshot
- unknown version
- malformed manifest
- missing server artifact

DONE WHEN
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test
```

This is much more reliable than giving an LLM a giant "migrate this project to Rust" prompt.

# Suggested milestones

I would organize GitHub like this:

| Milestone               | Result                            |
| ----------------------- | --------------------------------- |
| **M0 Spec**             | TS behavior + fixtures frozen     |
| **M1 Foundation**       | crate/types/errors/client         |
| **M2 Core providers**   | Vanilla + Paper family + Purpur   |
| **M3 Modded providers** | Fabric + Forge                    |
| **M4 Hybrid providers** | Mohist + Arclight                 |
| **M5 Downloads**        | safe streaming + hashes           |
| **M6 Parity**           | TS compatibility matrix passes    |
| **M7 v0.1**             | docs + CI + crates.io-ready       |
| **M8 Next-gen**         | caching, plugins, progress, Magma |

## Recommended PR size

```text
PR 001 crate bootstrap
PR 002 domain models
PR 003 errors + HTTP abstraction
PR 004 provider framework
PR 005 fixture infrastructure
PR 006 vanilla
PR 007 paper
PR 008 velocity/folia/waterfall
PR 009 purpur
PR 010 download engine
PR 011 hashing / verification
PR 012 fabric
PR 013 forge
PR 014 mohist
PR 015 arclight parsing
PR 016 arclight provider
PR 017 compatibility suite
PR 018 public API polish
PR 019 documentation/examples
PR 020 CI/release
```

## One architectural change I'd strongly recommend

Don't reproduce:

```text
MinecraftServerManager
    ├── provider lookup
    ├── HTTP
    ├── downloads
    ├── filesystem
    ├── verification
    └── file metadata
```

The TS class currently owns a lot of those responsibilities.

Use:

```text
MinecraftClient
│
├── ProviderRegistry
│   ├── VanillaProvider
│   ├── PaperProvider
│   └── ...
│
├── HttpClient
│
└── Downloader
    ├── streaming
    ├── atomic file
    └── checksum
```

That will make both the Rust library **and LLM-generated PRs dramatically easier to reason about**.

### My recommended direction

**New Rust repository, clean implementation, TS-compatible behavior, fixture-driven migration.** Don't mechanically port the TypeScript architecture.

The current project is small enough that this can become a genuinely solid Rust crate rather than a translation of a JS library.

If you want, the next useful step is for me to turn this into actual **`ROADMAP.md` + `AGENTS.md` + 20 copy-paste LLM task prompts**, or we can create the Rust repository structure and start Phase 0/1.
