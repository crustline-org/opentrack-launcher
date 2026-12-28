//! What can go wrong, in a form that an interface can translate.

use std::fmt;

use serde::Serialize;

pub type Result<T, E = Problem> = std::result::Result<T, E>;

/// The interface has a text for each of these.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Code {
    /// The brand names no network.
    NotConfigured,
    NoPlayer,
    PlayerExists,
    /// The file of the player is damaged or belongs to another account of the
    /// computer. The recovery phrase brings the player back.
    PlayerUnreadable,
    WrongPhrase,
    /// This launcher still holds the player, who has to move to the service.
    NotMoved,
    /// The service that holds the players is not installed or does not run.
    ServiceMissing,
    /// The service has another player than this launcher wants to move there.
    OtherPlayer,
    /// The player did not let the window for the words run as an administrator.
    Declined,
    WrongNickname,
    /// No Hub has answered.
    NoHub,
    /// The server cannot be found or does not answer.
    Unreachable,
    /// The server lets the player in, but its owner has not finished setting it
    /// up for this game.
    NotReady,
    /// Something else answers at the address of the server.
    Impostor,
    /// The server does not let the player in and says why.
    Refused,
    /// This computer has no TPM 2.0 chip that the launcher can use.
    DeviceRequired,
    /// The game of the player does not fit the server.
    DoesNotFit,
    /// It is not known whether it fits. The player can try it anyway.
    UnknownFit,
    GameMissing,
    GameFailed,
    /// No compatibility layer is installed, or the chosen one is gone.
    LayerMissing,
    /// The layer cannot load the module of this server.
    LayerUnfit,
    /// A part of the launcher that goes into the game is not there.
    ModuleMissing,
    /// It is there, but older than this launcher.
    ModuleOutdated,
    /// The multiplayer module of this server is not on the computer.
    ClientMissing,
    /// The same, or a build of it that the server does not take, and the
    /// launcher can download the right one. [`Engine::offer`] says more.
    ///
    /// [`Engine::offer`]: crate::Engine::offer
    ClientToDownload,
    /// The download did not succeed or was stopped.
    DownloadFailed,
    /// The newer version of this launcher cannot be downloaded or installed.
    UpdateFailed,
    /// Another game is being started or is running.
    Busy,
    Other,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Problem {
    pub code: Code,
    /// In English and for people who want to know more. A refusal and a game
    /// that does not fit are explained here.
    pub detail: String,
}

impl Problem {
    pub fn new(code: Code, detail: impl fmt::Display) -> Self {
        Self {
            code,
            detail: detail.to_string(),
        }
    }

    /// Keeps the whole chain of causes.
    pub fn from_error(code: Code, error: &anyhow::Error) -> Self {
        Self::new(code, format_args!("{error:#}"))
    }
}

impl From<Code> for Problem {
    fn from(code: Code) -> Self {
        Self::new(code, "")
    }
}

impl From<anyhow::Error> for Problem {
    fn from(error: anyhow::Error) -> Self {
        Self::from_error(Code::Other, &error)
    }
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}: {}", self.code, self.detail)
    }
}

impl std::error::Error for Problem {}
