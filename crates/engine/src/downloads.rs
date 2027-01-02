//! Modules that the launcher can download from the site of their authors.
//!
//! The address and the key of the authors come from the brand, never from a
//! server or a Hub: a server only says which version it needs. The authors sign
//! which files belong to a version, or the brand names the hash of the one that
//! its own authors have tried. Nothing is used before that is checked.
//!
//! Each version has a folder of its own. The signatures are written last, so a
//! folder without them is not complete.

use std::cmp::Reverse;
use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use anyhow::{Context as _, Result, bail, ensure};
use crustline_core::compat::{Descriptor, Version};
use ed25519_dalek::VerifyingKey;
use reqwest::{Client, Response, redirect};
use serde::{Deserialize, Deserializer, Serialize, de};
use sha2::{Digest as _, Sha256};
use url::Url;

mod americasm;
mod archive;
mod fastermp;
mod vimp;

const CONNECT: Duration = Duration::from_secs(20);
/// Between two pieces. A slow line may take long for the whole file.
const STALL: Duration = Duration::from_secs(30);
/// Of a manifest or a signature.
const MAX_TEXT: usize = 4096;
/// Of a library. FasterMP has the same limit.
const MAX_LIBRARY: u64 = 64 * 1024 * 1024;
/// The files may lie on another server than the one in the brand.
const HOPS: usize = 3;
/// How often the player hears about the progress, in bytes.
const STEP: u64 = 512 * 1024;

/// Where a module comes from. Each multiplayer publishes its files in a way of
/// its own.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(tag = "kind", deny_unknown_fields)]
pub enum Source {
    #[serde(rename = "fastermp")]
    FasterMp {
        /// Has the newest build, and all of them in `builds`.
        from: Url,
        /// Of the authors, 64 hexadecimal digits.
        #[serde(deserialize_with = "key")]
        key: VerifyingKey,
        /// No server gets an older one, because it has mistakes that are known.
        #[serde(default)]
        oldest: u32,
    },
    #[serde(rename = "americasm")]
    AmericasM {
        /// The repository with the releases.
        from: Url,
        #[serde(deserialize_with = "key")]
        key: VerifyingKey,
        #[serde(default = "first")]
        oldest: Version,
    },
    #[serde(rename = "vimp")]
    ViMp {
        /// The repository with the releases, on GitHub.
        from: Url,
        #[serde(deserialize_with = "key")]
        key: VerifyingKey,
        #[serde(default = "first")]
        oldest: Version,
    },
    /// One version as a ZIP file, for authors who do not sign.
    #[serde(rename = "archive")]
    Archive {
        /// The file.
        from: Url,
        version: Version,
        /// In bytes.
        size: u64,
        /// Of the file, 64 hexadecimal digits.
        #[serde(deserialize_with = "sha256")]
        sha256: [u8; 32],
    },
}

/// Which versions a server lets in. Build N of FasterMP is the version N.0.0.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Needed {
    min: Version,
    max: Option<Version>,
}

/// What the player decides about.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Offer {
    pub name: String,
    /// As the authors write it, such as `214` or `6.4.0`.
    pub version: String,
    /// The site it comes from.
    pub site: String,
    /// In bytes, if the site says so.
    pub size: Option<u64>,
    /// The authors sign their files. Otherwise the brand says which one it is.
    pub is_signed: bool,
}

/// In bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Progress {
    pub done: u64,
    pub total: Option<u64>,
}

/// One version on the site.
pub struct Release {
    pub version: Version,
    files: Vec<Remote>,
    /// What the authors have signed, byte for byte, with the names in the
    /// folder.
    proofs: Vec<(String, Vec<u8>)>,
    client: Client,
}

/// How the version in a folder was proven.
struct Proven {
    version: Version,
    /// Of the file that goes into the game.
    hash: Hash,
}

/// A file that is only used if it is the one that the authors have signed.
struct Remote {
    name: String,
    url: Url,
    hash: Hash,
    /// If the brand or the list of releases says so.
    size: Option<u64>,
    /// In bytes.
    most: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Hash {
    Sha256([u8; 32]),
    Blake3([u8; 32]),
}

/// Computes either of them, piece by piece.
enum Hasher {
    Sha256(Sha256),
    Blake3(Box<blake3::Hasher>),
}

/// The versions of one module that were downloaded.
pub struct Store<'a> {
    pub folder: PathBuf,
    pub source: &'a Source,
    /// The one that goes into the game, and those that have to be beside it.
    pub file: &'a Path,
    pub with: &'a [PathBuf],
}

impl Default for Needed {
    fn default() -> Self {
        Self {
            min: first(),
            max: None,
        }
    }
}

impl Needed {
    /// `name` is that of the module.
    pub fn of(compat: Option<&Descriptor>, name: &str) -> Self {
        let component = compat.and_then(|compat| compat.component.as_ref());
        let component = component.filter(|component| component.name == name);
        component.map_or_else(Self::default, |component| Self {
            min: component.min,
            max: component.max,
        })
    }

    /// Any version will do.
    pub fn is_open(&self) -> bool {
        *self == Self::default()
    }

    fn has(&self, version: Version) -> bool {
        version >= self.min && self.max.is_none_or(|max| version <= max)
    }
}

impl Hash {
    fn start(self) -> Hasher {
        match self {
            Self::Sha256(_) => Hasher::Sha256(Sha256::new()),
            Self::Blake3(_) => Hasher::Blake3(Box::default()),
        }
    }
}

impl Hasher {
    fn update(&mut self, bytes: &[u8]) {
        match self {
            Self::Sha256(hasher) => hasher.update(bytes),
            Self::Blake3(hasher) => {
                hasher.update(bytes);
            }
        }
    }

    fn finish(self) -> Hash {
        match self {
            Self::Sha256(hasher) => Hash::Sha256(hasher.finalize().into()),
            Self::Blake3(hasher) => Hash::Blake3(hasher.finalize().into()),
        }
    }
}

impl Source {
    /// In the brand.
    pub fn check(&self) -> Result<()> {
        ensure!(
            self.from().scheme() == "https" || is_local(self.from()),
            "the download does not start with https://"
        );
        Ok(())
    }

    /// The first one goes into the game, and the other has to be beside it.
    /// `None` for an archive, of which the brand can name any file.
    pub fn files(&self) -> Option<[&'static str; 2]> {
        match self {
            Self::FasterMp { .. } => Some(fastermp::FILES),
            Self::AmericasM { .. } => Some(americasm::FILES),
            Self::ViMp { .. } | Self::Archive { .. } => None,
        }
    }

    pub fn is_signed(&self) -> bool {
        !matches!(self, Self::Archive { .. })
    }

    /// Looks what is on the site, and downloads no library.
    pub async fn find(&self, needed: Needed) -> Result<Release> {
        let release = match self {
            Self::FasterMp { from, key, oldest } => {
                fastermp::find(from, key, *oldest, needed).await
            }
            Self::AmericasM { from, key, oldest } => {
                americasm::find(from, key, *oldest, needed).await
            }
            Self::ViMp { from, key, oldest } => vimp::find(from, key, *oldest, needed).await,
            Self::Archive {
                from,
                version,
                size,
                sha256,
            } => archive::release(from, *version, *size, *sha256),
        };
        let release = release?;
        ensure!(
            needed.has(release.version),
            "the server needs another version than {}, which is the best one on the site",
            self.label(release.version)
        );
        Ok(release)
    }

    /// The only version, if the brand names one.
    pub fn only(&self) -> Option<Version> {
        match self {
            Self::Archive { version, .. } => Some(*version),
            _ => None,
        }
    }

    /// Whether the module gets its own updates while the game runs.
    pub fn updates_itself(&self) -> bool {
        matches!(self, Self::FasterMp { .. })
    }

    /// As the authors write it. It also names the folder.
    pub fn label(&self, version: Version) -> String {
        match self {
            Self::FasterMp { .. } => version.0.to_string(),
            _ => version.to_string(),
        }
    }

    pub fn site(&self) -> &str {
        self.from().host_str().unwrap_or_default()
    }

    fn from(&self) -> &Url {
        match self {
            Self::FasterMp { from, .. }
            | Self::AmericasM { from, .. }
            | Self::ViMp { from, .. }
            | Self::Archive { from, .. } => from,
        }
    }

    /// The version in this folder, if it was checked.
    fn proven(&self, folder: &Path) -> Option<Proven> {
        let read = |file: &str| fs::read(folder.join(file)).ok();
        match self {
            Self::FasterMp { key, .. } => fastermp::proven(read, key),
            Self::AmericasM { key, .. } => americasm::proven(read, key),
            Self::ViMp { .. } | Self::Archive { .. } => archive::proven(read),
        }
    }
}

impl Release {
    pub async fn size(&self) -> Option<u64> {
        let mut sum = 0;
        for file in &self.files {
            sum += match file.size {
                Some(size) => size,
                None => {
                    let answer = self.client.head(file.url.clone()).send().await.ok()?;
                    let answer = answer.error_for_status().ok()?;
                    let length = answer.headers().get(reqwest::header::CONTENT_LENGTH)?;
                    length.to_str().ok()?.parse::<u64>().ok()?
                }
            };
        }
        Some(sum)
    }

    /// Fetches one file and checks it. `done` counts the bytes of all files.
    async fn fetch(
        &self,
        remote: &Remote,
        file: &Path,
        done: &mut u64,
        report: &mut impl FnMut(u64) -> Result<()>,
    ) -> Result<()> {
        let url = &remote.url;
        let mut answer = get(&self.client, url).await?;
        let mut target =
            fs::File::create(file).with_context(|| format!("cannot write {}", file.display()))?;
        let (mut hash, mut length) = (remote.hash.start(), 0);
        while let Some(chunk) = answer.chunk().await? {
            length += chunk.len() as u64;
            ensure!(length <= remote.most, "{url} is too large");
            hash.update(&chunk);
            target
                .write_all(&chunk)
                .with_context(|| format!("cannot write {}", file.display()))?;
            *done += chunk.len() as u64;
            report(*done)?;
        }
        target.sync_all()?;
        ensure!(
            hash.finish() == remote.hash,
            "{url} is not the file that was checked"
        );
        Ok(())
    }
}

impl Store<'_> {
    /// Complete ones, the newest first, with their folders.
    fn versions(&self) -> Vec<(Version, PathBuf)> {
        let entries = fs::read_dir(&self.folder).into_iter().flatten().flatten();
        let mut versions: Vec<_> = entries
            .filter_map(|entry| {
                let folder = entry.path();
                let Proven { version, .. } = self.source.proven(&folder)?;
                let is_own = entry.file_name().to_str()? == self.source.label(version);
                let mut files = self.with.iter().map(PathBuf::as_path).chain([self.file]);
                let is_whole = files.all(|file| folder.join(file).is_file());
                (is_own && is_whole).then_some((version, folder))
            })
            .collect();
        versions.sort_by_key(|(version, _)| Reverse(*version));
        versions
    }

    pub fn files(&self) -> Vec<PathBuf> {
        let versions = self.versions().into_iter();
        versions.map(|(_, folder)| folder.join(self.file)).collect()
    }

    /// The newest one that was downloaded.
    pub fn newest(&self) -> Option<Version> {
        self.versions().first().map(|(version, _)| *version)
    }

    /// The version in the brand, if only older ones were downloaded.
    pub fn update(&self) -> Option<Version> {
        let newest = self.newest()?;
        self.source.only().filter(|only| *only > newest)
    }

    /// Copies what the newest version has written into the folder of one that is about
    /// to be downloaded.
    pub fn carry(&self, version: Version, keep: &[PathBuf]) -> Result<()> {
        let versions = self.versions();
        let new = self.folder.join(self.source.label(version));
        let Some((_, old)) = versions.first().filter(|(_, folder)| *folder != new) else {
            return Ok(());
        };
        // The player has used both already.
        if versions.iter().any(|(_, folder)| *folder == new) {
            return Ok(());
        }
        for path in keep {
            let (from, to) = (old.join(path), new.join(path));
            // Of a download that was cut off. The player may have played since then.
            remove(&to)
                .and_then(|()| copy(&from, &to))
                .with_context(|| format!("cannot copy {}", from.display()))?;
        }
        Ok(())
    }

    /// The version for a server, ready to start. `None` if it has to be
    /// downloaded first. `chosen` is the file that the player wants, if the
    /// server takes it.
    pub fn take(&self, needed: Needed, chosen: Option<&Path>) -> Result<Option<PathBuf>> {
        let mut versions = self.versions();
        let chosen = chosen.and_then(Path::parent);
        versions.sort_by_key(|(_, folder)| Some(folder.as_path()) != chosen);
        let mut fitting = versions.into_iter();
        // A module may have changed itself to another version since then.
        let found = fitting.find(|(version, folder)| {
            needed.has(*version) && (needed.max.is_none() || self.is_unchanged(folder))
        });
        let Some((version, folder)) = found else {
            return Ok(None);
        };
        if let Source::FasterMp { .. } = self.source {
            fastermp::pin(&folder, needed.max.map(|_| version.0))?;
        }
        Ok(Some(folder.join(self.file)))
    }

    fn is_unchanged(&self, folder: &Path) -> bool {
        let file = fs::read(folder.join(self.file)).ok();
        let proven = self.source.proven(folder);
        proven.zip(file).is_some_and(|(proven, file)| {
            let mut hash = proven.hash.start();
            hash.update(&file);
            hash.finish() == proven.hash
        })
    }

    /// Downloads a version and returns its first file. `stop` ends it early.
    pub async fn put(
        &self,
        release: &Release,
        stop: &AtomicBool,
        on_progress: impl Fn(Progress),
    ) -> Result<PathBuf> {
        let folder = self.folder.join(self.source.label(release.version));
        fs::create_dir_all(&folder)
            .with_context(|| format!("cannot create {}", folder.display()))?;
        let names = release.proofs.iter().map(|(name, _)| name.as_str());
        for name in names.chain([archive::NOTE]) {
            let proof = folder.join(name);
            if proof.exists() {
                fs::remove_file(&proof)
                    .with_context(|| format!("cannot remove {}", proof.display()))?;
            }
        }
        let total = release.size().await;
        on_progress(Progress { done: 0, total });
        let mut told = 0;
        let mut report = |done: u64| {
            if stop.load(Ordering::Relaxed) {
                bail!("the download was stopped");
            }
            if done - told >= STEP || Some(done) == total {
                told = done;
                on_progress(Progress { done, total });
            }
            Ok(())
        };
        let mut done = 0;
        for remote in &release.files {
            let file = folder.join(&remote.name);
            let fetched = release.fetch(remote, &file, &mut done, &mut report);
            if let Err(error) = fetched.await {
                // Nothing that is not checked stays where the game could find it.
                let _ = fs::remove_file(&file);
                return Err(error);
            }
        }
        for (name, text) in &release.proofs {
            let proof = folder.join(name);
            fs::write(&proof, text).with_context(|| format!("cannot write {}", proof.display()))?;
        }
        if self.source.files().is_none() {
            let (folder, file) = (folder.clone(), self.file.to_owned());
            let version = release.version;
            // This takes some seconds.
            let unpack = move || archive::unpack(&folder, &file, version);
            tokio::task::spawn_blocking(unpack).await??;
        }
        Ok(folder.join(self.file))
    }
}

fn remove(path: &Path) -> io::Result<()> {
    let removed = match path.symlink_metadata() {
        Ok(data) if data.is_dir() => fs::remove_dir_all(path),
        Ok(_) => fs::remove_file(path),
        Err(error) => Err(error),
    };
    removed.or_else(|error| match error.kind() {
        io::ErrorKind::NotFound => Ok(()),
        _ => Err(error),
    })
}

/// Nothing if there is nothing.
fn copy(from: &Path, to: &Path) -> io::Result<()> {
    if from.is_dir() {
        fs::create_dir_all(to)?;
        for entry in fs::read_dir(from)? {
            let entry = entry?;
            copy(&entry.path(), &to.join(entry.file_name()))?;
        }
    } else if from.is_file() {
        to.parent().map_or(Ok(()), fs::create_dir_all)?;
        fs::copy(from, to)?;
    }
    Ok(())
}

fn first() -> Version {
    Version(0, 0, 0)
}

/// `hops` is how many times the site may send us on. The signature counts, and
/// not where a file lies.
fn client(from: &Url, hops: usize) -> Result<Client> {
    let client = Client::builder()
        .https_only(!is_local(from))
        .redirect(match hops {
            0 => redirect::Policy::none(),
            hops => redirect::Policy::limited(hops),
        })
        .connect_timeout(CONNECT)
        .read_timeout(STALL)
        // Otherwise the size of the files is not known.
        .no_gzip()
        // GitHub answers nobody without a name.
        .user_agent("crustline-launcher")
        .build()?;
    Ok(client)
}

fn hex_of<const N: usize>(text: impl AsRef<[u8]>) -> Result<[u8; N]> {
    let mut bytes = [0; N];
    hex::decode_to_slice(text.as_ref().trim_ascii(), &mut bytes)
        .context("a signature or a hash has another form")?;
    Ok(bytes)
}

/// Only for tests on this computer.
fn is_local(url: &Url) -> bool {
    url.scheme() == "http" && matches!(url.host_str(), Some("127.0.0.1" | "localhost"))
}

fn below(url: &Url, parts: &[&str]) -> Result<Url> {
    let mut url = url.clone();
    url.path_segments_mut()
        .ok()
        .context("the address of the download has no path")?
        .pop_if_empty()
        .extend(parts);
    Ok(url)
}

async fn get(client: &Client, url: &Url) -> Result<Response> {
    let answer = client.get(url.clone()).send().await?.error_for_status()?;
    // A redirect is no error, but the brand names another place.
    ensure!(answer.status().is_success(), "{url} is somewhere else");
    Ok(answer)
}

async fn small(client: &Client, url: Url, most: usize) -> Result<Vec<u8>> {
    let mut answer = get(client, &url).await?;
    let mut text = Vec::new();
    while let Some(chunk) = answer.chunk().await? {
        ensure!(text.len() + chunk.len() <= most, "{url} is too large");
        text.extend_from_slice(&chunk);
    }
    Ok(text)
}

fn key<'de, D: Deserializer<'de>>(deserializer: D) -> Result<VerifyingKey, D::Error> {
    let text = String::deserialize(deserializer)?;
    let mut key = [0; 32];
    let is_hex = hex::decode_to_slice(&text, &mut key).is_ok();
    let key = is_hex
        .then(|| VerifyingKey::from_bytes(&key).ok())
        .flatten();
    key.ok_or_else(|| de::Error::custom("\"key\" is an Ed25519 key of 64 hexadecimal digits"))
}

fn sha256<'de, D: Deserializer<'de>>(deserializer: D) -> Result<[u8; 32], D::Error> {
    let text = String::deserialize(deserializer)?;
    hex_of(text).map_err(|_| de::Error::custom("\"sha256\" has 64 hexadecimal digits"))
}

#[cfg(test)]
pub(crate) mod tests {
    use crustline_core::compat::Component;

    use super::*;
    use crate::brand::Brand;
    use crate::site::{Site, library};

    pub fn key_in_the_brand(name: &str) -> VerifyingKey {
        let brand = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../brand");
        let brand = Brand::read(&brand).unwrap();
        let mut clients = brand.game.start.clients().iter();
        let client = clients.find(|client| client.name == name).unwrap();
        match client.download.as_ref().unwrap() {
            Source::FasterMp { key, .. }
            | Source::AmericasM { key, .. }
            | Source::ViMp { key, .. } => *key,
            Source::Archive { .. } => unreachable!("an archive has no key"),
        }
    }

    #[test]
    fn a_server_names_builds_as_versions() {
        let compat = |max| Descriptor {
            component: Some(Component {
                name: "FasterMP".into(),
                min: Version(210, 0, 0),
                max,
            }),
            ..Descriptor::default()
        };
        let exact = compat(Some(Version(212, 0, 0)));
        let needed = Needed::of(Some(&exact), "FasterMP");
        assert_eq!(
            [209, 210, 212, 213].map(|build| needed.has(Version(build, 0, 0))),
            [false, true, true, false]
        );
        assert!(Needed::of(Some(&compat(None)), "FasterMP").has(Version(999, 0, 0)));
        assert_eq!(Needed::of(Some(&exact), "Other"), Needed::default());
        assert_eq!(Needed::of(None, "FasterMP"), Needed::default());
    }

    fn source(site: &Site, key: &str) -> Source {
        let text = serde_json::json!({
            "kind": "fastermp", "from": site.address, "key": key, "oldest": 200,
        });
        serde_json::from_value(text).unwrap()
    }

    fn files(source: &Source) -> [PathBuf; 2] {
        source.files().unwrap().map(PathBuf::from)
    }

    fn store<'a>(folder: PathBuf, source: &'a Source, files: &'a [PathBuf; 2]) -> Store<'a> {
        let [file, with] = files;
        Store {
            folder,
            source,
            file,
            with: std::slice::from_ref(with),
        }
    }

    fn exactly(build: u32) -> Needed {
        Needed {
            min: Version(build, 0, 0),
            max: Some(Version(build, 0, 0)),
        }
    }

    async fn download(store: &Store<'_>, needed: Needed) -> Result<PathBuf> {
        let release = store.source.find(needed).await?;
        store.put(&release, &AtomicBool::new(false), |_| {}).await
    }

    #[tokio::test]
    async fn each_server_gets_its_build() {
        let site = Site::new();
        let source = source(&site, &site.key());
        let place = tempfile::tempdir().unwrap();
        let with = files(&source);
        let store = store(place.path().join("app.fastermp"), &source, &with);
        let any = Needed::default();
        let read = |file: &Path| fs::read_to_string(file).unwrap();
        assert_eq!(store.take(any, None).unwrap(), None);
        download(&store, exactly(200)).await.unwrap();
        let old = store.take(exactly(200), None).unwrap().unwrap();
        assert_eq!(read(&old), library(200));
        // The only one that the site has.
        assert_eq!(read(&old.with_file_name("sixm_host.dll")), "host 202");
        assert_eq!(read(&old.with_file_name("sixm-server-build.txt")), "200\n");

        // Nobody else needs this build, so FasterMP may leave it.
        assert_eq!(store.take(any, None).unwrap().as_ref(), Some(&old));
        assert!(!old.with_file_name("sixm-server-build.txt").exists());
        fs::write(&old, library(202)).unwrap();
        assert_eq!(store.take(exactly(200), None).unwrap(), None);
        download(&store, exactly(200)).await.unwrap();
        assert_eq!(read(&old), library(200));

        let newer = Needed {
            min: Version(201, 0, 0),
            max: None,
        };
        assert_eq!(store.take(newer, None).unwrap(), None);
        download(&store, newer).await.unwrap();
        let new = store.take(any, None).unwrap().unwrap();
        assert_eq!(read(&new), library(202));
        assert_eq!(store.files(), [new.clone(), old.clone()]);
        assert_eq!(store.take(any, Some(&old)).unwrap(), Some(old.clone()));
        assert_eq!(store.take(newer, Some(&old)).unwrap(), Some(new));
    }

    #[tokio::test]
    async fn only_signed_files_are_kept() {
        let site = Site::new();
        let own = source(&site, &site.key());
        let place = tempfile::tempdir().unwrap();
        let with = files(&own);
        let store = store(place.path().into(), &own, &with);
        let problem = async |needed| format!("{:#}", download(&store, needed).await.unwrap_err());
        assert!(problem(exactly(199)).await.contains("too old"));
        assert!(problem(exactly(203)).await.contains("best one"));

        site.put("builds/201/sixm.dll", "something else");
        assert!(problem(exactly(201)).await.contains("was checked"));
        assert!(!place.path().join("201").join("sixm.dll").exists());
        assert_eq!(store.take(exactly(201), None).unwrap(), None);

        let release = own.find(Needed::default()).await.unwrap();
        assert_eq!(release.size().await, Some(11 + 8));
        let stopped = store.put(&release, &AtomicBool::new(true), |_| {}).await;
        assert!(stopped.unwrap_err().to_string().contains("stopped"));
        assert_eq!(store.take(Needed::default(), None).unwrap(), None);

        // An old manifest is signed too, but it is not that of this build.
        let text = |file: &str| {
            let files = site.files.lock().unwrap();
            String::from_utf8(files[&format!("/downloads/{file}")].clone()).unwrap()
        };
        for file in ["update.json", "update.sig"] {
            site.put(
                &format!("builds/201/{file}"),
                &text(&format!("builds/200/{file}")),
            );
        }
        assert!(problem(exactly(201)).await.contains("another build"));
        site.put("update.json", &"x".repeat(MAX_TEXT + 1));
        assert!(problem(Needed::default()).await.contains("too large"));

        let site = Site::new();
        let stranger = "4ff860b1fac61cad8bddc5d74929ec740df2a81506e20d71ad8309efe26e0377";
        let stranger = source(&site, stranger);
        let error = stranger.find(Needed::default()).await.err().unwrap();
        assert!(error.to_string().contains("have not signed"));
    }

    #[tokio::test]
    async fn an_archive_is_unpacked_if_it_is_the_one_in_the_brand() {
        let site = Site::new();
        let archive = site.archive(&[
            ("Some-1.2.3/some.exe", "program"),
            ("Some-1.2.3/mods/some.dll", "library"),
        ]);
        let source = |sha256: &str| -> Source {
            let text = serde_json::json!({
                "kind": "archive", "from": format!("{}/some.zip", site.address),
                "version": "1.2.3", "size": archive.len(), "sha256": sha256,
            });
            serde_json::from_value(text).unwrap()
        };
        let place = tempfile::tempdir().unwrap();
        let with = [PathBuf::from("mods/some.dll")];
        let store_of = |source| Store {
            folder: place.path().into(),
            source,
            file: Path::new("some.exe"),
            with: &with,
        };

        let other = source(&"0".repeat(64));
        let store = store_of(&other);
        let error = download(&store, Needed::default()).await.unwrap_err();
        assert!(error.to_string().contains("was checked"));
        assert!(store.files().is_empty());
        let left = fs::read_dir(place.path().join("1.2.3")).unwrap().count();
        assert_eq!(left, 0);

        let own = source(&hex::encode(Sha256::digest(&archive)));
        let store = store_of(&own);
        let file = download(&store, Needed::default()).await.unwrap();
        assert!(file.ends_with("1.2.3/some.exe"));
        assert_eq!(fs::read_to_string(&file).unwrap(), "program");
        assert_eq!(store.files(), std::slice::from_ref(&file));
        assert!(!place.path().join("1.2.3").join(archive::FILE).exists());
        assert!(download(&store, exactly(2)).await.is_err());
    }

    #[tokio::test]
    async fn an_archive_of_vi_mp_has_to_be_in_the_signed_list() {
        let site = Site::new();
        for version in ["0.3.9", "0.3.10"] {
            site.archive_release(version);
        }
        let source = serde_json::json!({
            "kind": "vimp", "from": site.repository, "key": site.key(), "oldest": "0.3.9",
        });
        let source: Source = serde_json::from_value(source).unwrap();
        let place = tempfile::tempdir().unwrap();
        let store = Store {
            folder: place.path().into(),
            source: &source,
            file: Path::new("vimp.asi"),
            with: &[],
        };
        let file = download(&store, Needed::default()).await.unwrap();
        assert!(file.ends_with("0.3.10/vimp.asi"));
        assert_eq!(fs::read_to_string(file).unwrap(), "asi 0.3.10");
        assert_eq!(store.newest(), Some(Version(0, 3, 10)));

        // An old release under a new name is signed, but its list names another file.
        let link = |version: &str, file: &str| {
            format!("some/repository/releases/download/v{version}/{file}")
        };
        for file in ["SHA256SUMS.txt", "SHA256SUMS.txt.sig"] {
            let files = site.files.lock().unwrap();
            let old = files[&format!("/{}", link("0.3.9", file))].clone();
            drop(files);
            site.replace(&link("0.3.10", file), &String::from_utf8(old).unwrap());
        }
        let error = source.find(Needed::default()).await.err().unwrap();
        assert!(error.to_string().contains("does not name"), "{error}");
        site.replace(&link("0.3.10", "SHA256SUMS.txt"), "something else");
        let error = source.find(Needed::default()).await.err().unwrap();
        assert!(error.to_string().contains("have not signed"), "{error}");
    }

    #[tokio::test]
    async fn a_release_of_americasm_is_chosen_from_the_list() {
        let site = Site::new();
        for version in ["6.3.1", "6.10.0", "6.4.0"] {
            site.release(version);
        }
        let key = site.key();
        let source = serde_json::json!({
            "kind": "americasm", "from": site.repository, "key": key, "oldest": "6.0.0",
        });
        let source: Source = serde_json::from_value(source).unwrap();
        let place = tempfile::tempdir().unwrap();
        let with = files(&source);
        let store = store(place.path().into(), &source, &with);
        let read = |file: PathBuf| fs::read_to_string(file).unwrap();
        let old = Version(6, 3, 1);
        let exact = Needed {
            min: old,
            max: Some(old),
        };
        download(&store, exact).await.unwrap();
        let file = store.take(exact, None).unwrap().unwrap();
        assert!(file.ends_with("6.3.1/americasm.asi"));
        assert_eq!(
            read(file.with_file_name("americasm-signatures.toml")),
            "toml 6.3.1"
        );
        assert_eq!(store.newest(), Some(old));

        let release = source.find(Needed::default()).await.unwrap();
        assert_eq!(release.version, Version(6, 10, 0));
        assert_eq!(release.size().await, Some(10 + 11));
        download(&store, Needed::default()).await.unwrap();
        let newest = store.take(Needed::default(), None).unwrap().unwrap();
        assert_eq!(read(newest), "asi 6.10.0");

        // The list is not signed, and a file can be exchanged.
        site.release("5.0.0");
        let ancient = Needed {
            min: first(),
            max: Some(Version(5, 0, 0)),
        };
        assert!(source.find(ancient).await.is_err());
        site.replace("files/6.4.0/americasm.asi", "asi 6.4.1");
        let changed = Version(6, 4, 0);
        let changed = Needed {
            min: changed,
            max: Some(changed),
        };
        let error = download(&store, changed).await.unwrap_err();
        assert!(error.to_string().contains("was checked"));
        assert_eq!(store.take(changed, None).unwrap(), None);
    }
}
