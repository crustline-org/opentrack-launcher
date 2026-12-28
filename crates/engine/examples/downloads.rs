//! Downloads every module that the brand in `brand` offers, as for a player who
//! has none, and looks whether the launcher would use it.
//!
//! `cargo run -p opentrack-launcher-engine --example downloads`

use std::path::Path;

use anyhow::ensure;
use opentrack_launcher_engine::Engine;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let directory = tempfile::tempdir()?;
    let engine = Engine::open(Path::new("brand"), directory.path(), directory.path())?;
    let clients = engine.look().clients.iter();
    for client in clients.filter(|client| client.has_download) {
        let name = Some(client.name.as_str());
        let offer = engine.offer(None, name).await?;
        println!(
            "{} {} from {}, {:?} bytes",
            offer.name, offer.version, offer.site, offer.size
        );
        engine.download(None, name, |_| {}).await?;
        ensure!(
            engine.update(None, name).await.is_none(),
            "this is not the newest one"
        );
        let installed = engine.installed(false).await?.clients;
        let mut files = installed
            .into_iter()
            .filter(|other| other.name == client.name);
        let files = files.next().map(|client| client.files).unwrap_or_default();
        ensure!(files.len() == 1, "the launcher does not find the download");
        println!("downloaded and checked: {}", files[0].display());
    }
    Ok(())
}
