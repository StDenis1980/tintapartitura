//! The folders `tintapartitura-cli mcp` may read and write (`--automation-read-root`,
//! `--automation-write-root`), with the rules of the other Tinta apps, so one host passes the same
//! flags to all of them:
//!
//! - Each flag may be given more than once, as `--flag DIR` or `--flag=DIR`; every folder must exist
//!   when the server starts and is compared with its links followed.
//! - A file is read, or written, only when it (its folder, for a new file) lies inside a root of its
//!   kind, compared by whole components. `..` and links that lead out are refused.
//! - A file that is there already (or a link, even a broken one) is never replaced by a new file.
//!   The one exception is the score the assistant opened, which `save_score` may save over when
//!   told to; the program keeps a `.bak` copy of it first.
//!
//! A path is checked and then used; a program that swaps a folder for a link in between can still
//! win that race. The roots keep an assistant to the folders it was given; they do not guard against
//! other programs on the computer.

use std::io::Write;
use std::path::{Component, Path, PathBuf};

/// Which flag a folder came from.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Read,
    Write,
}

/// Reads `--automation-read-root` / `--automation-write-root` in either spelling. `Ok(None)` when
/// `arg` is neither.
pub fn consume(arg: &str, rest: &mut dyn Iterator<Item = String>) -> Result<Option<(Kind, PathBuf)>, String> {
    let (flag, inline) = arg.split_once('=').map_or((arg, None), |(f, v)| (f, Some(v.to_owned())));
    let kind = match flag {
        "--automation-write-root" => Kind::Write,
        "--automation-read-root" => Kind::Read,
        _ => return Ok(None),
    };
    let value = match inline {
        Some(v) => v,
        None => {
            let v = rest.next().ok_or_else(|| format!("{flag} needs a folder"))?;
            if v.starts_with('-') {
                return Err(format!("{flag} needs a folder; use {flag}=<dir> for one starting with '-'"));
            }
            v
        }
    };
    if value.is_empty() {
        return Err(format!("{flag} needs a non-empty folder"));
    }
    Ok(Some((kind, PathBuf::from(value))))
}

#[derive(Debug, Clone)]
pub struct Roots {
    read: Vec<PathBuf>,
    write: Vec<PathBuf>,
}

impl Roots {
    /// Both kinds are required: a server without them would not be confined.
    pub fn new(read: &[PathBuf], write: &[PathBuf]) -> Result<Self, String> {
        if read.is_empty() || write.is_empty() {
            return Err(
                "mcp needs --automation-read-root FOLDER and --automation-write-root FOLDER (the same folder may be both): \
the assistant reads and writes files only there"
                    .into(),
            );
        }
        let open = |paths: &[PathBuf], flag: &str| -> Result<Vec<PathBuf>, String> {
            paths
                .iter()
                .map(|p| {
                    std::fs::canonicalize(p)
                        .and_then(|c| {
                            if c.is_dir() {
                                Ok(c)
                            } else {
                                Err(std::io::ErrorKind::NotADirectory.into())
                            }
                        })
                        .map_err(|e| format!("{flag} `{}`: {e}", p.display()))
                })
                .collect()
        };
        Ok(Self {
            read: open(read, "--automation-read-root")?,
            write: open(write, "--automation-write-root")?,
        })
    }

    pub fn read_roots(&self) -> Vec<String> {
        self.read.iter().map(|p| shown(p)).collect()
    }

    pub fn write_roots(&self) -> Vec<String> {
        self.write.iter().map(|p| shown(p)).collect()
    }

    /// The existing file `path` (absolute, or relative to the first read root), links followed.
    pub fn source(&self, path: &str) -> Result<PathBuf, String> {
        if path.is_empty() {
            return Err("`path` is empty".into());
        }
        let resolved = std::fs::canonicalize(self.read[0].join(path)).map_err(|e| format!("{path}: {e}"))?;
        if !self.read.iter().any(|r| inside(&resolved, r)) {
            return Err(format!("{path}: outside the read folders {}", self.read_roots().join(", ")));
        }
        if !resolved.is_file() {
            return Err(format!("{path}: not a file"));
        }
        Ok(resolved)
    }

    /// Where `path` (absolute, or relative to the first write root) may be written: inside a write
    /// root, in a folder that exists. The file itself may or may not be there.
    pub fn target(&self, path: &str) -> Result<PathBuf, String> {
        if path.is_empty() {
            return Err("`path` is empty".into());
        }
        let given = self.write[0].join(path);
        let (Some(folder), Some(leaf)) = (given.parent(), given.file_name()) else {
            return Err(format!("{path}: not a file name"));
        };
        let folder =
            std::fs::canonicalize(folder).map_err(|e| format!("{path}: the folder it goes in cannot be used ({e}); it must exist"))?;
        let entry = folder.join(leaf);
        if !self.write.iter().any(|r| inside(&entry, r)) {
            return Err(format!("{path}: outside the write folders {}", self.write_roots().join(", ")));
        }
        Ok(entry)
    }

    /// Like [`Roots::target`], but the file must not be there.
    pub fn new_target(&self, path: &str) -> Result<PathBuf, String> {
        let entry = self.target(path)?;
        if std::fs::symlink_metadata(&entry).is_ok() {
            return Err(format!(
                "{}: a file of that name is there already, and it is not replaced: give another `path`",
                shown(&entry)
            ));
        }
        Ok(entry)
    }
}

fn inside(path: &Path, root: &Path) -> bool {
    let mut path = path.components();
    root.components().all(|r| path.next().is_some_and(|p| same(p, r)))
}

fn same(a: Component, b: Component) -> bool {
    a == b
        || (cfg!(windows)
            && matches!((a.as_os_str().to_str(), b.as_os_str().to_str()), (Some(a), Some(b)) if a.to_lowercase() == b.to_lowercase()))
}

/// `path` as people read it, without Windows' `\\?\` prefix.
pub fn shown(path: &Path) -> String {
    let text = path.display().to_string();
    text.strip_prefix(r"\\?\UNC\")
        .map(|rest| format!(r"\\{rest}"))
        .or_else(|| text.strip_prefix(r"\\?\").map(str::to_owned))
        .unwrap_or(text)
}

/// Writes `bytes` to `to`, which must not exist: through a temporary file beside it, linked into
/// place in one step that fails if the name was taken meanwhile.
pub fn write_new(to: &Path, bytes: &[u8]) -> Result<(), String> {
    let fail = |e: std::io::Error| format!("{}: {e}", shown(to));
    let folder = to.parent().ok_or_else(|| format!("{}: not a file name", shown(to)))?;
    let tmp = folder.join(format!(".tinta-partitura-{}.tmp", std::process::id()));
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .open(&tmp)
        .map_err(fail)?;
    let written = file.write_all(bytes).and_then(|()| file.sync_all());
    drop(file);
    let linked = written.and_then(|()| std::fs::hard_link(&tmp, to));
    let _ = std::fs::remove_file(&tmp);
    match linked {
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Err(format!(
            "{}: a file of that name appeared meanwhile, and it is not replaced",
            shown(to)
        )),
        // No links on this file system: write in place, still never replacing.
        Err(_) => {
            let mut file = std::fs::OpenOptions::new().write(true).create_new(true).open(to).map_err(fail)?;
            if let Err(e) = file.write_all(bytes).and_then(|()| file.sync_all()) {
                drop(file);
                let _ = std::fs::remove_file(to);
                return Err(fail(e));
            }
            Ok(())
        }
        Ok(()) => Ok(()),
    }
}
