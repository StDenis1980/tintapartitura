//! Scores kept to start new pieces from: the players, their clefs, the key, the time signature
//! and the page, without music. Each is a MusicXML file in a folder beside the settings.

use std::path::{Path, PathBuf};

use crate::{Error, MAX_FILE, file_name_part};

fn place(dir: &Path, name: &str) -> Option<PathBuf> {
    let name = file_name_part(name);
    (!name.is_empty()).then(|| dir.join(format!("{name}.musicxml")))
}

/// The names of the templates in `dir`, in order.
pub fn list(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            (path.extension()? == "musicxml").then(|| path.file_stem()?.to_str().map(str::to_owned))?
        })
        .collect();
    names.sort_by_key(|name| name.to_lowercase());
    names
}

/// Keeps `score` (see [`crate::Document::template`]) under `name`, in place of one so named.
pub fn save(dir: &Path, name: &str, score: &[u8]) -> Result<(), Error> {
    let path = place(dir, name).ok_or(std::io::Error::from(std::io::ErrorKind::InvalidInput))?;
    std::fs::create_dir_all(dir)?;
    Ok(std::fs::write(path, score)?)
}

pub fn read(dir: &Path, name: &str) -> Result<Vec<u8>, Error> {
    let path = place(dir, name).ok_or(std::io::Error::from(std::io::ErrorKind::NotFound))?;
    if std::fs::metadata(&path)?.len() > MAX_FILE {
        return Err(std::io::Error::from(std::io::ErrorKind::FileTooLarge).into());
    }
    Ok(std::fs::read(path)?)
}

pub fn remove(dir: &Path, name: &str) -> Result<(), Error> {
    match place(dir, name) {
        Some(path) => Ok(std::fs::remove_file(path)?),
        None => Ok(()),
    }
}
