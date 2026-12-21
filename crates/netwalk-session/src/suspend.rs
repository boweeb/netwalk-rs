//! The suspended game: one slot, held by one session, stored as a replay.
//!
//! A replay holds the starting position and every action, so restoring plays
//! the log through the core and rebuilds the undo history. There is no second
//! save format.

use crate::script::{MAX_FILE_BYTES, display_path};
use crate::session::Current;
use crate::storage::{FileLock, ReadError, read_limited, replace_file};
use netwalk_core::{Action, Level, Origin, PlayTime, Replay, Start, StepKind, TimedAction};
use netwalk_protocol::LevelRef;
use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// A session's hold on the suspended game.
#[derive(Debug)]
pub(crate) enum Slot {
    /// Playback and test sessions have none, and never touch the file.
    Absent,
    /// This session may restore, replace, and delete the file.
    Held { path: PathBuf, _lock: FileLock },
    /// This session cannot use the file, and why.
    Unavailable(String),
}

/// What opening the slot found.
#[derive(Debug)]
pub(crate) struct Opened {
    pub(crate) slot: Slot,
    /// The suspended game, paused.
    pub(crate) game: Option<Current>,
    /// What the player should know about the slot.
    pub(crate) warning: Option<String>,
}

impl Opened {
    fn unavailable(why: String) -> Opened {
        Opened {
            warning: Some(why.clone()),
            slot: Slot::Unavailable(why),
            game: None,
        }
    }
}

impl Slot {
    /// Takes the slot if no other session holds it, and restores its game. A
    /// file that cannot be restored is set aside and reported.
    pub(crate) fn open(path: PathBuf, levels: &[Level]) -> Opened {
        let lock = match FileLock::try_acquire(&path) {
            Ok(Some(lock)) => lock,
            Ok(None) => {
                return Opened::unavailable(
                    "another session holds the suspended game, \
                     so this one cannot restore or suspend a game"
                        .to_string(),
                );
            }
            Err(error) => {
                return Opened::unavailable(format!("cannot lock the suspended game: {error}"));
            }
        };
        let (game, warning) = match read(&path, levels) {
            Ok(game) => (game, None),
            Err(why) => match set_aside(&path) {
                Ok(aside) => {
                    let aside = display_path(&aside);
                    let warning = format!(
                        "the suspended game could not be restored ({why}). \
                         It was set aside as {aside}"
                    );
                    (None, Some(warning))
                }
                // Overwriting it would destroy what the player may yet recover.
                Err(error) => {
                    return Opened::unavailable(format!(
                        "the suspended game could not be restored ({why}), \
                         or set aside ({error})"
                    ));
                }
            },
        };
        Opened {
            slot: Slot::Held { path, _lock: lock },
            game,
            warning,
        }
    }

    /// Writes the game to the slot. A session without a slot has nothing to do.
    pub(crate) fn save(&self, game: &Current, elapsed: PlayTime) -> Result<(), String> {
        match self {
            Slot::Absent => Ok(()),
            Slot::Unavailable(why) => Err(why.clone()),
            Slot::Held { path, .. } => {
                replace_file(path, replay(game, elapsed)?.to_string().as_bytes())
                    .map_err(|error| format!("cannot save the game: {error}"))
            }
        }
    }

    /// Deletes the saved game, once its game is won or replaced.
    pub(crate) fn clear(&self) -> Result<(), String> {
        let Slot::Held { path, .. } = self else {
            return Ok(());
        };
        match fs::remove_file(path) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => {
                Err(format!("cannot delete the old suspended game: {error}"))
            }
            _ => Ok(()),
        }
    }
}

fn replay(current: &Current, elapsed: PlayTime) -> Result<Replay, String> {
    let replay = Replay::recording(current.start.clone(), current.game.log())
        .with_origin(current.origin)
        .with_elapsed(elapsed);
    match &current.level {
        Some(level) => replay
            .with_level(&level.id)
            .map_err(|error| format!("cannot save the game: {error}")),
        None => Ok(replay),
    }
}

/// Reads the saved game. A missing file holds none, and neither does one whose
/// game is already won.
fn read(path: &Path, levels: &[Level]) -> Result<Option<Current>, String> {
    let text = match read_limited(path, MAX_FILE_BYTES) {
        Ok(text) => text,
        Err(ReadError::Io(error)) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(ReadError::Io(error)) => return Err(error.to_string()),
        Err(ReadError::TooLarge) => {
            return Err(format!("it is larger than {MAX_FILE_BYTES} bytes"));
        }
    };
    restore(&text, levels)
}

fn restore(text: &str, levels: &[Level]) -> Result<Option<Current>, String> {
    let replay = Replay::parse(text).map_err(|error| error.to_string())?;
    let Start::Embedded(start) = replay.start() else {
        return Err("it does not hold its starting position".to_string());
    };
    let mut game = start.into_game().map_err(|error| error.to_string())?;
    for step in replay.steps() {
        let StepKind::Action(TimedAction {
            action,
            at: Some(at),
            expect_refused: false,
        }) = step.kind
        else {
            return Err(format!("line {}: not a saved action", step.line));
        };
        game.apply(action, at)
            .map_err(|refusal| format!("line {}: {refusal}", step.line))?;
    }
    let closing = replay.elapsed().unwrap_or_default().max(game.elapsed());
    // A restored game is paused. Only a won game refuses, and it is finished.
    if game.apply(Action::Pause, closing).is_err() {
        return Ok(None);
    }
    let level = replay.level().map(|id| {
        let known = levels.iter().find(|level| level.id() == id);
        LevelRef {
            id: id.to_string(),
            // A custom level may have been removed since.
            name: known.map_or(id, Level::name).to_string(),
        }
    });
    let mut current = Current::from_snapshot(game, start);
    current.level = level;
    // Only a file that says it began as a puzzle may be ranked.
    current.origin = replay.origin().unwrap_or(Origin::Snapshot);
    Ok(Some(current))
}

/// Renames the file to a name not yet in use, so nothing is overwritten.
fn set_aside(path: &Path) -> io::Result<PathBuf> {
    let mut number = 1u32;
    loop {
        let mut name = OsString::from(path);
        name.push(format!(".bad-{number}"));
        let aside = PathBuf::from(name);
        // The slot's lock keeps other sessions out meanwhile.
        if !aside.try_exists()? {
            fs::rename(path, &aside)?;
            return Ok(aside);
        }
        number += 1;
    }
}
