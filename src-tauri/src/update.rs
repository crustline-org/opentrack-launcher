//! Newer versions of the launcher itself, from where the brand says.
//!
//! The site is not trusted: only a file is installed that the owner has signed
//! for exactly the version that the site names.

use std::time::Duration;

use opentrack_launcher_engine::{Code, Problem, Progress};
use serde::Serialize;
use tauri::ipc::Channel;
use tauri::{AppHandle, State};
use tauri_plugin_updater::{Error, Update, UpdaterExt};
use tokio::sync::Mutex;

use crate::{Launcher, Result};

const PATIENCE: Duration = Duration::from_secs(20);

/// What was found last and can be installed.
#[derive(Default)]
pub struct Found(Mutex<Option<Update>>);

#[derive(Serialize)]
pub struct NewLauncher {
    version: String,
}

/// What this launcher is.
#[derive(Serialize)]
pub struct Version {
    number: String,
    /// The start of its commit, or nothing if that is not known.
    build: &'static str,
    /// Published, and not built to try something.
    is_release: bool,
    updates_itself: bool,
}

#[tauri::command]
pub fn version(app: AppHandle, launcher: State<'_, Launcher>) -> Result<Version> {
    Ok(Version {
        number: app.package_info().version.to_string(),
        build: env!("LAUNCHER_BUILD"),
        is_release: option_env!("LAUNCHER_RELEASE") == Some("true"),
        // Packages for other systems are not published as updates.
        updates_itself: cfg!(windows) && launcher.engine()?.updates().is_some(),
    })
}

fn failed(error: Error) -> Problem {
    Problem::new(Code::UpdateFailed, error)
}

/// Asks whether there is a newer version. `None` as well if the brand has no
/// updates, or none for this kind of package.
#[tauri::command]
pub async fn new_launcher(
    app: AppHandle,
    launcher: State<'_, Launcher>,
    found: State<'_, Found>,
) -> Result<Option<NewLauncher>> {
    let Some(updates) = launcher.engine()?.updates() else {
        return Ok(None);
    };
    // Without encryption only to this computer, which the brand has checked.
    let is_encrypted = updates.from.scheme() == "https";
    let updater = app
        .updater_builder()
        .pubkey(&updates.key)
        .endpoints(vec![updates.from.clone()])
        .map_err(failed)?
        .timeout(PATIENCE)
        .configure_client(move |client| client.https_only(is_encrypted))
        .build()
        .map_err(failed)?;
    let update = match updater.check().await {
        Ok(update) => update,
        Err(Error::TargetNotFound(_) | Error::TargetsNotFound(_)) => None,
        Err(error) => return Err(failed(error)),
    };
    let new = update.as_ref().map(|update| NewLauncher {
        version: update.version.clone(),
    });
    *found.0.lock().await = update;
    Ok(new)
}

/// Installs what [`new_launcher`] has found, and opens it. Only after the player
/// has agreed.
#[tauri::command]
pub async fn install_launcher(
    app: AppHandle,
    launcher: State<'_, Launcher>,
    found: State<'_, Found>,
    on_progress: Channel<Progress>,
) -> Result<()> {
    // The launcher closes, and a game that runs needs it.
    let _held = launcher.engine()?.hold()?;
    let found = found.0.lock().await;
    let update = found.as_ref().ok_or(Code::UpdateFailed)?;
    let mut done = 0;
    let report = |part: usize, total| {
        done += part as u64;
        // The window may have been closed.
        let _ = on_progress.send(Progress { done, total });
    };
    let file = update.download(report, || {}).await.map_err(failed)?;
    // On Windows, this starts the installer and ends the launcher.
    update.install(file).map_err(failed)?;
    app.restart()
}
