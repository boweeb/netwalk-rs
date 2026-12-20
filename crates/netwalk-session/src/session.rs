//! The session thread: the one place that touches the game.
//!
//! Every request arrives in a single inbox and is handled in order, so the
//! game needs no locks. The messages here are internal. They are not part of
//! the protocol, and nothing a client sends can become one, because a client
//! may not supply time.

use crate::clock::SuppliedClock;
use crate::runner::{Failure, FailureKind};
use netwalk_core::{Action, Expectation, Game, PlayTime, Snapshot, Status};
use std::io;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::{self, JoinHandle};

/// One step of playback.
///
/// An action travels together with its time, because sending them separately
/// could stamp an action with the wrong time and make results vary between
/// runs. An expectation is checked here, because an outside client looking at
/// published state could miss moments.
#[derive(Debug)]
pub(crate) enum Step {
    /// Try an action at a time.
    Action {
        action: Action,
        at: PlayTime,
        expect_refused: bool,
    },
    /// Check the game.
    Expect(Expectation),
}

/// What the session's inbox accepts.
enum Message {
    /// Play a step, which was written on this line of the script. The reply
    /// says whether it passed.
    Step {
        line: usize,
        step: Step,
        reply: Sender<Result<PlayTime, Failure>>,
    },
    /// Stop and hand the game back.
    Shutdown,
}

/// The way into a running session.
pub(crate) struct SessionHandle {
    inbox: Sender<Message>,
    thread: JoinHandle<Game>,
}

/// The session thread stopped before it could answer.
#[derive(Debug)]
pub(crate) struct SessionLost;

/// What the thread keeps for describing the game in a failure.
struct Session {
    game: Game,
    clock: SuppliedClock,
    par: Option<u32>,
    puzzle: Option<String>,
}

impl SessionHandle {
    /// Starts the thread, which owns the game from now on.
    pub(crate) fn spawn(game: Game, start: &Snapshot) -> io::Result<SessionHandle> {
        let (inbox, messages) = mpsc::channel();
        let session = Session {
            clock: SuppliedClock::new(game.elapsed()),
            game,
            par: start.par(),
            puzzle: start.puzzle().map(str::to_string),
        };
        let thread = thread::Builder::new()
            .name("session".to_string())
            .spawn(move || session.run(&messages))?;
        Ok(SessionHandle { inbox, thread })
    }

    /// Plays one step and waits for the session's verdict.
    pub(crate) fn play(
        &self,
        line: usize,
        step: Step,
    ) -> Result<Result<PlayTime, Failure>, SessionLost> {
        let (reply, verdict) = mpsc::channel();
        self.inbox
            .send(Message::Step { line, step, reply })
            .map_err(|_| SessionLost)?;
        verdict.recv().map_err(|_| SessionLost)
    }

    /// Stops the session and returns the game as it ended.
    pub(crate) fn finish(self) -> Result<Game, SessionLost> {
        // The thread may already be gone, and joining reports that.
        let _ = self.inbox.send(Message::Shutdown);
        self.thread.join().map_err(|_| SessionLost)
    }
}

impl Session {
    fn run(mut self, messages: &Receiver<Message>) -> Game {
        while let Ok(message) = messages.recv() {
            match message {
                Message::Step { line, step, reply } => {
                    let verdict = self.step(line, step);
                    // The runner stops listening after a failure it has seen.
                    let _ = reply.send(verdict);
                }
                Message::Shutdown => break,
            }
        }
        self.game
    }

    /// Plays a step. On a pass, says where the game's own time now stands,
    /// which is where an untimed action that follows belongs.
    fn step(&mut self, line: usize, step: Step) -> Result<PlayTime, Failure> {
        let kind = match step {
            Step::Action {
                action,
                at,
                expect_refused,
            } => {
                self.clock.advance_to(at);
                match (self.game.apply(action, self.clock.now()), expect_refused) {
                    (Ok(_), false) | (Err(_), true) => return Ok(self.game.elapsed()),
                    (Ok(_), true) => FailureKind::NotRefused,
                    (Err(refusal), false) => FailureKind::Refused(refusal),
                }
            }
            Step::Expect(expectation) => match expectation.check(&self.game) {
                Ok(()) => return Ok(self.game.elapsed()),
                Err(mismatch) => FailureKind::Expectation(mismatch),
            },
        };
        Err(Failure {
            line,
            kind,
            snapshot: self.describe(),
        })
    }

    /// The game as a snapshot, for a failure report.
    ///
    /// A paused game cannot be saved, because it hides its board from a
    /// player. A failure report is for the script's author, so it shows a
    /// resumed copy instead, and says so.
    fn describe(&self) -> String {
        let paused = self.game.status() == Status::Paused;
        let mut shown = self.game.clone();
        if paused {
            // Resuming at the game's own time cannot be refused, so a failed
            // resume would only mean the report has no snapshot.
            let _ = shown.apply(Action::Resume, shown.elapsed());
        }
        let text = match Snapshot::take(&shown, self.par, self.puzzle.as_deref()) {
            Ok(snapshot) => snapshot.to_string(),
            Err(error) => format!("(no snapshot: {error})\n"),
        };
        if paused {
            format!("(the game is paused; its board is shown as if resumed)\n{text}")
        } else {
            text
        }
    }
}
