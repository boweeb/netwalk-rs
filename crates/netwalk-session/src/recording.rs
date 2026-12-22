//! Recording a game as it is played, one file for each.
//!
//! A recording is a replay. Its start and earlier actions are written at once,
//! and every later action is appended as one line before the session handles
//! anything else, so a crash loses at most the action in progress.

use crate::session::Current;
use crate::storage::{utc_date, utc_time_of_day};
use netwalk_core::{InvalidLevel, Logged, Replay};
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::Path;
use std::time::SystemTime;
use tempfile::NamedTempFile;

/// The game so far as a replay: its starting position and every action.
pub(crate) fn replay(current: &Current) -> Result<Replay, InvalidLevel> {
    let replay =
        Replay::recording(current.start.clone(), current.game.log()).with_origin(current.origin);
    match &current.level {
        Some(level) => replay.with_level(&level.id),
        None => Ok(replay),
    }
}

/// A recording being written.
#[derive(Debug)]
pub(crate) struct Recording {
    pub(crate) file: File,
    /// How many of the game's actions are in the file.
    written: usize,
}

impl Recording {
    /// Creates a new file in this directory, named by date and time, holding
    /// the game so far. It appears whole or not at all, and replaces nothing.
    pub(crate) fn begin(
        directory: &Path,
        current: &Current,
        now: SystemTime,
    ) -> io::Result<Recording> {
        let text = replay(current).map_err(io::Error::other)?.to_string();
        fs::create_dir_all(directory)?;
        let mut temporary = NamedTempFile::new_in(directory)?;
        temporary.write_all(text.as_bytes())?;
        temporary.as_file().sync_all()?;
        let stamp = format!("{}-{}", utc_date(now), utc_time_of_day(now));
        let mut name = format!("{stamp}.replay");
        let mut number = 1u32;
        loop {
            match temporary.persist_noclobber(directory.join(&name)) {
                Ok(file) => {
                    return Ok(Recording {
                        file,
                        written: current.game.log().len(),
                    });
                }
                // Another game started within the same second.
                Err(error) if error.error.kind() == io::ErrorKind::AlreadyExists => {
                    temporary = error.file;
                    number += 1;
                    name = format!("{stamp}-{number}.replay");
                }
                Err(error) => return Err(error.error),
            }
        }
    }

    /// Writes the actions that are not in the file yet, each as a whole line
    /// with no buffer to outlive the call.
    pub(crate) fn append(&mut self, log: &[Logged]) -> io::Result<()> {
        for logged in log.iter().skip(self.written) {
            self.file.write_all(format!("{logged}\n").as_bytes())?;
            self.written += 1;
        }
        Ok(())
    }
}
