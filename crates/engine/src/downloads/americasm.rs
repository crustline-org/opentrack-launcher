//! AmericasM signs each file of a release, with its version, its name and its
//! BLAKE3. The list of releases itself is not signed, so it only says where to
//! look.

use anyhow::{Context as _, Result, ensure};
use crustline_core::compat::Version;
use ed25519_dalek::{Signature, VerifyingKey};
use serde::Deserialize;
use url::Url;

use super::{
    HOPS, Hash, MAX_LIBRARY, MAX_TEXT, Needed, Proven, Release, Remote, below, client, hex_of,
    small,
};

/// On the site and in the folder.
pub const FILES: [&str; 2] = ["americasm.asi", "americasm-signatures.toml"];
/// What the signatures begin with.
const PURPOSE: &[u8] = b"AMERICASM-ASI-RELEASE-V1\0";
/// Of the list of releases, with everything that is said about them.
pub const MAX_LIST: usize = 4 * 1024 * 1024;

/// One of the list, as Gitea and GitHub write it.
#[derive(Debug, Deserialize)]
pub struct Listed {
    pub tag_name: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    assets: Vec<Asset>,
}

#[derive(Debug, Deserialize)]
pub struct Asset {
    name: String,
    size: u64,
}

/// Beside each file.
#[derive(Debug, Deserialize)]
struct Proof {
    version: String,
    filename: String,
    blake3_hex: String,
    signature_hex: String,
}

impl Listed {
    /// `None` for something else than a finished version.
    pub fn version(&self) -> Option<Version> {
        let version = self.tag_name.strip_prefix('v')?.parse().ok()?;
        (!self.draft && !self.prerelease).then_some(version)
    }

    pub fn size(&self, name: &str) -> Option<u64> {
        let asset = self.assets.iter().find(|asset| asset.name == name);
        asset.map(|asset| asset.size)
    }
}

fn proof_of(file: &str) -> String {
    format!("{file}.sig.json")
}

/// The version and the hash of this file.
fn check(text: &[u8], file: &str, key: &VerifyingKey) -> Result<(Version, Hash)> {
    let proof: Proof = serde_json::from_slice(text).context("the signature has another form")?;
    ensure!(proof.filename == file, "the signature is for another file");
    let hash = hex_of(&proof.blake3_hex)?;
    let mut signed = PURPOSE.to_vec();
    for part in [&proof.version, &proof.filename] {
        signed.extend(u32::try_from(part.len())?.to_le_bytes());
        signed.extend(part.as_bytes());
    }
    signed.extend(hash);
    key.verify_strict(
        &signed,
        &Signature::from_bytes(&hex_of(&proof.signature_hex)?),
    )
    .context("the authors have not signed this")?;
    let version = proof.version.parse().map_err(anyhow::Error::msg)?;
    Ok((version, Hash::Blake3(hash)))
}

pub async fn find(
    from: &Url,
    key: &VerifyingKey,
    oldest: Version,
    needed: Needed,
) -> Result<Release> {
    let client = client(from, HOPS)?;
    let mut list = from.clone();
    list.set_path(&format!(
        "/api/v1/repos/{}/releases",
        from.path().trim_matches('/')
    ));
    list.set_query(Some("limit=50"));
    let list = small(&client, list, MAX_LIST).await?;
    let list: Vec<Listed> =
        serde_json::from_slice(&list).context("the list of releases has another form")?;
    let fitting = list.iter().filter_map(|listed| {
        let version = listed.version()?;
        let is_whole = FILES.iter().all(|file| listed.size(file).is_some());
        (is_whole && version >= oldest && needed.has(version)).then_some((version, listed))
    });
    let best = fitting.max_by_key(|(version, _)| *version);
    let (version, listed) = best.context("no release fits this server")?;
    let folder = below(from, &["releases", "download", &listed.tag_name])?;
    let (mut files, mut proofs) = (Vec::new(), Vec::new());
    for name in FILES {
        let proof = small(&client, below(&folder, &[&proof_of(name)])?, MAX_TEXT).await?;
        let (signed, hash) = check(&proof, name, key)?;
        ensure!(signed == version, "this is another version");
        files.push(Remote {
            name: name.into(),
            url: below(&folder, &[name])?,
            hash,
            size: listed.size(name),
            most: MAX_LIBRARY,
        });
        proofs.push((proof_of(name), proof));
    }
    Ok(Release {
        version,
        files,
        proofs,
        client,
    })
}

pub fn proven(read: impl Fn(&str) -> Option<Vec<u8>>, key: &VerifyingKey) -> Option<Proven> {
    let [library, other] = FILES.map(|file| check(&read(&proof_of(file))?, file, key).ok());
    let (library, other) = library.zip(other)?;
    let (version, hash) = library;
    (version == other.0).then_some(Proven { version, hash })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::downloads::tests::key_in_the_brand;

    /// Published by AmericasM.
    const REAL: &str = r#"{
  "version": "6.4.0",
  "filename": "americasm.asi",
  "blake3_hex": "24c3e7497cfc4e12f0950f4f344eae5a760bbbc91b47e0299419127ae971b525",
  "signer_pubkey_hex": "dbcc7b2b3a2d5cda645c04c7f73132f406e714e7910f0a7185c89ea4bbc7ffea",
  "signature_hex": "0a72d96d2a5119f9df2614326a99c26a6ca0acbc437ad616ecb9af70a94f8eac4be764c8b11659b3bd27f486db45529caac5e555856cc44cfe38e14af96f5708"
}"#;

    #[test]
    fn the_key_in_the_brand_is_that_of_americasm() {
        let key = key_in_the_brand("AmericasM");
        let check = |text: &str| check(text.as_bytes(), FILES[0], &key);
        assert_eq!(check(REAL).unwrap().0, Version(6, 4, 0));
        assert!(check(&REAL.replace("6.4.0", "6.5.0")).is_err());
        assert!(check(&REAL.replace("24c3", "24c4")).is_err());
        assert!(super::check(REAL.as_bytes(), FILES[1], &key).is_err());
    }
}
