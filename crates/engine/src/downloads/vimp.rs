//! VI:MP signs the list with the hashes of a release. The archive of the release
//! has everything in it.

use anyhow::{Context as _, Result};
use crustline_core::compat::Version;
use ed25519_dalek::{Signature, VerifyingKey};
use url::Url;

use super::americasm::{Listed, MAX_LIST};
use super::{HOPS, Hash, MAX_TEXT, Needed, Release, Remote, archive, below, client, hex_of, small};

const SUMS: &str = "SHA256SUMS.txt";
const SIGNATURE: &str = "SHA256SUMS.txt.sig";
/// Of the list with the hashes, which also has every file in the archive.
const MAX_SUMS: usize = 1024 * 1024;
const MAX_ARCHIVE: u64 = 512 * 1024 * 1024;

/// The tag is not signed, but it is in this name.
fn archive_of(tag: &str) -> String {
    format!("VI-MP-{tag}-windows-x64.zip")
}

/// The hash of the file with this name.
fn check(sums: &[u8], signature: &[u8], key: &VerifyingKey, name: &str) -> Result<Hash> {
    key.verify_strict(sums, &Signature::from_bytes(&hex_of(signature)?))
        .context("the authors have not signed this")?;
    let sums = str::from_utf8(sums).context("the list of hashes has another form")?;
    let mut lines = sums.lines().filter_map(|line| line.split_once("  "));
    let hash = lines.find_map(|(hash, file)| (file.trim_end() == name).then_some(hash));
    let hash = hash.with_context(|| format!("the signed list does not name {name}"))?;
    Ok(Hash::Sha256(hex_of(hash)?))
}

pub async fn find(
    from: &Url,
    key: &VerifyingKey,
    oldest: Version,
    needed: Needed,
) -> Result<Release> {
    let client = client(from, HOPS)?;
    let mut list = from.clone();
    if from.host_str() == Some("github.com") {
        list.set_host(Some("api.github.com"))?;
    }
    list.set_path(&format!(
        "/repos/{}/releases",
        from.path().trim_matches('/')
    ));
    list.set_query(Some("per_page=50"));
    let list = small(&client, list, MAX_LIST).await?;
    let list: Vec<Listed> =
        serde_json::from_slice(&list).context("the list of releases has another form")?;
    let fitting = list.iter().filter_map(|listed| {
        let version = listed.version()?;
        let size = listed.size(&archive_of(&listed.tag_name))?;
        (version >= oldest && needed.has(version)).then_some((version, size, listed))
    });
    let best = fitting.max_by_key(|(version, ..)| *version);
    let (version, size, listed) = best.context("no release fits this server")?;
    let folder = below(from, &["releases", "download", &listed.tag_name])?;
    let sums = small(&client, below(&folder, &[SUMS])?, MAX_SUMS).await?;
    let signature = small(&client, below(&folder, &[SIGNATURE])?, MAX_TEXT).await?;
    let name = archive_of(&listed.tag_name);
    let file = Remote {
        name: archive::FILE.into(),
        url: below(&folder, &[&name])?,
        hash: check(&sums, &signature, key, &name)?,
        size: Some(size),
        most: MAX_ARCHIVE,
    };
    Ok(Release {
        version,
        files: vec![file],
        proofs: Vec::new(),
        client,
    })
}
