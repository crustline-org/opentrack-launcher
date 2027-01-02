//! The launcher in a network of real programs: a Hub, a node and a game.
//!
//! `CRUSTLINE_PROGRAMS` names the folder with `crustline-hub` and `crustd`,
//! built from the revision of crustline-core that Cargo.toml names. The game is
//! a shell script, so these tests need Linux and curl.
#![cfg(target_os = "linux")]

use std::cell::RefCell;
use std::fs;
use std::net::TcpListener;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use opentrack_launcher_engine::{Code, Engine, Fit, List, Settings, Stage};
use p256::ecdsa::signature::Signer as _;
use p256::ecdsa::{Signature, SigningKey};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tempfile::TempDir;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

const NETWORK: &str = "0011223344556677";
const GAME: &str = "org.example.game";
const PATIENCE: Duration = Duration::from_secs(30);
/// Any file that is small enough for a list.
const PICTURE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../src-tauri/icons/32x32.png"
);

/// A folder of its own for each program, which ends with the test.
struct Machine {
    directory: TempDir,
    process: Option<Child>,
}

impl Machine {
    fn new() -> Self {
        Self {
            directory: tempfile::tempdir().unwrap(),
            process: None,
        }
    }

    fn command(&self, program: &str, arguments: &[&str]) -> Command {
        let programs = std::env::var_os("CRUSTLINE_PROGRAMS")
            .expect("CRUSTLINE_PROGRAMS names the folder with crustline-hub and crustd");
        let mut command = Command::new(Path::new(&programs).join(program));
        command
            .args(arguments)
            .current_dir(self.directory.path())
            .stdin(Stdio::null());
        command
    }

    fn run(&self, program: &str, arguments: &[&str]) -> String {
        let output = self.command(program, arguments).output().unwrap();
        assert!(
            output.status.success(),
            "{program} {arguments:?}: {output:?}"
        );
        String::from_utf8(output.stdout).unwrap()
    }

    fn start(&mut self, program: &str, arguments: &[&str]) {
        let mut command = self.command(program, arguments);
        command.stdout(Stdio::null()).stderr(Stdio::null());
        self.process = Some(command.spawn().unwrap());
    }

    fn stop(&mut self) {
        if let Some(mut process) = self.process.take() {
            process.kill().unwrap();
            process.wait().unwrap();
        }
    }
}

impl Drop for Machine {
    fn drop(&mut self) {
        self.stop();
    }
}

fn free_port() -> u16 {
    let probe = TcpListener::bind("127.0.0.1:0").unwrap();
    probe.local_addr().unwrap().port()
}

fn id_in(text: &str) -> String {
    let mut words = text.split(|c: char| !c.is_ascii_alphanumeric());
    words.find(|word| word.len() == 64).unwrap().into()
}

struct World {
    hub: Machine,
    node: Machine,
    server: String,
    launcher: TempDir,
}

impl World {
    /// A Hub with one server, and a folder with a launcher and its game.
    fn start(script: &str) -> Self {
        let mut hub = Machine::new();
        let hub_id = id_in(&hub.run("crustline-hub", &["init", "--network", NETWORK]));
        let address = format!("127.0.0.1:{}", free_port());
        hub.start("crustline-hub", &["--listen", &address]);
        let hub_address = format!("https://{address}#{hub_id}");

        let mut node = Machine::new();
        node.run("crustd", &["init", "--network", NETWORK]);
        let server = id_in(&node.run("crustd", &["id"]));
        let listen = format!("127.0.0.1:{}", free_port());
        #[rustfmt::skip]
        node.start("crustd", &[
            "run", "--hub", &hub_address, "--name", "Driftline \u{202e}Roleplay", "--game", GAME,
            "--address", "127.0.0.1:27015", "--listen", &listen,
            "--language", "en", "--language", "de", "--mode", "Roleplay", "--picture", PICTURE,
        ]);

        let launcher = tempfile::tempdir().unwrap();
        let game = launcher.path().join("game");
        fs::create_dir(&game).unwrap();
        let program = game.join("start.sh");
        fs::write(&program, format!("#!/bin/sh\n{script}\n")).unwrap();
        fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
        let world = Self {
            hub,
            node,
            server,
            launcher,
        };
        world.brand(&json!({
            "name": "Example", "id": "com.example.launcher",
            "network": NETWORK, "hubs": [hub_address], "allow_networks": ["127.0.0.0/8"],
            "game": { "id": GAME, "start": {
                "kind": "program", "program": "start.sh", "arguments": ["one", "two"],
                "directory": "game",
            } },
        }));
        world
    }

    fn brand(&self, brand: &Value) {
        let directory = self.launcher.path().join("brand");
        fs::create_dir_all(&directory).unwrap();
        fs::write(directory.join("brand.json"), brand.to_string()).unwrap();
    }

    fn engine(&self) -> Engine {
        let path = self.launcher.path();
        Engine::open(&path.join("brand"), path, &path.join("data")).unwrap()
    }

    fn game(&self, file: &str) -> PathBuf {
        self.launcher.path().join("game").join(file)
    }
}

async fn choose_nickname(engine: &Engine) {
    let settings = Settings {
        nickname: "Alex_Rivers".into(),
        language: Some("ru".into()),
        ..Settings::default()
    };
    engine.change_settings(&settings).await.unwrap();
}

async fn wait_for_servers(engine: &Engine) -> List {
    let start = Instant::now();
    loop {
        let list = engine.servers().await.unwrap();
        if !list.servers.is_empty() {
            return list;
        }
        assert!(start.elapsed() < PATIENCE, "{:?}", list.problem);
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

#[tokio::test]
#[ignore = "needs CRUSTLINE_PROGRAMS"]
async fn a_new_player_finds_a_server_and_plays_there_later_without_a_hub() {
    let script = r#"
        pwd > folder; echo "$@" > arguments
        address=${CRUSTLINE_SESSION%%/*}; secret=${CRUSTLINE_SESSION#*/}
        ask() { curl --silent -H "Authorization: Bearer $secret" "$@"; }
        ask --fail "http://$address/game/v1/info" > about
        ask --fail "http://$address/game/v1/servers" > servers
        id=$(sed 's/.*"server_id":"\([0-9a-f]*\)".*/\1/' about)
        ask --json "{\"server_id\":\"$id\"}" "http://$address/game/v1/choose" > moved
        other=$(printf %064d 0)
        ask --json "{\"server_id\":\"$other\"}" "http://$address/game/v1/choose" > refused
    "#;
    let mut world = World::start(script);
    let engine = world.engine();
    let list = wait_for_servers(&engine).await;
    let [server] = list.servers.as_slice() else {
        panic!("{list:?}");
    };
    assert_eq!(server.id, world.server);
    assert_eq!(server.name, "Driftline Roleplay");
    assert_eq!((server.hubs, list.asked), (1, 1));
    assert_eq!((server.is_saved, server.fit), (false, Fit::Unknown));
    assert_eq!(server.languages, ["en", "de"]);
    assert_eq!(server.mode.as_deref(), Some("Roleplay"));
    assert!(engine.ping(&server.id).await.unwrap().is_some());
    assert_eq!((server.is_favourite, server.played), (false, None));
    engine.set_favourite(&server.id, true).await.unwrap();

    let without_player = engine.play(Some(&world.server), None, false, |_| {}).await;
    assert_eq!(without_player.unwrap_err().code, Code::WrongNickname);
    choose_nickname(&engine).await;
    let without_player = engine.play(Some(&world.server), None, false, |_| {}).await;
    assert_eq!(without_player.unwrap_err().code, Code::NoPlayer);

    engine.create_player().await.unwrap();
    let stages = RefCell::new(Vec::new());
    let played = engine.play(Some(&world.server), None, false, |stage| {
        stages.borrow_mut().push(stage)
    });
    played.await.unwrap();
    assert_eq!(
        stages.into_inner(),
        [Stage::SigningIn, Stage::Starting, Stage::Running]
    );
    assert_eq!(
        fs::read_to_string(world.game("arguments")).unwrap(),
        "one two\n"
    );
    let folder = fs::read_to_string(world.game("folder")).unwrap();
    assert_eq!(Path::new(folder.trim()), world.game(""));
    let about: Value = serde_json::from_slice(&fs::read(world.game("about")).unwrap()).unwrap();
    assert_eq!(about["nickname"], "Alex_Rivers");
    assert_eq!(about["server_id"], world.server);
    assert_eq!(about["language"], "ru");
    // The game sees the list of the launcher and can move inside it only.
    let read = |file: &str| -> Value {
        serde_json::from_slice(&fs::read(world.game(file)).unwrap()).unwrap()
    };
    let servers = read("servers");
    let [listed] = servers["servers"].as_array().unwrap().as_slice() else {
        panic!("{servers}");
    };
    assert_eq!(listed["server_id"], world.server);
    assert_eq!(listed["name"], "Driftline Roleplay");
    assert_eq!(
        (&listed["is_current"], &listed["is_favourite"]),
        (&json!(true), &json!(true))
    );
    assert_eq!(read("moved"), about);
    assert_eq!(read("refused")["error"], "refused");

    world.hub.stop();
    let list = engine.servers().await.unwrap();
    assert_eq!(list.problem.unwrap().code, Code::NoHub);
    assert_eq!(list.servers.len(), 1);
    assert_eq!(
        (list.servers[0].is_saved, list.servers[0].players),
        (true, None)
    );
    assert!(list.servers[0].is_favourite && list.servers[0].played.is_some());
    engine
        .play(Some(&world.server), None, false, |_| {})
        .await
        .unwrap();

    world.node.stop();
    let error = engine
        .play(Some(&world.server), None, false, |_| {})
        .await
        .unwrap_err();
    assert_eq!(error.code, Code::Unreachable);
    assert_eq!(engine.ping(&world.server).await.unwrap(), None);
}

/// A list as `crust-release approve` makes it, and the key for it.
fn approved(version: u64, server: Value) -> (String, String) {
    let signed = json!({ "network": NETWORK, "version": version, "servers": [server] });
    sign_list(&signed)
}

fn sign_list(signed: &Value) -> (String, String) {
    let key = SigningKey::from_slice(&[7; 32]).unwrap();
    let signed = signed.to_string();
    let message = format!("opentrack approved servers v1\n{signed}");
    let signature: Signature = key.sign(message.as_bytes());
    let file = json!({ "signed": signed, "signature": hex::encode(signature.to_der()) });
    let key = key.verifying_key().to_encoded_point(true);
    (file.to_string(), hex::encode(key))
}

#[tokio::test]
#[ignore = "needs CRUSTLINE_PROGRAMS"]
async fn only_approved_servers_are_shown() {
    let world = World::start("true");
    wait_for_servers(&world.engine()).await;
    let folder = world.launcher.path().join("brand");
    let brand = fs::read(folder.join("brand.json")).unwrap();
    let mut brand: Value = serde_json::from_slice(&brand).unwrap();
    let (other, key) = approved(1, json!({ "id": "07".repeat(32) }));
    brand["approved"] = json!({ "from": [], "keys": [key], "file": "approved.json" });
    world.brand(&brand);

    let list = world.engine().servers().await.unwrap();
    assert!(list.servers.is_empty() && list.problem.is_some());

    fs::write(folder.join("approved.json"), other).unwrap();
    let list = world.engine().servers().await.unwrap();
    assert!(list.servers.is_empty() && list.problem.is_none());

    let sign = |version, server| {
        fs::write(folder.join("approved.json"), approved(version, server).0).unwrap();
    };
    sign(2, json!({ "id": world.server }));
    let list = world.engine().servers().await.unwrap();
    assert_eq!(list.servers[0].id, world.server);
    let (game, own) = (&list.servers[0].game.clone(), &list.servers[0].name.clone());
    assert_ne!(own, "Approved");

    let cards = json!([{ "game": game, "name": "Approved", "summary": "By us" }]);
    sign(3, json!({ "id": world.server, "cards": cards }));
    let list = world.engine().servers().await.unwrap();
    assert_eq!(list.servers[0].name, "Approved");
    assert_eq!(list.servers[0].summary.as_deref(), Some("By us"));
    assert!(list.servers[0].players.is_some());

    // An open list also shows a server that it does not name, unless it is refused.
    let open = |version, refused: &[&str]| {
        let list = json!({
            "network": NETWORK, "version": version, "open": true,
            "refused": refused, "servers": [],
        });
        fs::write(folder.join("approved.json"), sign_list(&list).0).unwrap();
    };
    open(4, &[]);
    let list = world.engine().servers().await.unwrap();
    assert_eq!(&list.servers[0].name, own);
    assert_eq!(list.servers[0].picture, None);
    open(5, &[&world.server]);
    assert!(world.engine().servers().await.unwrap().servers.is_empty());

    // The picture comes from the Hub once the list names it.
    let picture = hex::encode(Sha256::digest(fs::read(PICTURE).unwrap()));
    let cards = json!([{ "game": game, "picture": picture }]);
    sign(6, json!({ "id": world.server, "cards": cards }));
    let engine = world.engine();
    let list = engine.servers().await.unwrap();
    assert_eq!(list.servers[0].picture.as_ref(), Some(&picture));
    let shown = engine.picture(&picture).await.unwrap().unwrap();
    assert!(shown.starts_with("data:image/png;base64,"));
}

#[tokio::test]
#[ignore = "needs CRUSTLINE_PROGRAMS"]
async fn problems_with_the_game_are_told_apart() {
    let world = World::start("exit 3");
    let engine = world.engine();
    wait_for_servers(&engine).await;
    choose_nickname(&engine).await;
    engine.create_player().await.unwrap();
    let error = engine
        .play(Some(&world.server), None, false, |_| {})
        .await
        .unwrap_err();
    assert_eq!(error.code, Code::GameFailed);
    fs::remove_file(world.game("start.sh")).unwrap();
    let error = engine
        .play(Some(&world.server), None, false, |_| {})
        .await
        .unwrap_err();
    assert_eq!(error.code, Code::GameMissing);
}

#[tokio::test]
#[ignore = "needs CRUSTLINE_PROGRAMS"]
async fn a_game_starts_in_the_layer_that_the_player_has_chosen() {
    let world = World::start("exit 9");
    let path = world.launcher.path();
    let mut brand: Value =
        serde_json::from_slice(&fs::read(path.join("brand/brand.json")).unwrap()).unwrap();
    brand["game"]["start"] = json!({
        "kind": "layer", "program": "title.bin", "module": "module/owner.so",
        "environment": { "OWNER_TITLE": "{game}" },
        "layers": [{
            "name": "Layer", "program": "Layer/bin/layer", "unpacked": true,
            "arguments": ["run", "{game}"], "modules_variable": "LAYER_MODULES",
        }],
    });
    world.brand(&brand);
    let engine = world.engine();
    choose_nickname(&engine).await;
    engine.create_player().await.unwrap();
    let play = || engine.play(Some(&world.server), None, false, |_| {});
    assert_eq!(play().await.unwrap_err().code, Code::LayerMissing);

    let layer = path.join("tools/layer-2.0/bin/layer");
    fs::create_dir_all(layer.parent().unwrap()).unwrap();
    let script = r#"#!/bin/sh
        printf '%s\n' "$@" "$OWNER_TITLE" "$LAYER_MODULES" "${CRUSTLINE_SESSION:+session}" > seen
    "#;
    fs::write(&layer, script).unwrap();
    fs::set_permissions(&layer, fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(play().await.unwrap_err().code, Code::LayerMissing);
    let mut settings = engine.player().await.unwrap().settings;
    settings.added_layers = vec![layer.clone()];
    settings.game_directory = Some(world.game(""));
    engine.change_settings(&settings).await.unwrap();
    let layers = engine.installed(false).await.unwrap().layers;
    assert_eq!((layers.len(), layers[0].name.as_str()), (1, "Layer"));
    assert!(layers[0].is_chosen && layers[0].is_ready);

    assert_eq!(play().await.unwrap_err().code, Code::GameMissing);
    fs::write(world.game("title.bin"), "").unwrap();
    let found = engine.installed(false).await.unwrap();
    assert_eq!(found.games[0].directory, world.game(""));
    assert!(found.is_complete);
    assert_eq!(play().await.unwrap_err().code, Code::ModuleMissing);
    fs::create_dir(path.join("module")).unwrap();
    fs::write(path.join("module/owner.so"), "").unwrap();
    wait_for_servers(&engine).await;
    play().await.unwrap();
    let seen = fs::read_to_string(layer.with_file_name("seen")).unwrap();
    let title = world.game("title.bin").display().to_string();
    let modules = path.join("module").display().to_string();
    let expected = ["run", &title, &title, &modules, "session"];
    assert_eq!(seen.lines().collect::<Vec<_>>(), expected);
}

/// Answers each request for the list like a Hub that carries it.
async fn hub_with_list(file: String) -> String {
    hub_with_files(file, String::new()).await
}

/// The same for the servers without a node.
async fn hub_with_files(file: String, outside: String) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move {
        loop {
            let (mut visitor, _) = listener.accept().await.unwrap();
            let mut request = vec![0; 4096];
            let length = visitor.read(&mut request).await.unwrap();
            let asks = |path: &[u8]| request[..length].starts_with(path);
            let (status, file) = if asks(b"GET /crustline/v1/approved ") {
                ("200 OK", file.as_str())
            } else if asks(b"GET /crustline/v1/outside?all=1 ") && !outside.is_empty() {
                ("200 OK", outside.as_str())
            } else {
                ("404 Not Found", "")
            };
            let length = file.len();
            let answer = format!(
                "HTTP/1.1 {status}\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n{file}"
            );
            visitor.write_all(answer.as_bytes()).await.unwrap();
        }
    });
    format!("http://{address}")
}

#[tokio::test]
async fn a_hub_is_enough_for_the_approved_list() {
    let (list, key) = approved(7, json!({ "id": "07".repeat(32) }));
    let hub = hub_with_list(list.clone()).await;
    let launcher = tempfile::tempdir().unwrap();
    let brand = launcher.path().join("brand");
    fs::create_dir(&brand).unwrap();
    let text = json!({
        "name": "Example", "id": "com.example.launcher",
        "network": NETWORK, "hubs": [hub], "allow_networks": ["127.0.0.0/8"],
        "approved": { "from": [], "keys": [key] },
        "game": { "id": GAME, "start": { "kind": "program", "program": "none" } },
    });
    fs::write(brand.join("brand.json"), text.to_string()).unwrap();
    let data = launcher.path().join("data");
    let engine = Engine::open(&brand, launcher.path(), &data).unwrap();
    engine.servers().await.unwrap();
    // It is kept for a start without any place.
    let kept = fs::read_to_string(data.join("com.example.launcher/approved.json"));
    assert_eq!(kept.unwrap(), list);
}

#[tokio::test]
async fn servers_without_a_node_need_the_list_and_the_brand() {
    // The SHA-256 of what they are, see `opentrack_approved::outside`.
    let id = "217d8618e4efa7c81b3e393ca7915e8e0c15a45a6e800b2aef7979a55d71b95c";
    let outside = json!({ "servers": [
        { "game": GAME, "address": "192.0.2.1:30120", "name": "Harbor", "players": 0, "max_players": 9, "locked": true, "picture": "ab".repeat(32) },
        { "game": "another", "address": "192.0.2.2:1", "name": "Other", "players": 3, "max_players": 9 },
    ]});
    let show = async |refused: &[&str], is_wanted: bool| {
        let (list, key) = sign_list(&json!({
            "network": NETWORK, "version": 1, "open": true, "refused": refused, "servers": [],
        }));
        let hub = hub_with_files(list, outside.to_string()).await;
        let launcher = tempfile::tempdir().unwrap();
        let brand = launcher.path().join("brand");
        fs::create_dir(&brand).unwrap();
        let mut text = json!({
            "name": "Example", "id": "com.example.launcher",
            "network": NETWORK, "hubs": [hub], "allow_networks": ["127.0.0.0/8"],
            "approved": { "from": [], "keys": [key] },
            "game": { "id": GAME, "start": { "kind": "program", "program": "none" } },
        });
        if is_wanted {
            text["outside"] = json!({ "owners": "https://example.org" });
        }
        fs::write(brand.join("brand.json"), text.to_string()).unwrap();
        let data = launcher.path().join("data");
        let engine = Engine::open(&brand, launcher.path(), &data).unwrap();
        engine.servers().await.unwrap().servers
    };
    let servers = show(&[], true).await;
    let [server] = &servers[..] else {
        panic!("{servers:?}")
    };
    assert_eq!((server.id.as_str(), server.name.as_str()), (id, "Harbor"));
    assert_eq!((server.is_outside, server.players), (true, Some(0)));
    assert!(server.is_locked);
    assert_eq!(server.picture, Some("ab".repeat(32)));
    assert!(show(&[id], true).await.is_empty());
    assert!(show(&[], false).await.is_empty());
}

/// A Hub that lets everybody wait, and how many have asked it for servers.
async fn slow_hub(pause: Duration) -> (String, Arc<AtomicUsize>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let asked = Arc::new(AtomicUsize::new(0));
    let count = asked.clone();
    tokio::spawn(async move {
        loop {
            let (mut visitor, _) = listener.accept().await.unwrap();
            let count = count.clone();
            tokio::spawn(async move {
                let mut request = vec![0; 4096];
                let length = visitor.read(&mut request).await.unwrap();
                if request[..length].starts_with(b"GET /crustline/v1/servers") {
                    count.fetch_add(1, Ordering::SeqCst);
                }
                tokio::time::sleep(pause).await;
                // An empty page: no servers, and no next page.
                let page = b"\xa2\x00\x80\x01\xf6";
                let head = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    page.len()
                );
                let _ = visitor.write_all(head.as_bytes()).await;
                let _ = visitor.write_all(page).await;
            });
        }
    });
    (format!("http://{address}"), asked)
}

#[tokio::test]
async fn a_page_that_is_loaded_again_waits_for_nothing_twice() {
    let pause = Duration::from_millis(700);
    let (one, asked) = slow_hub(pause).await;
    let (two, _) = slow_hub(pause).await;
    let launcher = tempfile::tempdir().unwrap();
    let brand = launcher.path().join("brand");
    fs::create_dir(&brand).unwrap();
    let text = json!({
        "name": "Example", "id": "com.example.launcher",
        "network": NETWORK, "hubs": [one, two], "allow_networks": ["127.0.0.0/8"],
        "game": { "id": GAME, "start": { "kind": "program", "program": "none" } },
    });
    fs::write(brand.join("brand.json"), text.to_string()).unwrap();
    let data = launcher.path().join("data");
    let engine = Engine::open(&brand, launcher.path(), &data).unwrap();

    let start = Instant::now();
    let load = || async {
        // As the page does it: first the player, then the list.
        engine.player().await.unwrap();
        let player = start.elapsed();
        let list = engine.servers().await.unwrap();
        assert!(list.problem.is_none(), "{:?}", list.problem);
        player
    };
    let later = |pause| async move {
        tokio::time::sleep(Duration::from_millis(pause)).await;
        load().await
    };
    let (_, second, third) = tokio::join!(later(0), later(100), later(200));
    // The page is there at once, although the Hubs are still being asked.
    assert!(second.max(third) < Duration::from_millis(600), "{third:?}");
    assert_eq!(asked.load(Ordering::SeqCst), 1);
    // Servers and projects are two questions. Nobody waits for more than that.
    assert!(start.elapsed() < pause * 3, "{:?}", start.elapsed());
}
