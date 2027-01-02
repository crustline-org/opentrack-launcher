//! The window of the launcher. All work is done by the engine.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod update;

use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};

use opentrack_launcher_engine::brand::Look;
use opentrack_launcher_engine::{
    Code, Engine, Installed, List, Offer, Player, Problem, Progress, Series, Settings, ShownGame,
    Stage, Totals,
};
use tauri::ipc::Channel;
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_dialog::DialogExt;

/// Names another folder than `brand` beside the launcher, for developers.
const BRAND: &str = "CRUSTLINE_BRAND";

/// Tells the page that there is a [`Wanted`] server.
const WANTED: &str = "wanted";

type Result<T> = std::result::Result<T, Problem>;

/// If the brand has a mistake, the window opens anyway and shows it.
struct Launcher(std::result::Result<Engine, Problem>);

impl Launcher {
    fn open(app: &AppHandle) -> Self {
        let engine = || -> std::result::Result<Engine, Box<dyn std::error::Error>> {
            let program = std::env::current_exe()?;
            let program = program.parent().ok_or("the launcher has no folder")?;
            let brand = match std::env::var_os(BRAND) {
                Some(brand) => PathBuf::from(brand),
                None => app.path().resource_dir()?.join("brand"),
            };
            let data = app.path().local_data_dir()?;
            Engine::open(&brand, program, &data).map_err(|error| format!("{error:#}").into())
        };
        Self(engine().map_err(|error| Problem::new(Code::Other, error)))
    }

    fn engine(&self) -> Result<&Engine> {
        self.0.as_ref().map_err(Clone::clone)
    }
}

/// The server of the last link that a site has opened, until the page asks for it.
#[derive(Default)]
struct Wanted(Mutex<Option<String>>);

/// Looks for a link among the arguments with which the system has started the launcher.
fn follow_link(app: &AppHandle, arguments: impl IntoIterator<Item = String>) {
    let (Some(launcher), Some(wanted)) = (app.try_state::<Launcher>(), app.try_state::<Wanted>())
    else {
        return;
    };
    let Ok(engine) = launcher.engine() else {
        return;
    };
    // The first one is the program.
    let mut arguments = arguments.into_iter().skip(1);
    if let Some(server) = arguments.find_map(|link| engine.linked_server(&link)) {
        *wanted.0.lock().unwrap_or_else(PoisonError::into_inner) = Some(server);
        // A page that has not started yet asks by itself.
        let _ = app.emit(WANTED, ());
    }
}

/// The server that a site wants to show. It is told only once.
#[tauri::command]
fn wanted_server(wanted: State<'_, Wanted>) -> Option<String> {
    let mut wanted = wanted.0.lock().unwrap_or_else(PoisonError::into_inner);
    wanted.take()
}

#[tauri::command]
fn look(launcher: State<'_, Launcher>) -> Result<Look> {
    Ok(launcher.engine()?.look().clone())
}

#[tauri::command]
async fn player(launcher: State<'_, Launcher>) -> Result<Player> {
    launcher.engine()?.player().await
}

#[cfg(not(windows))]
#[tauri::command]
async fn create_player(launcher: State<'_, Launcher>) -> Result<()> {
    launcher.engine()?.create_player().await
}

#[cfg(not(windows))]
#[tauri::command]
async fn restore_player(launcher: State<'_, Launcher>, phrase: String) -> Result<()> {
    launcher.engine()?.restore_player(&phrase).await
}

/// Opens the window of the Crustline service for the 24 words. On Windows, the
/// page has no other way to a player and never sees the words.
#[tauri::command]
async fn open_words(launcher: State<'_, Launcher>) -> Result<()> {
    launcher.engine()?.open_words().await
}

#[cfg(not(windows))]
#[tauri::command]
async fn phrase(launcher: State<'_, Launcher>) -> Result<String> {
    let phrase = launcher.engine()?.phrase().await?;
    Ok(phrase.to_string())
}

#[tauri::command]
async fn change_settings(launcher: State<'_, Launcher>, settings: Settings) -> Result<()> {
    launcher.engine()?.change_settings(&settings).await
}

/// The games and what they need. With `search`, looks for them on the disks of
/// this computer.
#[tauri::command]
async fn installed(launcher: State<'_, Launcher>, search: bool) -> Result<Installed> {
    launcher.engine()?.installed(search).await
}

/// The game in a folder that the player has chosen.
#[tauri::command]
async fn game_in(launcher: State<'_, Launcher>, directory: PathBuf) -> Result<Option<ShownGame>> {
    Ok(launcher.engine()?.game_in(&directory))
}

/// The multiplayer module in a folder that the player has chosen, or below.
#[tauri::command]
async fn client_in(
    launcher: State<'_, Launcher>,
    name: String,
    directory: PathBuf,
) -> Result<Option<PathBuf>> {
    Ok(launcher.engine()?.client_in(&name, &directory).await)
}

#[tauri::command]
async fn servers(launcher: State<'_, Launcher>) -> Result<List> {
    launcher.engine()?.servers().await
}

/// A picture of the list as a `data:` address. The page itself loads nothing.
#[tauri::command]
async fn picture(launcher: State<'_, Launcher>, hash: String) -> Result<Option<String>> {
    launcher.engine()?.picture(&hash).await
}

/// How many players there were.
#[tauri::command]
async fn history(launcher: State<'_, Launcher>) -> Result<Option<Totals>> {
    Ok(launcher.engine()?.history().await)
}

#[tauri::command]
async fn server_history(
    launcher: State<'_, Launcher>,
    servers: Vec<String>,
) -> Result<Option<Series>> {
    Ok(launcher.engine()?.server_history(&servers).await)
}

#[tauri::command]
async fn set_favourite(
    launcher: State<'_, Launcher>,
    server: String,
    is_favourite: bool,
) -> Result<()> {
    let engine = launcher.engine()?;
    engine.set_favourite(&server, is_favourite).await
}

#[tauri::command]
async fn ping(launcher: State<'_, Launcher>, server: String) -> Result<Option<u64>> {
    launcher.engine()?.ping(&server).await
}

#[tauri::command]
async fn play(
    launcher: State<'_, Launcher>,
    server: Option<String>,
    client: Option<String>,
    accept_unknown: bool,
    on_stage: Channel<Stage>,
) -> Result<()> {
    let report = move |stage| {
        // The window may have been closed.
        let _ = on_stage.send(stage);
    };
    let engine = launcher.engine()?;
    let (server, client) = (server.as_deref(), client.as_deref());
    engine.play(server, client, accept_unknown, report).await
}

/// What a download would bring for this server.
#[tauri::command]
async fn offer(
    launcher: State<'_, Launcher>,
    server: Option<String>,
    client: Option<String>,
) -> Result<Offer> {
    let engine = launcher.engine()?;
    engine.offer(server.as_deref(), client.as_deref()).await
}

/// A newer version of a module that was downloaded before.
#[tauri::command]
async fn update(
    launcher: State<'_, Launcher>,
    server: Option<String>,
    client: Option<String>,
) -> Result<Option<Offer>> {
    let engine = launcher.engine()?;
    Ok(engine.update(server.as_deref(), client.as_deref()).await)
}

/// The page calls it only after the player has agreed. It names a server, and
/// the address comes from the brand.
#[tauri::command]
async fn download(
    launcher: State<'_, Launcher>,
    server: Option<String>,
    client: Option<String>,
    on_progress: Channel<Progress>,
) -> Result<PathBuf> {
    let report = move |progress| {
        // The window may have been closed.
        let _ = on_progress.send(progress);
    };
    let engine = launcher.engine()?;
    let (server, client) = (server.as_deref(), client.as_deref());
    engine.download(server, client, report).await
}

/// What a download of this compatibility layer would bring.
#[tauri::command]
async fn layer_offer(launcher: State<'_, Launcher>, name: String) -> Result<Offer> {
    launcher.engine()?.layer_offer(&name).await
}

/// The page calls it only after the player has agreed. It names a layer, and
/// the address comes from the brand.
#[tauri::command]
async fn download_layer(
    launcher: State<'_, Launcher>,
    name: String,
    on_progress: Channel<Progress>,
) -> Result<PathBuf> {
    let report = move |progress| {
        // The window may have been closed.
        let _ = on_progress.send(progress);
    };
    launcher.engine()?.download_layer(&name, report).await
}

#[tauri::command]
fn stop_download(launcher: State<'_, Launcher>) -> Result<()> {
    launcher.engine()?.stop_download();
    Ok(())
}

/// Lets the player choose the folder of the game. `None` if they changed their
/// mind.
#[tauri::command]
async fn choose_directory(app: AppHandle) -> Option<PathBuf> {
    // This command runs beside the main thread, which a dialog must not block.
    let chosen = app.dialog().file().blocking_pick_folder()?;
    chosen.into_path().ok()
}

/// Lets the player choose the program of a compatibility layer.
#[tauri::command]
async fn choose_program(app: AppHandle) -> Option<PathBuf> {
    let dialog = app.dialog().file();
    #[cfg(windows)]
    let dialog = dialog.add_filter("Program", &["exe"]);
    dialog.blocking_pick_file()?.into_path().ok()
}

/// Opens a link of the brand in the browser. The page names it by its number
/// and cannot open anything else.
/// One of the links of the brand, or without a number the page for the owners of servers
/// that are not connected.
#[tauri::command]
fn open_link(launcher: State<'_, Launcher>, index: Option<usize>) -> Result<()> {
    let look = launcher.engine()?.look();
    let url = match index {
        Some(index) => look.links.get(index).map(|link| &link.url),
        None => look.for_owners.as_ref(),
    };
    let url = url.ok_or(Code::Other)?;
    open::that_detached(url.as_str()).map_err(|error| Problem::new(Code::Other, error))
}

fn main() {
    let builder = tauri::Builder::default();
    // A second launcher would write the same files.
    #[cfg(windows)]
    let builder = builder.plugin(tauri_plugin_single_instance::init(|app, arguments, _| {
        if let Some(window) = app.get_webview_window("main") {
            let _ = window.unminimize();
            let _ = window.set_focus();
        }
        follow_link(app, arguments);
    }));
    builder
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .setup(|app| {
            let launcher = Launcher::open(app.handle());
            if let (Ok(engine), Some(window)) = (&launcher.0, app.get_webview_window("main")) {
                window.set_title(&engine.look().name)?;
            }
            app.manage(launcher);
            app.manage(update::Found::default());
            app.manage(Wanted::default());
            follow_link(
                app.handle(),
                std::env::args_os().filter_map(|it| it.into_string().ok()),
            );
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            look,
            player,
            #[cfg(not(windows))]
            create_player,
            #[cfg(not(windows))]
            restore_player,
            #[cfg(not(windows))]
            phrase,
            open_words,
            change_settings,
            installed,
            game_in,
            client_in,
            servers,
            picture,
            history,
            server_history,
            set_favourite,
            ping,
            play,
            offer,
            update,
            download,
            layer_offer,
            download_layer,
            stop_download,
            update::version,
            update::new_launcher,
            update::install_launcher,
            choose_directory,
            choose_program,
            open_link,
            wanted_server
        ])
        .run(tauri::generate_context!())
        .expect("the window cannot be opened");
}
