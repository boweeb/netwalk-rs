//! The visible state of a session, as published to its clients.

use crate::server::Cell;
use serde::{Deserialize, Serialize};

/// Where the session stands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    /// No game has been started.
    #[default]
    NoGame,
    /// A puzzle is being generated.
    Generating,
    /// Board actions are accepted.
    Playing,
    /// The clock is stopped and the board is hidden.
    Paused,
    /// Every piece is live.
    Won,
}

/// The board as rows of text, one string per row and one character per cell.
/// The three layers line up.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoardView {
    /// Whether opposite edges are adjacent.
    pub wrap: bool,
    /// Where the server is.
    pub server: Cell,
    /// The pieces, in snapshot notation: a box-drawing character, or `·` for
    /// an empty cell.
    pub pieces: Vec<String>,
    /// `#` where power reaches, and `.` elsewhere.
    pub live: Vec<String>,
    /// `L` for locked, `?` for tentative, and `.` elsewhere.
    pub marks: Vec<String>,
}

/// The level a game belongs to.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LevelRef {
    /// The identifier.
    pub id: String,
    /// The display name.
    pub name: String,
}

/// How a won game went. Each part is present as far as it applies.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameResult {
    /// The score.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub score: Option<u64>,
    /// Par over moves, in thousandths.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub efficiency_thousandths: Option<u64>,
    /// The speed factor, in thousandths.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub speed_thousandths: Option<u64>,
    /// The place taken in the level's table, from one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rank: Option<u32>,
}

/// The complete visible state. Every update stands alone, so a lost one never
/// corrupts later ones.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Update {
    /// Increases with every update.
    pub number: u64,
    /// Where the session stands.
    pub status: Status,
    /// The board. Absent while paused or generating, and without a game.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub board: Option<BoardView>,
    /// Moves made, net of undo. Present when there is a game.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub moves: Option<u32>,
    /// Play time so far. Present when there is a game.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub elapsed_ms: Option<u64>,
    /// Whether time is passing, so that a display may advance its own clock.
    pub clock_running: bool,
    /// Whether games are being recorded, so that a client knows what to ask
    /// for to change it.
    pub recording: bool,
    /// The level, when known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub level: Option<LevelRef>,
    /// The puzzle's par, when known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub par: Option<u32>,
    /// The puzzle code, when known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub puzzle: Option<String>,
    /// Present once the game is won.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<GameResult>,
    /// Everything currently wrong that the player should know.
    pub warnings: Vec<String>,
}
