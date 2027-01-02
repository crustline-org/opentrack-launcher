//! What a server owner changes: the folder `brand` beside the launcher.
//!
//! It is read at every start, so an owner needs no compiler. Mistakes are
//! reported with the name of the field.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Component, Path, PathBuf};

use anyhow::{Context, Result, bail, ensure};
use base64::Engine as _;
use base64::prelude::BASE64_STANDARD;
use crustline_client::helper::VARIABLE;
use crustline_core::record::{Network, SubjectId};
use crustline_net::hub::HubAddress;
use crustline_net::outgoing::AddressRange;
use opentrack_approved::Key;
use serde::{Deserialize, Deserializer, Serialize, de};
use url::Url;

use crate::downloads::Source;
use crate::game::{Wanted, file_in, join};
use crate::layers::{Environment, Preset};

pub const FILE: &str = "brand.json";
const MAX_PICTURE: u64 = 8 * 1024 * 1024;

/// The contents of `brand.json`.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Brand {
    /// Lets editors check the file. Not used here.
    #[serde(rename = "$schema", default)]
    _schema: Option<String>,
    pub name: String,
    /// Names the folder with the player and the settings, so it must not
    /// change after the first release.
    pub id: String,
    /// Of the links with which a site opens the launcher, such as `example` for
    /// `example://server/<ServerID>`. The installer tells it to the system.
    #[serde(default)]
    pub scheme: Option<String>,
    /// By language, such as `en`.
    #[serde(default)]
    pub tagline: BTreeMap<String, String>,
    #[serde(default)]
    pub logo: Option<PathBuf>,
    #[serde(default)]
    pub background: Option<PathBuf>,
    #[serde(default)]
    pub theme: Theme,
    /// Replaces the colours of the interface by their names.
    #[serde(default)]
    pub colors: BTreeMap<String, String>,
    #[serde(default)]
    pub links: Vec<Link>,
    /// `null` until the owner has chosen one.
    #[serde(default, deserialize_with = "network")]
    pub network: Option<Network>,
    #[serde(default, deserialize_with = "parsed")]
    pub hubs: Vec<HubAddress>,
    /// Shows only these servers, in this order. Empty shows all.
    #[serde(default, deserialize_with = "server_ids")]
    pub servers: Vec<SubjectId>,
    /// The same, but the owner can change the list after the release.
    #[serde(default)]
    pub approved: Option<Approved>,
    /// Shows servers that run no node, apart from the others.
    #[serde(default)]
    pub outside: Option<Outside>,
    pub game: Game,
    /// Where a collector publishes how many players there were, such as
    /// `https://example.org/data`. Hubs keep no history.
    #[serde(default)]
    pub history: Option<Url>,
    /// Where newer versions of this launcher are. Without it, the player
    /// installs them.
    #[serde(default)]
    pub updates: Option<Updates>,
    /// Only for tests in a local network.
    #[serde(default, deserialize_with = "parsed")]
    pub allow_networks: Vec<AddressRange>,
}

/// The Hubs take these servers from the official lists of their multiplayers, see
/// `opentrack_approved::outside`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Outside {
    /// Where the owner of such a server reads how to connect it.
    pub owners: Url,
}

/// A list of servers that the owner has signed, see `opentrack_approved`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Approved {
    /// Where the newest one is. Each of these is enough.
    pub from: Vec<Url>,
    /// Of those who may sign it. One signature is enough.
    pub keys: Vec<Key>,
    /// In the folder of the brand, for players who cannot reach `from`.
    #[serde(default)]
    pub file: Option<PathBuf>,
}

/// The colours to start from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    #[default]
    Dark,
    Blue,
    Light,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Link {
    pub label: String,
    pub url: Url,
    /// With it, the link is also at the top of the window.
    #[serde(default)]
    pub icon: Option<PathBuf>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Updates {
    /// The file `latest.json` of the updater of Tauri.
    pub from: Url,
    /// As `tauri signer generate` prints it. Nothing else is installed than what
    /// its other half has signed.
    pub key: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Game {
    /// As the servers announce it, for example `mp.open`.
    pub id: String,
    pub start: Start,
}

/// How the game is started.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
pub enum Start {
    /// With the open.mp launcher or SA-MP, whichever is installed.
    SanAndreas,
    /// A game that contains the Crustline library.
    Program {
        /// In the folder of the game.
        program: PathBuf,
        #[serde(default)]
        arguments: Vec<String>,
        /// Folder of the game, beside the launcher. Without it, the player
        /// chooses where the game is.
        #[serde(default)]
        directory: Option<PathBuf>,
        /// File in the folder of the brand that says which servers fit.
        #[serde(default)]
        setup: Option<PathBuf>,
    },
    /// A game for another system, in a compatibility layer. The player brings
    /// both.
    Layer {
        /// Name of the game's file in the folder that the player chooses.
        /// Without it, any game for a console fits that says what it is.
        #[serde(default)]
        program: Option<PathBuf>,
        /// Library beside the launcher that brings Crustline into the game.
        #[serde(default)]
        module: Option<PathBuf>,
        /// Instead of a module.
        #[serde(default)]
        starter: Option<Starter>,
        /// For the module or the starter.
        #[serde(default)]
        environment: Environment,
        /// For layers that are not in `layers`.
        #[serde(default = "usual_arguments")]
        arguments: Vec<String>,
        layers: Vec<Preset>,
        #[serde(default)]
        setup: Option<PathBuf>,
    },
}

/// A program that starts the layer with a list of servers in the game and signs
/// the player in by itself.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Starter {
    /// Beside the launcher.
    pub program: PathBuf,
    /// In addition to those that it always gets.
    #[serde(default)]
    pub arguments: Vec<String>,
    /// Without any, the game needs no module to reach a server.
    #[serde(default)]
    pub clients: Vec<Client>,
}

/// A module that connects the game with the servers of one multiplayer. The
/// player brings it, and only one is in the game at a time.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Client {
    /// As the player knows it. It is kept in the settings, so it must not
    /// change after the first release.
    pub name: String,
    /// What its servers announce as their game.
    pub game: String,
    /// By which it is recognized: beside the launcher, or anywhere on the disks
    /// of the player.
    pub file: PathBuf,
    /// Files that must be in the same folder too.
    #[serde(default)]
    pub with: Vec<PathBuf>,
    /// For the starter. `{file}` is the path of `file`, and `{folder}` its
    /// folder.
    pub arguments: Vec<String>,
    /// The folder with the module, as seen from the one of `file`.
    #[serde(default)]
    pub modules: Option<PathBuf>,
    /// The starter can load it into any layer. Otherwise the layer has to load
    /// modules itself.
    #[serde(default)]
    pub is_loaded_by_starter: bool,
    /// Where the launcher can get it if the player agrees. Without it, the
    /// player installs the module.
    #[serde(default)]
    pub download: Option<Source>,
}

impl Client {
    /// The module in this folder.
    pub fn in_folder(&self, folder: &Path) -> Option<PathBuf> {
        let file = file_in(folder, &self.file)?;
        let home = file.parent()?;
        let is_whole = self.with.iter().all(|other| file_in(home, other).is_some());
        is_whole.then_some(file)
    }

    /// The folder that a layer has to load. `file` is where it was found.
    pub fn modules_folder(&self, file: &Path) -> PathBuf {
        let home = file.parent().unwrap_or(Path::new(""));
        match &self.modules {
            Some(folder) => join(home, folder),
            None => home.into(),
        }
    }
}

impl Start {
    pub fn starter(&self) -> Option<&Starter> {
        match self {
            Self::Layer { starter, .. } => starter.as_ref(),
            _ => None,
        }
    }

    pub fn clients(&self) -> &[Client] {
        self.starter().map_or(&[], |starter| &starter.clients)
    }

    /// The layers that the brand describes.
    pub fn layers(&self) -> &[Preset] {
        match self {
            Self::Layer { layers, .. } => layers,
            _ => &[],
        }
    }

    fn shown_layers(&self) -> Vec<ShownLayer> {
        let mut shown: Vec<ShownLayer> = Vec::new();
        for layer in self.layers() {
            // The same layer can lie in folders of different kinds.
            if let Some(known) = shown.iter_mut().find(|known| known.name == layer.name) {
                known.has_download |= layer.download.is_some();
                continue;
            }
            let fitting = self.clients().iter();
            let fitting = fitting.filter(|client| client.is_loaded_by_starter);
            let fitting: Vec<_> = fitting.map(|client| client.name.clone()).collect();
            let takes_all = layer.modules().is_some() || fitting.len() == self.clients().len();
            shown.push(ShownLayer {
                name: layer.name.clone(),
                note: layer.note.clone(),
                has_download: layer.download.is_some(),
                clients: (!takes_all).then_some(fitting),
            });
        }
        shown
    }

    /// Whether some module needs a layer that loads modules itself.
    pub fn wants_modules(&self) -> bool {
        let mut clients = self.clients().iter();
        clients.any(|client| !client.is_loaded_by_starter)
    }

    pub fn setup(&self) -> Option<&Path> {
        match self {
            Self::SanAndreas => None,
            Self::Program { setup, .. } | Self::Layer { setup, .. } => setup.as_deref(),
        }
    }
}

impl Game {
    /// What the servers of this launcher announce.
    pub fn ids(&self) -> Vec<&str> {
        let clients = self.start.clients();
        if clients.is_empty() {
            return vec![&self.id];
        }
        clients.iter().map(|client| client.game.as_str()).collect()
    }

    /// By what the game is recognized. `None` if the owner delivers it together
    /// with the launcher.
    pub fn wanted(&self) -> Option<Wanted> {
        match &self.start {
            Start::SanAndreas => Some(Wanted::File("gta_sa.exe".into())),
            Start::Program {
                directory: Some(_), ..
            } => None,
            Start::Program { program, .. } => Some(Wanted::File(program.clone())),
            Start::Layer { program, .. } => {
                Some(program.clone().map_or(Wanted::Console, Wanted::File))
            }
        }
    }
}

fn usual_arguments() -> Vec<String> {
    vec!["run".into(), "{game}".into()]
}

/// What the interface may know.
#[derive(Clone, Debug, Serialize)]
pub struct Look {
    pub name: String,
    pub tagline: BTreeMap<String, String>,
    /// Pictures as `data:` addresses, so that the interface needs no files.
    pub logo: Option<String>,
    pub background: Option<String>,
    pub theme: Theme,
    pub colors: BTreeMap<String, String>,
    pub links: Vec<ShownLink>,
    /// For the owners of servers without a node, if those are shown.
    pub for_owners: Option<Url>,
    pub is_configured: bool,
    /// The launcher is for certain servers and not for the whole network.
    pub has_own_servers: bool,
    /// The player has to say where the game is, or can do so.
    pub asks_for_game: bool,
    pub uses_layers: bool,
    /// The layers that the brand describes, each name once.
    pub layers: Vec<ShownLayer>,
    /// The modules that connect the game with servers.
    pub clients: Vec<ShownClient>,
    /// There are charts of the players.
    pub has_history: bool,
    /// The game shows the list itself and can start without a server.
    pub starts_alone: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct ShownLink {
    pub label: String,
    pub url: Url,
    /// A `data:` address, as of the logo.
    pub icon: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct ShownClient {
    pub name: String,
    /// What its servers announce.
    pub game: String,
    /// The launcher offers to download it.
    pub has_download: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct ShownLayer {
    pub name: String,
    pub note: String,
    /// The launcher offers to download it.
    pub has_download: bool,
    /// The modules that work with it. `None` if all of them do.
    pub clients: Option<Vec<String>>,
}

impl Brand {
    pub fn read(directory: &Path) -> Result<Self> {
        let path = directory.join(FILE);
        let text = fs::read(&path).with_context(|| format!("cannot read {}", path.display()))?;
        let brand: Self = serde_json::from_slice(&text)
            .with_context(|| format!("{} has a mistake", path.display()))?;
        brand
            .check()
            .with_context(|| format!("{} has a mistake", path.display()))?;
        Ok(brand)
    }

    fn check(&self) -> Result<()> {
        ensure!(!self.name.trim().is_empty(), "\"name\" is empty");
        let is_plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '-');
        ensure!(
            (3..=64).contains(&self.id.len())
                && self.id.chars().all(is_plain)
                && self.id.starts_with(|c: char| c.is_ascii_alphabetic())
                && !self.id.ends_with('.'),
            "\"id\" has 3 to 64 letters, digits, dots or dashes, such as com.example.launcher"
        );
        for (name, color) in &self.colors {
            let digits = color.strip_prefix('#').unwrap_or_default();
            let is_color = matches!(digits.len(), 3 | 6 | 8)
                && digits.bytes().all(|digit| digit.is_ascii_hexdigit());
            ensure!(
                is_color,
                "the color {name:?} is not written like \"#5b9bdb\""
            );
            let is_name = name.bytes().all(|c| c.is_ascii_lowercase() || c == b'-');
            ensure!(is_name, "there is no color {name:?}");
        }
        if let Some(scheme) = &self.scheme {
            let is_sign = |c: u8| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-';
            ensure!(
                (3..=32).contains(&scheme.len())
                    && scheme.starts_with(|first: char| first.is_ascii_lowercase())
                    && scheme.bytes().all(is_sign),
                "\"scheme\" needs 3 to 32 small letters, digits or dashes, a letter first"
            );
        }
        for link in &self.links {
            ensure!(
                link.url.scheme() == "https",
                "the link {:?} does not start with https://",
                link.label
            );
        }
        if let Some(updates) = &self.updates {
            ensure!(
                is_safe(&updates.from),
                "\"updates\": \"from\" does not start with https://"
            );
            ensure!(
                BASE64_STANDARD
                    .decode(&updates.key)
                    .is_ok_and(|key| key.starts_with(b"untrusted comment:")),
                "\"updates\": \"key\" is not a public key of `tauri signer generate`"
            );
        }
        if let Some(approved) = &self.approved {
            ensure!(
                self.servers.is_empty(),
                "\"servers\" and \"approved\" exclude each other"
            );
            ensure!(!approved.keys.is_empty(), "\"approved\" names no key");
            ensure!(
                approved.from.iter().all(is_safe),
                "\"approved\" has an address that does not start with https://"
            );
        }
        if let Some(outside) = &self.outside {
            ensure!(
                self.approved.is_some(),
                "\"outside\" needs \"approved\", with which you can hide such a server"
            );
            ensure!(
                is_safe(&outside.owners),
                "\"outside\" has an address that does not start with https://"
            );
        }
        if let Some(history) = &self.history {
            ensure!(is_safe(history), "\"history\" does not start with https://");
        }
        ensure!(!self.game.id.is_empty(), "\"game\": \"id\" is empty");
        let mut files: Vec<_> = self.logo.iter().chain(&self.background).collect();
        files.extend(self.links.iter().filter_map(|link| link.icon.as_ref()));
        let approved = self.approved.iter();
        files.extend(approved.filter_map(|approved| approved.file.as_ref()));
        match &self.game.start {
            Start::SanAndreas => {}
            Start::Program {
                program,
                directory,
                setup,
                ..
            } => files.extend([program].into_iter().chain(directory).chain(setup)),
            Start::Layer {
                program,
                module,
                starter,
                environment,
                layers,
                setup,
                ..
            } => {
                files.extend(program.iter().chain(module).chain(setup));
                if let Some(starter) = starter {
                    ensure!(
                        module.is_none(),
                        "\"starter\" and \"module\" exclude each other"
                    );
                    files.push(&starter.program);
                    for client in &starter.clients {
                        files.extend([&client.file].into_iter().chain(&client.with));
                        files.extend(&client.modules);
                        let same = |other: &&Client| {
                            other.name == client.name || other.game == client.game
                        };
                        ensure!(
                            !client.name.is_empty()
                                && !client.game.is_empty()
                                && starter.clients.iter().filter(same).count() == 1,
                            "the client {:?} needs a name and a game of its own",
                            client.name
                        );
                        if let Some(download) = &client.download {
                            download.check()?;
                            check_downloaded(client, download)?;
                        }
                    }
                }
                check_variables(environment.keys())?;
                for layer in layers {
                    let choices = layer.choices.as_ref();
                    let values = choices.map_or(&[][..], |choices| &choices.values);
                    files.extend([&layer.program].into_iter().chain(&layer.with));
                    files.extend(layer.folders.values());
                    files.extend(&layer.keep);
                    files.extend(choices.map(|choices| &choices.file));
                    check_variables(
                        layer
                            .environment
                            .keys()
                            .chain(&layer.modules_variable)
                            .chain(layer.folders.keys())
                            .chain(values.iter().filter_map(|value| value.variable.as_ref())),
                    )?;
                    if let Some(link) = &layer.modules_link {
                        files.push(&link.folder);
                        // Otherwise it would stay for the modules of the starter.
                        let mut names = link.environment.keys();
                        ensure!(
                            starter.is_some()
                                && layer.modules_variable.is_none()
                                && names.all(|name| layer.environment.contains_key(name)),
                            "the layer {:?} cannot have this modules_link",
                            layer.name
                        );
                    }
                    ensure!(
                        !layer.unpacked || layer.program.components().count() > 1,
                        "the program of the layer {:?} names no folder",
                        layer.name
                    );
                    if let Some(download) = &layer.download {
                        download.check()?;
                        // The folder of the program names the one with the
                        // downloads, and only an archive can have any files.
                        ensure!(
                            layer.unpacked && download.files().is_none(),
                            "the layer {:?} cannot have this download",
                            layer.name
                        );
                        let folder = layer.program.components().next();
                        let same = |other: &&Preset| {
                            other.download.is_some() && other.program.components().next() == folder
                        };
                        ensure!(
                            layers.iter().filter(same).count() == 1,
                            "the layer {:?} shares its folder with another download",
                            layer.name
                        );
                    }
                }
            }
        }
        for file in files {
            let mut parts = file.components();
            ensure!(
                !file.as_os_str().is_empty()
                    && parts.all(|part| matches!(part, Component::Normal(_) | Component::CurDir)),
                "{:?} has to be a path inside its folder",
                file.display()
            );
        }
        Ok(())
    }

    pub fn look(&self, directory: &Path) -> Result<Look> {
        let picture = |file: &Option<PathBuf>| {
            let file = file.as_ref().map(|file| directory.join(file));
            file.map(|file| data_address(&file)).transpose()
        };
        let starter = self.game.start.starter();
        let clients = self.game.start.clients().iter();
        let clients = clients.map(|client| ShownClient {
            name: client.name.clone(),
            game: client.game.clone(),
            has_download: client.download.is_some(),
        });
        let links = self.links.iter().map(|link| {
            Ok(ShownLink {
                label: link.label.clone(),
                url: link.url.clone(),
                icon: picture(&link.icon)?,
            })
        });
        Ok(Look {
            name: self.name.clone(),
            tagline: self.tagline.clone(),
            logo: picture(&self.logo)?,
            background: picture(&self.background)?,
            theme: self.theme,
            colors: self.colors.clone(),
            links: links.collect::<Result<_>>()?,
            for_owners: self.outside.as_ref().map(|outside| outside.owners.clone()),
            is_configured: self.network.is_some(),
            has_own_servers: !self.servers.is_empty() || self.approved.is_some(),
            asks_for_game: self.game.wanted().is_some(),
            uses_layers: matches!(self.game.start, Start::Layer { .. }),
            layers: self.game.start.shown_layers(),
            clients: clients.collect(),
            has_history: self.history.is_some(),
            starts_alone: starter.is_some(),
        })
    }
}

impl Brand {
    /// The server that a link of a site names. Anybody can write such a link, so
    /// nothing else in it counts.
    pub fn linked_server(&self, link: &str) -> Option<String> {
        let link: Url = link.parse().ok()?;
        // The system may hand it over with a slash at the end.
        let id = link.path().trim_matches('/');
        let is_ours =
            self.scheme.as_deref() == Some(link.scheme()) && link.host_str() == Some("server");
        is_ours.then(|| parse_id(id)).flatten()?;
        Some(id.to_ascii_lowercase())
    }
}

/// Nobody on the way can read or change what comes from there.
fn is_safe(url: &Url) -> bool {
    let is_local = matches!(url.host_str(), Some("127.0.0.1" | "localhost"));
    url.scheme() == "https" || url.scheme() == "http" && is_local
}

/// The files have the names that the authors gave them, and the game names the
/// folder with the downloads.
fn check_downloaded(client: &Client, download: &Source) -> Result<()> {
    let is_plain = |c: u8| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'-');
    ensure!(
        client.game.bytes().all(is_plain)
            && !client.game.starts_with('.')
            && !client.game.ends_with('.'),
        "the game {:?} has to have only letters, digits, dots and dashes",
        client.game
    );
    if let Some([library, other]) = download.files() {
        ensure!(
            client.file == Path::new(library)
                && client.with.iter().all(|file| file == Path::new(other))
                && client.modules.is_none(),
            "the client {:?} has other files than its download",
            client.name
        );
    }
    Ok(())
}

fn check_variables<'a>(names: impl Iterator<Item = &'a String>) -> Result<()> {
    for name in names {
        let is_plain = |c: u8| c.is_ascii_uppercase() || c.is_ascii_digit() || c == b'_';
        ensure!(
            !name.is_empty() && name.bytes().all(is_plain),
            "the variable {name:?} has other signs than A to Z, 0 to 9 and _"
        );
        // It holds the password for the session.
        ensure!(name != VARIABLE, "the launcher itself sets {VARIABLE}");
    }
    Ok(())
}

fn data_address(path: &Path) -> Result<String> {
    let extension = path.extension().and_then(|extension| extension.to_str());
    let kind = match extension.map(str::to_ascii_lowercase).as_deref() {
        Some("svg") => "svg+xml",
        Some("png") => "png",
        Some("jpg" | "jpeg") => "jpeg",
        Some("webp") => "webp",
        _ => bail!("{} is not an SVG, PNG, JPEG or WebP file", path.display()),
    };
    let context = || format!("cannot read {}", path.display());
    let size = fs::metadata(path).with_context(context)?.len();
    ensure!(size <= MAX_PICTURE, "{} is over 8 MB", path.display());
    let bytes = fs::read(path).with_context(context)?;
    Ok(format!(
        "data:image/{kind};base64,{}",
        BASE64_STANDARD.encode(bytes)
    ))
}

fn network<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<Network>, D::Error> {
    let Some(text) = Option::<String>::deserialize(deserializer)? else {
        return Ok(None);
    };
    let mut network = [0; 8];
    hex::decode_to_slice(&text, &mut network)
        .map_err(|_| de::Error::custom("\"network\" has 16 hexadecimal digits"))?;
    Ok(Some(Network(network)))
}

fn server_ids<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<SubjectId>, D::Error> {
    let texts = Vec::<String>::deserialize(deserializer)?;
    texts
        .iter()
        .map(|text| parse_id(text).ok_or_else(|| de::Error::custom(wrong_id(text))))
        .collect()
}

pub fn parse_id(text: &str) -> Option<SubjectId> {
    let mut id = [0; 32];
    hex::decode_to_slice(text, &mut id).ok()?;
    Some(SubjectId(id))
}

fn wrong_id(text: &str) -> String {
    format!("{text:?} is not a ServerID of 64 hexadecimal digits")
}

fn parsed<'de, D, T>(deserializer: D) -> Result<Vec<T>, D::Error>
where
    D: Deserializer<'de>,
    T: std::str::FromStr<Err: std::fmt::Display>,
{
    let texts = Vec::<String>::deserialize(deserializer)?;
    let parse = |text: &String| {
        text.parse()
            .map_err(|error| de::Error::custom(format!("{text:?}: {error}")))
    };
    texts.iter().map(parse).collect()
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn read(change: impl FnOnce(&mut Value)) -> Result<Brand> {
        let mut value = json!({
            "name": "Example", "id": "com.example.launcher",
            "network": "0011223344556677",
            "game": { "id": "org.example.game", "start": { "kind": "program", "program": "game.exe" } }
        });
        change(&mut value);
        let directory = tempfile::tempdir().unwrap();
        fs::write(directory.path().join(FILE), value.to_string()).unwrap();
        Brand::read(directory.path())
    }

    #[test]
    fn the_brand_of_this_repository_is_correct() {
        let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../brand");
        let brand = Brand::read(&directory).unwrap();
        let look = brand.look(&directory).unwrap();
        assert!(look.logo.unwrap().starts_with("data:image/svg+xml;base64,"));
        let icon = look.links[0].icon.as_ref().unwrap();
        assert!(icon.starts_with("data:image/png;base64,"));
        // Without a good signature, all launchers would show no servers.
        let approved = brand.approved.unwrap();
        let file = fs::read(directory.join(approved.file.unwrap())).unwrap();
        let network = brand.network.unwrap().0;
        let list = opentrack_approved::List::read(&file, &approved.keys, network).unwrap();
        assert!(!list.servers.is_empty());
    }

    #[test]
    fn a_link_names_only_a_server() {
        let brand = read(|brand| brand["scheme"] = json!("example")).unwrap();
        let id = "0a".repeat(32);
        let server = |link: String| brand.linked_server(&link);
        for good in [
            format!("example://server/{id}"),
            format!("EXAMPLE://server/{}/", id.to_uppercase()),
            format!("example://server/{id}?from=site#top"),
        ] {
            assert_eq!(server(good.clone()).as_ref(), Some(&id), "{good}");
        }
        for bad in [
            format!("other://server/{id}"),
            format!("example://play/{id}"),
            format!("example://server/{id}/more"),
            format!("example://server/{}", &id[2..]),
            "example://server/".into(),
            "--help".into(),
            id.clone(),
        ] {
            assert_eq!(server(bad.clone()), None, "{bad}");
        }
        let none = read(|_| {}).unwrap();
        assert_eq!(none.linked_server(&format!("example://server/{id}")), None);
        for scheme in ["", "ab", "Example", "1example", "a b c", "https:"] {
            assert!(read(|brand| brand["scheme"] = json!(scheme)).is_err());
        }
    }

    #[test]
    fn mistakes_in_layers_are_named() {
        type Change = fn(&mut Value);
        let read = |change: Change| {
            read(|brand| {
                let layer = json!({ "name": "One", "program": "One/one.exe", "arguments": [] });
                let mut start =
                    json!({ "kind": "layer", "program": "game.exe", "layers": [layer] });
                change(&mut start);
                brand["game"]["start"] = start;
            })
        };
        assert!(read(|_| {}).is_ok());
        let cases: [(Change, &str); 10] = [
            (
                |start| {
                    let from = "http://example.org";
                    let download =
                        json!({ "kind": "fastermp", "from": from, "key": "00".repeat(32) });
                    let client = json!({ "name": "One", "game": "one", "file": "sixm.dll", "arguments": [], "download": download });
                    start["starter"] = json!({ "program": "start.exe", "clients": [client] });
                },
                "https://",
            ),
            (
                |start| {
                    let from = "https://example.org";
                    let download =
                        json!({ "kind": "fastermp", "from": from, "key": "00".repeat(32) });
                    let client = json!({ "name": "One", "game": "one", "file": "a.dll", "arguments": [], "download": download });
                    start["starter"] = json!({ "program": "start.exe", "clients": [client] });
                },
                "other files",
            ),
            (
                |start| {
                    let client = |name: &str| json!({ "name": name, "game": "org.example.game", "file": "a.dll", "arguments": [] });
                    let clients = [client("One"), client("Two")];
                    start["starter"] = json!({ "program": "start.exe", "clients": clients });
                },
                "a game of its own",
            ),
            (
                |start| start["starter"] = json!({ "program": "../start.exe" }),
                "../start.exe",
            ),
            (
                |start| {
                    start["module"] = json!("module.dll");
                    start["starter"] = json!({ "program": "start.exe" });
                },
                "exclude each other",
            ),
            (
                |start| start["module"] = json!("../module.dll"),
                "../module.dll",
            ),
            (
                |start| start["environment"] = json!({ "CRUSTLINE_SESSION": "" }),
                "CRUSTLINE_SESSION",
            ),
            (
                |start| start["layers"][0]["modules_variable"] = json!("a=b"),
                "a=b",
            ),
            (
                |start| start["layers"][0]["modules_link"] = json!({ "folder": "../mods" }),
                "modules_link",
            ),
            (
                |start| {
                    start["layers"][0]["unpacked"] = json!(true);
                    start["layers"][0]["program"] = json!("one.exe");
                },
                "names no folder",
            ),
        ];
        for (change, expected) in cases {
            let error = read(change).unwrap_err();
            assert!(format!("{error:#}").contains(expected), "{error:#}");
        }
    }

    #[test]
    fn mistakes_are_named() {
        assert!(read(|_| {}).is_ok());
        let cases: [(&str, Value, &str); 13] = [
            ("history", json!("http://example.org"), "https://"),
            (
                "updates",
                json!({ "from": "http://example.org", "key": "" }),
                "https://",
            ),
            (
                "updates",
                json!({ "from": "https://example.org", "key": "abcd" }),
                "tauri signer generate",
            ),
            ("id", json!("../other"), "\"id\" has"),
            ("network", json!("12"), "16 hexadecimal digits"),
            ("servers", json!(["12"]), "not a ServerID"),
            ("hubs", json!(["nonsense"]), "nonsense"),
            ("colors", json!({ "accent": "red;}" }), "accent"),
            ("logo", json!("../logo.svg"), "../logo.svg"),
            ("logo", json!("/etc/passwd"), "/etc/passwd"),
            (
                "links",
                json!([{ "label": "Site", "url": "file:///etc" }]),
                "https://",
            ),
            (
                "links",
                json!([{ "label": "Site", "url": "https://example.org", "icon": "../icon.png" }]),
                "../icon.png",
            ),
            ("colour", json!({}), "colour"),
        ];
        for (field, value, expected) in cases {
            let error = read(|brand| brand[field] = value).unwrap_err();
            assert!(format!("{error:#}").contains(expected), "{error:#}");
        }
    }
}
