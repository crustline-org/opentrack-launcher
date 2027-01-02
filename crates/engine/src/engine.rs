use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::ops::Deref;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use anyhow::{Context, Result as AnyResult};
use base64::Engine as _;
use base64::prelude::BASE64_STANDARD;
use crustline_chip::keeper::{Keeper, Player as _, State};
use crustline_client::catalog::Catalog;
use crustline_client::gather::Question;
use crustline_client::helper::{Banned, Guide, Later, Listed, Visit};
use crustline_client::hub::HubClient;
use crustline_client::hub_list::HubList;
use crustline_client::hubs::{Found, HubChoice, Hubs};
use crustline_client::launch::{game_visit, read_setup};
use crustline_client::play::{usual_directory, usual_nickname};
use crustline_client::profile::Profile;
use crustline_client::visit::Visited;
use crustline_core::compat::{Descriptor, Setup};
use crustline_core::phrase::Entropy;
use crustline_core::picture::{Picture, PictureHash, Size};
use crustline_core::record::{Network, SubjectId};
use crustline_net::hub::{HubAddress, HubConnector};
use crustline_net::outgoing::resolve;
use crustline_net::system_clock;
use opentrack_approved::{Approval, Ask, outside};
use serde::Serialize;
use tokio::net::TcpStream;
use tokio::process::Command;
use tokio::sync::{Mutex, MutexGuard};
use tokio::time::timeout;

use crate::brand::{Brand, Client, Look, Start, Updates, parse_id};
use crate::charts::{self, Charts, Series, Totals};
use crate::downloads::{Needed, Offer, Progress, Release, Source, Store};
use crate::game::{self, Game, Wanted as WantedGame};
use crate::history::History;
use crate::layers::{self, Preset, Shown};
use crate::play::{self, Places, Ready, Stage};
use crate::problem::{Code, Problem, Result};
use crate::protection;
use crate::servers::{self, Choice, Fit, List, sign_in_address};
use crate::service::{self, Service, Wanted};
use crate::settings::Settings;
use crate::starter::{self, Wish};

#[cfg(not(windows))]
mod in_file;

/// The layers that were downloaded, in the folder of the player.
const LAYERS: &str = "layers";
/// The newest list of approved servers, in the folder of the player.
const APPROVED: &str = "approved.json";
/// How many Hubs are asked, as in the terminal program.
const HUBS: usize = 3;
/// The Hubs copy from each other, so for the list these are enough, and nobody
/// has to wait while others are looked for.
const HUBS_FOR_LIST: usize = 2;
/// How often the launcher looks for Hubs for the day when those of today are gone.
const LEARN: Duration = Duration::from_secs(30 * 60);

/// How long a look at the disks counts if some module is missing.
const SEARCH_AGAIN_MS: u64 = 24 * 60 * 60 * 1000;
/// Copies of one module that the player can choose from.
const MAX_COPIES: usize = 9;
/// How long the charts are kept.
const KEPT: Duration = Duration::from_secs(5 * 60);

const NO_ID: &str = "this is not a ServerID";
const PICTURE_PATIENCE: Duration = Duration::from_secs(4);
/// How long a start may wait for the news about a module.
const UPDATE_PATIENCE: Duration = Duration::from_secs(5);
const PING_PATIENCE: Duration = Duration::from_secs(3);
/// How often the launcher looks whether the window for the words is closed.
const LOOK: Duration = Duration::from_millis(300);

/// A launcher with its brand and its player. A copy is the same launcher.
#[derive(Clone)]
pub struct Engine(Arc<Parts>);

impl Deref for Engine {
    type Target = Parts;

    fn deref(&self) -> &Parts {
        &self.0
    }
}

pub struct Parts {
    brand: Brand,
    look: Look,
    setup: Setup,
    /// The brand says what the game is like, so that a server whose needs are
    /// not known is worth a question to the player.
    has_setup: bool,
    /// The folder with the launcher, where a game can be as well.
    program: PathBuf,
    data: PathBuf,
    /// Holds the secret of the player, on systems that have it.
    service: Option<Arc<dyn Service>>,
    /// Held while the files of the player are in use. Not while the Hubs are asked
    /// for the list, because the page needs the player before it shows anything.
    files: Mutex<()>,
    /// What the Hubs have said last. Held while they are asked, so that a page that
    /// was loaded again waits for the same answer instead of asking once more.
    round: Mutex<Option<Round>>,
    /// Kept for the next round, because their connections are open.
    hubs: Mutex<Option<Hubs>>,
    learned: Mutex<Option<Instant>>,
    /// The servers of the last list, by their ServerIDs.
    known: Mutex<HashMap<String, Known>>,
    charts: Mutex<Option<Kept>>,
    /// Which servers the owner has approved, if the brand asks for that.
    approval: Option<Mutex<Approval>>,
    /// The Hubs that are asked for servers without a node. None if the brand does not
    /// want these.
    outside: Vec<Ask>,
    /// Held while a game is started or runs.
    game: Mutex<()>,
    /// The player no longer wants the download that runs.
    is_stopped: AtomicBool,
}

/// The answers to one question for all servers.
#[derive(Clone)]
struct Round {
    ended: Instant,
    found: Arc<Found>,
    /// `None` if the list of approved servers cannot be read.
    choice: Option<Arc<Choice>>,
    outside: Arc<Vec<outside::Server>>,
    problem: Option<Problem>,
}

/// When the charts were read, and what they were.
type Kept = (Instant, Option<Arc<Charts>>);

/// What the interface shows about the player.
#[derive(Clone, Debug, Serialize)]
pub struct Player {
    pub state: PlayerState,
    /// The service of this computer holds the player, and
    /// [`Engine::open_words`] opens its window. Otherwise the launcher does.
    pub in_service: bool,
    /// Whether this computer has the chip that the service needs.
    pub has_chip: bool,
    pub settings: Settings,
}

/// What is on this computer and needed to play.
#[derive(Clone, Debug, Serialize)]
pub struct Installed {
    /// Empty as well if the game comes with the launcher.
    pub games: Vec<ShownGame>,
    /// The compatibility layers. Empty as well if the game needs none.
    pub layers: Vec<Shown>,
    /// Those that the launcher has downloaded and of which the brand has a newer version.
    pub layer_updates: Vec<LayerUpdate>,
    /// The modules that connect the game with servers, all that the brand names.
    pub clients: Vec<InstalledClient>,
    /// Nothing is missing, or the disks were looked through not long ago, so
    /// there is no need to search.
    pub is_complete: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct LayerUpdate {
    pub name: String,
    pub version: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct InstalledClient {
    pub name: String,
    /// Where copies of it are, the one that is used first.
    pub files: Vec<PathBuf>,
    /// The launcher has downloaded the first one.
    pub is_downloaded: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ShownGame {
    pub directory: PathBuf,
    pub name: String,
    pub is_chosen: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PlayerState {
    Missing,
    /// This launcher holds the secret from before, and the service should.
    Unmoved,
    Ready,
}

impl Engine {
    /// `brand` is the folder with `brand.json`, `program` the one with the
    /// launcher, and `data` the one in which every launcher has its folder.
    pub fn open(brand: &Path, program: &Path, data: &Path) -> AnyResult<Self> {
        Self::open_with(brand, program, data, service::of_this_system(program))
    }

    /// As [`Self::open`], with another service, for tests.
    pub fn open_with(
        brand: &Path,
        program: &Path,
        data: &Path,
        service: Option<Arc<dyn Service>>,
    ) -> AnyResult<Self> {
        let directory = brand;
        let brand = Brand::read(directory)?;
        let look = brand.look(directory)?;
        let mut setup = match brand.game.start.setup() {
            Some(file) => read_setup(&directory.join(file))?,
            None => Setup::default(),
        };
        let has_setup = setup != Setup::default();
        setup.game.get_or_insert_with(|| brand.game.id.clone());
        let data = data.join(&brand.id);
        std::fs::create_dir_all(&data)
            .with_context(|| format!("cannot create {}", data.display()))?;
        let approval = match (&brand.approved, brand.network) {
            (Some(approved), Some(network)) => {
                let source = opentrack_approved::Source {
                    keys: approved.keys.clone(),
                    network: network.0,
                    sites: approved.from.clone(),
                    files: approved
                        .file
                        .iter()
                        .map(|file| directory.join(file))
                        .collect(),
                    kept: data.join(APPROVED),
                };
                let hubs = brand.hubs.iter();
                let hubs = hubs.map(|hub| ask_hub(hub, network, "approved", &[]));
                let approval = Approval::new(source)?.with_others(hubs.collect());
                Some(Mutex::new(approval))
            }
            _ => None,
        };
        let outside = match (&brand.outside, brand.network) {
            (Some(_), Some(network)) => {
                // Nothing else vouches for what they say.
                let hubs = brand.hubs.iter();
                let hubs = hubs.filter(|hub| hub.id().is_some() || !hub.is_encrypted());
                hubs.map(|hub| ask_hub(hub, network, outside::PATH, outside::QUESTION))
                    .collect()
            }
            _ => Vec::new(),
        };
        Ok(Self(Arc::new(Parts {
            brand,
            look,
            setup,
            has_setup,
            program: program.into(),
            data,
            service,
            files: Mutex::default(),
            round: Mutex::default(),
            hubs: Mutex::default(),
            learned: Mutex::default(),
            known: Mutex::default(),
            charts: Mutex::default(),
            approval,
            outside,
            game: Mutex::default(),
            is_stopped: AtomicBool::new(false),
        })))
    }

    pub fn look(&self) -> &Look {
        &self.look
    }

    /// The server that a link of a site names, if the link is for this launcher.
    pub fn linked_server(&self, link: &str) -> Option<String> {
        self.brand.linked_server(link)
    }

    pub async fn player(&self) -> Result<Player> {
        let _files = self.files.lock().await;
        let settings = self.settings()?;
        let service = self.service.as_ref();
        Ok(Player {
            state: self.player_state(),
            in_service: service.is_some(),
            has_chip: service.is_none_or(|service| service.has_chip()),
            settings,
        })
    }

    /// Without the service, a file is all there is to a player.
    fn player_state(&self) -> PlayerState {
        let exists = self.profile_path().exists();
        let Some(service) = &self.service else {
            return if exists {
                PlayerState::Ready
            } else {
                PlayerState::Missing
            };
        };
        if exists {
            match self.profile() {
                Ok(profile) if profile.secret().is_some() => return PlayerState::Unmoved,
                Ok(_) => {}
                // Playing says what is wrong. A new player would not help.
                Err(_) => return PlayerState::Ready,
            }
        }
        let keeper = self.brand.network.map(|network| service.keeper(network));
        let state = keeper.map(|keeper| keeper.and_then(|keeper| keeper.look(None)));
        match state {
            Some(Ok(State::Player)) => PlayerState::Ready,
            _ => PlayerState::Missing,
        }
    }

    /// Opens the window of the service, where the player is made, moved from
    /// this launcher or removed, and where the 24 words are. Returns when it
    /// is closed. Fails with [`Code::NoPlayer`] if there is no player then.
    pub async fn open_words(&self) -> Result<()> {
        let service = self.service.clone().ok_or(Code::ServiceMissing)?;
        let network = self.network()?;
        let (secret, settings) = {
            let _files = self.files.lock().await;
            let path = self.profile_path();
            // A damaged file must not look like no player.
            let profile = path.exists().then(|| self.profile()).transpose()?;
            let secret = profile.as_ref().and_then(Profile::secret);
            let secret = secret.map(|secret| Entropy::new(*secret.as_bytes()));
            (secret, self.settings()?)
        };
        // The window can be open for long, and the list works in the meantime.
        let work = move || use_window(service.as_ref(), network, settings.language, secret);
        let used = tokio::task::spawn_blocking(work).await;
        let used = used.context("the window was interrupted")??;
        let _files = self.files.lock().await;
        self.take_from_service(&used.keeper)?;
        let mut settings = self.settings()?;
        settings.phrase_saved = used.has_words || (settings.phrase_saved && !used.is_new);
        settings.write(&self.settings_path())?;
        Ok(())
    }

    /// Makes the file of the player fit to the service: it holds no secret, or
    /// loses it if the service has the same.
    fn take_from_service(&self, keeper: &Keeper) -> Result<()> {
        if !matches!(keeper.look(None), Ok(State::Player)) {
            return Err(Code::NoPlayer.into());
        }
        let mut profile = self.profile_in_service()?;
        let Some(secret) = profile.secret() else {
            return Ok(());
        };
        // The key for any server shows whether they are the same.
        let server = SubjectId([0; 32]);
        if keeper.key(server)? != secret.key(server)? {
            return Err(Code::OtherPlayer.into());
        }
        Ok(profile.move_to(keeper)?)
    }

    /// The service can have a player that another launcher has made. Then this
    /// one only has no file for it yet.
    fn profile_in_service(&self) -> Result<Profile> {
        let path = self.profile_path();
        if path.exists() {
            return self.profile();
        }
        let protection = protection::of_this_system();
        Ok(Profile::create_in_keeper(
            &path,
            self.network()?,
            protection,
        )?)
    }

    /// The player for a sign-in.
    fn signing_profile(&self) -> Result<Profile> {
        let Some(service) = &self.service else {
            return self.profile();
        };
        if !service.has_chip() {
            return Err(Code::DeviceRequired.into());
        }
        let keeper = service.keeper(self.network()?)?;
        let missing = |error| Problem::from_error(Code::ServiceMissing, &error);
        let has_player = keeper.look(None).map_err(missing)? == State::Player;
        let is_unmoved = self.player_state() == PlayerState::Unmoved;
        match (has_player, is_unmoved) {
            (_, true) => Err(Code::NotMoved.into()),
            (false, false) => Err(Code::NoPlayer.into()),
            (true, false) => self.profile_in_service(),
        }
    }

    pub async fn change_settings(&self, settings: &Settings) -> Result<()> {
        play::check_nickname(&settings.nickname)?;
        let _files = self.files.lock().await;
        settings.write(&self.settings_path())?;
        Ok(())
    }

    /// The games, layers and modules that are known. With `search`, all disks
    /// are looked through first, which can take some seconds.
    pub async fn installed(&self, search: bool) -> Result<Installed> {
        if search {
            self.search().await?;
        }
        let _files = self.files.lock().await;
        let settings = self.settings()?;
        let games = self.games(&settings);
        let start = &self.brand.game.start;
        let layers = match start {
            Start::Layer { layers, .. } => {
                let game = games.first().map(|game| game.directory.as_path());
                self.known_layers(layers, &settings, game)
            }
            _ => Vec::new(),
        };
        let clients = start.clients().iter().map(|client| {
            let files = self.client_files(client, &settings);
            let first = files.first();
            InstalledClient {
                name: client.name.clone(),
                is_downloaded: first.is_some_and(|file| file.starts_with(self.downloads())),
                files,
            }
        });
        let clients: Vec<_> = clients.collect();
        let layer_updates = start.layers().iter().filter_map(|preset| {
            let store = self.layer_store(preset)?;
            Some(LayerUpdate {
                name: preset.name.clone(),
                version: store.source.label(store.update()?),
            })
        });
        let has_layer = layers.iter().any(|layer| layer.is_ready);
        let has_all = (!games.is_empty() || !self.look.asks_for_game)
            && (has_layer || !self.look.uses_layers);
        // Few players have every module, and nobody should wait for the disks
        // at each start because of that.
        let mut missing = clients.iter().filter(|client| client.files.is_empty());
        let searched = History::read(&self.history_path()).searched;
        let is_recent = system_clock().saturating_sub(searched) < SEARCH_AGAIN_MS;
        let is_complete = has_all && (is_recent || missing.next().is_none());
        let games = games
            .into_iter()
            .enumerate()
            .map(|(index, game)| ShownGame {
                directory: game.directory,
                name: game.name,
                is_chosen: index == 0,
            });
        Ok(Installed {
            games: games.collect(),
            layers,
            layer_updates: layer_updates.collect(),
            clients,
            is_complete,
        })
    }

    async fn search(&self) -> Result<()> {
        let wanted = self.brand.game.wanted();
        let presets = self.brand.game.start.layers().to_vec();
        let clients = self.brand.game.start.clients().to_vec();
        let near = self.near(&presets, &clients);
        let work = move || {
            let mut files: Vec<_> = presets.iter().map(Preset::inner_path).collect();
            files.extend(clients.iter().map(|client| client.file.as_path()));
            let mut found = game::search(wanted.as_ref(), &files, near);
            let clients = clients.iter().map(|client| {
                let copies = found.files.iter();
                let copies = copies.filter(|path| ends_with(path, &client.file));
                let copies = copies.filter(|path| {
                    let folder = path.ancestors().nth(client.file.components().count());
                    folder.is_some_and(|folder| client.in_folder(folder).is_some())
                });
                let mut copies: Vec<_> = copies.cloned().collect();
                let time = |path: &PathBuf| path.metadata().and_then(|file| file.modified()).ok();
                copies.sort_by_cached_key(|path| Reverse(time(path)));
                copies.dedup();
                copies.truncate(MAX_COPIES);
                (client.name.clone(), copies)
            });
            let clients: BTreeMap<_, _> = clients.collect();
            found
                .files
                .retain(|program| presets.iter().any(|preset| preset.fits(program)));
            (found.games, found.files, clients)
        };
        let found = tokio::task::spawn_blocking(work).await;
        let (games, layers, clients) = found.context("the search was interrupted")?;
        let _files = self.files.lock().await;
        self.change_history(|history| {
            history.games = games;
            history.layers = layers;
            history.clients = clients;
            history.searched = system_clock();
        })
    }

    /// Where a layer or a module is likely: beside the launcher, and in the
    /// folders that installers make for each user.
    fn near(&self, presets: &[Preset], clients: &[Client]) -> Vec<PathBuf> {
        let mut near = vec![self.program.clone()];
        if let Some(local) = game::variable("LOCALAPPDATA") {
            let layers = presets.iter().filter_map(|preset| {
                let first = preset.program.components().next()?;
                Some(first.as_os_str())
            });
            let clients = clients.iter().map(|client| client.name.as_ref());
            let names: BTreeSet<_> = layers.chain(clients).collect();
            for folder in [local.clone(), local.join("Programs")] {
                near.extend(names.iter().map(|name| folder.join(name)));
            }
        }
        near.retain(|folder| folder.is_dir());
        near
    }

    /// The module with this name in a folder that the player has chosen, or
    /// somewhere below. `None` if it is not there.
    pub async fn client_in(&self, name: &str, directory: &Path) -> Option<PathBuf> {
        let client = self.client_named(name)?.clone();
        let directory = directory.to_owned();
        let work =
            move || game::find_below(&directory, &client.file, |folder| client.in_folder(folder));
        tokio::task::spawn_blocking(work).await.ok()?
    }

    fn client_named(&self, name: &str) -> Option<&Client> {
        let mut clients = self.brand.game.start.clients().iter();
        clients.find(|client| client.name == name)
    }

    /// The game in a folder that the player has chosen. `None` if there is no
    /// game that fits this launcher.
    pub fn game_in(&self, directory: &Path) -> Option<ShownGame> {
        let game = self.brand.game.wanted()?.game_in(directory)?;
        Some(ShownGame {
            directory: game.directory,
            name: game.name,
            is_chosen: true,
        })
    }

    /// The games that are still there. The first one is what the player has
    /// chosen or else what was found first.
    fn games(&self, settings: &Settings) -> Vec<Game> {
        let Some(wanted) = self.brand.game.wanted() else {
            return Vec::new();
        };
        let is_san_andreas = self.brand.game.start == Start::SanAndreas;
        let usual = is_san_andreas.then(usual_directory).flatten();
        let found = History::read(&self.history_path()).games;
        let chosen = settings.game_directory.clone();
        let mut games: Vec<Game> = Vec::new();
        for folder in chosen.into_iter().chain(usual).chain(found) {
            if !games.iter().any(|game| game.directory == folder) {
                games.extend(WantedGame::game_in(&wanted, &folder));
            }
        }
        games
    }

    fn known_layers(
        &self,
        presets: &[Preset],
        settings: &Settings,
        game: Option<&Path>,
    ) -> Vec<Shown> {
        let layers = self.layer_programs(settings);
        let places = Places::new(&self.program, settings, game, &layers);
        let layers = layers::list(presets, &places.layers(), places.added_layers);
        let with_modules = self.brand.game.start.wants_modules();
        let chosen = layers::chosen(&layers, places.layer, with_modules);
        let is_chosen = |layer| chosen.is_some_and(|chosen| chosen == layer);
        let shown = layers.iter().map(|layer| layer.show(is_chosen(layer)));
        shown.collect()
    }

    /// The copies of a module that are still there: what the player has chosen,
    /// then the one beside the launcher, then what was found, then what the
    /// launcher has downloaded.
    fn client_files(&self, client: &Client, settings: &Settings) -> Vec<PathBuf> {
        let chosen = settings.clients.get(&client.name).cloned();
        let beside = client.in_folder(&self.program);
        let found = History::read(&self.history_path()).clients;
        let found = found.get(&client.name).into_iter().flatten().cloned();
        // The search comes across the downloads as well.
        let found = found.filter(|file| !file.starts_with(self.downloads()));
        let store = self.store(client);
        let downloaded = store.map(|store| store.files()).unwrap_or_default();
        let mut files: Vec<PathBuf> = Vec::new();
        for file in chosen
            .into_iter()
            .chain(beside)
            .chain(found)
            .chain(downloaded)
        {
            if file.is_file() && !files.contains(&file) {
                files.push(file);
            }
        }
        files
    }

    fn downloads(&self) -> PathBuf {
        self.data.join("modules")
    }

    /// The builds of a module that the launcher has downloaded. `None` if it
    /// cannot.
    fn store<'a>(&self, client: &'a Client) -> Option<Store<'a>> {
        let source = client.download.as_ref()?;
        let folder = self.downloads().join(&client.game);
        Some(Store {
            folder,
            source,
            file: &client.file,
            with: &client.with,
        })
    }

    /// The copy of the module that goes into the game. A copy of the player's
    /// own comes first, and the player or the module itself keeps it up to date.
    fn client_file(&self, client: &Client, settings: &Settings, needed: Needed) -> Result<PathBuf> {
        let first = self.client_files(client, settings).into_iter().next();
        let Some(store) = self.store(client) else {
            return first.ok_or_else(|| Problem::new(Code::ClientMissing, &client.name));
        };
        if let Some(file) = &first
            && !file.starts_with(&store.folder)
        {
            return Ok(file.clone());
        }
        let file = store.take(needed, first.as_deref())?;
        file.ok_or_else(|| Problem::new(Code::ClientToDownload, &client.name))
    }

    /// Which builds of the module this server lets in, as far as it says so.
    async fn needed(&self, server: Option<&str>, client: &Client) -> Needed {
        let known = self.known.lock().await;
        let known = server.and_then(|server| known.get(server));
        Needed::of(known.and_then(|known| known.compat.as_ref()), &client.name)
    }

    /// What [`Self::download`] would bring for this server, or for the module
    /// with the name `client`. Only the site of the authors is asked.
    pub async fn offer(&self, server: Option<&str>, client: Option<&str>) -> Result<Offer> {
        let (client, source) = self.downloadable(server, client).await?;
        let release = source.find(self.needed(server, client).await).await;
        let release = release.map_err(failed)?;
        Ok(offer(&client.name, source, &release).await)
    }

    /// A newer version of a module that the launcher has downloaded before and
    /// that does not update itself. `None` as well if the site does not answer
    /// soon, because the player can start without it.
    pub async fn update(&self, server: Option<&str>, client: Option<&str>) -> Option<Offer> {
        let (client, source) = self.downloadable(server, client).await.ok()?;
        let store = self.store(client)?;
        let settings = self.settings().ok()?;
        let used = self.client_files(client, &settings).into_iter().next()?;
        let is_open = self.needed(server, client).await.is_open();
        if !is_open || source.updates_itself() || !used.starts_with(&store.folder) {
            return None;
        }
        let look = async {
            let release = source.find(Needed::default()).await.ok()?;
            (Some(release.version) > store.newest()).then_some(release)
        };
        let release = timeout(UPDATE_PATIENCE, look).await.ok()??;
        Some(offer(&client.name, source, &release).await)
    }

    /// Downloads the module for this server from the site of its authors. Only
    /// after the player has agreed. Returns the file that is now there.
    pub async fn download(
        &self,
        server: Option<&str>,
        client: Option<&str>,
        on_progress: impl Fn(Progress),
    ) -> Result<PathBuf> {
        // A game that runs may use the files.
        let _game = self.game.try_lock().map_err(|_| Code::Busy)?;
        self.is_stopped.store(false, Ordering::Relaxed);
        let (client, source) = self.downloadable(server, client).await?;
        let store = self.store(client).ok_or(Code::ClientMissing)?;
        let needed = self.needed(server, client).await;
        let release = source.find(needed).await.map_err(failed)?;
        let put = store.put(&release, &self.is_stopped, on_progress);
        let file = put.await.map_err(failed)?;
        // An update takes the place of the version that the player has chosen.
        let _files = self.files.lock().await;
        let mut settings = self.settings()?;
        if needed.is_open()
            && let Some(chosen) = settings.clients.get_mut(&client.name)
            && chosen.starts_with(&store.folder)
        {
            chosen.clone_from(&file);
            settings.write(&self.settings_path())?;
        }
        Ok(file)
    }

    /// Where newer versions of this launcher are.
    pub fn updates(&self) -> Option<&Updates> {
        self.brand.updates.as_ref()
    }

    /// Keeps games from starting until the answer is dropped. Fails while one
    /// runs, because it needs this launcher.
    pub fn hold(&self) -> Result<MutexGuard<'_, ()>> {
        Ok(self.game.try_lock().map_err(|_| Code::Busy)?)
    }

    /// Ends the download that runs, if there is one.
    pub fn stop_download(&self) {
        self.is_stopped.store(true, Ordering::Relaxed);
    }

    async fn downloadable(
        &self,
        server: Option<&str>,
        client: Option<&str>,
    ) -> Result<(&Client, &Source)> {
        let client = self.client_for(server, client).await?;
        let client = client.ok_or(Code::ClientMissing)?;
        let source = client.download.as_ref();
        let source = source.ok_or_else(|| Problem::new(Code::ClientMissing, &client.name))?;
        Ok((client, source))
    }

    /// The module that takes the player to this server, or the one that the
    /// player wants. `None` if the game needs none.
    async fn client_for(
        &self,
        server: Option<&str>,
        wish: Option<&str>,
    ) -> Result<Option<&Client>> {
        let clients = self.brand.game.start.clients();
        if let [] | [_] = clients {
            return Ok(clients.first());
        }
        let game = match server {
            Some(id) => {
                let known = self.known.lock().await;
                let game = known.get(id).map(|known| known.game.clone());
                Some(game.ok_or(Code::Unreachable)?)
            }
            None => None,
        };
        let mut clients = clients.iter();
        let client = clients.find(|client| match &game {
            Some(game) => client.game == *game,
            None => Some(client.name.as_str()) == wish,
        });
        Ok(Some(client.ok_or(Code::ClientMissing)?))
    }

    /// Those that were found and those that the player has added.
    fn layer_programs(&self, settings: &Settings) -> Vec<PathBuf> {
        let mut programs = History::read(&self.history_path()).layers;
        // The search comes across the downloads as well, whole or not.
        programs
            .retain(|program| program.is_file() && !program.starts_with(self.data.join(LAYERS)));
        let presets = self.brand.game.start.layers().iter();
        programs.extend(
            presets
                .filter_map(|preset| Some(self.layer_store(preset)?.files()))
                .flatten(),
        );
        programs.extend(settings.added_layers.iter().cloned());
        programs
    }

    /// The versions of a layer that the launcher has downloaded. `None` if it
    /// cannot.
    fn layer_store<'a>(&self, preset: &'a Preset) -> Option<Store<'a>> {
        let source = preset.download.as_ref()?;
        let folder = preset.program.components().next()?;
        Some(Store {
            folder: self.data.join(LAYERS).join(folder),
            source,
            file: preset.inner_path(),
            with: preset.with.as_slice(),
        })
    }

    /// The layer with this name that the launcher can download.
    fn downloadable_layer(&self, name: &str) -> Result<(&Preset, Store<'_>)> {
        let mut presets = self.brand.game.start.layers().iter();
        let found = presets.find_map(|preset| {
            let store = self.layer_store(preset).filter(|_| preset.name == name)?;
            Some((preset, store))
        });
        found.ok_or_else(|| Problem::new(Code::LayerMissing, name))
    }

    /// What [`Self::download_layer`] would bring.
    pub async fn layer_offer(&self, name: &str) -> Result<Offer> {
        let (preset, store) = self.downloadable_layer(name)?;
        let release = store.source.find(Needed::default()).await.map_err(failed)?;
        Ok(offer(&preset.name, store.source, &release).await)
    }

    /// Downloads a layer from the site of its authors. Only after the player
    /// has agreed. Returns its program.
    pub async fn download_layer(
        &self,
        name: &str,
        on_progress: impl Fn(Progress),
    ) -> Result<PathBuf> {
        // A game that runs may use the files.
        let _game = self.game.try_lock().map_err(|_| Code::Busy)?;
        self.is_stopped.store(false, Ordering::Relaxed);
        let (preset, store) = self.downloadable_layer(name)?;
        let release = store.source.find(Needed::default()).await.map_err(failed)?;
        // The old version stays, and what it has written too.
        store.carry(release.version, &preset.keep).map_err(failed)?;
        let put = store.put(&release, &self.is_stopped, on_progress);
        let program = put.await.map_err(failed)?;
        // An update takes the place of the version that the player has chosen.
        let _files = self.files.lock().await;
        let mut settings = self.settings()?;
        if let Some(chosen) = &mut settings.layer
            && chosen.starts_with(&store.folder)
        {
            chosen.clone_from(&program);
            settings.write(&self.settings_path())?;
        }
        Ok(program)
    }

    /// The servers from the Hubs and those that the player has joined.
    pub async fn servers(&self) -> Result<List> {
        let round = self.round().await?;
        let _files = self.files.lock().await;
        // Looking around is possible without a player.
        let profile = self.profile().ok();
        let history = History::read(&self.history_path());
        let profile = profile.as_ref();
        let mut problem = round.problem;
        // Without the list, a server that nobody has approved could be on top.
        let choice = round.choice.unwrap_or_else(|| {
            let error = anyhow::anyhow!("the list of approved servers cannot be read");
            problem.get_or_insert_with(|| Problem::from_error(Code::NoHub, &error));
            Arc::new(Choice::Only(Vec::new()))
        });
        let found = &round.found;
        let mut servers =
            servers::list(&self.brand, &choice, &self.setup, profile, &history, found);
        let outside = servers::outside(&self.brand, &choice, &history, found, &round.outside);
        let projects = servers::projects(&found.catalog, &choice, &history, &servers);
        let mut known = known(profile, found);
        known.extend(outside.iter().map(|server| {
            // No node answers there, so the address is of no use here.
            let about = Known {
                address: None,
                game: server.game.clone(),
                compat: None,
            };
            (server.id.clone(), about)
        }));
        *self.known.lock().await = known;
        servers.extend(outside);
        Ok(List {
            servers,
            projects,
            asked: found.asked,
            problem,
        })
    }

    /// Asks the Hubs, or waits for the answer if they are being asked already.
    async fn round(&self) -> Result<Round> {
        let network = self.network()?;
        let called = Instant::now();
        let mut last = self.round.lock().await;
        if let Some(round) = &*last
            && round.ended >= called
        {
            return Ok(round.clone());
        }
        let kept = self.hubs.lock().await.take();
        let mut hubs = match kept {
            Some(hubs) => hubs,
            None => self.hubs_for(network, HUBS_FOR_LIST)?,
        };
        let game = match self.brand.game.ids().as_slice() {
            [game] => Some((*game).to_owned()),
            // One question is faster than one for each game.
            _ => None,
        };
        let question = Question::Servers(game);
        let (answer, choice, outside) = tokio::join!(
            hubs.ask(&question),
            self.choice(),
            outside::ask(&self.outside)
        );
        let (found, problem) = match answer {
            Ok(found) => {
                self.keep(hubs, found.asked).await;
                (found, None)
            }
            Err(error) => {
                let nothing = Found {
                    catalog: Catalog::default(),
                    identity: Vec::new(),
                    asked: 0,
                };
                (nothing, Some(Problem::from_error(Code::NoHub, &error)))
            }
        };
        let round = Round {
            ended: Instant::now(),
            found: Arc::new(found),
            choice: choice.map(Arc::new),
            outside: Arc::new(outside),
            problem,
        };
        *last = Some(round.clone());
        Ok(round)
    }

    /// Keeps Hubs that have answered. Sometimes looks for others first, but nobody
    /// waits for that.
    async fn keep(&self, mut hubs: Hubs, asked: usize) {
        // Those that stood in for the usual ones are looked for again when needed.
        let is_usual = asked <= self.brand.hubs.len().max(HUBS_FOR_LIST);
        let mut learned = self.learned.lock().await;
        if learned.is_some_and(|learned| learned.elapsed() < LEARN) {
            if is_usual {
                *self.hubs.lock().await = Some(hubs);
            }
            return;
        }
        *learned = Some(Instant::now());
        let engine = self.clone();
        tokio::spawn(async move {
            hubs.remember(Vec::new()).await;
            if is_usual {
                engine.hubs.lock().await.get_or_insert(hubs);
            }
        });
    }

    /// `None` if the owner has a list of approved servers, but it cannot be read.
    async fn choice(&self) -> Option<Choice> {
        let Some(approval) = &self.approval else {
            let own = &self.brand.servers;
            return Some(if own.is_empty() {
                Choice::All
            } else {
                Choice::Only(own.clone())
            });
        };
        approval.lock().await.list().await.map(Choice::Approved)
    }

    /// For a server or a whole project.
    pub async fn set_favourite(&self, server: &str, is_favourite: bool) -> Result<()> {
        parse_id(server).context(NO_ID)?;
        let _files = self.files.lock().await;
        self.change_history(|history| history.set_favourite(server, is_favourite))
    }

    /// A picture of the list as a `data:` address, by its SHA-256. `None` if
    /// nobody has it.
    pub async fn picture(&self, hash: &str) -> Result<Option<String>> {
        let mut bytes = [0; 32];
        hex::decode_to_slice(hash, &mut bytes).context("this is not a SHA-256")?;
        let picture = self.find_picture(PictureHash(bytes)).await?;
        Ok(picture.map(|picture| {
            let kind = picture.format().media_type();
            let text = BASE64_STANDARD.encode(picture.bytes());
            format!("data:{kind};base64,{text}")
        }))
    }

    async fn find_picture(&self, hash: PictureHash) -> Result<Option<Picture>> {
        let network = self.network()?;
        let shelf = match &self.approval {
            Some(approval) => Some(approval.lock().await.shelf()),
            None => None,
        };
        let read = |file: Option<Vec<u8>>| Picture::new(file?, Size::List).ok();
        if let Some(shelf) = &shelf
            && let Some(picture) = read(shelf.named(hash.0).await)
        {
            return Ok(Some(picture));
        }
        for address in &self.brand.hubs {
            let hub = HubClient::new(address.clone(), network);
            let asked = timeout(PICTURE_PATIENCE, hub.picture(hash, Size::List));
            if let Ok(Ok(Some(picture))) = asked.await {
                return Ok(Some(picture));
            }
        }
        // The Hubs forget what no server names, such as a picture from before a change.
        Ok(match shelf {
            Some(shelf) => read(shelf.beside(hash.0).await),
            None => None,
        })
    }

    /// How many players there were on all servers of this launcher. `None` if
    /// the brand names no history or it cannot be read.
    pub async fn history(&self) -> Option<Totals> {
        Some(self.charts().await?.totals())
    }

    /// The same for the last day of some servers together.
    pub async fn server_history(&self, servers: &[String]) -> Option<Series> {
        self.charts().await?.servers(servers)
    }

    async fn charts(&self) -> Option<Arc<Charts>> {
        let base = self.brand.history.as_ref()?;
        let mut kept = self.charts.lock().await;
        if let Some((read, charts)) = &*kept
            && read.elapsed() < KEPT
        {
            return charts.clone();
        }
        let charts = charts::read(base, &self.brand.game.ids()).await;
        // A failure counts too, or every server would ask again.
        let charts = charts
            .inspect_err(|error| eprintln!("no history: {error:#}"))
            .ok()
            .map(Arc::new);
        *kept = Some((Instant::now(), charts.clone()));
        charts
    }

    /// How long a server of the last list takes to answer, in milliseconds.
    /// `None` if it does not. The server sees the address of the player.
    pub async fn ping(&self, server: &str) -> Result<Option<u64>> {
        let known = self.known.lock().await.get(server).cloned();
        let Some((host, port)) = known.and_then(|known| known.address) else {
            return Ok(None);
        };
        let answer = async {
            let addresses = resolve(&host, port, &self.brand.allow_networks).await?;
            let start = Instant::now();
            // The operating system answers, so a busy node does not matter.
            TcpStream::connect(addresses.as_slice()).await?;
            anyhow::Ok(start.elapsed())
        };
        let took = timeout(PING_PATIENCE, answer).await;
        let took = took.ok().and_then(Result::ok);
        Ok(took.map(|took| took.as_millis().max(1) as u64))
    }

    /// Signs in to a server and starts the game. Without a server, the player
    /// chooses one in the game, if the brand has a starter for that.
    /// `accept_unknown` is the decision of the player to try a server that may
    /// not fit. `client` names the module for a game without a server. For a
    /// game that the launcher starts itself, this returns when the game ends.
    pub async fn play(
        &self,
        server: Option<&str>,
        client: Option<&str>,
        accept_unknown: bool,
        on_stage: impl Fn(Stage),
    ) -> Result<()> {
        let known = server.map(|id| parse_id(id).context(NO_ID)).transpose()?;
        let _game = self.game.try_lock().map_err(|_| Code::Busy)?;
        let files = self.files.lock().await;
        let settings = self.settings()?;
        let nickname = &settings.nickname;
        play::check_nickname(nickname)?;
        let mut profile = self.signing_profile()?;
        // Whoever has no game does not have to visit the server.
        let game = self.games(&settings).into_iter().next();
        let game = game.map(|game| game.directory);
        let layers = self.layer_programs(&settings);
        let places = Places::new(&self.program, &settings, game.as_deref(), &layers);
        let client = self.client_for(server, client).await?;
        let file = match client {
            Some(client) => {
                let needed = self.needed(server, client).await;
                Some(self.client_file(client, &settings, needed)?)
            }
            None => None,
        };
        let others = self.brand.game.start.clients().iter();
        let others = others.filter(|other| client.is_some_and(|client| client.name != other.name));
        let others = others.map(|other| {
            let file = self.client_files(other, &settings).into_iter().next();
            (other, file)
        });
        let wish = Wish {
            nickname,
            server,
            client: client.zip(file.as_deref()),
            others: others.collect(),
            approved: self.approval.is_some().then(|| self.data.join(APPROVED)),
        };
        let ready = play::prepare(&self.brand, &places, &wish)?;
        let prepared = match ready {
            Ready::Starter(command) => {
                // The player can look at the list while the game runs.
                drop(files);
                return self.play_with_starter(command, server, on_stage).await;
            }
            Ready::Program(prepared) => Some(prepared),
            Ready::SanAndreas => None,
        };
        let (id, server) = server.zip(known).context(NO_ID)?;
        on_stage(Stage::SigningIn);
        let mut hubs = self.hubs()?;
        let visited = self.visit(&mut profile, &mut hubs, id, nickname, accept_unknown);
        let visited = visited.await?;
        on_stage(Stage::Starting);
        match prepared {
            Some(prepared) => {
                hubs.remember(visited.joined.hubs).await;
                let language = settings.language.as_deref();
                let visit = game_visit(&profile, server, hubs.allowed(), Some(nickname), language);
                let visit = visit.await?;
                drop(files);
                play::run(prepared, visit, Arc::new(self.clone()), on_stage).await
            }
            None => {
                play::start_san_andreas(&visited, &hubs, game.as_deref()).await?;
                hubs.remember(visited.joined.hubs).await;
                Ok(())
            }
        }
    }

    async fn play_with_starter(
        &self,
        command: Command,
        server: Option<&str>,
        on_stage: impl Fn(Stage),
    ) -> Result<()> {
        let running = starter::start(command, &on_stage).await;
        if let Some(server) = server {
            let _files = self.files.lock().await;
            self.remember(server, running.as_ref().err())?;
        }
        running?.finish().await
    }

    /// Keeps whether the server has let the player in.
    fn remember(&self, server: &str, problem: Option<&Problem>) -> Result<()> {
        let now = system_clock();
        match problem {
            None => self.change_history(|history| history.admitted(server, now)),
            Some(problem) if problem.code == Code::Refused => {
                self.change_history(|history| history.refused(server, &problem.detail, now))
            }
            Some(_) => Ok(()),
        }
    }

    /// Signs in, remembers how it went, and refuses a game that does not fit.
    async fn visit(
        &self,
        profile: &mut Profile,
        hubs: &mut Hubs,
        id: &str,
        nickname: &str,
        accept_unknown: bool,
    ) -> Result<Visited> {
        let server = parse_id(id).context(NO_ID)?;
        let visited = play::sign_in(profile, hubs, server, nickname).await;
        self.remember(id, visited.as_ref().err())?;
        let visited = visited?;
        let accept_unknown = accept_unknown || !self.has_setup;
        play::check_fit(&self.brand, &self.setup, &visited, accept_unknown)?;
        Ok(visited)
    }

    /// For a game that moves to another server. It follows the rules of
    /// [`Self::play`], and nobody is there to accept a server that may not fit.
    async fn visit_from_game(&self, server: SubjectId) -> Result<Visit> {
        let id = hex::encode(server.0);
        let _files = self.files.lock().await;
        let settings = self.settings()?;
        let nickname = &settings.nickname;
        play::check_nickname(nickname)?;
        let mut profile = self.signing_profile()?;
        let mut hubs = self.hubs()?;
        let visited = self.visit(&mut profile, &mut hubs, &id, nickname, false);
        let visited = visited.await?;
        hubs.remember(visited.joined.hubs).await;
        let language = settings.language.as_deref();
        let visit = game_visit(&profile, server, hubs.allowed(), Some(nickname), language);
        Ok(visit.await?)
    }

    fn network(&self) -> Result<Network> {
        Ok(self.brand.network.ok_or(Code::NotConfigured)?)
    }

    fn hubs(&self) -> Result<Hubs> {
        self.hubs_for(self.network()?, HUBS)
    }

    fn hubs_for(&self, network: Network, wanted: usize) -> Result<Hubs> {
        let choice = HubChoice {
            named: self.brand.hubs.clone(),
            wanted,
            list: HubList::open(&self.data.join("hubs.txt"))?,
            allowed: self.brand.allow_networks.clone(),
        };
        Ok(Hubs::new(choice, network, |note| eprintln!("{note}")))
    }

    fn profile(&self) -> Result<Profile> {
        let path = self.profile_path();
        if !path.exists() {
            return Err(Code::NoPlayer.into());
        }
        Profile::open_protected(&path, protection::of_this_system())
            .map_err(|error| Problem::from_error(Code::PlayerUnreadable, &error))
    }

    fn settings(&self) -> Result<Settings> {
        let mut settings = Settings::read(&self.settings_path())?;
        if settings.nickname.is_empty() && self.brand.game.start == Start::SanAndreas {
            settings.nickname = usual_nickname().unwrap_or_default();
        }
        Ok(settings)
    }

    fn change_history(&self, change: impl FnOnce(&mut History)) -> Result<()> {
        let path = self.history_path();
        let mut history = History::read(&path);
        change(&mut history);
        Ok(history.write(&path)?)
    }

    fn history_path(&self) -> PathBuf {
        self.data.join("history.json")
    }

    fn profile_path(&self) -> PathBuf {
        self.data.join("player.profile")
    }

    fn settings_path(&self) -> PathBuf {
        self.data.join("settings.json")
    }
}

/// For a file that a Hub may have.
fn ask_hub(
    hub: &HubAddress,
    network: Network,
    file: &'static str,
    question: &'static [(&'static str, &'static str)],
) -> Ask {
    let hub = Arc::new(HubConnector::new(hub.clone(), network));
    Arc::new(move || {
        let hub = hub.clone();
        Box::pin(async move { hub.get(file, question).await.ok()? })
    })
}

async fn offer(name: &str, source: &Source, release: &Release) -> Offer {
    Offer {
        name: name.into(),
        version: source.label(release.version),
        site: source.site().into(),
        size: release.size().await,
        is_signed: source.is_signed(),
    }
}

fn failed(error: anyhow::Error) -> Problem {
    Problem::from_error(Code::DownloadFailed, &error)
}

/// Whether this is the file, whatever its letters look like.
fn ends_with(path: &Path, file: &Path) -> bool {
    let depth = file.components().count();
    let mut parts: Vec<_> = path.components().rev().take(depth).collect();
    parts.reverse();
    let mut pairs = parts.iter().zip(file.components());
    parts.len() == depth && pairs.all(|(one, other)| one.as_os_str().eq_ignore_ascii_case(other))
}

struct Used {
    keeper: Keeper,
    has_words: bool,
    /// The service had no player before, and the launcher had none either.
    is_new: bool,
}

/// Opens the window and waits until it is closed. `secret` is the player that
/// the launcher has held until now.
fn use_window(
    service: &dyn Service,
    network: Network,
    language: Option<String>,
    secret: Option<Entropy>,
) -> Result<Used> {
    let keeper = service.keeper(network)?;
    let before = keeper.look(None);
    let window = service.open_window(&Wanted {
        network,
        language,
        install: before.is_err(),
        is_move: secret.is_some(),
    })?;
    let has_words = loop {
        if let Some(has_words) = window.wait(LOOK)? {
            break has_words;
        }
        // The window may put the service in first, and the service forgets
        // offers when it stops. So this asks as long as the window is open.
        if let Some(secret) = &secret
            && matches!(keeper.look(None), Ok(State::Nothing))
        {
            let _ = keeper.offer(secret);
        }
    };
    let is_new = secret.is_none() && !matches!(before, Ok(State::Player));
    Ok(Used {
        keeper,
        has_words,
        is_new,
    })
}

/// What the launcher needs to know about a server of the list.
#[derive(Clone)]
struct Known {
    address: Option<(String, u16)>,
    game: String,
    /// What the server needs from the game of a player.
    compat: Option<Descriptor>,
}

/// What the Hubs say, and otherwise what is known from the last visit.
fn known(profile: Option<&Profile>, found: &Found) -> HashMap<String, Known> {
    let saved = profile.iter().flat_map(|profile| profile.servers());
    let saved = saved.map(|(id, server)| {
        let said = server.announcement();
        let said = said.map(|said| (said.game, said.compat));
        (id, server.endpoints(), said.unwrap_or_default())
    });
    let listed = found.catalog.servers.iter().map(|server| {
        let said = &server.announcement;
        let about = (said.game.clone(), said.compat.clone());
        (server.id, said.endpoints.clone(), about)
    });
    let known = saved.chain(listed).map(|(id, endpoints, (game, compat))| {
        let known = Known {
            address: sign_in_address(&endpoints),
            game,
            compat,
        };
        (hex::encode(id.0), known)
    });
    known.collect()
}

/// A game that the launcher has started may show the list and change the
/// server. It gets what the window gets, and no more.
impl Guide for Engine {
    fn servers(&self) -> Later<'_, Vec<Listed>> {
        Box::pin(async move {
            let list = self.servers().await?;
            Ok(list.servers.into_iter().map(listed).collect())
        })
    }

    fn visit(&self, server: SubjectId) -> Later<'_, Visit> {
        Box::pin(async move { Ok(self.visit_from_game(server).await?) })
    }
}

fn listed(server: servers::Server) -> Listed {
    Listed {
        server_id: server.id,
        name: server.name,
        players: server.players,
        max_players: server.max_players,
        queue: server.queue,
        languages: server.languages,
        mode: server.mode,
        summary: server.summary,
        picture: server.picture,
        fit: match server.fit {
            Fit::Yes => "yes",
            Fit::No => "no",
            Fit::Unknown => "unknown",
        },
        reasons: server.reasons,
        // The launcher knows only what the server said, not when it ends.
        ban: server.ban.map(|ban| Banned {
            reason: ban.text,
            expires: None,
        }),
        is_favourite: server.is_favourite,
        is_current: false,
    }
}
