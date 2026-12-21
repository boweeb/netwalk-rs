//! What a client sends.
//!
//! Unknown keys are errors, so that a misspelled option, or an attempt to
//! supply a time, is refused instead of being ignored.

use serde::{Deserialize, Serialize};

/// Which way a client takes part.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    /// Sends requests. There is at most one at a time.
    Interactive,
    /// Only receives.
    Observer,
}

/// A direction to turn a piece.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Turn {
    /// Counterclockwise.
    Left,
    /// Clockwise.
    Right,
}

/// A player's mark on a piece.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mark {
    /// No mark.
    None,
    /// "I think so."
    Tentative,
    /// "I'm sure." The piece cannot be rotated.
    Locked,
}

/// Something a player does to the game.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Action {
    /// Turn one piece a quarter-turn.
    Rotate {
        /// The column, from zero at the left.
        x: u8,
        /// The row, from zero at the top.
        y: u8,
        /// The direction.
        turn: Turn,
    },
    /// Set the mark on one piece.
    Mark {
        /// The column.
        x: u8,
        /// The row.
        y: u8,
        /// The mark to leave there.
        mark: Mark,
    },
    /// Promote every tentative mark to a lock.
    LockTentative,
    /// Remove every tentative mark.
    ClearTentative,
    /// Remove every mark.
    ClearMarks,
    /// Take back the latest change.
    Undo,
    /// Stop the clock and hide the board.
    Pause,
    /// Start the clock again.
    Resume,
}

/// What a new game is made from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StartSource {
    /// A level, by its identifier.
    Level(String),
    /// A puzzle code, as typed.
    Puzzle(String),
    /// The text of a snapshot.
    Snapshot(String),
}

/// A message from a client. The greeting comes first. Every later message is a
/// request with an `id`, which its reply repeats.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum ClientMessage {
    /// The greeting.
    Hello {
        /// The client's [protocol version](crate::PROTOCOL_VERSION).
        protocol: u32,
        /// How it wants to take part.
        role: Role,
    },
    /// Act on the game.
    Action {
        /// The request identifier.
        id: u64,
        /// What to do.
        action: Action,
    },
    /// Start a game. The reply comes when generation ends.
    Start {
        /// The request identifier.
        id: u64,
        /// What to start from.
        source: StartSource,
        /// Replace an unfinished game instead of refusing.
        #[serde(default)]
        discard: bool,
    },
    /// Give up on the generation in progress.
    Cancel {
        /// The request identifier.
        id: u64,
    },
    /// List the levels.
    Levels {
        /// The request identifier.
        id: u64,
    },
    /// List a level's high scores.
    Scores {
        /// The request identifier.
        id: u64,
        /// The level identifier.
        level: String,
    },
    /// Ask for the game as snapshot text.
    Snapshot {
        /// The request identifier.
        id: u64,
    },
    /// Turn recording on or off.
    Recording {
        /// The request identifier.
        id: u64,
        /// Whether to record.
        on: bool,
    },
    /// End the session.
    Quit {
        /// The request identifier.
        id: u64,
        /// Leave without saving an unfinished game.
        #[serde(default)]
        discard: bool,
    },
}
