//! The player in the hands of the service. A stand-in takes the place of the
//! service and of the window, with the files that the real service has.

use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crustline_chip::keeper::{Caller, Keeper, State, Vault};
use crustline_core::phrase::Entropy;
use crustline_core::record::Network;
use opentrack_launcher_engine::{
    Code, Engine, PlayerState, Problem, Service, Settings, Wanted, Window,
};
use serde_json::json;
use tempfile::TempDir;

const NETWORK: &str = "0011223344556677";
const NET: Network = Network([0x00, 0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77]);

/// What the player does in the window. Returns whether they have the words.
type Work = Box<dyn FnOnce(&Keeper) -> bool + Send>;

struct StandIn {
    vault: Arc<Vault>,
    is_installed: Arc<AtomicBool>,
    has_chip: AtomicBool,
    work: Mutex<Option<Work>>,
    wanted: Mutex<Vec<Wanted>>,
}

fn ask(vault: &Arc<Vault>, is_installed: &Arc<AtomicBool>, is_administrator: bool) -> Keeper {
    let (vault, is_installed) = (Arc::clone(vault), Arc::clone(is_installed));
    let caller = Caller {
        person: "S-1-5-21-1".into(),
        is_administrator,
    };
    let answer = move |request: &[u8]| {
        anyhow::ensure!(is_installed.load(Ordering::SeqCst), "it does not run");
        Ok(vault.answer(&caller, request, 1_800_000_000_000))
    };
    Keeper::new(NET, Box::new(answer))
}

impl Service for StandIn {
    fn keeper(&self, network: Network) -> anyhow::Result<Keeper> {
        assert_eq!(network, NET);
        Ok(ask(&self.vault, &self.is_installed, false))
    }

    fn open_window(&self, wanted: &Wanted) -> Result<Box<dyn Window>, Problem> {
        self.wanted.lock().unwrap().push(wanted.clone());
        let work = self.work.lock().unwrap().take();
        let work = work.ok_or(Code::Declined)?;
        if wanted.install {
            self.is_installed.store(true, Ordering::SeqCst);
        }
        Ok(Box::new(Open {
            keeper: ask(&self.vault, &self.is_installed, true),
            is_move: wanted.is_move,
            work: Mutex::new(Some(work)),
        }))
    }

    fn has_chip(&self) -> bool {
        self.has_chip.load(Ordering::SeqCst)
    }
}

struct Open {
    keeper: Keeper,
    is_move: bool,
    work: Mutex<Option<Work>>,
}

impl Window for Open {
    fn wait(&self, _: Duration) -> anyhow::Result<Option<bool>> {
        // As the real window, this one waits for the player of the launcher.
        if self.is_move && self.keeper.look(None)? == State::Nothing {
            return Ok(None);
        }
        let work = self.work.lock().unwrap().take().unwrap();
        Ok(Some(work(&self.keeper)))
    }
}

struct World {
    directory: TempDir,
    service: Arc<StandIn>,
    engine: Engine,
}

impl World {
    fn new() -> Self {
        let directory = tempfile::tempdir().unwrap();
        let service = Arc::new(StandIn {
            vault: Arc::new(Vault::new(directory.path().into())),
            is_installed: Arc::default(),
            has_chip: AtomicBool::new(true),
            work: Mutex::default(),
            wanted: Mutex::default(),
        });
        let path = directory.path();
        let brand = json!({
            "name": "Example", "id": "com.example.launcher", "network": NETWORK,
            "game": { "id": "org.example.game", "start": { "kind": "program", "program": "game" } },
        });
        fs::write(path.join("brand.json"), brand.to_string()).unwrap();
        let shared: Arc<dyn Service> = service.clone();
        let engine = Engine::open_with(path, path, &path.join("data"), Some(shared)).unwrap();
        Self {
            directory,
            service,
            engine,
        }
    }

    async fn state(&self) -> PlayerState {
        let player = self.engine.player().await.unwrap();
        assert!(player.in_service);
        player.state
    }

    async fn open(&self, work: impl FnOnce(&Keeper) -> bool + Send + 'static) -> Result<(), Code> {
        *self.service.work.lock().unwrap() = Some(Box::new(work));
        let opened = self.engine.open_words().await;
        opened.map_err(|problem| problem.code)
    }

    fn wanted(&self) -> (bool, bool) {
        let wanted = self.service.wanted.lock().unwrap();
        let last = wanted.last().unwrap();
        (last.install, last.is_move)
    }

    fn profile(&self) -> std::path::PathBuf {
        let data = self.directory.path().join("data/com.example.launcher");
        data.join("player.profile")
    }

    async fn is_saved(&self) -> bool {
        self.engine.player().await.unwrap().settings.phrase_saved
    }

    async fn play(&self) -> Code {
        let server = "05".repeat(32);
        let played = self.engine.play(Some(&server), None, false, |_| {}).await;
        played.unwrap_err().code
    }
}

fn holds(file: &Path, secret: [u8; 32]) -> bool {
    let bytes = fs::read(file).unwrap();
    bytes.windows(32).any(|part| part == secret)
}

#[tokio::test]
async fn a_new_player_is_made_in_the_window_and_never_reaches_the_launcher() {
    let world = World::new();
    assert_eq!(world.state().await, PlayerState::Missing);
    // The player says no to Windows.
    let declined = world.engine.open_words().await.unwrap_err();
    assert_eq!(declined.code, Code::Declined);
    // They close the window without a player.
    assert_eq!(world.open(|_| false).await, Err(Code::NoPlayer));
    assert_eq!(world.wanted(), (true, false));

    let secret = [7; 32];
    let made = world.open(move |window| {
        window.restore(None, &Entropy::new(secret)).unwrap();
        false
    });
    made.await.unwrap();
    assert_eq!(world.wanted(), (false, false), "the service runs already");
    assert_eq!(world.state().await, PlayerState::Ready);
    assert!(!holds(&world.profile(), secret));
    assert!(!world.is_saved().await);

    world.open(|_| true).await.unwrap();
    assert!(world.is_saved().await);
    // Looking at the words again does not undo that.
    world.open(|_| false).await.unwrap();
    assert!(world.is_saved().await);
}

#[tokio::test]
async fn a_player_of_another_launcher_is_used_and_needs_the_chip() {
    let world = World::new();
    world.service.is_installed.store(true, Ordering::SeqCst);
    world.service.keeper(NET).unwrap().create().unwrap();
    assert_eq!(world.state().await, PlayerState::Ready);
    let settings = Settings {
        nickname: "Alex_Rivers".into(),
        ..Settings::default()
    };
    world.engine.change_settings(&settings).await.unwrap();
    // It gets as far as looking for the game.
    assert_eq!(world.play().await, Code::GameMissing);
    assert!(world.profile().exists());

    world.service.has_chip.store(false, Ordering::SeqCst);
    assert!(!world.engine.player().await.unwrap().has_chip);
    assert_eq!(world.play().await, Code::DeviceRequired);

    world.service.has_chip.store(true, Ordering::SeqCst);
    world.service.is_installed.store(false, Ordering::SeqCst);
    assert_eq!(world.state().await, PlayerState::Missing);
    assert_eq!(world.play().await, Code::ServiceMissing);
}

/// On Windows, the old file is encrypted in a way that only the launcher knows.
#[cfg(not(windows))]
mod from_before {
    use crustline_chip::keeper::Player as _;
    use crustline_client::profile::{Profile, SavedServer};
    use crustline_core::record::SubjectId;

    use super::*;

    const SERVER: SubjectId = SubjectId([5; 32]);

    /// A launcher from before, with a player and a server that it has joined.
    fn with_old_player(secret: [u8; 32]) -> World {
        let world = World::new();
        let mut profile = Profile::create(&world.profile(), NET, Entropy::new(secret)).unwrap();
        let server = SavedServer {
            identity: Vec::new(),
            announcement: vec![3],
        };
        profile.remember(SERVER, server).unwrap();
        world
    }

    #[tokio::test]
    async fn an_old_player_moves_with_accounts_and_servers() {
        let secret = [7; 32];
        let world = with_old_player(secret);
        assert_eq!(world.state().await, PlayerState::Unmoved);
        let settings = Settings {
            nickname: "Alex_Rivers".into(),
            ..Settings::default()
        };
        world.engine.change_settings(&settings).await.unwrap();
        world.service.is_installed.store(true, Ordering::SeqCst);
        assert_eq!(world.play().await, Code::NotMoved);
        world.service.is_installed.store(false, Ordering::SeqCst);

        let moved = world.open(|window| {
            window.accept(None).unwrap();
            false
        });
        moved.await.unwrap();
        assert_eq!(world.wanted(), (true, true));
        assert_eq!(world.state().await, PlayerState::Ready);
        assert!(!holds(&world.profile(), secret));
        let profile = Profile::open(&world.profile()).unwrap();
        assert!(profile.secret().is_none());
        assert_eq!(profile.servers().count(), 1);
        let keeper = world.service.keeper(NET).unwrap();
        let key = Entropy::new(secret).key(SERVER).unwrap();
        assert_eq!(keeper.key(SERVER).unwrap(), key);
    }

    #[tokio::test]
    async fn an_old_player_is_kept_if_the_service_has_another() {
        let secret = [7; 32];
        let world = with_old_player(secret);
        let other = world.open(|window| {
            // Another launcher was faster.
            window.restore(None, &Entropy::new([8; 32])).unwrap();
            false
        });
        assert_eq!(other.await, Err(Code::OtherPlayer));
        assert_eq!(world.state().await, PlayerState::Unmoved);
        assert!(holds(&world.profile(), secret));

        // They remove that one, and the launcher offers its own.
        let moved = world.open(|window| {
            window.forget(None).unwrap();
            false
        });
        assert_eq!(moved.await, Err(Code::NoPlayer));
        let moved = world.open(|window| {
            window.accept(None).unwrap();
            true
        });
        moved.await.unwrap();
        assert_eq!(world.state().await, PlayerState::Ready);
        assert!(!holds(&world.profile(), secret));
    }
}
