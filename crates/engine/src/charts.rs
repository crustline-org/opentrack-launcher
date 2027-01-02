//! How many players there were. Somebody measures it and publishes one file
//! for each game, because Hubs keep no history.
//!
//! The files are not signed, so only charts come from them. Which servers there
//! are and how many players they have now comes from the Hubs.

use std::collections::HashMap;
use std::time::Duration;

use anyhow::{Context, Result, ensure};
use crustline_net::system_clock;
use reqwest::{Client, redirect};
use serde::{Deserialize, Serialize};
use url::Url;

/// For all games together. Some systems look for an unknown name for very long.
const TIMEOUT: Duration = Duration::from_secs(10);
/// Enough for more than 10,000 servers.
const MAX_FILE: usize = 8 * 1024 * 1024;
/// More points than any chart needs.
const MAX_POINTS: usize = 2000;
/// A chart that ends earlier would look as if it were about now.
const MAX_AGE_MS: u64 = 2 * 60 * 60 * 1000;

/// Average numbers of players, oldest first.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Series {
    /// When the first point begins, in Unix milliseconds.
    pub from: u64,
    /// How long a point is, in milliseconds.
    pub step: u64,
    /// `None` where nothing was measured, which is not the same as no players.
    pub players: Vec<Option<u64>>,
}

/// Some servers of the launcher together.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Span {
    pub day: Series,
    pub week: Series,
}

/// All servers of the launcher together.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Totals {
    #[serde(flatten)]
    pub all: Span,
    /// Only the servers with a node, if that was measured.
    pub connected: Option<Span>,
}

#[derive(Debug, Deserialize)]
struct File {
    version: u32,
    game: String,
    updated_at: u64,
    #[serde(flatten)]
    all: Span,
    connected: Option<Span>,
    /// At the same times as the points of `day`.
    servers: HashMap<String, Vec<Option<u64>>>,
}

/// Of one or more games.
#[derive(Debug)]
pub struct Charts(Vec<File>);

impl Series {
    fn empty_like(&self) -> Self {
        Self {
            players: vec![None; self.players.len()],
            ..*self
        }
    }

    /// Adds points that begin at `from`. They can be a little earlier or later
    /// than the own ones, because each game has its own file.
    fn add(&mut self, from: u64, players: &[Option<u64>]) {
        let (own, other) = (i128::from(self.from), i128::from(from));
        let step = i128::from(self.step.max(1));
        let shift = (other - own + step / 2).div_euclid(step);
        for (point, more) in players.iter().enumerate() {
            let place = usize::try_from(point as i128 + shift).ok();
            let sum = place.and_then(|place| self.players.get_mut(place));
            if let (Some(sum), Some(more)) = (sum, more) {
                *sum = Some(sum.unwrap_or_default().saturating_add(*more));
            }
        }
    }
}

impl File {
    fn read(file: &[u8], game: &str, now: u64) -> Result<Self> {
        let file: Self = serde_json::from_slice(file)?;
        ensure!(file.version == 1, "version {} is unknown", file.version);
        ensure!(file.game == game, "the file is about {}", file.game);
        let age = now.saturating_sub(file.updated_at);
        ensure!(age <= MAX_AGE_MS, "the file is too old");
        let spans = [Some(&file.all), file.connected.as_ref()];
        let spans = spans.into_iter().flatten();
        for series in spans.flat_map(|span| [&span.day, &span.week]) {
            ensure!(
                series.players.len() <= MAX_POINTS && series.step > 0,
                "the chart makes no sense"
            );
        }
        Ok(file)
    }
}

/// Adds up the same series of several games.
fn sum<'a>(series: impl Iterator<Item = &'a Series> + Clone) -> Option<Series> {
    // The newest one has the points of now.
    let newest = series.clone().max_by_key(|series| series.from)?;
    let mut sum = newest.empty_like();
    for other in series.filter(|other| other.step == newest.step) {
        sum.add(other.from, &other.players);
    }
    Some(sum)
}

impl Span {
    fn sum<'a>(spans: impl Iterator<Item = &'a Self> + Clone) -> Option<Self> {
        Some(Self {
            day: sum(spans.clone().map(|span| &span.day))?,
            week: sum(spans.map(|span| &span.week))?,
        })
    }
}

impl Charts {
    pub fn totals(&self) -> Totals {
        let files = self.0.iter();
        Totals {
            all: Span::sum(files.clone().map(|file| &file.all)).expect("there is a file"),
            connected: Span::sum(files.filter_map(|file| file.connected.as_ref())),
        }
    }

    /// The last day of these servers together. They have the same game.
    pub fn servers(&self, ids: &[String]) -> Option<Series> {
        let is_known = |file: &&File| ids.iter().any(|id| file.servers.contains_key(id));
        let file = self.0.iter().find(is_known)?;
        let day = &file.all.day;
        let mut sum = day.empty_like();
        for players in ids.iter().filter_map(|id| file.servers.get(id)) {
            sum.add(day.from, players);
        }
        Some(sum)
    }
}

/// Reads the files of these games. A game without one has no servers yet.
pub async fn read(base: &Url, games: &[&str]) -> Result<Charts> {
    let client = Client::builder()
        .timeout(TIMEOUT)
        .redirect(redirect::Policy::none())
        .build()?;
    let asked = games.iter().map(|game| {
        let (client, base, game) = (client.clone(), base.clone(), (*game).to_owned());
        tokio::spawn(async move { fetch(&client, &base, &game).await })
    });
    let asked: Vec<_> = asked.collect();
    let mut files = Vec::new();
    let mut problem = None;
    for file in asked {
        match file.await? {
            Ok(file) => files.push(file),
            Err(error) => problem = Some(error),
        }
    }
    match problem {
        Some(error) if files.is_empty() => Err(error),
        _ => Ok(Charts(files)),
    }
}

async fn fetch(client: &Client, base: &Url, game: &str) -> Result<File> {
    let mut url = base.clone();
    url.path_segments_mut()
        .ok()
        .context("the address of the history has no path")?
        .pop_if_empty()
        .push("history")
        .push(&format!("{game}.json"));
    let mut response = client.get(url).send().await?.error_for_status()?;
    let mut file = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        ensure!(
            file.len() + chunk.len() <= MAX_FILE,
            "the file is too large"
        );
        file.extend_from_slice(&chunk);
    }
    File::read(&file, game, system_clock())
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: u64 = 10_000_000;

    fn file(game: &str, from: u64, players: &str, servers: &str) -> Result<File> {
        let text = format!(
            r#"{{"version":1,"game":"{game}","updated_at":{NOW},
            "day":{{"from":{from},"step":10,"players":{players}}},
            "week":{{"from":0,"step":40,"players":[null,7]}},
            "servers":{servers}}}"#
        );
        File::read(text.as_bytes(), game, NOW)
    }

    #[test]
    fn games_and_servers_are_added_up() {
        let one = file(
            "one",
            1000,
            "[null,5,9]",
            r#"{"a":[null,5,6],"b":[null,null,3]}"#,
        );
        let two = file("two", 1011, "[1,2,3]", r#"{"c":[1,2,3]}"#);
        let charts = Charts(vec![one.unwrap(), two.unwrap()]);
        let totals = charts.totals();
        assert_eq!(totals.all.day.from, 1011);
        assert_eq!(totals.all.day.players, [Some(6), Some(11), Some(3)]);
        assert_eq!(totals.all.week.players, [None, Some(14)]);
        assert_eq!(totals.connected, None);
        let ids = ["b", "a", "x"].map(String::from);
        let servers = charts.servers(&ids).unwrap();
        assert_eq!(servers.players, [None, Some(5), Some(9)]);
        assert_eq!(charts.servers(&["x".into()]), None);
    }

    #[test]
    fn servers_with_a_node_are_added_up_alone() {
        let text = format!(
            r#"{{"version":1,"game":"one","updated_at":{NOW},"servers":{{}},
            "day":{{"from":0,"step":10,"players":[9]}},"week":{{"from":0,"step":40,"players":[8]}},
            "connected":{{"day":{{"from":0,"step":10,"players":[2]}},
            "week":{{"from":0,"step":40,"players":[1]}}}}}}"#
        );
        let one = File::read(text.as_bytes(), "one", NOW).unwrap();
        // This one does not say which servers have a node.
        let two = file("two", 0, "[5]", "{}").unwrap();
        let totals = Charts(vec![one, two]).totals();
        assert_eq!(totals.all.day.players, [Some(14)]);
        let connected = totals.connected.as_ref().unwrap();
        assert_eq!(connected.day.players, [Some(2)]);
        // The interface finds the numbers of all servers at the top.
        let sent = serde_json::to_value(&totals).unwrap();
        assert_eq!(sent["day"]["players"][0], 14);
        assert_eq!(sent["connected"]["week"]["players"][0], 1);

        let odd = text.replace(r#""step":10,"players":[2]"#, r#""step":0,"players":[2]"#);
        assert!(File::read(odd.as_bytes(), "one", NOW).is_err());
    }

    #[test]
    fn a_file_that_does_not_fit_is_refused() {
        assert!(File::read(b"{}", "one", NOW).is_err());
        let text = r#"{"version":1,"game":"one","updated_at":5,"servers":{},
            "day":{"from":0,"step":1,"players":[]},"week":{"from":0,"step":1,"players":[]}}"#;
        assert!(File::read(text.as_bytes(), "one", 5).is_ok());
        assert!(File::read(text.as_bytes(), "two", 5).is_err());
        assert!(File::read(text.as_bytes(), "one", 5 + MAX_AGE_MS + 1).is_err());
        let still = text.replace(r#""step":1"#, r#""step":0"#);
        assert!(File::read(still.as_bytes(), "one", 5).is_err());
    }

    #[test]
    fn numbers_from_a_stranger_cannot_stop_the_launcher() {
        let huge = u64::MAX;
        let a = file("one", huge, &format!("[{huge},{huge}]"), "{}").unwrap();
        let b = file("two", 0, &format!("[{huge},1]"), "{}").unwrap();
        let totals = Charts(vec![a, b]).totals();
        assert_eq!(totals.all.day.players, [Some(huge), Some(huge)]);
    }
}
