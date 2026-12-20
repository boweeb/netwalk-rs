//! Reading a script and the snapshot it starts from.
//!
//! The core only reads and writes text. Finding the files is done here.

use netwalk_core::{ParseError, Replay, ReplayError, Snapshot, Start};
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// A script ready to play: the replay and its starting position.
#[derive(Clone, Debug)]
pub struct Script {
    /// The steps to play.
    pub replay: Replay,
    /// The position the game starts from.
    pub start: Snapshot,
}

/// Why a script could not be loaded. All of these are bad input, not a failed script.
#[derive(Debug)]
pub enum LoadError {
    /// A file could not be read.
    Read {
        /// The file.
        path: PathBuf,
        /// What the system said.
        source: io::Error,
    },
    /// The script is not a valid replay.
    Replay {
        /// The script file.
        path: PathBuf,
        /// The first problem, with its line.
        source: ReplayError,
    },
    /// The snapshot file the script names is not a valid snapshot.
    Snapshot {
        /// The snapshot file.
        path: PathBuf,
        /// The first problem, with its line.
        source: ParseError,
    },
}

impl fmt::Display for LoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LoadError::Read { path, source } => {
                write!(f, "cannot read {}: {source}", path.display())
            }
            LoadError::Replay { path, source } => write!(f, "{}: {source}", path.display()),
            LoadError::Snapshot { path, source } => write!(f, "{}: {source}", path.display()),
        }
    }
}

impl std::error::Error for LoadError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            LoadError::Read { source, .. } => Some(source),
            LoadError::Replay { source, .. } => Some(source),
            LoadError::Snapshot { source, .. } => Some(source),
        }
    }
}

fn read(path: &Path) -> Result<String, LoadError> {
    fs::read_to_string(path).map_err(|source| LoadError::Read {
        path: path.to_path_buf(),
        source,
    })
}

/// Reads a script. A snapshot file it names is found relative to the script,
/// so a script works from any directory.
///
/// # Errors
///
/// Fails when a file cannot be read or is not valid. Nothing has been played.
pub fn load_script(path: &Path) -> Result<Script, LoadError> {
    let replay = Replay::parse(&read(path)?).map_err(|source| LoadError::Replay {
        path: path.to_path_buf(),
        source,
    })?;
    let start = match replay.start() {
        Start::Embedded(snapshot) => snapshot.clone(),
        Start::File(name) => {
            let snapshot_path = path.parent().unwrap_or_else(|| Path::new("")).join(name);
            Snapshot::parse(&read(&snapshot_path)?).map_err(|source| LoadError::Snapshot {
                path: snapshot_path,
                source,
            })?
        }
    };
    Ok(Script { replay, start })
}
