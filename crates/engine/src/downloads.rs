//! Modules that the launcher can download from the site of their authors.
//!
//! The address and the key of the authors come from the brand, never from a
//! server or a Hub: a server only says which build it needs. The authors sign
//! which files belong to a build, and nothing is used before that is checked.
//!
//! Each build has a folder of its own. The signed manifest is written last, so
//! a folder without one is not complete.

use std::cmp::Reverse;
use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use anyhow::{Context as _, Result, bail, ensure};
use crustline_core::compat::Descriptor;
use ed25519_dalek::{Signature, VerifyingKey};
use reqwest::{Client, Response, redirect};
use serde::{Deserialize, Deserializer, Serialize, de};
use sha2::{Digest as _, Sha256};
use url::Url;

const CONNECT: Duration = Duration::from_secs(20);
/// Between two pieces. A slow line may take long for the whole file.
const STALL: Duration = Duration::from_secs(30);
/// Of a manifest or a signature, as FasterMP has it.
const MAX_TEXT: usize = 4096;
/// Of a library, as FasterMP has it.
const MAX_LIBRARY: u64 = 64 * 1024 * 1024;
/// How often the player hears about the progress, in bytes.
const STEP: u64 = 512 * 1024;

const MANIFEST: &str = "update.json";
const SIGNATURE: &str = "update.sig";
/// The files of FasterMP, on its site and in the folder.
pub const LIBRARY: &str = "sixm.dll";
pub const HOST: &str = "sixm_host.dll";
/// FasterMP stays on the build in this file instead of updating itself. The
/// note holds for three days, so it is written again before each start.
const PIN: &str = "sixm-server-build.txt";

/// Where a module comes from. Each multiplayer publishes its files in a way of
/// its own.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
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
}

/// Which builds a server lets in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Needed {
    min: u32,
    max: Option<u32>,
}

/// What the player decides about.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Offer {
    pub name: String,
    pub build: u32,
    /// The site it comes from.
    pub site: String,
    /// In bytes, if the site says so.
    pub size: Option<u64>,
}

/// In bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Progress {
    pub done: u64,
    pub total: Option<u64>,
}

/// What the authors have signed. Other fields are about their servers.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
struct Manifest {
    build: u32,
    sha256: String,
    /// Missing in some older ones.
    host_sha256: Option<String>,
}

/// As it was signed, byte for byte.
struct Signed {
    manifest: Manifest,
    text: Vec<u8>,
    signature: Vec<u8>,
}

/// One build on the site.
pub struct Release {
    build: Signed,
    /// The site has only the newest one, and older builds work with it: they
    /// leave a host alone that is newer than their own.
    host: String,
    library_url: Url,
    host_url: Url,
    client: Client,
}

/// The builds of one module that were downloaded.
pub struct Store<'a> {
    pub folder: PathBuf,
    pub source: &'a Source,
}

impl Needed {
    /// `name` is that of the module. Its build N has the version N.0.0.
    pub fn of(compat: Option<&Descriptor>, name: &str) -> Self {
        let component = compat.and_then(|compat| compat.component.as_ref());
        let component = component.filter(|component| component.name == name);
        component.map_or_else(Self::default, |component| Self {
            min: component.min.0,
            max: component.max.map(|max| max.0),
        })
    }

    fn has(&self, build: u32) -> bool {
        build >= self.min && self.max.is_none_or(|max| build <= max)
    }
}

impl Signed {
    fn check(text: Vec<u8>, signature: Vec<u8>, key: &VerifyingKey) -> Result<Self> {
        let mut bytes = [0; 64];
        hex::decode_to_slice(signature.trim_ascii(), &mut bytes)
            .context("the signature has another form")?;
        key.verify_strict(&text, &Signature::from_bytes(&bytes))
            .context("the authors have not signed this")?;
        let manifest = serde_json::from_slice(&text).context("the manifest has another form")?;
        Ok(Self {
            manifest,
            text,
            signature,
        })
    }
}

impl Source {
    /// In the brand.
    pub fn check(&self) -> Result<()> {
        let Self::FasterMp { from, .. } = self;
        ensure!(
            from.scheme() == "https" || is_local(from),
            "the download does not start with https://"
        );
        Ok(())
    }

    /// Looks what is on the site, and downloads no library.
    pub async fn find(&self, needed: Needed) -> Result<Release> {
        let Self::FasterMp { from, key, oldest } = self;
        let client = Client::builder()
            .https_only(!is_local(from))
            .redirect(redirect::Policy::none())
            .connect_timeout(CONNECT)
            .read_timeout(STALL)
            // Otherwise the size of the files is not known.
            .no_gzip()
            .build()?;
        let signed = async |parts: &[&str]| {
            let folder = below(from, parts)?;
            let text = small(&client, below(&folder, &[MANIFEST])?).await?;
            let signature = small(&client, below(&folder, &[SIGNATURE])?).await?;
            anyhow::Ok((Signed::check(text, signature, key)?, folder))
        };
        let (newest, top) = signed(&[]).await?;
        let host = newest.manifest.host_sha256.clone();
        let host = host.context("the newest build names no host")?;
        let wanted = needed.max.unwrap_or(newest.manifest.build);
        ensure!(
            wanted >= *oldest,
            "the server needs build {wanted}, which is too old to be safe"
        );
        let (build, folder) = if wanted >= newest.manifest.build {
            (newest, top.clone())
        } else {
            let (build, folder) = signed(&["builds", &wanted.to_string()]).await?;
            ensure!(build.manifest.build == wanted, "this is another build");
            (build, folder)
        };
        let number = build.manifest.build;
        ensure!(
            needed.has(number),
            "the server needs a newer build than {number}, which is the newest one"
        );
        Ok(Release {
            build,
            host,
            library_url: below(&folder, &[LIBRARY])?,
            host_url: below(&top, &[HOST])?,
            client,
        })
    }

    pub fn site(&self) -> &str {
        let Self::FasterMp { from, .. } = self;
        from.host_str().unwrap_or_default()
    }
}

impl Release {
    pub fn number(&self) -> u32 {
        self.build.manifest.build
    }

    pub async fn size(&self) -> Option<u64> {
        let mut sum = 0;
        for url in [&self.library_url, &self.host_url] {
            let answer = self.client.head(url.clone()).send().await.ok()?;
            let answer = answer.error_for_status().ok()?;
            let length = answer.headers().get(reqwest::header::CONTENT_LENGTH)?;
            sum += length.to_str().ok()?.parse::<u64>().ok()?;
        }
        Some(sum)
    }

    /// Fetches one file and checks it. `done` counts the bytes of all files.
    async fn fetch(
        &self,
        url: &Url,
        sha256: &str,
        file: &Path,
        done: &mut u64,
        report: &mut impl FnMut(u64) -> Result<()>,
    ) -> Result<()> {
        let mut answer = get(&self.client, url).await?;
        let mut target =
            fs::File::create(file).with_context(|| format!("cannot write {}", file.display()))?;
        let (mut hash, mut length) = (Sha256::new(), 0);
        while let Some(chunk) = answer.chunk().await? {
            length += chunk.len() as u64;
            ensure!(length <= MAX_LIBRARY, "{url} is too large");
            hash.update(&chunk);
            target
                .write_all(&chunk)
                .with_context(|| format!("cannot write {}", file.display()))?;
            *done += chunk.len() as u64;
            report(*done)?;
        }
        target.sync_all()?;
        ensure!(
            hex::encode(hash.finalize()).eq_ignore_ascii_case(sha256),
            "{url} is not the file that the authors have signed"
        );
        Ok(())
    }
}

impl Store<'_> {
    /// Complete ones, the newest first, with their folders.
    fn builds(&self) -> Vec<(u32, PathBuf)> {
        let entries = fs::read_dir(&self.folder).into_iter().flatten().flatten();
        let mut builds: Vec<_> = entries
            .filter_map(|entry| Some((entry.file_name().to_str()?.parse().ok()?, entry.path())))
            .filter(|(build, folder)| {
                self.manifest(folder)
                    .is_some_and(|manifest| manifest.build == *build)
                    && [LIBRARY, HOST]
                        .iter()
                        .all(|file| folder.join(file).is_file())
            })
            .collect();
        builds.sort_by_key(|(build, _)| Reverse(*build));
        builds
    }

    fn manifest(&self, folder: &Path) -> Option<Manifest> {
        let Source::FasterMp { key, .. } = self.source;
        let read = |file| fs::read(folder.join(file)).ok();
        let signed = Signed::check(read(MANIFEST)?, read(SIGNATURE)?, key);
        Some(signed.ok()?.manifest)
    }

    pub fn files(&self) -> Vec<PathBuf> {
        let builds = self.builds().into_iter();
        builds.map(|(_, folder)| folder.join(LIBRARY)).collect()
    }

    /// The build for a server, ready to start. `None` if it has to be
    /// downloaded first. `chosen` is the file that the player wants, if the
    /// server takes it.
    pub fn take(&self, needed: Needed, chosen: Option<&Path>) -> Result<Option<PathBuf>> {
        let mut builds = self.builds();
        let chosen = chosen.and_then(Path::parent);
        builds.sort_by_key(|(_, folder)| Some(folder.as_path()) != chosen);
        let fitting = builds.into_iter();
        let mut fitting = fitting.filter(|(build, _)| needed.has(*build));
        let Some((build, folder)) = (match needed.max {
            None => fitting.next(),
            // FasterMP may have changed itself to another build since then.
            Some(_) => fitting.find(|(_, folder)| self.is_unchanged(folder)),
        }) else {
            return Ok(None);
        };
        let pin = folder.join(PIN);
        if needed.max.is_some() {
            fs::write(&pin, format!("{build}\n"))
                .with_context(|| format!("cannot write {}", pin.display()))?;
        } else if pin.exists() {
            fs::remove_file(&pin).with_context(|| format!("cannot remove {}", pin.display()))?;
        }
        Ok(Some(folder.join(LIBRARY)))
    }

    fn is_unchanged(&self, folder: &Path) -> bool {
        let signed = self.manifest(folder).map(|manifest| manifest.sha256);
        let file = fs::read(folder.join(LIBRARY)).ok();
        signed.zip(file).is_some_and(|(signed, file)| {
            hex::encode(Sha256::digest(&file)).eq_ignore_ascii_case(&signed)
        })
    }

    /// Downloads a build. `stop` ends it early.
    pub async fn put(
        &self,
        release: &Release,
        stop: &AtomicBool,
        on_progress: impl Fn(Progress),
    ) -> Result<()> {
        let folder = self.folder.join(release.number().to_string());
        fs::create_dir_all(&folder)
            .with_context(|| format!("cannot create {}", folder.display()))?;
        let manifest = folder.join(MANIFEST);
        if manifest.exists() {
            fs::remove_file(&manifest)
                .with_context(|| format!("cannot remove {}", manifest.display()))?;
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
        let parts = [
            (
                &release.library_url,
                &release.build.manifest.sha256,
                LIBRARY,
            ),
            (&release.host_url, &release.host, HOST),
        ];
        for (url, sha256, name) in parts {
            let file = folder.join(name);
            let fetched = release.fetch(url, sha256, &file, &mut done, &mut report);
            if let Err(error) = fetched.await {
                // Nothing that is not checked stays where the game could find it.
                let _ = fs::remove_file(&file);
                return Err(error);
            }
        }
        fs::write(folder.join(SIGNATURE), &release.build.signature)?;
        fs::write(&manifest, &release.build.text)?;
        Ok(())
    }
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

async fn small(client: &Client, url: Url) -> Result<Vec<u8>> {
    let mut answer = get(client, &url).await?;
    let mut text = Vec::new();
    while let Some(chunk) = answer.chunk().await? {
        ensure!(text.len() + chunk.len() <= MAX_TEXT, "{url} is too large");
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

#[cfg(test)]
mod tests {
    use crustline_core::compat::{Component, Version};

    use super::*;
    use crate::brand::Brand;
    use crate::site::{Site, library};

    /// Published by FasterMP.
    const REAL: &str = r#"{"build":200,"host_sha256":"e24e3fc7bf353195d1ca037fc806887f07387b90db08beb0b78e3434d37bce11","sha256":"7f24e49360cd6f3fdb7a8ab4afefdd0f4df1640300a67288cf3ab08e9959417e"}"#;
    const REAL_SIGNATURE: &str = "dffa03e0d54a8ef0e55481f6d8e8c9beae37dd7157b55d4533282ecc474d6e71f7a88c4c64c4ac1a2b6bf77dea7c5e7972df306c3bbc6d58a9b6816f27129507";

    #[test]
    fn the_key_in_the_brand_is_that_of_fastermp() {
        let brand = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../brand");
        let brand = Brand::read(&brand).unwrap();
        let mut clients = brand.game.start.clients().iter();
        let source = clients.find_map(|client| client.download.as_ref());
        let Source::FasterMp { key, .. } = source.unwrap();
        let check = |text: &str| Signed::check(text.into(), REAL_SIGNATURE.into(), key);
        assert_eq!(check(REAL).unwrap().manifest.build, 200);
        assert!(check(&REAL.replace("200", "201")).is_err());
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
            [209, 210, 212, 213].map(|build| needed.has(build)),
            [false, true, true, false]
        );
        assert!(Needed::of(Some(&compat(None)), "FasterMP").has(999));
        assert_eq!(Needed::of(Some(&exact), "Other"), Needed::default());
        assert_eq!(Needed::of(None, "FasterMP"), Needed::default());
    }

    fn source(site: &Site, key: &str) -> Source {
        let text = serde_json::json!({
            "kind": "fastermp", "from": site.address, "key": key, "oldest": 200,
        });
        serde_json::from_value(text).unwrap()
    }

    fn exactly(build: u32) -> Needed {
        Needed {
            min: build,
            max: Some(build),
        }
    }

    async fn download(store: &Store<'_>, needed: Needed) -> Result<()> {
        let release = store.source.find(needed).await?;
        store.put(&release, &AtomicBool::new(false), |_| {}).await
    }

    #[tokio::test]
    async fn each_server_gets_its_build() {
        let site = Site::new();
        let source = source(&site, &site.key());
        let place = tempfile::tempdir().unwrap();
        let store = Store {
            folder: place.path().join("app.fastermp"),
            source: &source,
        };
        let any = Needed::default();
        let read = |file: &Path| fs::read_to_string(file).unwrap();
        assert_eq!(store.take(any, None).unwrap(), None);
        download(&store, exactly(200)).await.unwrap();
        let old = store.take(exactly(200), None).unwrap().unwrap();
        assert_eq!(read(&old), library(200));
        // The only one that the site has.
        assert_eq!(read(&old.with_file_name(HOST)), "host 202");
        assert_eq!(read(&old.with_file_name(PIN)), "200\n");

        // Nobody else needs this build, so FasterMP may leave it.
        assert_eq!(store.take(any, None).unwrap().as_ref(), Some(&old));
        assert!(!old.with_file_name(PIN).exists());
        fs::write(&old, library(202)).unwrap();
        assert_eq!(store.take(exactly(200), None).unwrap(), None);
        download(&store, exactly(200)).await.unwrap();
        assert_eq!(read(&old), library(200));

        let newer = Needed {
            min: 201,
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
        let store = Store {
            folder: place.path().into(),
            source: &own,
        };
        let problem = async |needed| format!("{:#}", download(&store, needed).await.unwrap_err());
        assert!(problem(exactly(199)).await.contains("too old"));
        assert!(problem(exactly(203)).await.contains("newest one"));

        site.put("builds/201/sixm.dll", "something else");
        assert!(problem(exactly(201)).await.contains("have signed"));
        assert!(!place.path().join("201").join(LIBRARY).exists());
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
        for file in [MANIFEST, SIGNATURE] {
            site.put(
                &format!("builds/201/{file}"),
                &text(&format!("builds/200/{file}")),
            );
        }
        assert!(problem(exactly(201)).await.contains("another build"));
        site.put(MANIFEST, &"x".repeat(MAX_TEXT + 1));
        assert!(problem(Needed::default()).await.contains("too large"));

        let site = Site::new();
        let stranger = "4ff860b1fac61cad8bddc5d74929ec740df2a81506e20d71ad8309efe26e0377";
        let stranger = source(&site, stranger);
        let error = stranger.find(Needed::default()).await.err().unwrap();
        assert!(error.to_string().contains("have not signed"));
    }
}
