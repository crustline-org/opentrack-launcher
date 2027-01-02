//! Servers that run no node, which a Hub takes from the official lists of their
//! multiplayers. `crustline-outside` in crustline-core writes the same list.
//!
//! Nothing here is signed. So only Hubs that the owner has named are asked, these servers
//! are shown apart from the others, and nobody signs in to them. The owner can refuse
//! each of them in the signed list, by [`Server::id`].

use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::net::{Ipv6Addr, SocketAddrV4};
use std::time::Duration;

use anyhow::{Context as _, Result, ensure};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer};
use sha2::{Digest as _, Sha256};
use tokio::task::JoinSet;
use tokio::time::{Instant, timeout_at};

use crate::{Ask, List, Word};

/// Where a Hub has the list. Without the question, it leaves out the servers that are empty
/// or need a password, and the pictures. An older Hub does so always.
pub const PATH: &str = "outside";
pub const QUESTION: &[(&str, &str)] = &[("all", "1")];
/// Comes before what is hashed, so that the number of such a server is never the
/// ServerID of a real one.
const PURPOSE: &str = "opentrack outside server v1\n";
const MAX_FILE: usize = 256 * 1024;
const MAX_SERVERS: usize = 1000;
const MAX_NAME: usize = 64;
const MAX_PLACES: u64 = 10_000;
const MAX_MODE: usize = 24;
const MAX_LANGUAGES: usize = 8;
const MAX_SUMMARY: usize = 120;
/// For all Hubs together.
const PATIENCE: Duration = Duration::from_secs(4);

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Server {
    /// What a server with a node would announce as its game.
    pub game: String,
    /// Where the game goes, such as `192.0.2.1:30120`. A name has no capitals.
    pub address: String,
    /// SHA-256 of the certificate, for a game that checks it.
    pub fingerprint: Option<String>,
    pub name: String,
    pub players: u64,
    pub max_players: u64,
    /// It lets in only who knows a password.
    #[serde(default)]
    pub locked: bool,
    /// SHA-256 of its picture, which the Hubs have like all others.
    pub picture: Option<String>,
    /// How it is played, such as `Roleplay`.
    #[serde(default, deserialize_with = "known")]
    pub mode: Option<String>,
    /// Codes such as `en`.
    #[serde(default, deserialize_with = "known")]
    pub languages: Vec<String>,
    /// One line of the owner of the server.
    #[serde(default, deserialize_with = "known")]
    pub summary: Option<String>,
}

/// What only describes a server is left out if it is not as expected. The server stays.
fn known<'a, T: Default + DeserializeOwned, D: Deserializer<'a>>(from: D) -> Result<T, D::Error> {
    let value = serde_json::Value::deserialize(from)?;
    Ok(serde_json::from_value(value).unwrap_or_default())
}

impl Server {
    /// Takes the place of a ServerID.
    pub fn id(&self) -> [u8; 32] {
        Sha256::digest(format!("{PURPOSE}{}\n{}", self.game, self.address)).into()
    }

    /// A stranger wrote all of it, and the address goes into the orders for a game.
    fn is_sound(&self) -> bool {
        let is_hash = |text: &String| {
            text.len() == 64 && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        };
        is_address(&self.address)
            && self.fingerprint.as_ref().is_none_or(is_hash)
            && self.picture.as_ref().is_none_or(is_hash)
            && !self.name.is_empty()
            && self.name.chars().count() <= MAX_NAME
            && self.players <= self.max_players
            && self.max_players <= MAX_PLACES
    }

    /// Leaves out what is too long or no code.
    fn tidy(mut self) -> Self {
        let fits = |text: &String, most| !text.trim().is_empty() && text.chars().count() <= most;
        self.mode = self.mode.filter(|mode| fits(mode, MAX_MODE));
        self.summary = self.summary.filter(|text| fits(text, MAX_SUMMARY));
        self.languages.retain(|code| {
            matches!(code.len(), 2 | 3) && code.bytes().all(|b| b.is_ascii_lowercase())
        });
        self.languages.truncate(MAX_LANGUAGES);
        self
    }

    /// Whether the owner lets it be shown. `known` are the game and the address of each
    /// server with a node, by its ServerID: one that the owner has approved takes the
    /// place of this one. Of the others nobody knows whether the address is theirs.
    pub fn is_shown<'a>(
        &self,
        list: &List,
        known: impl IntoIterator<Item = (&'a [u8; 32], &'a str, String)>,
    ) -> bool {
        let is_open = matches!(
            list.word(&self.id(), &self.game, &self.name),
            Word::New | Word::Free
        );
        is_open
            && !known.into_iter().any(|(id, game, address)| {
                game == self.game && address == self.address && list.place(id).is_some()
            })
    }
}

/// As [`Server::address`] is written, for a comparison.
pub fn address(host: &str, port: u16) -> String {
    match host.parse::<Ipv6Addr>() {
        Ok(ip) => format!("[{ip}]:{port}"),
        Err(_) => format!("{}:{port}", host.to_ascii_lowercase()),
    }
}

/// Leaves out what cannot be used. One address can be in the list several times, such as
/// once for each mode of the server. The game goes only to the address, so the one with
/// the most players stays.
pub fn read(file: &[u8]) -> Result<Vec<Server>> {
    #[derive(Deserialize)]
    struct File {
        servers: Vec<serde_json::Value>,
    }
    ensure!(file.len() <= MAX_FILE, "the list is too large");
    let file: File = serde_json::from_slice(file).context("this is not a list of servers")?;
    let servers = file.servers.into_iter();
    let servers = servers.filter_map(|server| Server::deserialize(server).ok());
    let mut places: HashMap<_, usize> = HashMap::new();
    let mut found: Vec<Server> = Vec::new();
    for server in servers.filter(Server::is_sound).map(Server::tidy) {
        match places.entry(server.id()) {
            Entry::Occupied(place) => {
                let other = &mut found[*place.get()];
                if server.players > other.players {
                    *other = server;
                }
            }
            Entry::Vacant(place) if found.len() < MAX_SERVERS => {
                place.insert(found.len());
                found.push(server);
            }
            Entry::Vacant(_) => {}
        }
    }
    Ok(found)
}

/// The list of the first Hub that has one. Empty without any.
pub async fn ask(hubs: &[Ask]) -> Vec<Server> {
    let mut tasks = JoinSet::new();
    for hub in hubs {
        tasks.spawn(hub());
    }
    let deadline = Instant::now() + PATIENCE;
    while let Ok(Some(answer)) = timeout_at(deadline, tasks.join_next()).await {
        // A Hub that has just started has nothing yet.
        if let Ok(Some(file)) = answer
            && let Ok(servers) = read(&file)
            && !servers.is_empty()
        {
            return servers;
        }
    }
    Vec::new()
}

/// `192.0.2.1:1`, `[2001:db8::1]:1` or `play.example.org:1`, each in its only spelling.
fn is_address(text: &str) -> bool {
    if let Ok(address) = text.parse::<SocketAddrV4>() {
        return address.port() != 0 && address.to_string() == text;
    }
    let Some((host, port)) = text.rsplit_once(':') else {
        return false;
    };
    if !port
        .parse::<u16>()
        .is_ok_and(|number| number != 0 && number.to_string() == port)
    {
        return false;
    }
    if let Some(inner) = host.strip_prefix('[') {
        let inner = inner.strip_suffix(']').unwrap_or_default();
        return inner
            .parse::<Ipv6Addr>()
            .is_ok_and(|ip| ip.to_string() == inner);
    }
    let labels: Vec<_> = host.split('.').collect();
    let is_label = |label: &&str| {
        (1..=63).contains(&label.len())
            && label
                .bytes()
                .all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'-'))
            && !label.starts_with('-')
            && !label.ends_with('-')
    };
    // The last part of a name has letters, and that of an address in digits has none.
    let is_name = |label: &&str| label.starts_with(|first: char| first.is_ascii_lowercase());
    host.len() <= 253
        && labels.len() >= 2
        && labels.iter().all(is_label)
        && labels.last().is_some_and(is_name)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;

    const GAME: &str = "org.example.game";

    fn server(address: &str) -> Server {
        Server {
            game: GAME.into(),
            address: address.into(),
            fingerprint: None,
            name: "Harbor".into(),
            players: 1,
            max_players: 100,
            locked: false,
            picture: None,
            mode: None,
            languages: Vec::new(),
            summary: None,
        }
    }

    fn list(name: &str, refused: Vec<[u8; 32]>) -> List {
        List {
            version: 1,
            servers: vec![crate::Server {
                id: [1; 32],
                name: name.into(),
                cards: Some(Vec::new()),
            }],
            pictures: Vec::new(),
            is_open: true,
            refused,
        }
    }

    /// `crustline-outside` has this test with the same number.
    #[test]
    fn the_number_is_the_same_everywhere() {
        assert_eq!(
            hex::encode(server("192.0.2.1:30120").id()),
            "217d8618e4efa7c81b3e393ca7915e8e0c15a45a6e800b2aef7979a55d71b95c"
        );
    }

    #[test]
    fn what_could_become_another_order_is_left_out() {
        let servers = [
            r#"{"game":"a","address":"8.8.8.8:1","name":"A","players":1,"max_players":2,"new":1}"#,
            r#"{"game":"a","address":"play.example.org:1","fingerprint":null,"name":"B","players":1,"max_players":2}"#,
            r#"{"game":"a","address":"[2001:db8::1]:1","name":"C","players":1,"max_players":2}"#,
            r#"{"game":"a","address":"8.8.8.8:1 x","name":"D","players":1,"max_players":2}"#,
            r#"{"game":"a","address":"localhost:1","name":"E","players":1,"max_players":2}"#,
            r#"{"game":"a","address":"8.8.8.8:1","fingerprint":"0\nquit","name":"F","players":1,"max_players":2}"#,
            r#"{"game":"a","address":"8.8.8.8:1","name":"G","players":3,"max_players":2}"#,
            r#"{"game":"a"}"#,
        ];
        let file = format!(r#"{{"servers":[{}]}}"#, servers.join(","));
        let read = read(file.as_bytes()).unwrap();
        let names: Vec<_> = read.iter().map(|server| server.name.as_str()).collect();
        assert_eq!(names, ["A", "B", "C"]);
        assert!(super::read(b"[]").is_err());
    }

    #[test]
    fn a_wrong_description_does_not_cost_the_server() {
        let read = |more: &str| {
            let file = format!(
                r#"{{"servers":[{{"game":"a","address":"8.8.8.8:1","name":"A","players":1,"max_players":2,{more}}}]}}"#
            );
            super::read(file.as_bytes()).unwrap().remove(0)
        };
        let good = read(r#""mode":"Roleplay","languages":["en","EN","x y"],"summary":"Jobs""#);
        assert_eq!(good.mode.as_deref(), Some("Roleplay"));
        assert_eq!(good.languages, ["en"]);
        assert_eq!(good.summary.as_deref(), Some("Jobs"));
        let long = "x".repeat(121);
        let wrong = read(&format!(r#""mode":7,"languages":"en","summary":"{long}""#));
        assert_eq!((wrong.mode, wrong.summary), (None, None));
        assert!(wrong.languages.is_empty());
    }

    #[test]
    fn of_one_address_the_fullest_stays() {
        let servers = [
            ("free roam", 1, 0),
            ("other", 2, 1),
            ("story mode", 1, 3),
            ("x", 1, 2),
        ];
        let servers = servers.map(|(name, port, players)| {
            format!(
                r#"{{"game":"a","address":"8.8.8.8:{port}","name":"{name}","players":{players},"max_players":9}}"#
            )
        });
        let file = format!(r#"{{"servers":[{}]}}"#, servers.join(","));
        let read = read(file.as_bytes()).unwrap();
        let names: Vec<_> = read.iter().map(|server| server.name.as_str()).collect();
        assert_eq!(names, ["story mode", "other"]);
    }

    #[test]
    fn the_owner_decides_and_an_approved_node_takes_its_place() {
        let server = server("192.0.2.1:30120");
        let none = || Vec::<(&[u8; 32], &str, String)>::new();
        assert!(server.is_shown(&list("Other", Vec::new()), none()));
        assert!(!server.is_shown(&list("Other", vec![server.id()]), none()));
        assert!(!server.is_shown(&list("HARBOR", Vec::new()), none()));
        let node = |id, port| vec![(id, GAME, address("192.0.2.1", port))];
        let list = list("Other", Vec::new());
        assert!(!server.is_shown(&list, node(&[1; 32], 30120)));
        assert!(server.is_shown(&list, node(&[1; 32], 30121)));
        // Anybody can announce any address.
        assert!(server.is_shown(&list, node(&[2; 32], 30120)));
        assert_eq!(address("Play.Example.org", 1), "play.example.org:1");
        assert_eq!(address("2001:DB8::1", 1), "[2001:db8::1]:1");
    }

    #[tokio::test]
    async fn one_hub_is_enough() {
        let hub = |file: Option<&'static str>| -> Ask {
            Arc::new(move || Box::pin(async move { file.map(|file| file.as_bytes().to_vec()) }))
        };
        let empty = r#"{"servers":[]}"#;
        let full = r#"{"servers":[{"game":"a","address":"8.8.8.8:1","name":"A","players":1,"max_players":2}]}"#;
        let silent: Ask = Arc::new(|| Box::pin(std::future::pending()));
        let hubs = [silent, hub(None), hub(Some(empty)), hub(Some(full))];
        assert_eq!(ask(&hubs).await.len(), 1);
        assert!(ask(&hubs[1..3]).await.is_empty());
    }
}
