//! The servers that the owner of a launcher has approved, in their order.
//!
//! Anybody can announce a server to a Hub, with any number of players. So the
//! owner signs a list, and only its servers are shown. The list may come from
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

use std::fs;
use std::path::PathBuf;
use std::str::FromStr;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context as _, Result, ensure};
use p256::ecdsa::signature::Verifier as _;
use p256::ecdsa::{Signature, VerifyingKey};
use serde::{Deserialize, Deserializer, de};
use tokio::task::JoinSet;
use tokio::time::{Instant, timeout_at};
use url::Url;

/// Comes before the text that is signed, so that a signature for something else,
/// such as a release, never counts here.
const PURPOSE: &[u8] = b"opentrack approved servers v1\n";
/// Room for thousands of servers.
const MAX_FILE: usize = 1024 * 1024;
/// For all sites together.
const PATIENCE: Duration = Duration::from_secs(4);
/// How long a list is used before the sites are asked again.
const FRESH: Duration = Duration::from_secs(5 * 60);
/// The same after no site had an answer.
const RETRY: Duration = Duration::from_secs(30);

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
    /// ServerIDs, the first one on top.
    pub servers: Vec<[u8; 32]>,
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
}

/// The name beside it is for the people who sign.
#[derive(Deserialize)]
struct Approved {
    id: String,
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
            let mut id = [0; 32];
            hex::decode_to_slice(&server.id, &mut id).context("the list has a wrong ServerID")?;
            Ok(id)
        });
        Ok(Self {
            version: signed.version,
            servers: servers.collect::<Result<_>>()?,
        })
    }
}

/// Keeps the newest list that anybody has shown.
pub struct Approval {
    source: Source,
    client: reqwest::Client,
    list: Option<Arc<List>>,
    next: Option<Instant>,
}

impl Approval {
    pub fn new(source: Source) -> Result<Self> {
        let mut approval = Self {
            source,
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

    /// `None` if there is no list that can be trusted. Then no server is approved.
    pub async fn list(&mut self) -> Option<Arc<List>> {
        if self.next.is_none_or(|next| Instant::now() >= next) {
            let has_answer = self.ask().await;
            self.next = Some(Instant::now() + if has_answer { FRESH } else { RETRY });
        }
        self.list.clone()
    }

    /// Returns whether any site has a list that can be trusted.
    async fn ask(&mut self) -> bool {
        let mut tasks = JoinSet::new();
        for site in &self.source.sites {
            tasks.spawn(fetch(self.client.clone(), site.clone()));
        }
        let deadline = Instant::now() + PATIENCE;
        let mut has_answer = false;
        while let Ok(Some(answer)) = timeout_at(deadline, tasks.join_next()).await {
            if let Ok(Ok(file)) = answer {
                has_answer |= self.offer(&file);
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

async fn fetch(client: reqwest::Client, site: Url) -> Result<Vec<u8>> {
    let mut answer = client.get(site).send().await?.error_for_status()?;
    let mut file = Vec::new();
    while let Some(part) = answer.chunk().await? {
        ensure!(file.len() + part.len() <= MAX_FILE, "the list is too large");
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
            assert_eq!((list.version, list.servers), (7, vec![[9; 32]]));
        }
    }

    /// Made with the program and a key that is for tests only.
    #[test]
    fn a_list_from_crust_release_can_be_read() {
        let key = "036254a820fb82e2903ee154455875d230429efdbe0ebb055fbcafbc2da950318e";
        let network = [0, 0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77];
        let file = include_bytes!("../tests/approved.json");
        let list = List::read(file, &[key.parse().unwrap()], network).unwrap();
        assert_eq!(list.servers, [[0xbb; 32], [0xaa; 32]]);
    }

    /// A newer program may say more about a server.
    #[test]
    fn unknown_fields_do_no_harm() {
        let more = text(1, 9).replace(r#""name":"A""#, r#""name":"A","picture":null"#);
        assert!(List::read(&sign(1, PURPOSE, &more), &[key(1)], NETWORK).is_ok());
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
        assert_eq!(approval.list().await.unwrap().servers, [[6; 32]]);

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
}
