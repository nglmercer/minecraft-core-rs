//! Live smoke test: resolves the newest build of every provider against the
//! real upstream APIs and prints what it found. Requires network access.
//!
//! ```sh
//! cargo run --example smoke
//! cargo run --example smoke -- paper 1.21.8
//! ```

use minecraft_core::{MinecraftClient, Result};

#[tokio::main]
async fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let client = MinecraftClient::builder().build()?;

    let cases: Vec<(String, Option<String>)> = match args.next() {
        Some(provider) => vec![(provider, args.next())],
        None => client
            .providers()
            .iter()
            .map(|id| (id.to_string(), None))
            .collect(),
    };

    let mut failures = 0;
    for (provider, requested) in cases {
        match probe(&client, &provider, requested.as_deref()).await {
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

    let build = match client.latest_build(provider, &version).await {
        Ok(build) => build,
        Err(_) if requested.is_none() => {
            // Fall back to a widely supported version for providers whose
            // newest listed version has no build yet.
            client.latest_build(provider, "1.20.1").await?
        }
        Err(error) => return Err(error),
    };

    let hash = build
        .artifact
        .hash
        .as_ref()
        .map(|h| h.algorithm.to_string())
        .unwrap_or_else(|| "-".to_owned());
    Ok(format!(
        "{provider:10} ok    {:>4} versions  {} build {}  [{hash}]  {}",
        versions.len(),
        build.version,
        build.build_id,
        build.artifact.url
    ))
}
