//! Starts a game through a program of the server owner, which brings a list of
//! servers into the game and signs the player in by itself. It says on its
//! standard output how it goes, one line each; `docs/branding.md` describes it.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::Context;
use serde_json::{Map, Value, json};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, BufReader, Split};
use tokio::process::{Child, ChildStdout, Command};
use tokio::task::JoinHandle;
use tokio::time::timeout;

use crate::brand::{Brand, Client, Starter};
use crate::game::join;
use crate::layers::Modules;
use crate::play::{Places, Stage, beside};
use crate::problem::{Code, Problem, Result};
use crate::text::clean;

/// The game may hold the output open for longer than its starter runs.
const REST: Duration = Duration::from_secs(1);
/// The end of what the starter writes about its errors.
const MAX_ERRORS: usize = 4096;
/// How a starter ends that does not know one of our arguments, because it is older
/// than the launcher, and what it writes then. It has not started the game.
const MISUSED: i32 = 2;
const UNKNOWN_ARGUMENT: &str = "unexpected argument '--";

/// What the player wants to start.
pub struct Wish<'a> {
    pub nickname: &'a str,
    /// ServerID. Without it, the player chooses in the game.
    pub server: Option<&'a str>,
    /// The module that goes into the game, and its file.
    pub client: Option<(&'a Client, &'a Path)>,
    /// The other modules of the brand, with their files if they are there. The
    /// player can move to their servers from inside the game.
    pub others: Vec<(&'a Client, Option<PathBuf>)>,
    /// The newest list of approved servers that this launcher knows.
    pub approved: Option<PathBuf>,
}

/// The game and what runs it.
pub struct Target<'a> {
    pub game: &'a Path,
    /// With its arguments and its environment.
    pub layer: &'a std::process::Command,
    /// The folder of the layer.
    pub home: &'a Path,
    /// `None` if the layer loads none itself.
    pub modules: Option<Modules<'a>>,
}

pub fn command(
    brand: &Brand,
    starter: &Starter,
    places: &Places<'_>,
    target: &Target<'_>,
    wish: &Wish<'_>,
) -> Result<Command> {
    let program = beside(places.program, &starter.program, Code::ModuleMissing)?;
    let mut command = Command::new(program);
    let mut option = |name: &str, value: OsString| {
        command.arg(name).arg(value);
    };
    if let Some(network) = brand.network {
        option("--network", hex::encode(network.0).into());
    }
    if !brand.hubs.is_empty() {
        let hubs: Vec<_> = brand.hubs.iter().map(|hub| hub.to_full_text()).collect();
        option("--hubs", hubs.join(",").into());
    }
    let game = wish
        .client
        .map_or(&brand.game.id, |(client, _)| &client.game);
    option("--game", game.into());
    option("--title", target.game.into());
    option("--nickname", wish.nickname.into());
    if let Some(history) = &brand.history {
        option("--history", history.as_str().into());
    }
    if let Some(approved) = &wish.approved {
        option("--approved", approved.into());
    }
    if let Some(server) = wish.server {
        option("--join", server.into());
    }
    if brand.outside.is_some() {
        command.arg("--outside");
    }
    let mut environment = Vec::new();
    if let Some((client, file)) = wish.client {
        let way = Way::new(client, file, target);
        let way = way.ok_or_else(|| Problem::new(Code::LayerUnfit, &client.name))?;
        command.args(way.arguments);
        environment = way.environment;
        if !wish.others.is_empty() {
            command.arg("--name").arg(&client.name);
        }
    }
    for (client, file) in &wish.others {
        let also = also(client, file.as_deref(), target);
        command.arg("--also").arg(also);
    }
    command.args(&starter.arguments).args(["--report", "--"]);
    let layer = target.layer;
    command.arg(layer.get_program()).args(layer.get_args());
    for (name, value) in layer.get_envs() {
        if let Some(value) = value {
            command.env(name, value);
        }
    }
    command.envs(environment);
    #[cfg(windows)]
    {
        /// The launcher shows what happens, so nobody needs a black window.
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    Ok(command)
}

/// How a module gets into the game.
struct Way {
    arguments: Vec<OsString>,
    /// Goes before that of the layer.
    environment: Vec<(String, OsString)>,
}

impl Way {
    /// `None` if the layer cannot load it.
    fn new(client: &Client, file: &Path, target: &Target<'_>) -> Option<Self> {
        let mut arguments: Vec<_> = filled(client, file).collect();
        let mut environment = Vec::new();
        match target.modules {
            Some(Modules::Variable(variable)) if client.is_loaded_by_starter => {
                arguments.extend(["--mods-variable".into(), variable.into()]);
            }
            Some(Modules::Variable(variable)) => {
                environment.push((variable.into(), client.modules_folder(file).into()));
            }
            // The module before it may have needed others.
            Some(Modules::Link(link)) if client.is_loaded_by_starter => {
                let usual = target.layer.get_envs().filter_map(|(name, value)| {
                    let name = name.to_str()?;
                    let is_changed = link.environment.contains_key(name);
                    is_changed.then_some((name.to_owned(), value?.to_owned()))
                });
                environment.extend(usual);
            }
            Some(Modules::Link(link)) => {
                arguments.extend([
                    "--mods-link".into(),
                    join(target.home, &link.folder).into(),
                    "--mods-from".into(),
                    client.modules_folder(file).into(),
                ]);
                let changed = link.environment.iter();
                environment.extend(changed.map(|(name, value)| (name.clone(), value.into())));
            }
            None if client.is_loaded_by_starter => {}
            None => return None,
        }
        Some(Self {
            arguments,
            environment,
        })
    }

    /// `None` if a path is not text, because JSON cannot hold it.
    fn to_json(&self) -> Option<(Value, Value)> {
        let arguments = self.arguments.iter().map(|text| text.to_str());
        let arguments: Option<Vec<_>> = arguments.collect();
        let mut environment = Map::new();
        for (name, value) in &self.environment {
            environment.insert(name.clone(), value.to_str()?.into());
        }
        Some((arguments?.into(), environment.into()))
    }
}

/// One line about a module to which the starter can change. Without
/// `arguments`, its servers are only shown.
fn also(client: &Client, file: Option<&Path>, target: &Target<'_>) -> String {
    let way = file.and_then(|file| Way::new(client, file, target)?.to_json());
    let mut also = json!({ "name": client.name, "game": client.game });
    if let Some((arguments, environment)) = way {
        also["arguments"] = arguments;
        also["environment"] = environment;
    }
    also.to_string()
}

fn filled<'a>(client: &'a Client, file: &'a Path) -> impl Iterator<Item = OsString> + 'a {
    client
        .arguments
        .iter()
        .map(move |text| match text.as_str() {
            "{file}" => file.into(),
            "{folder}" => file.parent().unwrap_or(Path::new("")).into(),
            text => text.into(),
        })
}

/// A game that runs.
pub struct Running {
    child: Child,
    lines: Split<BufReader<ChildStdout>>,
    errors: Arc<Mutex<Vec<u8>>>,
    keeping: JoinHandle<()>,
}

#[derive(Debug, PartialEq)]
enum Line {
    Stage(Stage),
    Problem(Problem),
}

fn read(line: &[u8]) -> Option<Line> {
    let line = String::from_utf8_lossy(line);
    let (word, rest) = line.trim().split_once(' ').unwrap_or((line.trim(), ""));
    Some(match word {
        "finding" | "signing-in" => Line::Stage(Stage::SigningIn),
        "starting" => Line::Stage(Stage::Starting),
        "running" => Line::Stage(Stage::Running),
        "problem" => {
            let (word, text) = rest.split_once(' ').unwrap_or((rest, ""));
            let code = match word {
                "no-chip" => Code::DeviceRequired,
                "no-player" => Code::NoPlayer,
                "not-found" | "unreachable" => Code::Unreachable,
                "refused" => Code::Refused,
                "not-ready" => Code::NotReady,
                "incomplete" => Code::ModuleMissing,
                _ => return Some(Line::Problem(Problem::new(Code::GameFailed, clean(rest)))),
            };
            Line::Problem(Problem::new(code, clean(text)))
        }
        // Of a newer starter.
        _ => return None,
    })
}

/// Returns when the game runs, or fails with the reason why it does not.
pub async fn start(mut command: Command, on_stage: &impl Fn(Stage)) -> Result<Running> {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command
        .spawn()
        .map_err(|error| Problem::new(Code::GameFailed, error))?;
    let output = child.stdout.take().context("the starter has no output")?;
    let errors = Arc::default();
    let error_output = child.stderr.take().context("the starter has no output")?;
    let keeping = tokio::spawn(keep_end(error_output, Arc::clone(&errors)));
    let mut running = Running {
        child,
        lines: BufReader::new(output).split(b'\n'),
        errors,
        keeping,
    };
    let mut stage = None;
    let mut problem = None;
    while let Some(line) = running.line().await? {
        match read(&line) {
            Some(Line::Stage(next)) => {
                if stage.replace(next) != Some(next) {
                    on_stage(next);
                }
                if next == Stage::Running {
                    return Ok(running);
                }
            }
            Some(Line::Problem(reason)) => problem = Some(reason),
            None => {}
        }
    }
    let ended = running.end().await;
    Err(match (problem, ended) {
        (Some(problem), _) | (None, Err(problem)) => problem,
        (None, Ok(())) => Code::GameFailed.into(),
    })
}

impl Running {
    /// The next line. `None` when the starter has ended.
    async fn line(&mut self) -> Result<Option<Vec<u8>>> {
        let line = tokio::select! {
            biased;
            line = self.lines.next_segment() => line,
            _ = self.child.wait() => {
                let rest = timeout(REST, self.lines.next_segment()).await;
                rest.unwrap_or(Ok(None))
            }
        };
        Ok(line.context("cannot read what the starter says")?)
    }

    /// Waits until the player leaves the game.
    pub async fn finish(mut self) -> Result<()> {
        // Moving to another server is said again, but the game shows it.
        while self.line().await?.is_some() {}
        self.end().await
    }

    async fn end(&mut self) -> Result<()> {
        let status = self.child.wait().await.context("cannot watch the game")?;
        if status.success() {
            return Ok(());
        }
        let _ = timeout(REST, &mut self.keeping).await;
        let errors = self.errors.lock().map(|errors| errors.clone());
        let errors = errors.unwrap_or_default();
        let errors = String::from_utf8_lossy(&errors);
        let code = if status.code() == Some(MISUSED) && errors.contains(UNKNOWN_ARGUMENT) {
            Code::ModuleOutdated
        } else {
            Code::GameFailed
        };
        Err(Problem::new(code, format!("{status}\n{errors}").trim()))
    }
}

async fn keep_end(mut output: impl AsyncRead + Unpin, kept: Arc<Mutex<Vec<u8>>>) {
    let mut buffer = [0; 1024];
    while let Ok(count @ 1..) = output.read(&mut buffer).await {
        let Ok(mut kept) = kept.lock() else {
            return;
        };
        kept.extend_from_slice(&buffer[..count]);
        let surplus = kept.len().saturating_sub(MAX_ERRORS);
        kept.drain(..surplus);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_have_a_meaning() {
        assert_eq!(read(b"finding\r"), Some(Line::Stage(Stage::SigningIn)));
        let refused = Problem::new(Code::Refused, "you are banned");
        let line = "problem refused you are\u{202e} banned";
        assert_eq!(read(line.as_bytes()), Some(Line::Problem(refused)));
        let chip = Problem::from(Code::DeviceRequired);
        assert_eq!(read(b"problem no-chip"), Some(Line::Problem(chip)));
        let setup = Problem::from(Code::NotReady);
        assert_eq!(read(b"problem not-ready"), Some(Line::Problem(setup)));
        let unknown = Problem::new(Code::GameFailed, "sleepy very");
        assert_eq!(read(b"problem sleepy very"), Some(Line::Problem(unknown)));
        assert_eq!(read(b"dancing"), None);
    }
}
