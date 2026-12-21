//! Message types shared by the `NetWalk` session and its clients.
//!
//! They travel as they are over in-process channels, and as JSON, one message
//! per line, over the transports. The golden tests fix that JSON form.
//!
//! The types are deliberately separate from the core's, so that the core can
//! change without breaking clients. The session translates between them. No
//! client message has a field for a time, because the session measures it.

mod client;
mod server;
mod update;

pub use client::{Action, ClientMessage, Mark, Role, StartSource, Turn};
pub use server::{
    Cell, Event, LevelInfo, Payload, Refusal, Rejection, Rules, ScoreEntry, ServerMessage,
    ServerPlacement,
};
pub use update::{BoardView, GameResult, LevelRef, Status, Update};

/// The protocol version a client states in its greeting. A change that an
/// older client could not read must raise it.
pub const PROTOCOL_VERSION: u32 = 1;
