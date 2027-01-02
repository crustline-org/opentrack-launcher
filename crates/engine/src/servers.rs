//! The list of servers that the player sees.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::sync::Arc;

use crustline_client::catalog::{self, Catalog};
use crustline_client::hubs::Found;
use crustline_client::profile::Profile;
use crustline_core::announcement::{About, Announcement, Endpoint, Purpose, Transport};
use crustline_core::compat::{Descriptor, Setup, Verdict, compare};
use crustline_core::picture::PictureHash;
use crustline_core::record::SubjectId;
use opentrack_approved::{self as approved, Word, outside};
use serde::Serialize;

use crate::brand::Brand;
use crate::history::{Ban, History};
use crate::problem::Problem;
use crate::text::clean;

#[derive(Clone, Debug, Serialize)]
pub struct List {
    pub servers: Vec<Server>,
    /// Those with a server in the list.
    pub projects: Vec<Project>,
    /// How many Hubs were asked.
    pub asked: usize,
    /// Why the Hubs could not be read. The saved servers are there anyway.
    pub problem: Option<Problem>,
}

/// Several servers that belong together. Both sides have confirmed it, but the
/// texts are the word of the project.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Project {
    pub id: String,
    pub name: String,
    pub languages: Vec<String>,
    pub mode: Option<String>,
    pub summary: Option<String>,
    pub picture: Option<String>,
    /// The player likes the project as a whole.
    pub is_favourite: bool,
}

/// `name`, `players`, `max_players`, `queue`, `languages`, `mode` and the text of a ban
/// are the word of the server, unless the owner of the launcher has signed another one.
/// The picture is shown only if the owner has approved it, or if the server runs no node:
/// then it is the one of the official list, as its name is.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Server {
    pub id: String,
    pub name: String,
    /// `None` if no Hub lists the server at the moment.
    pub players: Option<u64>,
    pub max_players: Option<u64>,
    /// How many wait for a free place.
    pub queue: Option<u64>,
    /// What it announces as its game, which says which module it needs.
    pub game: String,
    /// The project to which it belongs.
    pub project: Option<String>,
    /// How many Hubs list it.
    pub hubs: usize,
    /// The player has joined before, so the server can be reached without a
    /// Hub.
    pub is_saved: bool,
    /// It runs no node, so the player enters without a sign-in. Its name and its players
    /// come from the official list of its multiplayer.
    pub is_outside: bool,
    /// It lets in only who knows a password, for which neither we nor the game ask.
    pub is_locked: bool,
    /// Codes such as `en`.
    pub languages: Vec<String>,
    /// How it is played, such as `Roleplay`.
    pub mode: Option<String>,
    /// What awaits the player, in one line.
    pub summary: Option<String>,
    /// SHA-256 of the picture for the list.
    pub picture: Option<String>,
    pub is_favourite: bool,
    /// When the player was there last, in Unix milliseconds.
    pub played: Option<u64>,
    pub ban: Option<Ban>,
    pub fit: Fit,
    /// Why the game does not fit.
    pub reasons: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Fit {
    Yes,
    No,
    Unknown,
}

/// Which servers the owner of the launcher wants to show.
pub enum Choice {
    All,
    /// In this order.
    Only(Vec<SubjectId>),
    Approved(Arc<approved::List>),
}

impl Choice {
    fn place(&self, id: SubjectId) -> Option<usize> {
        match self {
            Self::All => None,
            Self::Only(only) => only.iter().position(|one| *one == id),
            // Those that nobody has looked at come last.
            Self::Approved(list) => Some(list.place(&id.0).unwrap_or(usize::MAX)),
        }
    }

    fn word(&self, id: SubjectId, said: &Announcement) -> Word<'_> {
        match self {
            Self::All => Word::Free,
            Self::Only(_) if self.place(id).is_some() => Word::Free,
            Self::Only(_) => Word::Hidden,
            Self::Approved(list) => list.word(&id.0, &said.game, &said.name),
        }
    }

    /// What players may see of an announcement. `None` for nothing.
    fn shown<'a>(&self, id: SubjectId, said: &'a Announcement) -> Option<Cow<'a, Announcement>> {
        let own = &said.about;
        match self.word(id, said) {
            Word::Hidden => None,
            Word::Free => Some(Cow::Borrowed(said)),
            Word::New => Some(Cow::Owned(Announcement {
                about: About {
                    picture: None,
                    ..own.clone()
                },
                ..said.clone()
            })),
            Word::Card(card) => Some(Cow::Owned(Announcement {
                name: approved::text(card.name.as_ref(), None).unwrap_or_else(|| said.name.clone()),
                about: about(own, &card.mode, &card.summary, card.picture),
                ..said.clone()
            })),
        }
    }

    /// The project that a server names, unless the owner has refused the one that leads it.
    fn project(&self, server: &catalog::Server) -> Option<SubjectId> {
        let is_refused = |id: &SubjectId| match self {
            Self::Approved(list) => list.refused.contains(&id.0),
            _ => false,
        };
        server.project.filter(|id| !is_refused(id))
    }

    /// What players may see of a project.
    fn tile<'a>(&self, listed: &'a catalog::ListedProject) -> (String, Cow<'a, About>) {
        let (name, own) = (&listed.project.name, &listed.project.about);
        let Self::Approved(list) = self else {
            return (name.clone(), Cow::Borrowed(own));
        };
        match list.project(&listed.id.0) {
            Some(tile) => (
                approved::text(tile.name.as_ref(), Some(name)).unwrap_or_else(|| name.clone()),
                Cow::Owned(about(own, &tile.mode, &tile.summary, tile.picture)),
            ),
            None if list.is_open => (name.clone(), Cow::Owned(about(own, &None, &None, None))),
            None => (name.clone(), Cow::Borrowed(own)),
        }
    }
}

/// The words of the owner before those of the server, and only the approved picture.
fn about(
    own: &About,
    mode: &Option<String>,
    summary: &Option<String>,
    picture: Option<approved::Hash>,
) -> About {
    About {
        languages: own.languages.clone(),
        mode: approved::text(mode.as_ref(), own.mode.as_ref()),
        summary: approved::text(summary.as_ref(), own.summary.as_ref()),
        picture: picture.map(|hash| PictureHash(hash.0)),
    }
}

/// Puts what the Hubs returned and what is saved into one list.
pub fn list(
    brand: &Brand,
    choice: &Choice,
    setup: &Setup,
    profile: Option<&Profile>,
    history: &History,
    found: &Found,
) -> Vec<Server> {
    let games = brand.game.ids();
    let mut servers = BTreeMap::new();
    for (id, saved) in profile.iter().flat_map(|profile| profile.servers()) {
        if let Some(announcement) = saved.announcement()
            && games.contains(&announcement.game.as_str())
            && let Some(shown) = choice.shown(id, &announcement)
        {
            servers.insert(id.0, saved_server(id, &shown, setup));
        }
    }
    for server in &found.catalog.servers {
        let said = &server.announcement;
        if games.contains(&said.game.as_str())
            && let Some(shown) = choice.shown(server.id, said)
        {
            let is_saved = servers.contains_key(&server.id.0);
            let project = choice.project(server).map(|id| hex::encode(id.0));
            let hubs = server.hubs.len();
            let listed = Server {
                project,
                hubs,
                is_saved,
                ..listed_server(server.id, &shown, setup)
            };
            servers.insert(server.id.0, listed);
        }
    }
    let mut servers: Vec<_> = servers.into_iter().collect();
    // The owner's order, and otherwise the servers where people are. A saved
    // server that no Hub lists comes last.
    servers.sort_by_key(|(id, server)| {
        let place = choice.place(SubjectId(*id));
        let players = server.players.map_or((1, 0), |players| (0, players));
        (place, players.0, std::cmp::Reverse(players.1))
    });
    let mut servers: Vec<_> = servers.into_iter().map(|(_, server)| server).collect();
    for server in &mut servers {
        server.recall(history);
    }
    servers
}

/// The servers without a node, which come after all others. Only the owner's signed list
/// lets them in.
pub fn outside(
    brand: &Brand,
    choice: &Choice,
    history: &History,
    found: &Found,
    servers: &[outside::Server],
) -> Vec<Server> {
    let Choice::Approved(list) = choice else {
        return Vec::new();
    };
    let games = brand.game.ids();
    let nodes: Vec<_> = found
        .catalog
        .servers
        .iter()
        .flat_map(|server| {
            let said = &server.announcement;
            let there = said.endpoints.iter();
            let there = there.filter(|endpoint| endpoint.purpose == Purpose::Game);
            there.map(|there| {
                let address = outside::address(&there.host, there.port);
                (&server.id.0, said.game.as_str(), address)
            })
        })
        .collect();
    let servers = servers
        .iter()
        .filter(|server| games.contains(&server.game.as_str()))
        .filter(|server| server.is_shown(list, nodes.iter().cloned()));
    let servers = servers.map(|server| {
        let mut shown = Server {
            id: hex::encode(server.id()),
            name: clean(&server.name),
            players: Some(server.players),
            max_players: Some(server.max_players),
            queue: Some(0),
            game: server.game.clone(),
            project: None,
            hubs: 0,
            is_saved: false,
            is_outside: true,
            is_locked: server.locked,
            languages: server.languages.clone(),
            mode: server.mode.as_deref().map(clean),
            summary: server.summary.as_deref().map(clean),
            picture: server.picture.clone(),
            is_favourite: false,
            played: None,
            ban: None,
            fit: Fit::Unknown,
            reasons: Vec::new(),
        };
        shown.recall(history);
        shown
    });
    let mut servers: Vec<_> = servers.collect();
    servers.sort_by_key(|server| std::cmp::Reverse(server.players));
    servers
}

impl Server {
    /// Adds what this launcher remembers.
    fn recall(&mut self, history: &History) {
        self.is_favourite = history.favourites.contains(&self.id);
        self.played = history.played.get(&self.id).copied();
        self.ban = history.bans.get(&self.id).cloned();
    }
}

/// The projects of these servers.
pub fn projects(
    catalog: &Catalog,
    choice: &Choice,
    history: &History,
    servers: &[Server],
) -> Vec<Project> {
    let listed = catalog.projects.iter().map(|listed| {
        let (name, about) = choice.tile(listed);
        let id = hex::encode(listed.id.0);
        Project {
            is_favourite: history.favourites.contains(&id),
            id,
            name: clean(&name),
            languages: about.languages.clone(),
            mode: about.mode.as_deref().map(clean),
            summary: about.summary.as_deref().map(clean),
            picture: about.picture.map(|hash| hex::encode(hash.0)),
        }
    });
    let is_shown = |project: &Project| {
        let mut servers = servers.iter();
        servers.any(|server| server.project.as_ref() == Some(&project.id))
    };
    listed.filter(is_shown).collect()
}

/// Where a server answers the sign-in, the preferred address first.
pub fn sign_in_address(endpoints: &[Endpoint]) -> Option<(String, u16)> {
    let is_node = |endpoint: &&Endpoint| {
        endpoint.purpose == Purpose::Node && endpoint.transport == Transport::Tcp
    };
    let first = endpoints.iter().filter(is_node);
    let first = first.min_by_key(|endpoint| endpoint.priority)?;
    Some((first.host.clone(), first.port))
}

fn saved_server(id: SubjectId, announcement: &Announcement, setup: &Setup) -> Server {
    let (fit, reasons) = fit(announcement, setup);
    let about = &announcement.about;
    Server {
        id: hex::encode(id.0),
        name: clean(&announcement.name),
        players: None,
        max_players: None,
        queue: None,
        game: announcement.game.clone(),
        project: None,
        hubs: 0,
        is_saved: true,
        is_outside: false,
        is_locked: false,
        languages: about.languages.clone(),
        mode: about.mode.as_deref().map(clean),
        summary: about.summary.as_deref().map(clean),
        picture: about.picture.map(|hash| hex::encode(hash.0)),
        is_favourite: false,
        played: None,
        ban: None,
        fit,
        reasons,
    }
}

fn listed_server(id: SubjectId, announcement: &Announcement, setup: &Setup) -> Server {
    Server {
        players: Some(announcement.players),
        max_players: Some(announcement.max_players),
        queue: Some(announcement.queue),
        ..saved_server(id, announcement, setup)
    }
}

fn fit(announcement: &Announcement, setup: &Setup) -> (Fit, Vec<String>) {
    let unknown = Descriptor::default();
    let server = announcement.compat.as_ref().unwrap_or(&unknown);
    // The game is right already, because all others were left out.
    let setup = Setup {
        game: Some(announcement.game.clone()),
        ..setup.clone()
    };
    let findings = compare(&announcement.game, server, &setup);
    let fit = match findings.verdict() {
        Verdict::Compatible => Fit::Yes,
        Verdict::Incompatible => Fit::No,
        Verdict::Unknown => Fit::Unknown,
    };
    let reasons = findings.incompatible.iter().map(|reason| clean(reason));
    (fit, reasons.collect())
}

#[cfg(test)]
mod tests {
    use crustline_client::catalog::ListedProject;
    use crustline_core::project;

    use super::*;

    #[test]
    fn a_project_is_shown_only_with_a_server() {
        let listed = |id: u8, name: &str| ListedProject {
            id: SubjectId([id; 32]),
            project: project::Project {
                name: name.into(),
                game: "org.example.game".into(),
                servers: Vec::new(),
                about: About::default(),
            },
        };
        let catalog = Catalog {
            projects: vec![listed(1, "One\u{202e}"), listed(2, "Two")],
            ..Catalog::default()
        };
        let server = Server {
            id: "a".into(),
            name: String::new(),
            players: None,
            max_players: None,
            queue: None,
            game: "org.example.game".into(),
            project: Some("01".repeat(32)),
            hubs: 0,
            is_saved: false,
            is_outside: false,
            is_locked: false,
            languages: Vec::new(),
            mode: None,
            summary: None,
            picture: None,
            is_favourite: false,
            played: None,
            ban: None,
            fit: Fit::Unknown,
            reasons: Vec::new(),
        };
        let mut history = History::default();
        history.set_favourite(&"01".repeat(32), true);
        let projects = projects(&catalog, &Choice::All, &history, &[server]);
        assert!(projects[0].is_favourite);
        let names: Vec<_> = projects.iter().map(|project| &project.name).collect();
        assert_eq!(names, ["One"]);
    }

    #[test]
    fn a_card_replaces_the_words_but_not_the_facts() {
        let said = |game: &str| Announcement {
            name: "Rude".into(),
            game: game.into(),
            endpoints: Vec::new(),
            players: 5,
            max_players: 9,
            queue: 0,
            compat: None,
            about: About {
                mode: Some("Rude".into()),
                summary: Some("Rude".into()),
                picture: Some(PictureHash([6; 32])),
                ..About::default()
            },
            project: None,
            has_join_screen: false,
        };
        let card = approved::Card {
            game: "one".into(),
            name: Some("Quiet".into()),
            mode: Some(String::new()),
            summary: Some("By the sea".into()),
            picture: Some(approved::Hash([7; 32])),
            ..approved::Card::default()
        };
        let server = |id: u8, cards| approved::Server {
            id: [id; 32],
            name: String::new(),
            cards,
        };
        let list = approved::List {
            version: 1,
            servers: vec![server(1, Some(vec![card])), server(2, None)],
            pictures: Vec::new(),
            is_open: false,
            refused: vec![[4; 32]],
        };
        let open = approved::List {
            is_open: true,
            ..list.clone()
        };
        let [choice, open] = [list, open].map(|list| Choice::Approved(Arc::new(list)));
        let show_in = |choice: &Choice, id: u8, game: &str| {
            let said = said(game);
            let shown = choice.shown(SubjectId([id; 32]), &said)?;
            Some(listed_server(
                SubjectId([id; 32]),
                &shown,
                &Setup::default(),
            ))
        };
        let show = |id, game| show_in(&choice, id, game);
        let shown = show(1, "one").unwrap();
        assert_eq!((shown.name.as_str(), shown.players), ("Quiet", Some(5)));
        assert_eq!(shown.summary.as_deref(), Some("By the sea"));
        assert_eq!((shown.mode, shown.picture), (None, Some("07".repeat(32))));
        // A list from before there were cards.
        assert_eq!(show(2, "one").unwrap().name, "Rude");
        assert_eq!((show(1, "two"), show(3, "one")), (None, None));
        // In an open list, a new server has its own words, but no picture.
        let new = show_in(&open, 3, "one").unwrap();
        assert_eq!((new.name.as_str(), new.picture), ("Rude", None));
        assert_eq!(show_in(&open, 4, "one"), None);
        assert!(open.place(SubjectId([3; 32])) > open.place(SubjectId([2; 32])));
    }
}
