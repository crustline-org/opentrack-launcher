//! Signs in and starts the game.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::Context;
use crustline_client::device::DeviceRequired;
use crustline_client::helper::{Guide, Helper, VARIABLE, Visit};
use crustline_client::hubs::Hubs;
use crustline_client::join::{Impostor, Refusal};
use crustline_client::play::{self, Ticket};
use crustline_client::profile::Profile;
use crustline_client::visit::{Visited, visit};
use crustline_core::compat::{Setup, Verdict, compare};
use crustline_core::record::SubjectId;
use serde::Serialize;
use tokio::process::Command;

use crate::brand::{Brand, Start};
use crate::game::file_in;
use crate::layers;
use crate::module::start_with;
use crate::problem::{Code, Problem, Result};
use crate::settings::Settings;
use crate::starter::{self, Target, Wish};
use crate::text::clean;

/// What the player waits for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    SigningIn,
    Starting,
    /// Only for games that the launcher starts itself.
    Running,
}

/// Where the parts of the launcher are.
pub struct Places<'a> {
    /// Beside the launcher.
    pub program: &'a Path,
    /// The folder that was found or chosen.
    pub game: Option<&'a Path>,
    pub layer: Option<&'a Path>,
    /// Programs of layers outside the usual folders.
    pub added_layers: &'a [PathBuf],
}

impl<'a> Places<'a> {
    pub fn new(
        program: &'a Path,
        settings: &'a Settings,
        game: Option<&'a Path>,
        layers: &'a [PathBuf],
    ) -> Self {
        Self {
            program,
            game,
            layer: settings.layer.as_deref(),
            added_layers: layers,
        }
    }

    pub fn layers(&self) -> layers::Places {
        layers::Places::of_this_computer(self.program, self.game)
    }
}

pub fn check_nickname(nickname: &str) -> Result<()> {
    play::check_nickname(nickname).map_err(|error| Problem::from_error(Code::WrongNickname, &error))
}

pub async fn sign_in(
    profile: &mut Profile,
    hubs: &mut Hubs,
    server: SubjectId,
    nickname: &str,
) -> Result<Visited> {
    let result = visit(profile, hubs, server, Some(nickname)).await;
    result.map_err(|error| {
        if let Some(Refusal(reason)) = error.downcast_ref() {
            return Problem::new(Code::Refused, clean(reason));
        }
        let code = if error.is::<Impostor>() {
            Code::Impostor
        } else if error.is::<DeviceRequired>() {
            Code::DeviceRequired
        } else {
            Code::Unreachable
        };
        Problem::from_error(code, &error)
    })
}

/// Refuses a server that does not fit the game.
pub fn check_fit(brand: &Brand, setup: &Setup, visited: &Visited, accept: bool) -> Result<()> {
    let findings = compare(&brand.game.id, &visited.joined.compat, setup);
    match findings.verdict() {
        Verdict::Compatible => Ok(()),
        Verdict::Unknown if accept => Ok(()),
        Verdict::Unknown => Err(Problem::new(Code::UnknownFit, findings.unknown.join(", "))),
        Verdict::Incompatible => Err(Problem::new(
            Code::DoesNotFit,
            clean(&findings.incompatible.join("; ")),
        )),
    }
}

/// A game that is ready to start.
pub struct Prepared {
    command: Command,
    /// A module that the launcher has to load, because the layer cannot.
    module: Option<PathBuf>,
}

/// How the game starts.
pub enum Ready {
    /// The library of Crustline does it.
    SanAndreas,
    Program(Prepared),
    /// Another program does it, and signs in too.
    Starter(Command),
}

/// Looks whether everything is there. For San Andreas, the library does that.
pub fn prepare(brand: &Brand, places: &Places<'_>, wish: &Wish<'_>) -> Result<Ready> {
    match &brand.game.start {
        Start::SanAndreas => Ok(Ready::SanAndreas),
        Start::Program {
            program,
            arguments,
            directory,
            ..
        } => {
            let directory = match directory {
                Some(directory) => places.program.join(directory),
                None => places.game.ok_or(Code::GameMissing)?.to_owned(),
            };
            let mut command = Command::new(beside(&directory, program, Code::GameMissing)?);
            command.args(arguments).current_dir(directory);
            Ok(Ready::Program(Prepared {
                command,
                module: None,
            }))
        }
        Start::Layer {
            module,
            starter,
            environment,
            arguments,
            layers: presets,
            ..
        } => {
            let layers = layers::list(presets, &places.layers(), places.added_layers);
            let with_modules = brand.game.start.wants_modules();
            let layer = layers::chosen(&layers, places.layer, with_modules);
            let layer = layer.ok_or(Code::LayerMissing)?;
            if !layers::is_program(&layer.program) {
                return Err(Problem::new(Code::LayerMissing, layer.program.display()));
            }
            let game = brand.game.wanted().zip(places.game);
            let game = game.and_then(|(wanted, folder)| wanted.game_in(folder));
            let game = game.ok_or(Code::GameMissing)?.program;
            let mut command = Command::new(&layer.program);
            command
                .args(layer.arguments(arguments, &game))
                .envs(layer.environment(environment, &game));
            if let Some(directory) = layer.program.parent() {
                command.current_dir(directory);
            }
            if let Some(starter) = starter {
                let target = Target {
                    game: &game,
                    layer: command.as_std(),
                    home: layer.home(),
                    modules: layer.modules(),
                };
                let command = starter::command(brand, starter, places, &target, wish)?;
                return Ok(Ready::Starter(command));
            }
            let module = module.as_ref();
            let module = module.map(|module| beside(places.program, module, Code::ModuleMissing));
            let mut module = module.transpose()?;
            if let Some(variable) = layer.modules_variable()
                && let Some(directory) = module.as_deref().and_then(Path::parent)
            {
                command.env(variable, directory);
                module = None;
            }
            Ok(Ready::Program(Prepared { command, module }))
        }
    }
}

/// A file that must be there. `code` says what is missing otherwise.
pub fn beside(directory: &Path, file: &Path, code: Code) -> Result<PathBuf> {
    let missing = || Problem::new(code, directory.join(file).display());
    file_in(directory, file).ok_or_else(missing)
}

/// Starts San Andreas and returns as soon as it has the token.
pub async fn start_san_andreas(visited: &Visited, hubs: &Hubs, game: Option<&Path>) -> Result<()> {
    let token = visited.joined.token.as_ref();
    let token = token.context("this server is too old for signing in to the game")?;
    let address = play::game_address(&visited.endpoints, hubs.allowed()).await;
    let ticket = Ticket {
        address: address.map_err(|error| Problem::from_error(Code::Unreachable, &error))?,
        token: token.text.clone(),
    };
    let game = game.map(Path::to_owned);
    // SA-MP needs some seconds to read the token.
    let started = tokio::task::spawn_blocking(move || play::start(&ticket, game.as_deref()));
    let started = started.await.context("the start was interrupted")?;
    started.map_err(|error| Problem::from_error(Code::GameFailed, &error))
}

/// Runs a game that contains the Crustline library until it ends.
/// `guide` lets the game show the list of servers and move to another one.
pub async fn run(
    prepared: Prepared,
    visit: Visit,
    guide: Arc<dyn Guide>,
    on_stage: impl Fn(Stage),
) -> Result<()> {
    let session = Helper::new(visit).with_guide(guide).start().await?;
    let Prepared {
        mut command,
        module,
    } = prepared;
    command.env(VARIABLE, session);
    let started = match module {
        Some(module) => start_with(&mut command, &module),
        None => command.spawn(),
    };
    let mut child = started.map_err(|error| Problem::new(Code::GameFailed, error))?;
    on_stage(Stage::Running);
    let status = child.wait().await.context("cannot watch the game")?;
    if status.success() {
        Ok(())
    } else {
        Err(Problem::new(Code::GameFailed, status))
    }
}
