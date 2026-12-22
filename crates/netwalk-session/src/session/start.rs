//! Starting games: from a snapshot at once, or from a level or puzzle code
//! after generating on a worker.

use super::{Current, Session};
use crate::client::ConnectionId;
use crate::generation;
use netwalk_core::{
    Action, CodeGenerateError, GENERATOR_VERSION, Game, GenerateError, Level, Origin, PlayTime,
    Puzzle, PuzzleCode, Snapshot,
};
use netwalk_protocol::{LevelRef, Payload, Refusal, ServerMessage, StartSource};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// A generation in progress. Dropping it tells the worker to stop.
#[derive(Debug)]
pub(super) struct Job {
    number: u64,
    /// Who asked, and under which request identifier.
    requester: ConnectionId,
    request: u64,
    level: Option<LevelRef>,
    pub(super) cancel: Arc<AtomicBool>,
}

impl Drop for Job {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

/// A source that has been checked and can be acted on.
enum Checked {
    /// The game is already there.
    Ready(Box<Current>),
    /// The game has to be generated.
    Generate(PuzzleCode, Option<LevelRef>),
}

/// A seed from the operating system.
pub(super) fn random_seed() -> Result<u64, String> {
    let mut bytes = [0; 8];
    getrandom::fill(&mut bytes)
        .map_err(|error| format!("the system gave no random seed: {error}"))?;
    Ok(u64::from_le_bytes(bytes))
}

fn level_ref(level: &Level) -> LevelRef {
    LevelRef {
        id: level.id().to_string(),
        name: level.name().to_string(),
    }
}

fn invalid(error: &impl ToString) -> Refusal {
    Refusal::Invalid {
        message: error.to_string(),
    }
}

impl Session {
    /// Starts a game, or begins generating one. Returns the reply when it is
    /// already known, and `None` when it must wait for the worker.
    ///
    /// Everything is checked before anything changes, so a refusal leaves the
    /// current game exactly as it was.
    pub(super) fn start(
        &mut self,
        requester: ConnectionId,
        request: u64,
        source: &StartSource,
        discard: bool,
    ) -> Option<Result<Option<Payload>, Refusal>> {
        if self.generating.is_some() {
            return Some(Err(Refusal::Busy));
        }
        let checked = match self.check(source) {
            Ok(checked) => checked,
            Err(refusal) => return Some(Err(refusal)),
        };
        let unfinished = self.current.as_ref().is_some_and(Current::is_unfinished);
        if unfinished && !discard {
            return Some(Err(Refusal::UnfinishedGame));
        }
        match checked {
            Checked::Ready(current) => {
                self.replace(*current);
                Some(Ok(None))
            }
            Checked::Generate(code, level) => self.generate(requester, request, code, level),
        }
    }

    /// The level with this identifier.
    pub(super) fn level(&self, id: &str) -> Result<&Level, Refusal> {
        self.levels
            .iter()
            .find(|level| level.id() == id)
            .ok_or_else(|| {
                let id = id.escape_debug();
                invalid(&format!("there is no level \"{id}\""))
            })
    }

    fn check(&self, source: &StartSource) -> Result<Checked, Refusal> {
        match source {
            StartSource::Level(id) => {
                let level = self.level(id)?;
                let seed = (self.seed)().map_err(|message| Refusal::Failed { message })?;
                Ok(Checked::Generate(
                    PuzzleCode::new(*level.rules(), seed),
                    Some(level_ref(level)),
                ))
            }
            StartSource::Puzzle(text) => {
                let code = PuzzleCode::parse(text).map_err(|error| invalid(&error))?;
                if !code.is_current() {
                    return Err(invalid(&CodeGenerateError::OtherGenerator {
                        code: code.generator(),
                        current: GENERATOR_VERSION,
                    }));
                }
                // The first match wins, and built-in levels come first.
                let level = self
                    .levels
                    .iter()
                    .find(|level| level.rules() == code.rules())
                    .map(level_ref);
                Ok(Checked::Generate(code, level))
            }
            StartSource::Snapshot(text) => {
                let snapshot = Snapshot::parse(text).map_err(|error| invalid(&error))?;
                let game = snapshot.into_game().map_err(|error| invalid(&error))?;
                Ok(Checked::Ready(Box::new(Current::from_snapshot(
                    game, &snapshot,
                ))))
            }
        }
    }

    /// Makes this the game being played.
    fn replace(&mut self, current: Current) {
        self.clock.reset(current.game.elapsed());
        self.current = Some(current);
        self.clear_slot();
        self.sync_clock();
        // A failure is left as a warning, and the new game still starts.
        let _ = self.begin_recording();
        self.publish();
    }

    fn generate(
        &mut self,
        requester: ConnectionId,
        request: u64,
        code: PuzzleCode,
        level: Option<LevelRef>,
    ) -> Option<Result<Option<Payload>, Refusal>> {
        // A won game refuses, and it needs no pause.
        let _ = self.apply(Action::Pause);
        self.jobs += 1;
        let cancel = Arc::new(AtomicBool::new(false));
        let spawned = generation::spawn(
            self.jobs,
            code,
            self.limits,
            Arc::clone(&cancel),
            self.inbox.clone(),
        );
        if let Err(error) = spawned {
            let message = format!("cannot start the generator: {error}");
            return Some(Err(Refusal::Failed { message }));
        }
        self.generating = Some(Job {
            number: self.jobs,
            requester,
            request,
            level,
            cancel,
        });
        self.publish();
        None
    }

    /// Takes a worker's outcome. `None` means it stopped without one.
    pub(super) fn generated(
        &mut self,
        number: u64,
        outcome: Option<Result<Puzzle, GenerateError>>,
    ) {
        // A canceled job's worker may still report, and is ignored.
        let Some(job) = self.generating.take_if(|job| job.number == number) else {
            return;
        };
        let result = match outcome {
            Some(Ok(puzzle)) => {
                let mut game = Game::new(puzzle.board().clone());
                if self.controller != Some(job.requester) {
                    // Nobody who asked is watching, so no time should pass.
                    // A new game cannot refuse this.
                    let _ = game.apply(Action::Pause, PlayTime::ZERO);
                }
                self.replace(Current {
                    level: job.level.clone(),
                    origin: Origin::Puzzle,
                    ..Current::from_snapshot(game, &puzzle.snapshot())
                });
                Ok(())
            }
            Some(Err(error)) => Err(error.to_string()),
            None => Err("the generator stopped unexpectedly".to_string()),
        };
        if result.is_err() {
            // The old game is still there, paused.
            self.publish();
        }
        let reply = match result {
            Ok(()) => ServerMessage::Accepted {
                id: job.request,
                update: self.number,
                payload: None,
            },
            Err(message) => ServerMessage::Refused {
                id: job.request,
                refusal: Refusal::Failed { message },
            },
        };
        self.send(job.requester, reply);
    }

    /// Gives up on the generation in progress, and answers its start request.
    /// Returns false when there is none.
    pub(super) fn abandon(&mut self) -> bool {
        let Some(job) = self.generating.take() else {
            return false;
        };
        self.publish();
        self.send(
            job.requester,
            ServerMessage::Refused {
                id: job.request,
                refusal: Refusal::Canceled,
            },
        );
        true
    }
}
