//! Everything a Crustline launcher does, without a window.
//!
//! The application in `src-tauri` only passes calls on to [`Engine`]. A
//! launcher with another interface can use this library in the same way.

pub mod brand;
mod charts;
mod choices;
mod downloads;
mod engine;
mod game;
mod history;
mod layers;
mod module;
mod play;
mod problem;
mod protection;
mod servers;
mod service;
mod settings;
#[cfg(test)]
#[path = "../tests/site/mod.rs"]
mod site;
mod starter;
mod text;

pub use charts::{Series, Span, Totals};
pub use downloads::{Offer, Progress};
pub use engine::{Engine, Installed, InstalledClient, LayerUpdate, Player, PlayerState, ShownGame};
pub use layers::Shown as Layer;
pub use play::Stage;
pub use problem::{Code, Problem};
pub use servers::{Fit, List, Project, Server};
pub use service::{Service, Wanted, Window};
pub use settings::Settings;
