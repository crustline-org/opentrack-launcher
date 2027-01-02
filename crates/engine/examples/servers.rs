//! Prints the servers that a launcher with the brand in `brand` shows.
//!
//! `cargo run -p opentrack-launcher-engine --example servers`

use std::path::Path;

use opentrack_launcher_engine::Engine;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let directory = tempfile::tempdir()?;
    let engine = Engine::open(Path::new("brand"), directory.path(), directory.path())?;
    let list = engine.servers().await?;
    if let Some(problem) = list.problem {
        anyhow::bail!("{problem}");
    }
    println!("{} Hubs have been asked.", list.asked);
    let (mut pictures, mut missing) = (0, 0);
    for server in list.servers {
        let players = server.players.unwrap_or_default();
        let lock = if server.is_locked { ", password" } else { "" };
        println!(
            "{} ({players} players, {} Hubs{lock})",
            server.name, server.hubs
        );
        if let Some(hash) = server.picture {
            pictures += 1;
            missing += usize::from(engine.picture(&hash).await?.is_none());
        }
    }
    println!("{pictures} have a picture, and {missing} of these could not be had.");
    Ok(())
}
