//! The servers that the owner of a launcher has approved, in their order.
//!
//! Anybody can announce a server to a Hub, with any number of players and any picture.
//! So the owner signs a list with the pictures that may be shown. In an `open` list,
//! all other servers appear too, without pictures and below those of the owner, unless
//! they are `refused`. Otherwise only its servers are shown. The list may come from
//! anywhere, because the signature and the version are what counts: a site can
//! withhold a newer list, but not change one or go back to an older one.
//!
//! `crust-release approve` in crustline-core makes the file:
//!
//! ```json
//! {"signed": "{\"network\":\"…\",\"version\":1,\"servers\":[{\"id\":\"…\",\"name\":\"…\"}]}",
//!  "signature": "3045…"}
//! ```
//!
//! `signed` is text, so that everybody checks the same bytes.
//!
//! A server may have `cards`, one for each game: the pictures that the owner has
//! approved, and texts in place of those of the server. See [`Card`] and [`List::word`].

pub mod outside;

use std::collections::HashMap;
use std::fmt;
use std::fs;
use std::path::PathBuf;
use std::pin::Pin;
use std::str::FromStr;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use anyhow::{Context as _, Result, ensure};
use p256::ecdsa::signature::Verifier as _;
use p256::ecdsa::{Signature, VerifyingKey};
use serde::{Deserialize, Deserializer, de};
use sha2::{Digest as _, Sha256};
use tokio::task::JoinSet;
use tokio::time::{Instant, timeout_at};
use url::Url;

/// Comes before the text that is signed, so that a signature for something else,
/// such as a release, never counts here.
const PURPOSE: &[u8] = b"opentrack approved servers v1\n";
/// Room for thousands of servers.
const MAX_FILE: usize = 1024 * 1024;
/// A picture for a join screen has at most 240 KiB.
const MAX_PICTURE: usize = 256 * 1024;
/// Beside the list, for pictures that no Hub has. Their names are their SHA-256.
const PICTURES: &str = "pictures/";
/// For all sites together.
const PATIENCE: Duration = Duration::from_secs(4);
/// For the others after the first has answered. A newer list there is found next time.
const GRACE: Duration = Duration::from_secs(1);
/// How long a list is used before the sites are asked again.
const FRESH: Duration = Duration::from_secs(5 * 60);
/// The same after no site had an answer.
const RETRY: Duration = Duration::from_secs(30);

/// A place that is not a site, such as a Hub, which proves its identity in its own way.
/// `None` if it has no list or does not answer. The answer is checked like all others.
pub type Ask = Arc<dyn Fn() -> Pin<Box<dyn Future<Output = Option<Vec<u8>>> + Send>> + Send + Sync>;

/// Of somebody who may sign the list: a P-256 key as SEC1, in hexadecimal digits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Key(VerifyingKey);

impl FromStr for Key {
    type Err = anyhow::Error;

    fn from_str(text: &str) -> Result<Self> {
        let bytes = hex::decode(text).context("the key is not hexadecimal")?;
        let key = VerifyingKey::from_sec1_bytes(&bytes);
        Ok(Self(key.context("this is not a P-256 key")?))
    }
}

impl<'de> Deserialize<'de> for Key {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        text.parse().map_err(de::Error::custom)
    }
}

/// Whom to believe, and where to look.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Source {
    /// One of them has to have signed the list.
    pub keys: Vec<Key>,
    /// The list is only for this network.
    pub network: [u8; 8],
    pub sites: Vec<Url>,
    /// Copies on this computer, which are checked like all others.
    pub files: Vec<PathBuf>,
    /// Where the newest one is kept for the next start.
    pub kept: PathBuf,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct List {
    pub version: u64,
    /// The first one on top.
    pub servers: Vec<Server>,
    /// Folders with the approved pictures, such as that of a CDN. Whoever has them
    /// cannot exchange a picture, because the list names its hash.
    pub pictures: Vec<Url>,
    /// Shows also servers that are not in the list.
    pub is_open: bool,
    /// ServerIDs that are never shown.
    pub refused: Vec<[u8; 32]>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Server {
    /// ServerID.
    pub id: [u8; 32],
    /// A new server cannot take it, see [`List::word`].
    pub name: String,
    /// `None` in a list from before there were cards.
    pub cards: Option<Vec<Card>>,
}

/// What the owner says about a server in one game. A text that is `None` leaves the
/// word of the server, and an empty one shows nothing. Only the pictures that are
/// named here are shown.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Card {
    pub game: String,
    pub name: Option<String>,
    pub mode: Option<String>,
    pub summary: Option<String>,
    pub picture: Option<Hash>,
    /// While a player waits to come in.
    pub screen: Option<Screen>,
    pub project: Option<Project>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Screen {
    pub picture: Option<Hash>,
}

/// The tile under which the server appears.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Project {
    /// ProjectID.
    pub id: Hash,
    pub name: Option<String>,
    pub mode: Option<String>,
    pub summary: Option<String>,
    pub picture: Option<Hash>,
}

/// The text of the owner if there is one, and otherwise that of the server.
pub fn text(owner: Option<&String>, server: Option<&String>) -> Option<String> {
    let text = owner.or(server)?;
    (!text.is_empty()).then(|| text.clone())
}

/// 32 bytes as hexadecimal digits: the SHA-256 of a picture, or a ProjectID.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(try_from = "String")]
pub struct Hash(pub [u8; 32]);

impl TryFrom<String> for Hash {
    type Error = hex::FromHexError;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        let mut bytes = [0; 32];
        hex::decode_to_slice(text, &mut bytes)?;
        Ok(Self(bytes))
    }
}

impl fmt::Display for Hash {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(&hex::encode(self.0))
    }
}

/// What the owner says about a server in one game.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Word<'a> {
    /// It is not shown.
    Hidden,
    /// It is shown, and whatever it says itself, in a list from before there were cards.
    Free,
    /// Nobody has looked at it yet. It is shown without its pictures.
    New,
    /// It is shown with these pictures and texts.
    Card(&'a Card),
}

#[derive(Deserialize)]
struct File {
    signed: String,
    signature: String,
}

#[derive(Deserialize)]
struct Signed {
    network: String,
    version: u64,
    servers: Vec<Approved>,
    #[serde(default)]
    pictures: Vec<String>,
    #[serde(default)]
    open: bool,
    #[serde(default)]
    refused: Vec<String>,
}

#[derive(Deserialize)]
struct Approved {
    id: String,
    #[serde(default)]
    name: String,
    /// Read one by one, so that a newer program can sign what this one cannot read
    /// without taking all other servers away.
    cards: Option<Vec<serde_json::Value>>,
}

impl List {
    pub fn read(file: &[u8], keys: &[Key], network: [u8; 8]) -> Result<Self> {
        ensure!(file.len() <= MAX_FILE, "the list is too large");
        let file: File = serde_json::from_slice(file).context("this is not a signed list")?;
        let signature = hex::decode(&file.signature).context("the signature is malformed")?;
        let signature = Signature::from_der(&signature).context("the signature is malformed")?;
        let message = [PURPOSE, file.signed.as_bytes()].concat();
        ensure!(
            keys.iter()
                .any(|key| key.0.verify(&message, &signature).is_ok()),
            "nobody who may do so has signed the list"
        );
        let signed: Signed = serde_json::from_str(&file.signed)?;
        ensure!(
            signed.network == hex::encode(network),
            "the list is for another network"
        );
        let servers = signed.servers.iter().map(|server| {
            let id = server_id(&server.id)?;
            let cards = server.cards.as_ref().map(|cards| {
                let cards = cards.iter();
                cards
                    .filter_map(|card| Card::deserialize(card).ok())
                    .collect()
            });
            let name = server.name.clone();
            Ok(Server { id, name, cards })
        });
        let refused = signed.refused.iter().map(|id| server_id(id));
        let pictures = signed.pictures.iter();
        let pictures = pictures.filter_map(|folder| folder.parse().ok());
        Ok(Self {
            version: signed.version,
            servers: servers.collect::<Result<_>>()?,
            pictures: pictures.collect(),
            is_open: signed.open,
            refused: refused.collect::<Result<_>>()?,
        })
    }

    /// The place of a server in the order of the owner.
    pub fn place(&self, id: &[u8; 32]) -> Option<usize> {
        self.servers.iter().position(|server| server.id == *id)
    }

    /// `name` is what the server calls itself. A new server with the name of one in the
    /// list has to wait for the owner, because players could take it for the other.
    pub fn word(&self, id: &[u8; 32], game: &str, name: &str) -> Word<'_> {
        if self.refused.contains(id) {
            return Word::Hidden;
        }
        let unknown = if self.is_open {
            Word::New
        } else {
            Word::Hidden
        };
        let Some(place) = self.place(id) else {
            let name = plain(name);
            let mut servers = self.servers.iter();
            let is_taken = !name.is_empty() && servers.any(|other| plain(&other.name) == name);
            return if is_taken { Word::Hidden } else { unknown };
        };
        let Some(cards) = &self.servers[place].cards else {
            return if self.is_open { Word::New } else { Word::Free };
        };
        let card = cards.iter().find(|card| card.game == game);
        card.map_or(unknown, Word::Card)
    }

    /// The approved tile of a project. Its servers may have been approved at
    /// different times, so the first one counts.
    pub fn project(&self, id: &[u8; 32]) -> Option<&Project> {
        let cards = self.servers.iter().flat_map(|server| &server.cards);
        let mut projects = cards.flatten().filter_map(|card| card.project.as_ref());
        projects.find(|project| project.id.0 == *id)
    }
}

fn server_id(text: &str) -> Result<[u8; 32]> {
    let mut id = [0; 32];
    hex::decode_to_slice(text, &mut id).context("the list has a wrong ServerID")?;
    Ok(id)
}

/// Without what the eye does not notice.
fn plain(name: &str) -> String {
    let letters = name.chars().filter(|c| c.is_alphanumeric());
    letters.flat_map(char::to_lowercase).collect()
}

/// Keeps the newest list that anybody has shown.
pub struct Approval {
    source: Source,
    others: Vec<Ask>,
    away: Away,
    client: reqwest::Client,
    list: Option<Arc<List>>,
    next: Option<Instant>,
}

impl Approval {
    pub fn new(source: Source) -> Result<Self> {
        let mut approval = Self {
            source,
            others: Vec::new(),
            away: Away::default(),
            client: reqwest::Client::builder().timeout(PATIENCE).build()?,
            list: None,
            next: None,
        };
        let source = &approval.source;
        let files = source.files.iter().chain([&source.kept]);
        let files: Vec<_> = files.filter_map(|file| fs::read(file).ok()).collect();
        for file in files {
            approval.offer(&file);
        }
        Ok(approval)
    }

    /// Also asks these places for the list. One place is enough.
    #[must_use]
    pub fn with_others(mut self, others: Vec<Ask>) -> Self {
        self.others = others;
        self
    }

    /// `None` if there is no list that can be trusted. Then no server is approved.
    pub async fn list(&mut self) -> Option<Arc<List>> {
        if self.next.is_none_or(|next| Instant::now() >= next) {
            let has_answer = self.ask().await;
            self.next = Some(Instant::now() + if has_answer { FRESH } else { RETRY });
        }
        self.list.clone()
    }

    /// Where a picture may be, the best place first: the folders that the list names,
    /// and those beside the list itself.
    pub fn shelf(&self) -> Shelf {
        let beside = self.source.sites.iter();
        Shelf {
            client: self.client.clone(),
            away: self.away.clone(),
            named: self
                .list
                .as_ref()
                .map_or_else(Vec::new, |list| list.pictures.clone()),
            beside: beside.filter_map(|site| site.join(PICTURES).ok()).collect(),
        }
    }

    /// Returns whether any place has a list that can be trusted.
    async fn ask(&mut self) -> bool {
        let mut tasks = JoinSet::new();
        for site in &self.source.sites {
            let answer = fetch(self.client.clone(), site.clone(), MAX_FILE);
            tasks.spawn(async move { answer.await.ok() });
        }
        for other in &self.others {
            tasks.spawn(other());
        }
        let mut deadline = Instant::now() + PATIENCE;
        let mut has_answer = false;
        while let Ok(Some(answer)) = timeout_at(deadline, tasks.join_next()).await {
            if let Ok(Some(file)) = answer
                && self.offer(&file)
            {
                has_answer = true;
                deadline = deadline.min(Instant::now() + GRACE);
            }
        }
        has_answer
    }

    /// Takes the list if it is newer. Returns whether it can be trusted.
    fn offer(&mut self, file: &[u8]) -> bool {
        let source = &self.source;
        let Ok(list) = List::read(file, &source.keys, source.network) else {
            return false;
        };
        let known = self.list.as_ref();
        if known.is_none_or(|known| list.version > known.version) {
            // Without the copy, the next start only has to ask again.
            let _ = keep(&source.kept, file);
            self.list = Some(Arc::new(list));
        }
        true
    }
}

/// Folders that did not answer, and until when they are not asked again. Otherwise each
/// picture would wait for them.
type Away = Arc<Mutex<HashMap<Url, Instant>>>;

/// Has the pictures that no Hub may have: those that a server no longer names, and those
/// that the owner of the launcher has put in their place.
#[derive(Clone, Debug)]
pub struct Shelf {
    client: reqwest::Client,
    away: Away,
    named: Vec<Url>,
    beside: Vec<Url>,
}

impl Shelf {
    /// From the folders that the list names. Ask here before the Hubs.
    pub async fn named(&self, picture: [u8; 32]) -> Option<Vec<u8>> {
        self.find(&self.named, picture).await
    }

    /// From beside the list. Ask here after the Hubs.
    pub async fn beside(&self, picture: [u8; 32]) -> Option<Vec<u8>> {
        self.find(&self.beside, picture).await
    }

    async fn find(&self, folders: &[Url], picture: [u8; 32]) -> Option<Vec<u8>> {
        for folder in folders {
            let Ok(address) = folder.join(&hex::encode(picture)) else {
                continue;
            };
            let away = || self.away.lock().unwrap_or_else(PoisonError::into_inner);
            if away().get(folder).is_some_and(|end| Instant::now() < *end) {
                continue;
            }
            match fetch(self.client.clone(), address, MAX_PICTURE).await {
                Ok(file) if Sha256::digest(&file)[..] == picture => return Some(file),
                Err(error) if is_silence(&error) => {
                    away().insert(folder.clone(), Instant::now() + RETRY);
                }
                _ => {}
            }
        }
        None
    }
}

/// Whether nobody has answered, unlike a site that does not have the file.
fn is_silence(error: &anyhow::Error) -> bool {
    let error = error.downcast_ref::<reqwest::Error>();
    error.is_some_and(|error| error.status().is_none())
}

/// Another program may read the file at the same time.
fn keep(path: &PathBuf, file: &[u8]) -> std::io::Result<()> {
    if fs::read(path).is_ok_and(|known| known == file) {
        return Ok(());
    }
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    let new = path.with_extension(format!("{}.new", std::process::id()));
    fs::write(&new, file)?;
    fs::rename(new, path)
}

async fn fetch(client: reqwest::Client, site: Url, limit: usize) -> Result<Vec<u8>> {
    let mut answer = client.get(site).send().await?.error_for_status()?;
    let mut file = Vec::new();
    while let Some(part) = answer.chunk().await? {
        ensure!(file.len() + part.len() <= limit, "the file is too large");
        file.extend_from_slice(&part);
    }
    Ok(file)
}

#[cfg(test)]
mod tests {
    use p256::ecdsa::SigningKey;
    use p256::ecdsa::signature::Signer as _;
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
    use tokio::net::TcpListener;

    use super::*;

    const NETWORK: [u8; 8] = [1; 8];

    fn signer(seed: u8) -> SigningKey {
        SigningKey::from_slice(&[seed; 32]).unwrap()
    }

    fn key(seed: u8) -> Key {
        Key(*signer(seed).verifying_key())
    }

    fn sign(seed: u8, purpose: &[u8], signed: &str) -> Vec<u8> {
        let signature: Signature = signer(seed).sign(&[purpose, signed.as_bytes()].concat());
        let signature = hex::encode(signature.to_der());
        serde_json::to_vec(&serde_json::json!({ "signed": signed, "signature": signature }))
            .unwrap()
    }

    fn text(version: u64, server: u8) -> String {
        let id = hex::encode([server; 32]);
        format!(
            r#"{{"network":"0101010101010101","version":{version},"servers":[{{"id":"{id}","name":"A"}}]}}"#
        )
    }

    fn file(seed: u8, version: u64, server: u8) -> Vec<u8> {
        sign(seed, PURPOSE, &text(version, server))
    }

    fn ids(list: &List) -> Vec<[u8; 32]> {
        list.servers.iter().map(|server| server.id).collect()
    }

    async fn site(answer: Vec<u8>) -> Url {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move {
            loop {
                let (mut stream, _) = listener.accept().await.unwrap();
                let _ = stream.read(&mut [0; 2048]).await;
                let head = format!(
                    "HTTP/1.1 200 OK\r\nconnection: close\r\ncontent-length: {}\r\n\r\n",
                    answer.len()
                );
                let _ = stream.write_all(&[head.as_bytes(), &answer].concat()).await;
            }
        });
        format!("http://{address}/approved.json").parse().unwrap()
    }

    fn source(folder: &tempfile::TempDir, sites: Vec<Url>) -> Source {
        Source {
            keys: vec![key(1), key(2)],
            network: NETWORK,
            sites,
            files: Vec::new(),
            kept: folder.path().join("new/approved.json"),
        }
    }

    #[test]
    fn each_of_the_keys_is_enough() {
        for seed in [1, 2] {
            let list = List::read(&file(seed, 7, 9), &[key(1), key(2)], NETWORK).unwrap();
            assert_eq!((list.version, ids(&list)), (7, vec![[9; 32]]));
        }
    }

    /// Made with the program and a key that is for tests only.
    #[test]
    fn a_list_from_crust_release_can_be_read() {
        let key = "036254a820fb82e2903ee154455875d230429efdbe0ebb055fbcafbc2da950318e";
        let network = [0, 0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77];
        let file = include_bytes!("../tests/approved.json");
        let list = List::read(file, &[key.parse().unwrap()], network).unwrap();
        assert_eq!(ids(&list), [[0xbb; 32], [0xaa; 32]]);
        assert_eq!(list.word(&[0xaa; 32], "game", ""), Word::Free);
    }

    #[test]
    fn cards_from_crust_release_can_be_read() {
        let key = "026af29ace5eef22fc892d66d14e8e162dbe292875f77e977cdf15b161da7faebe";
        let network = [0, 0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77];
        let file = include_bytes!("../tests/cards.json");
        let list = List::read(file, &[key.parse().unwrap()], network).unwrap();
        assert_eq!(
            list.pictures[0].as_str(),
            "https://cdn.example.org/pictures/"
        );
        let Word::Card(card) = list.word(&[0xbb; 32], "org.example.game", "") else {
            panic!("the card cannot be read");
        };
        assert_eq!(card.picture, Some(Hash([0xcc; 32])));
        assert_eq!(card.summary.as_deref(), Some("Жизнь у моря"));
        assert_eq!(list.word(&[0xdd; 32], "org.example.game", ""), Word::Hidden);
        assert_eq!(list.word(&[0xaa; 32], "org.example.game", ""), Word::New);
        assert!(list.project(&[0xbb; 32]).is_some());
    }

    /// A newer program may say more about a server.
    #[test]
    fn unknown_fields_do_no_harm() {
        let more = text(1, 9).replace(r#""name":"A""#, r#""name":"A","picture":null"#);
        assert!(List::read(&sign(1, PURPOSE, &more), &[key(1)], NETWORK).is_ok());
    }

    fn with_cards(cards: &str) -> List {
        let more = text(1, 9).replace(r#""name":"A""#, &format!(r#""name":"A","cards":{cards}"#));
        List::read(&sign(1, PURPOSE, &more), &[key(1)], NETWORK).unwrap()
    }

    #[test]
    fn a_card_counts_only_for_its_game() {
        let project = hex::encode([5; 32]);
        let list = with_cards(&format!(
            r#"[{{"game":"one","name":"One","new":1,"project":{{"id":"{project}","name":"P"}}}}]"#
        ));
        let Word::Card(card) = list.word(&[9; 32], "one", "") else {
            panic!("there is no card");
        };
        assert_eq!((card.name.as_deref(), &card.picture), (Some("One"), &None));
        assert_eq!(list.word(&[9; 32], "two", ""), Word::Hidden);
        assert_eq!(list.word(&[8; 32], "one", ""), Word::Hidden);
        assert_eq!(list.project(&[5; 32]).unwrap().name.as_deref(), Some("P"));
        assert_eq!(list.project(&[6; 32]), None);
    }

    /// Otherwise the server could say anything, or all others would be gone.
    #[test]
    fn a_card_that_cannot_be_read_hides_only_its_server() {
        let list = with_cards(r#"[{"game":"one","picture":"no hash"},{"game":"two"}]"#);
        assert_eq!(list.word(&[9; 32], "one", ""), Word::Hidden);
        assert!(matches!(list.word(&[9; 32], "two", ""), Word::Card(_)));
    }

    #[test]
    fn an_open_list_shows_new_servers_but_not_twins_or_refused_ones() {
        let refused = hex::encode([7; 32]);
        let more = text(1, 9).replace(
            r#""servers""#,
            &format!(r#""open":true,"refused":["{refused}"],"servers""#),
        );
        let more = more.replace(
            r#""name":"A""#,
            r#""name":"Quiet Shore","cards":[{"game":"one"}]"#,
        );
        let list = List::read(&sign(1, PURPOSE, &more), &[key(1)], NETWORK).unwrap();
        assert_eq!(list.word(&[8; 32], "one", "Another"), Word::New);
        assert_eq!(list.word(&[8; 32], "one", "quiet  SHORE!"), Word::Hidden);
        assert_eq!(list.word(&[8; 32], "one", "🌊"), Word::New);
        assert_eq!(list.word(&[7; 32], "one", "Another"), Word::Hidden);
        assert!(matches!(
            list.word(&[9; 32], "one", "Quiet Shore"),
            Word::Card(_)
        ));
        assert_eq!(list.word(&[9; 32], "two", "Quiet Shore"), Word::New);
    }

    #[test]
    fn an_empty_text_of_the_owner_shows_nothing() {
        let [ours, theirs, empty] = ["ours", "theirs", ""].map(String::from);
        assert_eq!(super::text(Some(&ours), Some(&theirs)), Some(ours));
        assert_eq!(super::text(None, Some(&theirs)), Some(theirs.clone()));
        assert_eq!(super::text(Some(&empty), Some(&theirs)), None);
    }

    #[tokio::test]
    async fn a_picture_has_to_be_the_approved_one() {
        let folder = tempfile::tempdir().unwrap();
        let right = site(b"picture".to_vec()).await;
        let wrong = site(b"another".to_vec()).await;
        let mut approval = Approval::new(source(&folder, vec![wrong.clone(), right])).unwrap();
        let hash = Sha256::digest(b"picture").into();
        assert_eq!(approval.shelf().beside(hash).await.unwrap(), b"picture");
        assert_eq!(approval.shelf().named(hash).await, None);
        let named = text(1, 9).replace(
            r#""servers""#,
            &format!(r#""pictures":["{wrong}"],"servers""#),
        );
        assert!(approval.offer(&sign(1, PURPOSE, &named)));
        let hash = Sha256::digest(b"another").into();
        assert_eq!(approval.shelf().named(hash).await.unwrap(), b"another");
    }

    #[test]
    fn a_forged_list_is_refused() {
        let read = |file: &[u8]| {
            List::read(file, &[key(1)], NETWORK)
                .unwrap_err()
                .to_string()
        };
        assert!(read(&file(3, 1, 9)).contains("signed"));
        // A signature of the right key for something else.
        assert!(read(&sign(1, b"", &text(1, 9))).contains("signed"));
        // Another server under the old signature.
        let changed = String::from_utf8(file(1, 1, 0x99)).unwrap();
        let changed = changed.replace(&"99".repeat(32), &"88".repeat(32));
        assert!(read(changed.as_bytes()).contains("signed"));
        let other = text(1, 9).replace("0101010101010101", "0202020202020202");
        assert!(read(&sign(1, PURPOSE, &other)).contains("network"));
    }

    #[tokio::test]
    async fn the_newest_list_wins_and_stays() {
        let folder = tempfile::tempdir().unwrap();
        let sites = vec![
            site(file(1, 5, 5)).await,
            site(file(3, 9, 9)).await,
            site(b"<html>".to_vec()).await,
            site(file(2, 6, 6)).await,
        ];
        let mut approval = Approval::new(source(&folder, sites)).unwrap();
        assert_eq!(ids(&approval.list().await.unwrap()), [[6; 32]]);

        // Now there is only an older one.
        let sites = vec![site(file(1, 5, 5)).await];
        let mut approval = Approval::new(source(&folder, sites)).unwrap();
        assert_eq!(approval.list().await.unwrap().version, 6);
    }

    #[tokio::test]
    async fn without_a_site_a_copy_counts_and_otherwise_nothing() {
        let folder = tempfile::tempdir().unwrap();
        let nowhere = || vec!["http://127.0.0.1:9/approved.json".parse().unwrap()];
        let mut approval = Approval::new(source(&folder, nowhere())).unwrap();
        assert_eq!(approval.list().await, None);

        let copy = folder.path().join("copy.json");
        let mut with_copy = source(&folder, nowhere());
        with_copy.files.push(copy.clone());
        fs::write(&copy, file(3, 8, 8)).unwrap();
        assert_eq!(Approval::new(with_copy.clone()).unwrap().list().await, None);
        fs::write(&copy, file(1, 8, 8)).unwrap();
        let list = Approval::new(with_copy).unwrap().list().await;
        assert_eq!(list.unwrap().version, 8);
    }

    #[tokio::test]
    async fn any_other_place_is_enough() {
        let folder = tempfile::tempdir().unwrap();
        let nowhere = vec!["http://127.0.0.1:9/approved.json".parse().unwrap()];
        let place = |answer: Option<Vec<u8>>| -> Ask {
            Arc::new(move || {
                let answer = answer.clone();
                Box::pin(async move { answer })
            })
        };
        let silent: Ask = Arc::new(|| Box::pin(std::future::pending()));
        let others = vec![
            silent,
            place(None),
            place(Some(file(3, 9, 9))),
            place(Some(file(1, 4, 4))),
        ];
        let approval = Approval::new(source(&folder, nowhere)).unwrap();
        let start = Instant::now();
        let list = approval.with_others(others).list().await;
        assert_eq!(list.unwrap().version, 4);
        // Nobody waits long for the silent one.
        assert!(start.elapsed() < PATIENCE);
    }

    #[tokio::test]
    async fn a_silent_folder_is_not_asked_for_each_picture() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        drop(listener);
        let shelf = Shelf {
            client: reqwest::Client::new(),
            away: Away::default(),
            named: vec![format!("http://{address}/").parse().unwrap()],
            beside: Vec::new(),
        };
        assert_eq!(shelf.named([1; 32]).await, None);
        // Now somebody would answer, but it is too early.
        let listener = TcpListener::bind(address).await.unwrap();
        assert_eq!(shelf.named([1; 32]).await, None);
        let visit = tokio::time::timeout(Duration::from_millis(50), listener.accept());
        assert!(visit.await.is_err());
    }
}
