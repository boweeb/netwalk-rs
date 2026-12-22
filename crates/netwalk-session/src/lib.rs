//! The `NetWalk` session: it owns the game and serves its clients.
//!
//! One thread owns the game and handles one message at a time. Embedded
//! clients reach it through [`SessionHandle::connect`], and scripts through
//! the replay runner. Sockets arrive in a later step.

mod client;
mod clock;
mod generation;
mod outbox;
mod recording;
mod runner;
mod scores;
mod script;
mod session;
mod settings;
mod signals;
mod storage;
mod suspend;
mod translate;

pub use client::{ClientReceiver, ClientSender, Disconnected};
pub use clock::SuppliedClock;
pub use runner::{Failure, FailureKind, RunError, Summary, run};
pub use scores::read_scores;
pub use script::{LoadError, MAX_FILE_BYTES, Script, display_path, load_script};
pub use session::{Config, SessionHandle, SessionLost, ShutdownError, start};
pub use settings::{Levels, Settings, SettingsError, load_levels, load_settings};
pub use storage::{FileLock, Locations, load_snapshot, replace_file, save_snapshot};
