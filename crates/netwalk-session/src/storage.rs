//! Where files live, and how they are read, replaced, and locked.
//!
//! Settings, scores, and suspended games share these rules.

use crate::script::MAX_FILE_BYTES;
use etcetera::HomeDirError;
use etcetera::base_strategy::{BaseStrategy, Xdg};
use std::ffi::OsString;
use std::fs::{self, File, TryLockError};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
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
/// Fails when any step does. The old file is then untouched, unless only the
/// last step failed, which is making the replacement survive a power loss.
pub fn replace_file(path: &Path, contents: &[u8]) -> io::Result<()> {
    let directory = parent(path)?;
    fs::create_dir_all(directory)?;
    // In the same directory, because a rename cannot cross filesystems.
    let mut temporary = NamedTempFile::new_in(directory)?;
    temporary.write_all(contents)?;
    temporary.as_file().sync_all()?;
    temporary.persist(path).map_err(|error| error.error)?;
    sync_directory(directory)
}

/// Flushes a directory, because a rename is not durable until it is.
fn sync_directory(directory: &Path) -> io::Result<()> {
    match File::open(directory)?.sync_all() {
        // Some network filesystems cannot, and the file is already in place.
        Err(error)
            if matches!(
                error.kind(),
                io::ErrorKind::InvalidInput | io::ErrorKind::Unsupported
            ) =>
        {
            Ok(())
        }
        result => result,
    }
}

fn parent(path: &Path) -> io::Result<&Path> {
    path.parent()
        // A bare file name is in the current directory.
        .map(|parent| {
            if parent.as_os_str().is_empty() {
                Path::new(".")
            } else {
                parent
            }
        })
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "the path has no directory"))
}

/// Refuses to write what [`read_limited`] would later refuse to read.
pub(crate) fn check_size(bytes: u64) -> io::Result<()> {
    if bytes > MAX_FILE_BYTES {
        return Err(io::Error::other(format!(
            "it would be larger than {MAX_FILE_BYTES} bytes"
        )));
    }
    Ok(())
}

/// Writes a new file in this directory, named by the UTC date and time and
/// this extension. It appears whole or not at all, and replaces nothing.
pub(crate) fn create_dated(
    directory: &Path,
    extension: &str,
    now: SystemTime,
    contents: &[u8],
) -> io::Result<(File, PathBuf)> {
    fs::create_dir_all(directory)?;
    let mut temporary = NamedTempFile::new_in(directory)?;
    temporary.write_all(contents)?;
    temporary.as_file().sync_all()?;
    let stamp = format!("{}-{}", utc_date(now), utc_time_of_day(now));
    let mut path = directory.join(format!("{stamp}.{extension}"));
    let mut number = 1u32;
    loop {
        match temporary.persist_noclobber(&path) {
            Ok(file) => {
                sync_directory(directory)?;
                return Ok((file, path));
            }
            // Another was made within the same second.
            Err(error) if error.error.kind() == io::ErrorKind::AlreadyExists => {
                temporary = error.file;
                number += 1;
                path = directory.join(format!("{stamp}-{number}.{extension}"));
            }
            Err(error) => return Err(error.error),
        }
    }
}

/// Saves snapshot text the player asked to keep, and says where.
///
/// # Errors
///
/// Fails when the file cannot be written.
pub fn save_snapshot(locations: &Locations, text: &str) -> io::Result<PathBuf> {
    let directory = locations.snapshots_dir();
    create_dated(&directory, "snapshot", SystemTime::now(), text.as_bytes()).map(|(_, path)| path)
}

/// Reads snapshot text from a file the player named.
///
/// # Errors
///
/// Fails when the file cannot be read, is not text, or is too large to be a
/// snapshot.
pub fn load_snapshot(path: &Path) -> io::Result<String> {
    // Opening a pipe or a device could wait for ever.
    if !fs::metadata(path)?.is_file() {
        return Err(io::Error::other("it is not a file"));
    }
    read_limited(path, MAX_FILE_BYTES).map_err(|error| match error {
        ReadError::Io(error) => error,
        ReadError::TooLarge => {
            io::Error::other(format!("it is larger than {MAX_FILE_BYTES} bytes"))
        }
    })
}

const SECONDS_PER_DAY: u64 = 24 * 60 * 60;

/// The day in UTC, as `YYYY-MM-DD`. The standard library knows no time zones
/// and no calendar, and this is all of one that is needed.
pub(crate) fn utc_date(time: SystemTime) -> String {
    let since = time.duration_since(UNIX_EPOCH).unwrap_or_default();
    let days = since.as_secs() / SECONDS_PER_DAY;
    // Howard Hinnant's algorithm. It counts in 400-year eras from March 1 of
    // year zero, so that the leap day ends each year.
    let from_march = days + 719_468;
    let era = from_march / 146_097;
    let day_of_era = from_march % 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_from_march = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_from_march + 2) / 5 + 1;
    let month = if month_from_march < 10 {
        month_from_march + 3
    } else {
        month_from_march - 9
    };
    let year = era * 400 + year_of_era + u64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}

/// The time of day in UTC, as `HHMMSS`, for naming files.
pub(crate) fn utc_time_of_day(time: SystemTime) -> String {
    let since = time.duration_since(UNIX_EPOCH).unwrap_or_default();
    let seconds = since.as_secs() % SECONDS_PER_DAY;
    let (hours, minutes) = (seconds / 3600, seconds / 60 % 60);
    format!("{hours:02}{minutes:02}{:02}", seconds % 60)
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
    fn a_bare_file_name_is_in_the_current_directory() {
        assert_eq!(parent(Path::new("file")).unwrap(), Path::new("."));
        assert_eq!(parent(Path::new("a/file")).unwrap(), Path::new("a"));
        assert!(parent(Path::new("/")).is_err());
    }

    #[test]
    fn nothing_too_large_to_read_is_written() {
        assert!(check_size(MAX_FILE_BYTES).is_ok());
        assert!(check_size(MAX_FILE_BYTES + 1).is_err());
    }

    #[test]
    fn dates_follow_the_calendar() {
        for (seconds, date) in [
            (0, "1970-01-01"),
            (951_782_400, "2000-02-29"),
            (951_868_799, "2000-02-29"),
            (951_868_800, "2000-03-01"),
            (1_798_761_599, "2026-12-31"),
            (4_107_542_400, "2100-03-01"),
        ] {
            let time = UNIX_EPOCH + std::time::Duration::from_secs(seconds);
            assert_eq!(utc_date(time), date);
        }
        let time = UNIX_EPOCH + std::time::Duration::from_secs(951_868_799);
        assert_eq!(utc_time_of_day(time), "235959");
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
    fn saved_snapshots_never_replace_each_other() {
        let root = tempfile::tempdir().unwrap();
        let locations = Locations::under(root.path(), root.path(), root.path());

        let first = save_snapshot(&locations, "first").unwrap();
        let second = save_snapshot(&locations, "second").unwrap();

        assert_ne!(first, second);
        assert!(first.starts_with(locations.snapshots_dir()));
        assert_eq!(fs::read_to_string(first).unwrap(), "first");
        assert_eq!(fs::read_to_string(second).unwrap(), "second");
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
