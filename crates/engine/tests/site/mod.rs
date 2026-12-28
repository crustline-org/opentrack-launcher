//! A site on this computer that publishes builds as the multiplayers do.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::thread;

use ed25519_dalek::{Signer, SigningKey};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

/// A file that begins so says where the real one is.
const MOVED: &str = "moved to ";

type Files = Arc<Mutex<HashMap<String, Vec<u8>>>>;

pub struct Site {
    pub address: String,
    /// With the releases of AmericasM.
    pub repository: String,
    pub files: Files,
    key: SigningKey,
}

impl Site {
    /// Has the builds 200 to 202.
    pub fn new() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let root = format!("http://{}", listener.local_addr().unwrap());
        let address = format!("{root}/downloads");
        let repository = format!("{root}/some/repository");
        let files = Files::default();
        let served = files.clone();
        thread::spawn(move || {
            for stream in listener.incoming() {
                let _ = answer(stream.unwrap(), &served);
            }
        });
        let key = SigningKey::from_bytes(&[7; 32]);
        let site = Self {
            address,
            repository,
            files,
            key,
        };
        for build in 200..=202 {
            site.publish(build);
        }
        site
    }

    pub fn key(&self) -> String {
        hex::encode(self.key.verifying_key().as_bytes())
    }

    /// Makes this the newest build.
    pub fn publish(&self, build: u32) {
        let host = format!("host {build}");
        let library = library(build);
        let manifest = format!(
            r#"{{"build":{build},"host_sha256":"{}","sha256":"{}","servers":{{}}}}"#,
            hex::encode(Sha256::digest(&host)),
            hex::encode(Sha256::digest(&library)),
        );
        let signature = hex::encode(self.key.sign(manifest.as_bytes()).to_bytes());
        for folder in ["", &format!("builds/{build}/")] {
            self.put(&format!("{folder}update.json"), &manifest);
            self.put(&format!("{folder}update.sig"), &signature);
            self.put(&format!("{folder}sixm.dll"), &library);
        }
        self.put("sixm_host.dll", &host);
    }

    /// Adds one of AmericasM. Its files lie at another address.
    pub fn release(&self, version: &str) {
        let mut assets = Vec::new();
        for (name, text) in [
            ("americasm.asi", format!("asi {version}")),
            ("americasm-signatures.toml", format!("toml {version}")),
        ] {
            let hash = blake3::hash(text.as_bytes());
            let mut signed = b"AMERICASM-ASI-RELEASE-V1\0".to_vec();
            for part in [version, name] {
                signed.extend((part.len() as u32).to_le_bytes());
                signed.extend(part.as_bytes());
            }
            signed.extend(hash.as_bytes());
            let signature = hex::encode(self.key.sign(&signed).to_bytes());
            let proof = json!({
                "version": version, "filename": name, "blake3_hex": hash.to_hex().as_str(),
                "signer_pubkey_hex": self.key(), "signature_hex": signature,
            });
            assets.push(json!({ "name": name, "size": text.len() }));
            for (name, text) in [
                (name.to_owned(), text),
                (format!("{name}.sig.json"), proof.to_string()),
            ] {
                let link = format!("some/repository/releases/download/v{version}/{name}");
                let place = format!("files/{version}/{name}");
                self.replace(&link, &format!("{MOVED}/{place}"));
                self.replace(&place, &text);
            }
        }
        let list = "/api/v1/repos/some/repository/releases";
        let known = self.files.lock().unwrap().get(list).cloned();
        let known = known.unwrap_or_else(|| {
            let assets = json!([{ "name": "catalog.json", "size": 1 }]);
            json!([{ "tag_name": "catalog", "assets": assets }])
                .to_string()
                .into_bytes()
        });
        let mut known: Vec<Value> = serde_json::from_slice(&known).unwrap();
        known.push(json!({ "tag_name": format!("v{version}"), "assets": assets }));
        self.replace(&list[1..], &Value::from(known).to_string());
    }

    /// Puts a ZIP file at `some.zip` and returns it.
    pub fn archive(&self, entries: &[(&str, &str)]) -> Vec<u8> {
        let archive = zip(entries);
        let path = "/downloads/some.zip".into();
        self.files.lock().unwrap().insert(path, archive.clone());
        archive
    }

    /// Adds one of VI:MP.
    pub fn archive_release(&self, version: &str) {
        let folder = format!("some/repository/releases/download/v{version}");
        let name = format!("VI-MP-v{version}-windows-x64");
        let archive = zip(&[(&format!("{name}/vimp.asi"), &format!("asi {version}"))]);
        let sums = format!(
            "{}  {name}.zip\r\n\r\nFiles:\r\n",
            hex::encode(Sha256::digest(&archive))
        );
        let signature = hex::encode(self.key.sign(sums.as_bytes()).to_bytes());
        self.replace(&format!("{folder}/SHA256SUMS.txt"), &sums);
        self.replace(&format!("{folder}/SHA256SUMS.txt.sig"), &signature);
        let list = "/repos/some/repository/releases";
        let assets = json!([{ "name": format!("{name}.zip"), "size": archive.len() }]);
        let mut files = self.files.lock().unwrap();
        files.insert(format!("/{folder}/{name}.zip"), archive);
        let known = files.get(list).map(|known| known.as_slice());
        let mut known: Vec<Value> = serde_json::from_slice(known.unwrap_or(b"[]")).unwrap();
        known.push(json!({ "tag_name": format!("v{version}"), "assets": assets }));
        files.insert(list.into(), Value::from(known).to_string().into_bytes());
    }

    pub fn put(&self, file: &str, text: &str) {
        self.replace(&format!("downloads/{file}"), text);
    }

    pub fn replace(&self, path: &str, text: &str) {
        let path = format!("/{path}");
        self.files.lock().unwrap().insert(path, text.into());
    }
}

pub fn library(build: u32) -> String {
    format!("library {build}")
}

/// One request for each connection.
fn answer(mut stream: TcpStream, files: &Files) -> std::io::Result<()> {
    let mut lines = BufReader::new(stream.try_clone()?).lines();
    let first = lines.next().unwrap_or_else(|| Ok(String::new()))?;
    for line in lines {
        if line?.is_empty() {
            break;
        }
    }
    let mut words = first.split(' ');
    let (method, path) = (words.next(), words.next().unwrap_or_default());
    let path = path.split('?').next().unwrap_or_default();
    let file = files.lock().unwrap().get(path).cloned();
    let text = file
        .as_deref()
        .and_then(|file| std::str::from_utf8(file).ok());
    if let Some(place) = text.and_then(|text| text.strip_prefix(MOVED)) {
        return write!(
            stream,
            "HTTP/1.1 302 Found\r\nLocation: {place}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        );
    }
    let status = if file.is_some() {
        "200 OK"
    } else {
        "404 Not Found"
    };
    let file = file.unwrap_or_default();
    let length = file.len();
    write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n"
    )?;
    if method == Some("GET") {
        stream.write_all(&file)?;
    }
    Ok(())
}

fn zip(entries: &[(&str, &str)]) -> Vec<u8> {
    let mut archive = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, text) in entries {
        let options = zip::write::SimpleFileOptions::default();
        archive.start_file(*name, options).unwrap();
        archive.write_all(text.as_bytes()).unwrap();
    }
    archive.finish().unwrap().into_inner()
}
