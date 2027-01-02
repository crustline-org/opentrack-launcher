//! Downloads every layer and module that the brand in `brand` offers, as for a player who
//! has none, and looks whether the launcher would use it.
//!
//! `cargo run -p opentrack-launcher-engine --example downloads`

use std::path::Path;

use anyhow::ensure;
use opentrack_launcher_engine::Engine;
use sha2::{Digest, Sha256};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let directory = tempfile::tempdir()?;
    let engine = Engine::open(Path::new("brand"), directory.path(), directory.path())?;
    let layers = engine.look().layers.iter();
    for layer in layers.filter(|layer| layer.has_download) {
        let offer = engine.layer_offer(&layer.name).await?;
        println!(
            "{} {} from {}, {:?} bytes",
            offer.name, offer.version, offer.site, offer.size
        );
        let program = engine.download_layer(&layer.name, |_| {}).await?;
        let installed = engine.installed(false).await?.layers;
        let found = installed.iter().find(|other| other.program == program);
        ensure!(
            found.is_some_and(|found| found.name == layer.name && found.is_ready),
            "the launcher does not find the layer"
        );
        println!("downloaded and checked: {}", program.display());
    }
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
        // An archive brings its own list, to compare it with a known copy.
        let list = files[0].with_file_name("SHA256SUMS.txt");
        let Ok(list) = std::fs::read_to_string(list) else {
            continue;
        };
        let folder = files[0].parent().unwrap_or(Path::new(""));
        for (hash, file) in list.lines().filter_map(|line| line.split_once("  ")) {
            let found = hex::encode(Sha256::digest(std::fs::read(folder.join(file))?));
            ensure!(found == hash, "{file} is not the one in the list");
        }
        println!("its own list: {}", hex::encode(Sha256::digest(&list)));
    }
    Ok(())
}
