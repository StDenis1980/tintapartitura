//! Copies of unsaved work, so that a crash or a power cut loses a few seconds and not the
//! score. A window keeps one copy, holding a lock on it while it runs; a copy no one holds was
//! left behind and is offered at the next start.

use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

/// How long after a copy the next change waits to be copied.
pub const EVERY: std::time::Duration = std::time::Duration::from_secs(10);

/// One copy and the lock that says it is in use.
pub struct Copy {
    /// Where its files are, without their endings.
    stem: PathBuf,
    _lock: File,
}

impl Copy {
    /// A new, empty place in `dir`.
    pub fn new(dir: &Path) -> io::Result<Self> {
        std::fs::create_dir_all(dir)?;
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos();
        let stem = dir.join(format!("{}-{now}", std::process::id()));
        let lock = hold(&stem)?.ok_or_else(|| io::Error::other("the recovery copy is in use"))?;
        Ok(Self { stem, _lock: lock })
    }

    /// Replaces the copy. `opened` is the file the score came from, empty for a new one.
    pub fn write(&self, score: &[u8], opened: Option<&Path>) -> io::Result<()> {
        let partial = self.stem.with_extension("part");
        std::fs::write(&partial, score)?;
        std::fs::rename(partial, self.stem.with_extension("score"))?;
        let opened = opened.and_then(Path::to_str).unwrap_or_default();
        std::fs::write(self.stem.with_extension("path"), opened)
    }

    pub fn score(&self) -> io::Result<Vec<u8>> {
        std::fs::read(self.stem.with_extension("score"))
    }

    pub fn opened(&self) -> Option<PathBuf> {
        let text = std::fs::read_to_string(self.stem.with_extension("path")).ok()?;
        (!text.is_empty()).then(|| PathBuf::from(text))
    }

    /// The work is saved or given up: nothing is left of the copy.
    pub fn remove(self) {
        for ending in ["score", "path", "part", "lock"] {
            // A file that is not there, or will not go, is no reason to stop anything.
            let _ = std::fs::remove_file(self.stem.with_extension(ending));
        }
    }
}

/// The lock of `stem`, or `None` if a running window has it.
fn hold(stem: &Path) -> io::Result<Option<File>> {
    let lock = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(stem.with_extension("lock"))?;
    Ok(lock.try_lock().ok().map(|()| lock))
}

/// The copies left behind in `dir`, the newest first.
pub fn left_behind(dir: &Path) -> Vec<Copy> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut found: Vec<(Option<SystemTime>, Copy)> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ending| ending == "score"))
        .filter_map(|path| {
            let stem = path.with_extension("");
            let lock = hold(&stem).ok().flatten()?;
            let changed = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
            Some((changed, Copy { stem, _lock: lock }))
        })
        .collect();
    found.sort_by_key(|(changed, _)| std::cmp::Reverse(*changed));
    found.into_iter().map(|(_, copy)| copy).collect()
}

/// Keeps the copy of the open score up to date.
#[derive(Default)]
pub struct Keeper {
    copy: Option<Copy>,
    /// The state of the score the copy holds.
    revision: u64,
    written: Option<Instant>,
}

impl Keeper {
    /// Takes over a copy that was left behind, as the one of the score now open.
    pub fn adopt(&mut self, copy: Copy, revision: u64) {
        self.clear();
        self.copy = Some(copy);
        self.revision = revision;
    }

    pub fn clear(&mut self) {
        if let Some(copy) = self.copy.take() {
            copy.remove();
        }
        self.written = None;
    }

    /// Whether the state `revision` of the score should be copied now.
    pub fn due(&self, revision: u64, now: Instant) -> bool {
        (self.copy.is_none() || self.revision != revision) && self.written.is_none_or(|at| now.duration_since(at) >= EVERY)
    }

    pub fn keep(&mut self, dir: &Path, score: &[u8], opened: Option<&Path>, revision: u64, now: Instant) -> io::Result<()> {
        // A failure waits as long as a success before the next try.
        self.written = Some(now);
        if self.copy.is_none() {
            self.copy = Some(Copy::new(dir)?);
        }
        if let Some(copy) = &self.copy {
            copy.write(score, opened)?;
            self.revision = revision;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_copy_is_offered_only_once_no_window_holds_it() {
        let dir = std::env::temp_dir().join(format!("partitura-recovery-{}", std::process::id()));
        let mut keeper = Keeper::default();
        keeper
            .keep(&dir, b"score", Some(Path::new("/music/song.musicxml")), 1, Instant::now())
            .unwrap();
        assert!(left_behind(&dir).is_empty());
        // The window goes without saying anything, as in a crash.
        drop(keeper);
        let found = left_behind(&dir);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].score().unwrap(), b"score");
        assert_eq!(found[0].opened().as_deref(), Some(Path::new("/music/song.musicxml")));
        found.into_iter().for_each(Copy::remove);
        assert!(left_behind(&dir).is_empty());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
