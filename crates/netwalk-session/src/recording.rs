//! Recording a game as it is played, one file for each.
//!
//! A recording is a replay. Its start and earlier actions are written at once,
//! and every later action is appended as one line before the session handles
//! anything else, so a crash loses at most the action in progress.

use crate::session::Current;
use crate::storage::{check_size, create_dated};
use netwalk_core::{InvalidLevel, Logged, Replay};
use std::fs::File;
use std::io::{self, Write};
use std::path::Path;
use std::time::SystemTime;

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
        check_size(text.len() as u64)?;
        let (file, _) = create_dated(directory, "replay", now, text.as_bytes())?;
        Ok(Recording {
            file,
            written: current.game.log().len(),
        })
    }

    /// Writes the actions that are not in the file yet, each as a whole line
    /// with no buffer to outlive the call.
    pub(crate) fn append(&mut self, log: &[Logged]) -> io::Result<()> {
        for logged in log.iter().skip(self.written) {
            let line = format!("{logged}\n");
            check_size(self.file.metadata()?.len() + line.len() as u64)?;
            self.file.write_all(line.as_bytes())?;
            self.written += 1;
        }
        Ok(())
    }
}
