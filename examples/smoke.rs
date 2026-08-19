//! Live smoke test: resolves the newest build of every provider against the
//! real upstream APIs and prints what it found. Requires network access.
//!
//! ```sh
//! cargo run --example smoke                    # newest version, with fallback
//! cargo run --example smoke -- --strict        # no fallback (used by CI)
//! cargo run --example smoke -- paper 1.21.8
//! ```
//!
//! What `--strict` actually asserts:
//!
//! > Every provider endpoint must work, and at least one of the newest
//! > [`MAX_WALK_BACK`] advertised versions must have a build.
//!
//! It distinguishes two things the loose mode conflates:
//!
//! * **A broken endpoint** — any transport, API or decoding error — fails
//!   immediately. This is the drift a scheduled check exists to catch.
//! * **A version upstream advertises but has no builds for** — Mohist lists
//!   `1.21.4` and returns `[]` — is reported, and the probe walks back to the
//!   next-newest version. Only exhausting [`MAX_WALK_BACK`] versions fails.
//!
//! Without `--strict`, a failure at the newest version silently falls back to
//! `1.20.1`, which is friendlier for humans but hides drift.

use minecraft_core::{Error, MinecraftClient, Result};

/// How many of the newest advertised versions a strict probe will try before
/// giving up. Counts the newest version itself, not just the fallbacks.
const MAX_WALK_BACK: usize = 5;

#[tokio::main]
async fn main() -> Result<()> {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let strict = args.iter().any(|arg| arg == "--strict");
    args.retain(|arg| arg != "--strict");
    let mut args = args.into_iter();

    let client = MinecraftClient::builder().build()?;

    let cases: Vec<(String, Option<String>)> = match args.next() {
        Some(provider) => vec![(provider, args.next())],
        None => client
            .providers()
            .iter()
            .map(|id| (id.to_string(), None))
            .collect(),
    };

    if strict {
        println!(
            "strict mode: every endpoint must work, and at least one of the \
             newest {MAX_WALK_BACK} versions must have a build\n"
        );
    }

    let mut failures = 0;
    for (provider, requested) in cases {
        match probe(&client, &provider, requested.as_deref(), strict).await {
            Ok(line) => println!("{line}"),
            Err(error) => {
                failures += 1;
                println!("{provider:10} FAIL  {error}");
            }
        }
    }

    if failures > 0 {
        eprintln!("\n{failures} provider(s) failed");
        std::process::exit(1);
    }
    Ok(())
}

async fn probe(
    client: &MinecraftClient,
    provider: &str,
    requested: Option<&str>,
    strict: bool,
) -> Result<String> {
    let versions = client.versions(provider).await?;
    let version = match requested {
        Some(version) => version.to_owned(),
        // `Provider::versions` is contractually oldest-first, so the newest
        // version is the last entry.
        None => versions
            .last()
            .map(|v| v.to_string())
            .unwrap_or_else(|| "1.20.1".to_owned()),
    };

    let mut skipped = Vec::new();
    let build = match client.latest_build(provider, &version).await {
        Ok(build) => build,
        Err(error) if requested.is_some() => return Err(error),
        // Loose mode: fall back to a widely supported version.
        Err(_) if !strict => client.latest_build(provider, "1.20.1").await?,
        // Strict mode: a version upstream advertises but has no builds for is
        // an upstream quirk; anything else is drift.
        Err(Error::UnsupportedVersion { .. }) => {
            skipped.push(version.clone());
            walk_back(client, provider, &versions, &mut skipped).await?
        }
        Err(error) => return Err(error),
    };

    let hash = build
        .artifact
        .hash
        .as_ref()
        .map(|h| h.algorithm().to_string())
        .unwrap_or_else(|| "-".to_owned());
    let note = if skipped.is_empty() {
        String::new()
    } else {
        format!("  (no builds for {})", skipped.join(", "))
    };
    Ok(format!(
        "{provider:10} ok    {:>4} versions  {} build {}  [{hash}]  {}{note}",
        versions.len(),
        build.version,
        build.build_id,
        build.artifact.url
    ))
}

/// Walks back past versions upstream advertises but has no builds for,
/// recording them in `skipped`.
///
/// The newest version has already been tried by the caller — that is what put
/// the first entry in `skipped` — so the walk starts at the one below it and
/// tries `MAX_WALK_BACK - 1` more, keeping the total number of versions probed
/// equal to [`MAX_WALK_BACK`].
async fn walk_back(
    client: &MinecraftClient,
    provider: &str,
    versions: &[minecraft_core::MinecraftVersion],
    skipped: &mut Vec<String>,
) -> Result<minecraft_core::Build> {
    let mut last_error = None;
    for version in versions.iter().rev().skip(1).take(MAX_WALK_BACK - 1) {
        match client.latest_build(provider, version.as_str()).await {
            Ok(build) => return Ok(build),
            Err(error @ Error::UnsupportedVersion { .. }) => {
                skipped.push(version.to_string());
                last_error = Some(error);
            }
            // Not an empty version: a real failure.
            Err(error) => return Err(error),
        }
    }
    Err(last_error.unwrap_or(Error::UnknownProvider {
        provider: provider.to_owned(),
    }))
}
