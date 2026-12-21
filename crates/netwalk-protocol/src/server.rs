//! What the session sends.

use crate::client::Mark;
use crate::update::Update;
use serde::{Deserialize, Serialize};

/// A position on the board.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cell {
    /// The column, from zero at the left.
    pub x: u8,
    /// The row, from zero at the top.
    pub y: u8,
}

/// Something that happened because of an accepted action.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Event {
    /// A piece turned, costing one move.
    Rotated {
        /// The column.
        x: u8,
        /// The row.
        y: u8,
    },
    /// A piece was marked, or its mark was removed.
    Marked {
        /// The column.
        x: u8,
        /// The row.
        y: u8,
        /// Its mark now.
        mark: Mark,
    },
    /// Several marks changed at once.
    MarksChanged {
        /// The pieces whose marks changed.
        cells: Vec<Cell>,
    },
    /// The latest step was taken back. What it changed follows.
    Undone,
    /// Power now reaches, or no longer reaches, some pieces.
    PowerChanged {
        /// Pieces that became live.
        lit: Vec<Cell>,
        /// Pieces that stopped being live.
        unlit: Vec<Cell>,
    },
    /// Every piece is live. The game is over.
    Won,
    /// The game was paused.
    Paused,
    /// The game was resumed.
    Resumed,
}

/// Where the server is placed in a level's puzzles.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ServerPlacement {
    /// In the middle.
    Centered,
    /// Anywhere but the edge.
    Random,
}

/// A level's generation rules.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "each one is an independent level rule"
)]
pub struct Rules {
    /// Board width.
    pub width: u8,
    /// Board height.
    pub height: u8,
    /// Whether opposite edges are adjacent.
    pub wrap: bool,
    /// Whether tiles may have all four sides open.
    pub four_way_tiles: bool,
    /// Whether the server may have all four sides open.
    pub four_way_server: bool,
    /// Where the server goes.
    pub server: ServerPlacement,
    /// Whether a puzzle must have one solution.
    pub unique: bool,
    /// Whether some cells are left empty.
    pub empty_cells: bool,
}

/// A level a game can be started from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LevelInfo {
    /// The identifier, which a start request names.
    pub id: String,
    /// The display name.
    pub name: String,
    /// The display description, possibly empty.
    pub description: String,
    /// The generation rules.
    pub rules: Rules,
}

/// One entry of a level's high score table.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScoreEntry {
    /// The player's name.
    pub name: String,
    /// The score.
    pub score: u64,
    /// The time taken, in milliseconds.
    pub time_ms: u64,
    /// Moves made.
    pub moves: u32,
    /// The puzzle's par.
    pub par: u32,
    /// The puzzle code.
    pub puzzle: String,
    /// The day it was set, as `YYYY-MM-DD`.
    pub date: String,
}

/// What an accepted reply carries beyond its identifiers. It appears in the
/// reply as one extra key, named after the variant.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Payload {
    /// What an action caused. Empty when it had nothing to do.
    Events(Vec<Event>),
    /// The levels, built-in ones first.
    Levels(Vec<LevelInfo>),
    /// A level's high scores, best first.
    Scores(Vec<ScoreEntry>),
    /// The game as snapshot text.
    Snapshot(String),
}

/// Why a request was turned down. A refused request changes nothing.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Refusal {
    /// A game is being generated.
    Busy,
    /// There is no game.
    NoGame,
    /// Starting would replace an unfinished game, and the request did not
    /// say to discard it.
    UnfinishedGame,
    /// There is no generation to cancel.
    NotGenerating,
    /// The start request was canceled.
    Canceled,
    /// The game is paused.
    Paused,
    /// The game is won, so nothing changes anymore.
    GameOver,
    /// The position is not on the board.
    OutsideBoard {
        /// The column.
        x: u8,
        /// The row.
        y: u8,
    },
    /// The cell holds no piece.
    EmptyCell {
        /// The column.
        x: u8,
        /// The row.
        y: u8,
    },
    /// The piece is locked.
    Locked {
        /// The column.
        x: u8,
        /// The row.
        y: u8,
    },
    /// The board is hidden, so there is no snapshot to give.
    BoardHidden,
    /// This session cannot do that.
    Unsupported,
    /// What the request supplied cannot be used.
    Invalid {
        /// What is wrong with it.
        message: String,
    },
    /// The request was valid, but could not be carried out.
    Failed {
        /// Why.
        message: String,
    },
}

/// Why a greeting was turned down. The connection is then closed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Rejection {
    /// The client's protocol version is not supported.
    UnsupportedProtocol,
    /// Another client has control.
    ControlTaken,
    /// The session does not accept this role.
    UnsupportedRole,
    /// Something other than a greeting came first, or a second greeting came.
    GreetingExpected,
}

/// A message from the session.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ServerMessage {
    /// The greeting was accepted.
    Welcome {
        /// The session's [protocol version](crate::PROTOCOL_VERSION).
        protocol: u32,
        /// A name for this session.
        session: String,
    },
    /// The greeting was not accepted.
    Rejected {
        /// The version the session supports.
        protocol: u32,
        /// Why.
        reason: Rejection,
    },
    /// A request was carried out.
    Accepted {
        /// The request's identifier.
        id: u64,
        /// The number of the first update that includes the request's effect.
        update: u64,
        /// What else the request asked for.
        #[serde(flatten)]
        payload: Option<Payload>,
    },
    /// A request was turned down.
    Refused {
        /// The request's identifier.
        id: u64,
        /// Why.
        refusal: Refusal,
    },
    /// The visible state. Boxed because it is far larger than the replies.
    Update(Box<Update>),
}
