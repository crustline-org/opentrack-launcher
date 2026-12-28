//! A site that publishes builds as FasterMP does, on this computer.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::thread;

use ed25519_dalek::{Signer, SigningKey};
use sha2::{Digest, Sha256};

type Files = Arc<Mutex<HashMap<String, Vec<u8>>>>;

pub struct Site {
    pub address: String,
    pub files: Files,
    key: SigningKey,
}

impl Site {
    /// Has the builds 200 to 202.
    pub fn new() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}/downloads", listener.local_addr().unwrap());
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

    pub fn put(&self, file: &str, text: &str) {
        let path = format!("/downloads/{file}");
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
    let file = files.lock().unwrap().get(path).cloned();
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
