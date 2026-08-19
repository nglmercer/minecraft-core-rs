//! Lists the versions and the newest build of a provider.
//!
//! ```sh
//! cargo run --example list_versions -- paper
//! ```

use minecraft_core::{MinecraftClient, Result};

#[tokio::main]
async fn main() -> Result<()> {
    let provider = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "paper".to_owned());
    let client = MinecraftClient::builder().build()?;

    // `versions()` is oldest first, so the newest entries are at the end.
    let versions = client.versions(&provider).await?;
    println!("{provider}: {} versions", versions.len());
    for version in versions.iter().rev().take(10) {
        println!("  {version}");
    }

    if let Some(newest) = versions.last() {
        let build = client.latest_build(&provider, newest.as_str()).await?;
        println!(
            "latest build for {newest}: {} -> {}",
            build.build_id, build.artifact.url
        );
    }
    Ok(())
}
