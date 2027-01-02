//! A game that a program of the server owner starts. Both are shell scripts.
#![cfg(target_os = "linux")]

use std::cell::RefCell;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use opentrack_launcher_engine::{Code, Engine, Problem, Progress, Settings, Stage};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tempfile::TempDir;

mod site;
use site::{Site, library};

const SERVER: &str = "0707070707070707070707070707070707070707070707070707070707070707";
const DESCRIPTION: &str = r#"<Game><ExecutableList>
    <Executable Name="title.exe" TargetDeviceFamily="Scarlett" />
    </ExecutableList><ShellVisuals DefaultDisplayName="My Game" /></Game>"#;

struct Computer(TempDir);

impl Computer {
    /// Has everything but the starter.
    fn new() -> Self {
        let this = Self(tempfile::tempdir().unwrap());
        this.write("game/MicrosoftGame.Config", DESCRIPTION);
        this.write("game/title.exe", "");
        this.write("layer-1/layer.sh", "");
        this.write("client/client.dll", "");
        this.write("brand/brand.json", &brand().to_string());
        this
    }

    fn write(&self, file: &str, text: &str) {
        let path = self.0.path().join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, text).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    }

    fn path(&self, file: &str) -> String {
        self.0.path().join(file).display().to_string()
    }

    async fn engine(&self) -> Engine {
        let path = self.0.path();
        let open = Engine::open_with(&path.join("brand"), path, &path.join("data"), None);
        let engine = open.unwrap();
        let settings = Settings {
            nickname: "Alex_Rivers".into(),
            game_directory: Some(path.join("game")),
            ..Settings::default()
        };
        engine.change_settings(&settings).await.unwrap();
        engine.create_player().await.unwrap();
        engine
    }

    async fn play(&self, server: Option<&str>, script: &str) -> (Vec<Stage>, Result<(), Problem>) {
        self.write("starter/start.sh", &format!("#!/bin/sh\n{script}"));
        let stages = RefCell::new(Vec::new());
        let on_stage = |stage| stages.borrow_mut().push(stage);
        let engine = match Path::new(&self.path("data/com.example.launcher")).exists() {
            true => self.reopen(),
            false => self.engine().await,
        };
        let played = engine.play(server, None, false, on_stage).await;
        (stages.into_inner(), played)
    }

    fn reopen(&self) -> Engine {
        let path = self.0.path();
        Engine::open_with(&path.join("brand"), path, &path.join("data"), None).unwrap()
    }

    fn history(&self) -> Value {
        let file = self.path("data/com.example.launcher/history.json");
        serde_json::from_slice(&fs::read(file).unwrap()).unwrap()
    }
}

fn brand() -> Value {
    json!({
        "name": "Example", "id": "com.example.launcher", "network": "0011223344556677",
        "game": { "id": "org.example.game", "start": {
            "kind": "layer",
            "starter": {
                "program": "starter/start.sh", "arguments": ["--extra", "1"],
                "clients": [{
                    "name": "One", "game": "org.example.one", "file": "client/client.dll",
                    "arguments": ["--client", "{file}"], "is_loaded_by_starter": true,
                }],
            },
            "layers": [{
                "name": "Layer", "program": "layer/layer.sh", "unpacked": true,
                "arguments": ["run", "{game}"], "modules_variable": "LAYER_MODULES",
                "environment": { "LAYER_HOME": "{home}" },
            }],
        } },
    })
}

#[tokio::test]
async fn the_starter_gets_what_was_found() {
    let computer = Computer::new();
    let script = r#"
        printf '%s\n' "$@" "$LAYER_HOME" > "$0.seen"
        echo finding; echo signing-in; echo starting; echo running; echo starting; echo running
    "#;
    let (stages, played) = computer.play(Some(SERVER), script).await;
    played.unwrap();
    assert_eq!(stages, [Stage::SigningIn, Stage::Starting, Stage::Running]);
    let seen = fs::read_to_string(computer.path("starter/start.sh.seen")).unwrap();
    let title = computer.path("game/title.exe");
    #[rustfmt::skip]
    let expected = [
        "--network", "0011223344556677", "--game", "org.example.one", "--title", &title,
        "--nickname", "Alex_Rivers", "--join", SERVER,
        "--client", &computer.path("client/client.dll"), "--mods-variable", "LAYER_MODULES", "--extra", "1", "--report", "--",
        &computer.path("layer-1/layer.sh"), "run", &title, &computer.path("layer-1"),
    ];
    assert_eq!(seen.lines().collect::<Vec<_>>(), expected);
    assert!(computer.history()["played"][SERVER].is_u64());

    let installed = computer.reopen().installed(false).await.unwrap();
    assert!(installed.is_complete);
    assert_eq!(installed.games[0].name, "My Game");

    // Without a server, the player chooses in the game.
    let (stages, played) = computer.play(None, script).await;
    played.unwrap();
    assert_eq!(stages.last(), Some(&Stage::Running));
    let seen = fs::read_to_string(computer.path("starter/start.sh.seen")).unwrap();
    assert!(!seen.contains("--join"));
    assert!(!seen.contains("--outside"));
}

#[tokio::test]
async fn the_starter_hears_that_servers_without_a_node_are_shown() {
    let computer = Computer::new();
    let mut brand = brand();
    let key = "036254a820fb82e2903ee154455875d230429efdbe0ebb055fbcafbc2da950318e";
    brand["approved"] = json!({ "from": [], "keys": [key] });
    brand["outside"] = json!({ "owners": "https://example.org" });
    computer.write("brand/brand.json", &brand.to_string());
    let script = r#"printf '%s\n' "$@" > "$0.seen"; echo running"#;
    computer.play(Some(SERVER), script).await.1.unwrap();
    let seen = fs::read_to_string(computer.path("starter/start.sh.seen")).unwrap();
    assert!(seen.contains(&format!("--join\n{SERVER}\n--outside\n")));
}

#[tokio::test]
async fn problems_of_the_starter_are_told_apart() {
    let computer = Computer::new();
    let ban = "you are banned from this server: spam";
    let refused = format!("echo finding; echo 'problem refused {ban}'; exit 1");
    let (stages, played) = computer.play(Some(SERVER), &refused).await;
    assert_eq!(stages, [Stage::SigningIn]);
    assert_eq!(played.unwrap_err(), Problem::new(Code::Refused, ban));
    assert_eq!(computer.history()["bans"][SERVER]["text"], ban);
    assert!(computer.history()["played"].as_object().unwrap().is_empty());

    let (_, played) = computer
        .play(None, "echo 'no such layer' >&2; exit 2")
        .await;
    let problem = played.unwrap_err();
    assert_eq!(problem.code, Code::GameFailed);
    assert!(problem.detail.contains("no such layer"), "{problem}");

    // What clap writes in a starter that does not know `--approved` yet.
    let old = r#"echo "error: unexpected argument '--approved' found" >&2; exit 2"#;
    let (_, played) = computer.play(None, old).await;
    assert_eq!(played.unwrap_err().code, Code::ModuleOutdated);

    // Something that the game leaves behind holds the output open.
    let (_, played) = computer.play(None, "echo running; sleep 60 & exit 3").await;
    assert_eq!(played.unwrap_err().code, Code::GameFailed);

    fs::remove_file(computer.path("client/client.dll")).unwrap();
    let (_, played) = computer.play(None, "").await;
    assert_eq!(played.unwrap_err().code, Code::ClientMissing);
}

#[tokio::test]
async fn each_module_goes_into_the_game_in_its_own_way() {
    let computer = Computer::new();
    let mut brand = brand();
    let start = &mut brand["game"]["start"];
    start["starter"]["clients"] = json!([
        {
            "name": "One", "game": "org.example.one", "file": "client/client.dll",
            "arguments": ["--client", "{file}"], "is_loaded_by_starter": true,
        },
        {
            "name": "Two", "game": "org.example.two", "file": "two.exe", "with": ["two.dat"],
            "arguments": ["--two", "{folder}"], "modules": "mods",
        },
    ]);
    computer.write("brand/brand.json", &brand.to_string());
    let engine = computer.engine().await;
    let script = "#!/bin/sh\nprintf '%s\\n' \"$@\" \"$LAYER_MODULES\" > \"$0.seen\"; echo running";
    computer.write("starter/start.sh", script);
    let play =
        async |engine: &Engine, name: &str| engine.play(None, Some(name), false, |_| {}).await;

    // The file alone is not enough.
    computer.write("disk/Two 1.0/two.exe", "");
    let disk = computer.0.path().join("disk");
    assert_eq!(engine.client_in("Two", &disk).await, None);
    assert_eq!(
        play(&engine, "Two").await.unwrap_err().code,
        Code::ClientMissing
    );
    computer.write("disk/Two 1.0/two.dat", "");
    let file = engine.client_in("Two", &disk).await.unwrap();
    assert_eq!(file, disk.join("Two 1.0/two.exe"));
    let mut settings = engine.player().await.unwrap().settings;
    settings.clients.insert("Two".into(), file.clone());
    engine.change_settings(&settings).await.unwrap();
    let installed = engine.installed(false).await.unwrap();
    assert_eq!(installed.clients[1].files, [file]);
    play(&engine, "Two").await.unwrap();
    let seen = fs::read_to_string(computer.path("starter/start.sh.seen")).unwrap();
    let folder = computer.path("disk/Two 1.0");
    assert!(seen.contains("--game\norg.example.two\n"));
    assert!(seen.contains(&format!("--two\n{folder}\n--name\nTwo\n--also\n")));
    assert!(!seen.contains("\n--mods-variable\n") && !seen.contains("\n--client\n"));
    let client = computer.path("client/client.dll");
    let one = json!({
        "name": "One", "game": "org.example.one", "environment": {},
        "arguments": ["--client", client, "--mods-variable", "LAYER_MODULES"],
    });
    assert_eq!(also(&seen), one);
    assert!(seen.ends_with(&format!("{folder}/mods\n")));

    play(&engine, "One").await.unwrap();
    let seen = fs::read_to_string(computer.path("starter/start.sh.seen")).unwrap();
    let two = json!({
        "name": "Two", "game": "org.example.two", "arguments": ["--two", folder],
        "environment": { "LAYER_MODULES": format!("{folder}/mods") },
    });
    assert_eq!(also(&seen), two);
    assert!(seen.find("--also") < seen.find("--report"));

    // Nobody knows which module a server needs that is not in the list.
    let unknown = engine.play(Some(SERVER), None, false, |_| {}).await;
    assert_eq!(unknown.unwrap_err().code, Code::Unreachable);

    // A layer that loads no modules can take only the first one.
    let layer = &mut brand["game"]["start"]["layers"][0];
    layer.as_object_mut().unwrap().remove("modules_variable");
    computer.write("brand/brand.json", &brand.to_string());
    let engine = computer.reopen();
    play(&engine, "One").await.unwrap();
    let seen = fs::read_to_string(computer.path("starter/start.sh.seen")).unwrap();
    let shown = json!({ "name": "Two", "game": "org.example.two" });
    assert_eq!(also(&seen), shown);
    assert_eq!(
        play(&engine, "Two").await.unwrap_err().code,
        Code::LayerUnfit
    );

    // One that loads them only from a folder of its own.
    let layer = &mut brand["game"]["start"]["layers"][0];
    layer["environment"] = json!({ "NO_MODULES": "1" });
    layer["modules_link"] = json!({ "folder": "mods", "environment": { "NO_MODULES": "0" } });
    computer.write("brand/brand.json", &brand.to_string());
    let script = "#!/bin/sh\nprintf '%s\\n' \"$@\" \"$NO_MODULES\" > \"$0.seen\"; echo running";
    computer.write("starter/start.sh", script);
    let engine = computer.reopen();
    play(&engine, "Two").await.unwrap();
    let seen = fs::read_to_string(computer.path("starter/start.sh.seen")).unwrap();
    let from = format!("{folder}/mods");
    let home = Path::new(
        seen.lines()
            .skip_while(|line| *line != "--")
            .nth(1)
            .unwrap(),
    );
    let link = home.with_file_name("mods");
    let link = link.to_str().unwrap();
    assert!(seen.contains(&format!("--mods-link\n{link}\n--mods-from\n{from}\n")));
    assert!(seen.ends_with("\n0\n"));
    // The starter loads this one, and no other may get into the game.
    let one = json!({
        "name": "One", "game": "org.example.one", "arguments": ["--client", client],
        "environment": { "NO_MODULES": "1" },
    });
    assert_eq!(also(&seen), one);
    play(&engine, "One").await.unwrap();
    let seen = fs::read_to_string(computer.path("starter/start.sh.seen")).unwrap();
    let two = json!({
        "name": "Two", "game": "org.example.two",
        "arguments": ["--two", folder, "--mods-link", link, "--mods-from", from],
        "environment": { "NO_MODULES": "0" },
    });
    assert_eq!(also(&seen), two);
    assert!(seen.ends_with("\n1\n"));
}

#[tokio::test]
async fn a_module_that_is_not_there_is_downloaded() {
    let site = Site::new();
    let computer = Computer::new();
    let mut brand = brand();
    let client = &mut brand["game"]["start"]["starter"]["clients"][0];
    client["file"] = json!("sixm.dll");
    client["with"] = json!(["sixm_host.dll"]);
    client["download"] = json!({ "kind": "fastermp", "from": site.address, "key": site.key() });
    computer.write("brand/brand.json", &brand.to_string());
    let script = "printf '%s\\n' \"$@\" > \"$0.seen\"; echo running";

    let (_, played) = computer.play(Some(SERVER), script).await;
    let problem = played.unwrap_err();
    assert_eq!(problem, Problem::new(Code::ClientToDownload, "One"));

    let engine = computer.reopen();
    assert!(engine.look().clients[0].has_download);
    let offer = engine.offer(Some(SERVER), None).await.unwrap();
    assert_eq!(
        (offer.name.as_str(), offer.version.as_str()),
        ("One", "202")
    );
    assert_eq!((offer.site.as_str(), offer.size), ("127.0.0.1", Some(19)));
    let told = RefCell::new(Vec::new());
    let on_progress = |progress: Progress| told.borrow_mut().push(progress.done);
    let downloaded = engine.download(Some(SERVER), None, on_progress).await;
    let downloaded = downloaded.unwrap().display().to_string();
    assert_eq!(told.into_inner(), [0, 19]);

    let (_, played) = computer.play(Some(SERVER), script).await;
    played.unwrap();
    let file = computer.path("data/com.example.launcher/modules/org.example.one/202/sixm.dll");
    assert_eq!(downloaded, file);
    assert_eq!(fs::read_to_string(&file).unwrap(), library(202));
    let installed = computer.reopen().installed(false).await.unwrap();
    assert!(installed.clients[0].is_downloaded);
    let seen = fs::read_to_string(computer.path("starter/start.sh.seen")).unwrap();
    assert!(seen.contains(&format!("--client\n{file}\n")));

    // A copy of the player's own comes first.
    computer.write("sixm.dll", "");
    computer.write("sixm_host.dll", "");
    let installed = computer.reopen().installed(false).await.unwrap();
    let files = [computer.path("sixm.dll"), file].map(std::path::PathBuf::from);
    assert_eq!(installed.clients[0].files, files);

    site.files.lock().unwrap().clear();
    let failed = engine.offer(Some(SERVER), None).await.unwrap_err();
    assert_eq!(failed.code, Code::DownloadFailed);
}

#[tokio::test]
async fn a_downloaded_module_gets_its_updates() {
    let site = Site::new();
    site.release("6.3.1");
    let computer = Computer::new();
    let mut brand = brand();
    let client = &mut brand["game"]["start"]["starter"]["clients"][0];
    client["file"] = json!("americasm.asi");
    client["with"] = json!(["americasm-signatures.toml"]);
    client["download"] = json!({ "kind": "americasm", "from": site.repository, "key": site.key() });
    computer.write("brand/brand.json", &brand.to_string());
    let engine = computer.engine().await;
    // Playing asks for it, so there is nothing to update yet.
    assert_eq!(engine.update(None, None).await, None);
    let old = engine.download(None, None, |_| {}).await.unwrap();
    assert_eq!(engine.update(None, None).await, None);
    let mut settings = engine.player().await.unwrap().settings;
    settings.clients.insert("One".into(), old);
    engine.change_settings(&settings).await.unwrap();

    site.release("6.4.0");
    let update = engine.update(None, None).await.unwrap();
    assert_eq!((update.version.as_str(), update.size), ("6.4.0", Some(19)));
    // The old one can still be used.
    let (_, played) = computer.play(None, "echo running").await;
    played.unwrap();
    let new = engine.download(None, None, |_| {}).await.unwrap();
    assert_eq!(engine.update(None, None).await, None);
    let mut settings = engine.player().await.unwrap().settings;
    assert_eq!(settings.clients["One"], new);

    // Nobody waits for a site that does not answer, or gets an update for a
    // copy of their own.
    site.release("6.5.0");
    computer.write("americasm.asi", "");
    computer.write("americasm-signatures.toml", "");
    settings.clients.clear();
    engine.change_settings(&settings).await.unwrap();
    assert_eq!(engine.update(None, None).await, None);
}

#[tokio::test]
async fn an_archive_goes_into_the_game_with_its_folder() {
    let site = Site::new();
    let archive = site.archive(&[("One/one.exe", "program"), ("One/mods/one.dll", "library")]);
    let computer = Computer::new();
    let mut brand = brand();
    let client = &mut brand["game"]["start"]["starter"]["clients"][0];
    client["file"] = json!("one.exe");
    client["modules"] = json!("mods");
    client["arguments"] = json!(["--client", "{file}", "--folder", "{folder}"]);
    client["download"] = json!({
        "kind": "archive", "from": format!("{}/some.zip", site.address), "version": "1.2.3",
        "size": archive.len(), "sha256": hex::encode(Sha256::digest(&archive)),
    });
    computer.write("brand/brand.json", &brand.to_string());
    let engine = computer.engine().await;
    let offer = engine.offer(None, None).await.unwrap();
    assert_eq!((offer.version.as_str(), offer.is_signed), ("1.2.3", false));
    let file = engine.download(None, None, |_| {}).await.unwrap();
    let script = "printf '%s\\n' \"$@\" > \"$0.seen\"; echo running";
    let (_, played) = computer.play(None, script).await;
    played.unwrap();
    let seen = fs::read_to_string(computer.path("starter/start.sh.seen")).unwrap();
    let folder = file.parent().unwrap().display();
    assert!(seen.contains(&format!("--folder\n{folder}\n")));

    // VI:MP publishes archives too, but signs them.
    site.archive_release("0.3.9");
    let client = &mut brand["game"]["start"]["starter"]["clients"][0];
    client["file"] = json!("vimp.asi");
    client["download"] = json!({ "kind": "vimp", "from": site.repository, "key": site.key() });
    computer.write("brand/brand.json", &brand.to_string());
    let engine = computer.reopen();
    engine.download(None, None, |_| {}).await.unwrap();
    assert_eq!(engine.update(None, None).await, None);
    site.archive_release("0.3.10");
    let update = engine.update(None, None).await.unwrap();
    assert_eq!(
        (update.version.as_str(), update.is_signed),
        ("0.3.10", true)
    );
}

const OLD: &str = "data/com.example.launcher/layers/New/1.2.3";

#[tokio::test]
async fn a_layer_that_the_player_wants_is_downloaded() {
    let site = Site::new();
    let archive = site.archive(&[
        ("New-1.2.3/bin/new.sh", "MZ"),
        ("New-1.2.3/bin/new.json", "{}"),
    ]);
    let computer = Computer::new();
    fs::remove_dir_all(computer.path("layer-1")).unwrap();
    let mut brand = brand();
    let new = json!({
        "name": "New", "program": "New/bin/new.sh", "unpacked": true, "with": "bin/new.json",
        "arguments": ["run", "{game}"], "environment": { "LAYER_HOME": "{home}" },
        "download": {
            "kind": "archive", "from": format!("{}/some.zip", site.address), "version": "1.2.3",
            "size": archive.len(), "sha256": hex::encode(Sha256::digest(&archive)),
        },
    });
    let layers = brand["game"]["start"]["layers"].as_array_mut().unwrap();
    layers.push(new);
    computer.write("brand/brand.json", &brand.to_string());
    let engine = computer.engine().await;
    let shown = engine.look().layers.iter();
    let shown: Vec<_> = shown
        .map(|layer| (layer.name.as_str(), layer.has_download, &layer.clients))
        .collect();
    assert_eq!(shown, [("Layer", false, &None), ("New", true, &None)]);
    let script = r#"printf '%s\n' "$@" "$LAYER_HOME" > "$0.seen"; echo running"#;
    let (_, played) = computer.play(None, script).await;
    assert_eq!(played.unwrap_err().code, Code::LayerMissing);

    // Only what the brand offers, and only the file that it names.
    let other = engine.layer_offer("Layer").await.unwrap_err();
    assert_eq!(other.code, Code::LayerMissing);
    let offer = engine.layer_offer("New").await.unwrap();
    assert_eq!(
        (offer.name.as_str(), offer.version.as_str()),
        ("New", "1.2.3")
    );
    assert_eq!(offer.size, Some(archive.len() as u64));
    site.put("some.zip", &"x".repeat(archive.len()));
    let failed = engine.download_layer("New", |_| {}).await.unwrap_err();
    assert_eq!(failed.code, Code::DownloadFailed);
    assert!(engine.installed(false).await.unwrap().layers.is_empty());

    site.archive(&[
        ("New-1.2.3/bin/new.sh", "MZ"),
        ("New-1.2.3/bin/new.json", "{}"),
    ]);
    let program = engine.download_layer("New", |_| {}).await.unwrap();
    let home = computer.path("data/com.example.launcher/layers/New/1.2.3");
    assert_eq!(program, Path::new(&home).join("bin/new.sh"));
    let layers = engine.installed(false).await.unwrap().layers;
    assert!(layers.len() == 1 && layers[0].is_ready && layers[0].is_chosen);
    let (_, played) = computer.play(None, script).await;
    played.unwrap();
    let seen = fs::read_to_string(computer.path("starter/start.sh.seen")).unwrap();
    assert!(seen.contains(&format!("{}\nrun\n", program.display())));
    assert!(seen.ends_with(&format!("{home}\n")));

    // A newer launcher knows a newer version.
    assert!(
        engine
            .installed(false)
            .await
            .unwrap()
            .layer_updates
            .is_empty()
    );
    let mut settings = engine.player().await.unwrap().settings;
    settings.layer = Some(program.clone());
    engine.change_settings(&settings).await.unwrap();
    computer.write(&format!("{OLD}/data/saves/one.sav"), "1");
    computer.write(&format!("{OLD}/new.toml"), "old");
    computer.write(&format!("{OLD}/cache.bin"), "");
    let archive = site.archive(&[
        ("New-1.10.0/bin/new.sh", "MZ"),
        ("New-1.10.0/bin/new.json", "{}"),
    ]);
    let layer = &mut brand["game"]["start"]["layers"][1];
    layer["keep"] = json!(["data", "new.toml", "none"]);
    layer["download"]["version"] = json!("1.10.0");
    layer["download"]["size"] = json!(archive.len());
    layer["download"]["sha256"] = json!(hex::encode(Sha256::digest(&archive)));
    computer.write("brand/brand.json", &brand.to_string());
    let engine = computer.reopen();
    let found = engine.installed(false).await.unwrap();
    let [update] = &found.layer_updates[..] else {
        panic!("{:?}", found.layer_updates);
    };
    assert_eq!((&*update.name, &*update.version), ("New", "1.10.0"));

    // After a failure, the old one is played on.
    site.put("some.zip", &"x".repeat(archive.len()));
    engine.download_layer("New", |_| {}).await.unwrap_err();
    let chosen = async || engine.player().await.unwrap().settings.layer.unwrap();
    assert_eq!(chosen().await, program);
    computer.write(&format!("{OLD}/data/saves/one.sav"), "2");
    site.archive(&[
        ("New-1.10.0/bin/new.sh", "MZ"),
        ("New-1.10.0/bin/new.json", "{}"),
    ]);
    let newer = engine.download_layer("New", |_| {}).await.unwrap();
    assert_eq!(chosen().await, newer);
    let home = newer.ancestors().nth(2).unwrap();
    let read = |path: &str| fs::read_to_string(home.join(path)).unwrap();
    assert_eq!(
        (&*read("data/saves/one.sav"), &*read("new.toml")),
        ("2", "old")
    );
    assert!(!home.join("cache.bin").exists() && program.is_file());
    let found = engine.installed(false).await.unwrap();
    assert!(found.layer_updates.is_empty() && found.layers[0].program == newer);

    // What was played since then stays.
    fs::write(home.join("new.toml"), "new").unwrap();
    engine.download_layer("New", |_| {}).await.unwrap();
    assert_eq!(fs::read_to_string(home.join("new.toml")).unwrap(), "new");
}

/// What the starter heard about the other module.
fn also(seen: &str) -> Value {
    let mut lines = seen.lines().skip_while(|line| *line != "--also");
    serde_json::from_str(lines.nth(1).unwrap()).unwrap()
}
