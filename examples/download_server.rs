//! Downloads the newest build of a provider/version to a file.
//!
//! ```sh
//! cargo run --example download_server -- paper 1.21.8 ./server/server.jar
//! ```

use std::sync::Arc;

use minecraft_core::{MinecraftClient, Progress, Result};

#[tokio::main]
async fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let provider = args.next().unwrap_or_else(|| "paper".to_owned());
    let version = args.next().unwrap_or_else(|| "1.21.8".to_owned());
    let path = args
        .next()
        .unwrap_or_else(|| "./server/server.jar".to_owned());

    let client = MinecraftClient::builder()
        .on_progress(Arc::new(|progress: Progress| match progress.total {
            Some(total) => eprint!("\r{} / {total} bytes", progress.downloaded),
            None => eprint!("\r{} bytes", progress.downloaded),
        }))
        .build()?;

    let result = client
        .download_latest(&provider, &version)
        .to(&path)
        .await?;

    eprintln!();
    println!(
        "{} ({} bytes){}",
        result.path.display(),
        result.size,
        if result.reused { " [reused]" } else { "" }
    );
    Ok(())
}
