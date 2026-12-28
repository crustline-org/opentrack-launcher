//! FasterMP signs one manifest for each build, with the SHA-256 of its files.

use std::fs;
use std::path::Path;

use anyhow::{Context as _, Result, ensure};
use crustline_core::compat::Version;
use ed25519_dalek::{Signature, VerifyingKey};
use serde::Deserialize;
use url::Url;

use super::{
    Hash, MAX_LIBRARY, MAX_TEXT, Needed, Proven, Release, Remote, below, client, hex_of, small,
};

const MANIFEST: &str = "update.json";
const SIGNATURE: &str = "update.sig";
/// On the site and in the folder.
pub const FILES: [&str; 2] = ["sixm.dll", "sixm_host.dll"];
/// FasterMP stays on the build in this file instead of updating itself. The
/// note holds for three days, so it is written again before each start.
const PIN: &str = "sixm-server-build.txt";

/// Other fields are about their servers.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
struct Manifest {
    build: u32,
    sha256: String,
    /// Missing in some older ones.
    host_sha256: Option<String>,
}

fn check(text: &[u8], signature: &[u8], key: &VerifyingKey) -> Result<Manifest> {
    key.verify_strict(text, &Signature::from_bytes(&hex_of(signature)?))
        .context("the authors have not signed this")?;
    serde_json::from_slice(text).context("the manifest has another form")
}

pub async fn find(from: &Url, key: &VerifyingKey, oldest: u32, needed: Needed) -> Result<Release> {
    let client = client(from, 0)?;
    let signed = async |parts: &[&str]| {
        let folder = below(from, parts)?;
        let text = small(&client, below(&folder, &[MANIFEST])?, MAX_TEXT).await?;
        let signature = small(&client, below(&folder, &[SIGNATURE])?, MAX_TEXT).await?;
        let manifest = check(&text, &signature, key)?;
        anyhow::Ok((manifest, [text, signature], folder))
    };
    let (newest, proof, top) = signed(&[]).await?;
    // The site has only the newest one, and older builds work with it: they
    // leave a host alone that is newer than their own.
    let host = newest.host_sha256.as_ref();
    let host = hex_of(host.context("the newest build names no host")?)?;
    let wanted = needed.max.map_or(newest.build, |max| max.0);
    ensure!(
        wanted >= oldest,
        "the server needs build {wanted}, which is too old to be safe"
    );
    let (manifest, [text, signature], folder) = if wanted >= newest.build {
        (newest, proof, top.clone())
    } else {
        let found = signed(&["builds", &wanted.to_string()]).await?;
        ensure!(found.0.build == wanted, "this is another build");
        found
    };
    let [library, host_name] = FILES;
    let files = vec![
        Remote {
            name: library.into(),
            url: below(&folder, &[library])?,
            hash: Hash::Sha256(hex_of(&manifest.sha256)?),
            size: None,
            most: MAX_LIBRARY,
        },
        Remote {
            name: host_name.into(),
            url: below(&top, &[host_name])?,
            hash: Hash::Sha256(host),
            size: None,
            most: MAX_LIBRARY,
        },
    ];
    Ok(Release {
        version: Version(manifest.build, 0, 0),
        files,
        proofs: vec![(SIGNATURE.into(), signature), (MANIFEST.into(), text)],
        client,
    })
}

pub fn proven(read: impl Fn(&str) -> Option<Vec<u8>>, key: &VerifyingKey) -> Option<Proven> {
    let manifest = check(&read(MANIFEST)?, &read(SIGNATURE)?, key).ok()?;
    let hash = Hash::Sha256(hex_of(&manifest.sha256).ok()?);
    Some(Proven {
        version: Version(manifest.build, 0, 0),
        hash,
    })
}

/// Holds FasterMP on this build, or lets it update itself again.
pub fn pin(folder: &Path, build: Option<u32>) -> Result<()> {
    let pin = folder.join(PIN);
    if let Some(build) = build {
        fs::write(&pin, format!("{build}\n"))
            .with_context(|| format!("cannot write {}", pin.display()))?;
    } else if pin.exists() {
        fs::remove_file(&pin).with_context(|| format!("cannot remove {}", pin.display()))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::downloads::tests::key_in_the_brand;

    /// Published by FasterMP.
    const REAL: &str = r#"{"build":200,"host_sha256":"e24e3fc7bf353195d1ca037fc806887f07387b90db08beb0b78e3434d37bce11","sha256":"7f24e49360cd6f3fdb7a8ab4afefdd0f4df1640300a67288cf3ab08e9959417e"}"#;
    const REAL_SIGNATURE: &str = "dffa03e0d54a8ef0e55481f6d8e8c9beae37dd7157b55d4533282ecc474d6e71f7a88c4c64c4ac1a2b6bf77dea7c5e7972df306c3bbc6d58a9b6816f27129507";

    #[test]
    fn the_key_in_the_brand_is_that_of_fastermp() {
        let key = key_in_the_brand("FasterMP");
        let check = |text: &str| check(text.as_bytes(), REAL_SIGNATURE.as_bytes(), &key);
        assert_eq!(check(REAL).unwrap().build, 200);
        assert!(check(&REAL.replace("200", "201")).is_err());
    }
}
