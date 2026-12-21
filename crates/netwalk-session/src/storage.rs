//! Where files live, and how they are read, replaced, and locked.
//!
//! Settings, scores, and suspended games share these rules.

use etcetera::HomeDirError;
use etcetera::base_strategy::{BaseStrategy, Xdg};
use std::ffi::OsString;
use std::fs::{self, File, TryLockError};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use tempfile::NamedTempFile;

/// The name of the program's directory inside each base directory.
const APP: &str = "netwalk";

/// The directories the program keeps its files in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Locations {
    config: PathBuf,
    data: PathBuf,
    state: PathBuf,
}

impl Locations {
    /// Follows the XDG conventions, on macOS as well as Linux.
    ///
    /// # Errors
    ///
    /// Fails when the home directory cannot be found.
    pub fn find() -> Result<Locations, HomeDirError> {
        let xdg = Xdg::new()?;
        // The XDG strategy always has a state directory.
        let state = xdg
            .state_dir()
            .unwrap_or_else(|| xdg.home_dir().join(".local/state"));
        Ok(Locations::under(&xdg.config_dir(), &xdg.data_dir(), &state))
    }

    /// Uses these base directories, for tests and for hosts that choose their
    /// own.
    #[must_use]
    pub fn under(config: &Path, data: &Path, state: &Path) -> Locations {
        Locations {
            config: config.join(APP),
            data: data.join(APP),
            state: state.join(APP),
        }
    }

    /// The settings file.
    #[must_use]
    pub fn settings_file(&self) -> PathBuf {
        self.config.join("config.toml")
    }

    /// The custom levels file.
    #[must_use]
    pub fn levels_file(&self) -> PathBuf {
        self.config.join("levels.toml")
    }

    /// The high scores.
    #[must_use]
    pub fn scores_file(&self) -> PathBuf {
        self.data.join("scores.json")
    }

    /// Where saved snapshots go.
    #[must_use]
    pub fn snapshots_dir(&self) -> PathBuf {
        self.data.join("snapshots")
    }

    /// The suspended game.
    #[must_use]
    pub fn suspended_file(&self) -> PathBuf {
        self.state.join("suspended.replay")
    }

    /// Where recordings go.
    #[must_use]
    pub fn recordings_dir(&self) -> PathBuf {
        self.state.join("recordings")
    }

    /// Where logs go.
    #[must_use]
    pub fn log_dir(&self) -> PathBuf {
        self.state.clone()
    }
}

/// Why a file's text could not be had.
#[derive(Debug)]
pub(crate) enum ReadError {
    Io(io::Error),
    TooLarge,
}

/// Reads a whole file, refusing one larger than `limit` bytes without reading
/// it all.
pub(crate) fn read_limited(path: &Path, limit: u64) -> Result<String, ReadError> {
    let mut text = String::new();
    // One byte past the limit shows that the file is too big.
    File::open(path)
        .and_then(|file| file.take(limit + 1).read_to_string(&mut text))
        .map_err(ReadError::Io)?;
    if text.len() as u64 > limit {
        return Err(ReadError::TooLarge);
    }
    Ok(text)
}

/// Replaces a file's contents atomically, so a reader sees the old text or the
/// new, and a crash leaves one of the two. Missing directories are created.
/// The file is readable by its owner only.
///
/// # Errors
///
/// Fails when any step does. The old file is then untouched.
pub fn replace_file(path: &Path, contents: &[u8]) -> io::Result<()> {
    let directory = parent(path)?;
    fs::create_dir_all(directory)?;
    // In the same directory, because a rename cannot cross filesystems.
    let mut temporary = NamedTempFile::new_in(directory)?;
    temporary.write_all(contents)?;
    temporary.as_file().sync_all()?;
    temporary.persist(path).map_err(|error| error.error)?;
    Ok(())
}

fn parent(path: &Path) -> io::Result<&Path> {
    path.parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "the path has no directory"))
}

/// An exclusive hold on a data file, released when dropped.
///
/// The lock is on a separate file that is never renamed or deleted. Locking
/// the data file itself would fail, because replacing it leaves other programs
/// waiting on the old copy.
#[derive(Debug)]
pub struct FileLock {
    _file: File,
}

impl FileLock {
    /// Waits for the lock.
    ///
    /// # Errors
    ///
    /// Fails when the lock file cannot be opened or locked.
    pub fn acquire(path: &Path) -> io::Result<FileLock> {
        let file = lock_file(path)?;
        file.lock()?;
        Ok(FileLock { _file: file })
    }

    /// Takes the lock if nothing holds it, and returns `None` otherwise.
    ///
    /// # Errors
    ///
    /// Fails when the lock file cannot be opened or locked.
    pub fn try_acquire(path: &Path) -> io::Result<Option<FileLock>> {
        let file = lock_file(path)?;
        match file.try_lock() {
            Ok(()) => Ok(Some(FileLock { _file: file })),
            Err(TryLockError::WouldBlock) => Ok(None),
            Err(TryLockError::Error(error)) => Err(error),
        }
    }
}

fn lock_file(path: &Path) -> io::Result<File> {
    fs::create_dir_all(parent(path)?)?;
    let mut name = OsString::from(path);
    name.push(".lock");
    File::options()
        .create(true)
        .append(true)
        .open(PathBuf::from(name))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::env;

    #[test]
    fn locations_follow_xdg_on_this_system() {
        let home = PathBuf::from(env::var_os("HOME").unwrap());
        let base = |variable: &str, default: &str| {
            env::var_os(variable)
                .map(PathBuf::from)
                .filter(|path| path.is_absolute())
                .unwrap_or_else(|| home.join(default))
                .join("netwalk")
        };
        let config = base("XDG_CONFIG_HOME", ".config");
        let data = base("XDG_DATA_HOME", ".local/share");
        let state = base("XDG_STATE_HOME", ".local/state");

        let found = Locations::find().unwrap();

        assert_eq!(found.settings_file(), config.join("config.toml"));
        assert_eq!(found.levels_file(), config.join("levels.toml"));
        assert_eq!(found.scores_file(), data.join("scores.json"));
        assert_eq!(found.snapshots_dir(), data.join("snapshots"));
        assert_eq!(found.suspended_file(), state.join("suspended.replay"));
        assert_eq!(found.recordings_dir(), state.join("recordings"));
        assert_eq!(found.log_dir(), state);
    }

    #[test]
    fn replacing_creates_directories_and_leaves_no_temporary_file() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("a/b/file");

        replace_file(&path, b"first").unwrap();
        // A reader that opened the old file keeps seeing all of it.
        let mut reader = File::open(&path).unwrap();
        replace_file(&path, b"second").unwrap();

        let mut old = String::new();
        reader.read_to_string(&mut old).unwrap();
        assert_eq!(old, "first");
        assert_eq!(fs::read_to_string(&path).unwrap(), "second");
        let mode = std::os::unix::fs::PermissionsExt::mode(&path.metadata().unwrap().permissions());
        assert_eq!(mode & 0o777, 0o600, "readable by its owner only");
        assert_eq!(fs::read_dir(path.parent().unwrap()).unwrap().count(), 1);
    }

    #[test]
    fn a_failed_replacement_leaves_the_old_file() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("file");
        fs::create_dir(&path).unwrap();
        fs::write(path.join("kept"), "old").unwrap();

        assert!(replace_file(&path, b"new").is_err());

        assert_eq!(fs::read_to_string(path.join("kept")).unwrap(), "old");
        assert_eq!(fs::read_dir(root.path()).unwrap().count(), 1);
    }

    #[test]
    fn a_lock_is_held_on_its_own_file_until_dropped() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("data.json");

        let held = FileLock::acquire(&path).unwrap();
        assert!(FileLock::try_acquire(&path).unwrap().is_none());
        // Replacing the data does not disturb the lock.
        replace_file(&path, b"{}").unwrap();
        assert!(FileLock::try_acquire(&path).unwrap().is_none());
        drop(held);

        assert!(FileLock::try_acquire(&path).unwrap().is_some());
        assert!(root.path().join("data.json.lock").exists());
        assert_eq!(fs::read_to_string(&path).unwrap(), "{}");
    }
}
