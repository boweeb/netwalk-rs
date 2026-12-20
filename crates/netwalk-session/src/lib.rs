//! The `NetWalk` session: it owns the game and serves its clients.
//!
//! So far this is the minimal session that scripts play inside: one thread,
//! one inbox, a supplied clock, and the replay runner. Clients, storage, and
//! sockets arrive in later steps.

mod clock;
mod runner;
mod script;
mod session;

pub use clock::SuppliedClock;
pub use runner::{Failure, FailureKind, RunError, Summary, run};
pub use script::{LoadError, MAX_FILE_BYTES, Script, display_path, load_script};

// Declares the dependency direction from the TDD until the first real use.
use netwalk_protocol as _;
