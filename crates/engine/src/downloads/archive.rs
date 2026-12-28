//! One ZIP file whose hash is in the brand. A newer version comes with the next
//! release of the launcher.

use std::fs::{self, File};
use std::io;
use std::path::{Component, Path, PathBuf};

use anyhow::{Context as _, Result, ensure};
use crustline_core::compat::Version;
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};
use url::Url;
use zip::ZipArchive;

use super::{HOPS, Hash, Proven, Release, Remote, client, hex_of};

/// In the folder until it is unpacked.
pub const FILE: &str = "download.zip";
/// What was unpacked, written last.
pub const NOTE: &str = "download.json";
/// Of all files together, unpacked.
const MAX_UNPACKED: u64 = 4 * 1024 * 1024 * 1024;

#[derive(Debug, Serialize, Deserialize)]
struct Note {
    version: Version,
    /// Of the file that goes into the game.
    sha256: String,
}

pub fn release(from: &Url, version: Version, size: u64, sha256: [u8; 32]) -> Result<Release> {
    let file = Remote {
        name: FILE.into(),
        url: from.clone(),
        hash: Hash::Sha256(sha256),
        size: Some(size),
        most: size,
    };
    Ok(Release {
        version,
        files: vec![file],
        proofs: Vec::new(),
        client: client(from, HOPS)?,
    })
}

pub fn proven(read: impl Fn(&str) -> Option<Vec<u8>>) -> Option<Proven> {
    let note: Note = serde_json::from_slice(&read(NOTE)?).ok()?;
    Some(Proven {
        version: note.version,
        hash: Hash::Sha256(hex_of(note.sha256).ok()?),
    })
}

/// Unpacks the file in `folder` and removes it. `library` has to be in it.
pub fn unpack(folder: &Path, library: &Path, version: Version) -> Result<()> {
    let archive = folder.join(FILE);
    let unpacked = unpack_all(&archive, folder);
    let removed = fs::remove_file(&archive);
    unpacked?;
    removed.with_context(|| format!("cannot remove {}", archive.display()))?;
    let file = fs::read(folder.join(library))
        .with_context(|| format!("the archive has no {}", library.display()))?;
    let note = Note {
        version,
        sha256: hex::encode(Sha256::digest(file)),
    };
    let place = folder.join(NOTE);
    fs::write(&place, serde_json::to_vec(&note)?)
        .with_context(|| format!("cannot write {}", place.display()))
}

fn unpack_all(archive: &Path, folder: &Path) -> Result<()> {
    let file = File::open(archive).with_context(|| format!("cannot read {}", archive.display()))?;
    let mut archive = ZipArchive::new(io::BufReader::new(file)).context("this is no archive")?;
    let mut paths = Vec::new();
    let mut size = 0_u64;
    for index in 0..archive.len() {
        let entry = archive.by_index(index)?;
        let path = entry.enclosed_name();
        paths.push(path.with_context(|| format!("{:?} leads out of the folder", entry.name()))?);
        size = size.saturating_add(entry.size());
    }
    ensure!(size <= MAX_UNPACKED, "the archive is too large");
    let top = common_folder(&paths);
    for (index, path) in paths.iter().enumerate() {
        let mut entry = archive.by_index(index)?;
        let path = top
            .as_ref()
            .map_or(Ok(path.as_path()), |top| path.strip_prefix(top))?;
        let place = folder.join(path);
        if entry.is_dir() {
            fs::create_dir_all(&place)
                .with_context(|| format!("cannot create {}", place.display()))?;
            continue;
        }
        ensure!(entry.is_file(), "the archive has a link");
        let mut write = || -> io::Result<()> {
            place.parent().map_or(Ok(()), fs::create_dir_all)?;
            io::copy(&mut entry, &mut File::create(&place)?).map(drop)
        };
        write().with_context(|| format!("cannot write {}", place.display()))?;
    }
    Ok(())
}

/// Many archives have everything in one folder with the version in its name.
fn common_folder(paths: &[PathBuf]) -> Option<PathBuf> {
    let top = |path: &PathBuf| match path.components().next() {
        Some(Component::Normal(name)) => Some(PathBuf::from(name)),
        _ => None,
    };
    let first = top(paths.first()?)?;
    let is_inside = |path: &PathBuf| top(path).as_ref() == Some(&first);
    // A single file is no folder.
    let has_files = paths.iter().any(|path| path.components().count() > 1);
    (has_files && paths.iter().all(is_inside)).then_some(first)
}

#[cfg(test)]
mod tests {
    use std::io::Write as _;

    use zip::write::{SimpleFileOptions, ZipWriter};

    use super::*;

    fn pack(folder: &Path, names: &[&str]) {
        let mut archive = ZipWriter::new(File::create(folder.join(FILE)).unwrap());
        for name in names {
            let options = SimpleFileOptions::default();
            archive.start_file(*name, options).unwrap();
            archive.write_all(name.as_bytes()).unwrap();
        }
        archive.finish().unwrap();
    }

    #[test]
    fn files_stay_in_the_folder() {
        let place = tempfile::tempdir().unwrap();
        let folder = place.path().join("inside");
        fs::create_dir(&folder).unwrap();
        pack(&folder, &["some.exe", "../outside.exe"]);
        assert!(unpack(&folder, Path::new("some.exe"), Version(1, 0, 0)).is_err());
        assert!(!place.path().join("outside.exe").exists());
        assert!(!folder.join(NOTE).exists());
    }

    #[test]
    fn a_folder_around_everything_is_left_out() {
        let place = tempfile::tempdir().unwrap();
        for (names, file) in [
            (&["a/some.exe", "a/b/c.dll"][..], "b/c.dll"),
            (&["some.exe", "b/c.dll"][..], "b/c.dll"),
        ] {
            pack(place.path(), names);
            unpack(place.path(), Path::new("some.exe"), Version(1, 0, 0)).unwrap();
            assert!(place.path().join(file).is_file());
            fs::remove_dir_all(place.path().join("b")).unwrap();
        }
        pack(place.path(), &["a/other.exe"]);
        fs::remove_file(place.path().join("some.exe")).unwrap();
        assert!(unpack(place.path(), Path::new("some.exe"), Version(1, 0, 0)).is_err());
    }
}
