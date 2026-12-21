//! The worker thread that makes one puzzle, so the session stays responsive
//! and the player can give up.

use crate::session::Message;
use netwalk_core::{GenerateError, Limits, Puzzle, PuzzleCode, generate_attempt};
use std::io;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::thread;

/// Tries one attempt at a time until one succeeds or the limit is reached.
/// `None` when canceled. Canceling only discards work, so it never changes
/// which puzzle a seed gives.
fn attempts(
    code: &PuzzleCode,
    limits: &Limits,
    cancel: &AtomicBool,
) -> Option<Result<Puzzle, GenerateError>> {
    let mut last = None;
    for attempt in 0..limits.attempts {
        if cancel.load(Ordering::Relaxed) {
            return None;
        }
        match generate_attempt(code.rules(), code.seed(), attempt, limits) {
            Ok(puzzle) => return Some(Ok(puzzle)),
            Err(error) => last = Some(error),
        }
    }
    Some(Err(GenerateError {
        attempts: limits.attempts,
        last,
    }))
}

/// Sends the outcome when dropped, so the session hears even from a worker
/// that panicked, and is never left generating.
struct Report {
    inbox: Sender<Message>,
    job: u64,
    outcome: Option<Result<Puzzle, GenerateError>>,
}

impl Drop for Report {
    fn drop(&mut self) {
        // The session may have ended, and then nobody needs the puzzle.
        let _ = self.inbox.send(Message::Generated {
            job: self.job,
            outcome: self.outcome.take(),
        });
    }
}

/// Starts the worker.
pub(crate) fn spawn(
    job: u64,
    code: PuzzleCode,
    limits: Limits,
    cancel: Arc<AtomicBool>,
    inbox: Sender<Message>,
) -> io::Result<()> {
    let report = Report {
        inbox,
        job,
        outcome: None,
    };
    thread::Builder::new()
        .name("generation".to_string())
        .spawn(move || {
            // Takes the whole report, so that it is sent when the thread ends.
            let mut report = report;
            report.outcome = attempts(&code, &limits, &cancel);
        })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use netwalk_core::{LevelRules, generate};

    fn code() -> PuzzleCode {
        PuzzleCode::new(LevelRules::new(5, 5).unwrap(), 4)
    }

    #[test]
    fn the_worker_makes_the_same_puzzle_as_the_core() {
        let made = attempts(&code(), &Limits::CURRENT, &AtomicBool::new(false));

        assert_eq!(made, Some(generate(code().rules(), 4, &Limits::CURRENT)));
    }

    #[test]
    fn a_canceled_worker_gives_nothing() {
        assert_eq!(
            attempts(&code(), &Limits::CURRENT, &AtomicBool::new(true)),
            None
        );
    }
}
