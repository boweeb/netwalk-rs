//! Reading a script and the snapshot it starts from.
//!
//! The core only reads and writes text. Finding the files is done here.

use netwalk_core::{CodeGenerateError, Limits, ParseError, Replay, ReplayError, Snapshot, Start};
use std::fmt;
use std::fs;
use std::io::{self, Read};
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
    /// A file is larger than the limit, so it was not read.
    TooLarge {
        /// The file.
        path: PathBuf,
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
    /// The puzzle code the script starts from cannot be made into a puzzle.
    Puzzle {
        /// The script file.
        path: PathBuf,
        /// Why not.
        source: CodeGenerateError,
    },
}

impl fmt::Display for LoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LoadError::Read { path, source } => {
                write!(f, "cannot read {}: {source}", display_path(path))
            }
            LoadError::TooLarge { path } => write!(
                f,
                "{} is larger than {MAX_FILE_BYTES} bytes",
                display_path(path)
            ),
            LoadError::Replay { path, source } => write!(f, "{}: {source}", display_path(path)),
            LoadError::Snapshot { path, source } => {
                write!(f, "{}: {source}", display_path(path))
            }
            LoadError::Puzzle { path, source } => write!(f, "{}: {source}", display_path(path)),
        }
    }
}

impl std::error::Error for LoadError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            LoadError::Read { source, .. } => Some(source),
            LoadError::TooLarge { .. } => None,
            LoadError::Replay { source, .. } => Some(source),
            LoadError::Snapshot { source, .. } => Some(source),
            LoadError::Puzzle { source, .. } => Some(source),
        }
    }
}

/// The most a script or snapshot file may hold. Real ones are far smaller,
/// and reading is bounded so that a huge file cannot exhaust memory.
pub const MAX_FILE_BYTES: u64 = 64 * 1024 * 1024;

/// A path as printable text, with control characters escaped, so that a
/// strange file name cannot rewrite what a terminal shows.
#[must_use]
pub fn display_path(path: &Path) -> String {
    path.to_string_lossy().escape_debug().to_string()
}

fn read(path: &Path) -> Result<String, LoadError> {
    read_limited(path, MAX_FILE_BYTES)
}

fn read_limited(path: &Path, limit: u64) -> Result<String, LoadError> {
    let failed = |source| LoadError::Read {
        path: path.to_path_buf(),
        source,
    };
    let mut text = String::new();
    // One byte past the limit shows that the file is too big.
    fs::File::open(path)
        .and_then(|file| file.take(limit + 1).read_to_string(&mut text))
        .map_err(failed)?;
    if text.len() as u64 > limit {
        return Err(LoadError::TooLarge {
            path: path.to_path_buf(),
        });
    }
    Ok(text)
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
        Start::Puzzle(code) => code
            .generate(&Limits::CURRENT)
            .map_err(|source| LoadError::Puzzle {
                path: path.to_path_buf(),
                source,
            })?
            .snapshot(),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_over_the_limit_is_refused_and_one_at_it_is_read() {
        let path = std::env::temp_dir().join(format!("netwalk-limit-{}.txt", std::process::id()));
        std::fs::write(&path, "12345").unwrap();
        assert_eq!(read_limited(&path, 5).unwrap(), "12345");
        assert!(matches!(
            read_limited(&path, 4),
            Err(LoadError::TooLarge { .. })
        ));
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn control_characters_in_paths_are_escaped() {
        let shown = display_path(Path::new("a\nb\u{1b}[2Jc"));
        assert!(
            !shown.contains('\n') && !shown.contains('\u{1b}'),
            "{shown}"
        );
    }
}

#[cfg(test)]
mod puzzle_tests {
    use super::*;
    use netwalk_core::{GENERATOR_VERSION, LevelRules, PuzzleCode};

    fn script_in(name: &str, text: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("netwalk-script-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("s.replay");
        std::fs::write(&path, text).unwrap();
        path
    }

    #[test]
    fn a_script_can_start_from_a_puzzle_code() {
        let code = PuzzleCode::new(LevelRules::new(5, 5).unwrap(), 4);
        let path = script_in(
            "code",
            &format!("replay 1\nstart puzzle {code}\nexpect not won\n"),
        );

        let script = load_script(&path).unwrap();

        assert_eq!(script.start.puzzle(), Some(code.to_string().as_str()));
        assert!(script.start.par().is_some_and(|par| par >= 1));
        assert!(
            netwalk_core::generate(code.rules(), 4, &Limits::CURRENT)
                .is_ok_and(|puzzle| puzzle.board() == script.start.board())
        );
    }

    #[test]
    fn a_code_from_another_generator_is_refused_with_the_reason() {
        let code = PuzzleCode::new(LevelRules::new(5, 5).unwrap(), 4)
            .with_generator(GENERATOR_VERSION + 1);
        let path = script_in("old", &format!("replay 1\nstart puzzle {code}\n"));

        let error = load_script(&path).unwrap_err();

        assert!(matches!(error, LoadError::Puzzle { .. }));
        assert!(error.to_string().contains("generator version"), "{error}");
    }
}
