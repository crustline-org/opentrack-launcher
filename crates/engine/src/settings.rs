//! What the player has chosen. Contains no secret.

use std::collections::BTreeMap;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use crustline_net::private_file;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub nickname: String,
    /// Such as `en`. Without it, the interface follows the system.
    pub language: Option<String>,
    /// Where the game is, if the launcher does not come with it.
    pub game_directory: Option<PathBuf>,
    /// Program of the compatibility layer that the player has chosen. Without
    /// it, the first one that is found is used.
    pub layer: Option<PathBuf>,
    /// Programs of layers that the player has added.
    pub added_layers: Vec<PathBuf>,
    /// Files of the multiplayer modules that the player has chosen, by the names
    /// of the modules. Without a choice, the newest one is used.
    pub clients: BTreeMap<String, PathBuf>,
    /// Names of the modules that the launcher has offered to download, so that it
    /// asks only once.
    pub offered: Vec<String>,
    /// The player says that the recovery phrase is written down.
    pub phrase_saved: bool,
}

impl Settings {
    /// Without a file, or with one that makes no sense, the player simply
    /// chooses again.
    pub fn read(path: &Path) -> Result<Self> {
        match fs::read(path) {
            Ok(bytes) => Ok(serde_json::from_slice(&bytes).unwrap_or_default()),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(error).with_context(|| format!("cannot read {}", path.display())),
        }
    }

    pub fn write(&self, path: &Path) -> Result<()> {
        private_file::write(path, &serde_json::to_vec_pretty(self)?)
    }
}
