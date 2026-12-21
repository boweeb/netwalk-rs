//! The session thread: the one place that touches the game.
//!
//! Everything arrives in a single inbox and is handled in order, so the game
//! needs no locks. Playback steps are internal. They are not part of the
//! protocol, and nothing a client sends can become one, because a client may
//! not supply time.

use crate::client::{ClientReceiver, ClientSender, ConnectionId};
use crate::clock::Clock;
use crate::outbox::Outbox;
use crate::runner::{Failure, FailureKind};
use crate::settings::Levels;
use crate::translate;
use netwalk_core::{
    Action, Expectation, Game, GenerateError, Level, Limits, PlayTime, Puzzle, Score, Snapshot,
    Status,
};
use netwalk_protocol::{
    ClientMessage, GameResult, LevelRef, PROTOCOL_VERSION, Payload, Refusal, Rejection, Role,
    ServerMessage, Update,
};
use std::collections::BTreeMap;
use std::fmt;
use std::io;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

/// How often an unchanged state is published, so that a client that missed an
/// update soon catches up.
const IDLE_PUBLISH: Duration = Duration::from_secs(1);

mod start;
#[cfg(test)]
mod tests;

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
#[derive(Debug)]
pub(crate) enum Message {
    /// Play a step, which was written on this line of the script. The reply
    /// says whether it passed.
    Step {
        line: usize,
        step: Step,
        reply: Sender<Result<PlayTime, Failure>>,
    },
    /// A client opened a connection. It must greet before anything else.
    Connect { id: ConnectionId, client: Client },
    /// A client said something.
    Client {
        id: ConnectionId,
        message: ClientMessage,
    },
    /// A client went away.
    Disconnect { id: ConnectionId },
    /// A generation worker finished. No outcome means that it did not get to
    /// the end.
    Generated {
        job: u64,
        outcome: Option<Result<Puzzle, GenerateError>>,
    },
    /// Stop and hand the game back.
    Shutdown,
}

/// The session's end of one connection. Dropping it closes the outbox, so a
/// client is never left waiting, even when the session thread panics.
#[derive(Debug)]
pub(crate) struct Client {
    outbox: Arc<Outbox>,
    greeted: bool,
}

impl Drop for Client {
    fn drop(&mut self) {
        self.outbox.close();
    }
}

/// The game being played, with what the core does not keep about it.
#[derive(Debug)]
pub(crate) struct Current {
    pub(crate) game: Game,
    pub(crate) par: Option<u32>,
    pub(crate) puzzle: Option<String>,
    pub(crate) level: Option<LevelRef>,
    /// The board was solved before anyone played it, so it earns no score.
    pub(crate) solved_on_load: bool,
}

impl Current {
    /// A game started from a snapshot.
    pub(crate) fn from_snapshot(game: Game, start: &Snapshot) -> Current {
        Current {
            solved_on_load: game.status() == Status::Won,
            game,
            par: start.par(),
            puzzle: start.puzzle().map(str::to_string),
            level: None,
        }
    }
}

/// The state the session thread owns.
#[derive(Debug)]
struct Session {
    current: Option<Current>,
    clock: Clock,
    /// The instant the message being handled arrived.
    now: Instant,
    /// When the latest update was published.
    published: Instant,
    clients: BTreeMap<ConnectionId, Client>,
    /// The connection that holds control.
    controller: Option<ConnectionId>,
    /// The number of the latest update.
    number: u64,
    levels: Vec<Level>,
    warnings: Vec<String>,
    /// The limits that define the generator, except in tests.
    limits: Limits,
    /// Where the seed of a new puzzle comes from.
    seed: fn() -> Result<u64, String>,
    generating: Option<start::Job>,
    /// How many generations have been started, to tell their reports apart.
    jobs: u64,
    /// The session's own inbox, for workers to report to.
    inbox: Sender<Message>,
    quit: bool,
}

/// The way into a running session.
#[derive(Debug)]
pub struct SessionHandle {
    inbox: Sender<Message>,
    /// `None` once joined.
    thread: Option<JoinHandle<Option<Current>>>,
    connections: AtomicU64,
}

/// The session thread stopped unexpectedly. That is a bug.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SessionLost;

impl fmt::Display for SessionLost {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "the session stopped unexpectedly")
    }
}

impl std::error::Error for SessionLost {}

/// Starts a session with no game, offering these levels. Their warnings are
/// shown to the player.
///
/// # Errors
///
/// Fails when the system cannot start a thread.
pub fn start(levels: Levels) -> io::Result<SessionHandle> {
    SessionHandle::spawn(None, Clock::real(PlayTime::ZERO), levels)
}

impl SessionHandle {
    /// Starts the thread, which owns the game from now on.
    fn spawn(current: Option<Current>, clock: Clock, levels: Levels) -> io::Result<SessionHandle> {
        let (inbox, messages) = mpsc::channel();
        let session = Session::new(current, clock, levels, inbox.clone());
        let thread = thread::Builder::new()
            .name("session".to_string())
            .spawn(move || session.run(&messages))?;
        Ok(SessionHandle {
            inbox,
            thread: Some(thread),
            connections: AtomicU64::new(0),
        })
    }

    /// Starts a session that already holds a game, for playback.
    pub(crate) fn playback(game: Game, start: &Snapshot) -> io::Result<SessionHandle> {
        let clock = Clock::supplied(game.elapsed());
        let current = Current::from_snapshot(game, start);
        SessionHandle::spawn(Some(current), clock, Levels::default())
    }

    /// Opens a connection. The client's first message must be its greeting.
    /// When the session has ended, the connection is closed from the start.
    #[must_use]
    pub fn connect(&self) -> (ClientSender, ClientReceiver) {
        let id = self.connections.fetch_add(1, Ordering::Relaxed);
        let outbox = Arc::new(Outbox::default());
        let client = Client {
            outbox: Arc::clone(&outbox),
            greeted: false,
        };
        // A send that fails drops the client, which closes the outbox.
        let _ = self.inbox.send(Message::Connect { id, client });
        let sender = ClientSender {
            id,
            inbox: self.inbox.clone(),
            outbox: Arc::clone(&outbox),
        };
        let receiver = ClientReceiver {
            id,
            inbox: self.inbox.clone(),
            outbox,
        };
        (sender, receiver)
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
        self.join()?.map(|current| current.game).ok_or(SessionLost)
    }

    /// Stops the session and waits for its thread. Dropping the handle also
    /// stops it, without waiting or saying how it went.
    ///
    /// # Errors
    ///
    /// Fails when the session thread panicked, at any time.
    pub fn shutdown(self) -> Result<(), SessionLost> {
        self.join().map(|_| ())
    }

    fn join(mut self) -> Result<Option<Current>, SessionLost> {
        // The thread may already be gone, and joining reports that.
        let _ = self.inbox.send(Message::Shutdown);
        let thread = self.thread.take().ok_or(SessionLost)?;
        thread.join().map_err(|_| SessionLost)
    }
}

impl Drop for SessionHandle {
    fn drop(&mut self) {
        // The session holds a sender to its own inbox, so it never sees the
        // channel close and has to be told.
        let _ = self.inbox.send(Message::Shutdown);
    }
}

impl Session {
    fn new(
        current: Option<Current>,
        clock: Clock,
        levels: Levels,
        inbox: Sender<Message>,
    ) -> Session {
        let now = Instant::now();
        let mut session = Session {
            current,
            clock,
            now,
            published: now,
            clients: BTreeMap::new(),
            controller: None,
            number: 0,
            levels: levels.levels,
            warnings: levels.warnings,
            limits: Limits::CURRENT,
            seed: start::random_seed,
            generating: None,
            jobs: 0,
            inbox,
            quit: false,
        };
        if let Some(current) = &session.current {
            session.clock.reset(current.game.elapsed());
        }
        session.sync_clock();
        session
    }

    /// Runs the clock exactly while a game is being played.
    fn sync_clock(&mut self) {
        let playing = self
            .current
            .as_ref()
            .is_some_and(|current| current.game.status() == Status::Playing);
        self.clock.set_running(playing, self.now);
    }

    /// Notes the time, and publishes the state again if it has been idle.
    fn tick(&mut self, now: Instant) {
        self.now = now;
        if now.saturating_duration_since(self.published) >= IDLE_PUBLISH {
            self.publish();
        }
    }

    fn run(mut self, messages: &Receiver<Message>) -> Option<Current> {
        while !self.quit {
            let due = IDLE_PUBLISH.saturating_sub(self.published.elapsed());
            match messages.recv_timeout(due) {
                Ok(message) => {
                    self.now = Instant::now();
                    self.handle(message);
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
            self.tick(Instant::now());
        }
        self.current.take()
    }

    fn handle(&mut self, message: Message) {
        match message {
            Message::Step { line, step, reply } => {
                let verdict = self.step(line, step);
                // The runner stops listening after a failure it has seen.
                let _ = reply.send(verdict);
            }
            Message::Connect { id, client } => {
                self.clients.insert(id, client);
            }
            Message::Client { id, message } => self.client(id, message),
            Message::Disconnect { id } => self.lose(id),
            Message::Generated { job, outcome } => self.generated(job, outcome),
            Message::Shutdown => self.quit = true,
        }
    }

    fn client(&mut self, id: ConnectionId, message: ClientMessage) {
        // Messages still in the inbox from a dropped client are ignored.
        let Some(client) = self.clients.get(&id) else {
            return;
        };
        match (client.greeted, message) {
            (false, ClientMessage::Hello { protocol, role }) => self.greet(id, protocol, role),
            (false, _) | (true, ClientMessage::Hello { .. }) => {
                self.reject(id, Rejection::GreetingExpected);
            }
            (true, request) => self.request(id, &request),
        }
    }

    fn greet(&mut self, id: ConnectionId, protocol: u32, role: Role) {
        let rejection = if protocol != PROTOCOL_VERSION {
            Some(Rejection::UnsupportedProtocol)
        } else if role == Role::Observer {
            Some(Rejection::UnsupportedRole)
        } else if self.controller.is_some() {
            Some(Rejection::ControlTaken)
        } else {
            None
        };
        if let Some(reason) = rejection {
            self.reject(id, reason);
            return;
        }
        if let Some(client) = self.clients.get_mut(&id) {
            client.greeted = true;
        }
        self.controller = Some(id);
        self.send(
            id,
            ServerMessage::Welcome {
                protocol: PROTOCOL_VERSION,
                session: format!("{:04x}", std::process::id() & 0xffff),
            },
        );
        // The newcomer needs the state, and it costs the others nothing.
        self.publish();
    }

    /// Says why, then closes the connection.
    fn reject(&mut self, id: ConnectionId, reason: Rejection) {
        self.send(
            id,
            ServerMessage::Rejected {
                protocol: PROTOCOL_VERSION,
                reason,
            },
        );
        self.lose(id);
    }

    /// Queues a reply. A client whose queue is full is lost.
    fn send(&mut self, id: ConnectionId, message: ServerMessage) {
        let delivered = self
            .clients
            .get(&id)
            .is_none_or(|client| client.outbox.reply(message));
        if !delivered {
            self.lose(id);
        }
    }

    /// Forgets a connection. Losing the one in control pauses the game.
    fn lose(&mut self, id: ConnectionId) {
        self.clients.remove(&id);
        if self.controller == Some(id) {
            self.controller = None;
            // A won game refuses, and it needs no pause.
            let _ = self.apply(Action::Pause);
        }
    }

    fn request(&mut self, id: ConnectionId, request: &ClientMessage) {
        let (request_id, outcome) = match *request {
            // Handled by the greeting.
            ClientMessage::Hello { .. } => return,
            ClientMessage::Action { id, action } => (id, self.act(translate::action(action))),
            ClientMessage::Start {
                id: request_id,
                ref source,
                discard,
            } => match self.start(id, request_id, source, discard) {
                Some(outcome) => (request_id, outcome),
                // The reply is sent when generation ends.
                None => return,
            },
            ClientMessage::Cancel { id } => {
                let canceled = self.abandon();
                (id, canceled.then_some(None).ok_or(Refusal::NotGenerating))
            }
            ClientMessage::Levels { id } => {
                let levels = self.levels.iter().map(translate::level).collect();
                (id, Ok(Some(Payload::Levels(levels))))
            }
            ClientMessage::Snapshot { id } => (id, self.snapshot()),
            ClientMessage::Quit { id, discard: _ } => {
                self.abandon();
                self.quit = true;
                (id, Ok(None))
            }
            ClientMessage::Scores { id, .. } | ClientMessage::Recording { id, .. } => {
                (id, Err(Refusal::Unsupported))
            }
        };
        let reply = match outcome {
            Ok(payload) => ServerMessage::Accepted {
                id: request_id,
                // Any change has been published by now.
                update: self.number,
                payload,
            },
            Err(refusal) => ServerMessage::Refused {
                id: request_id,
                refusal,
            },
        };
        self.send(id, reply);
    }

    /// Applies an action at the clock's time, and publishes what it changed.
    fn apply(&mut self, action: Action) -> Result<Vec<netwalk_core::Event>, Refusal> {
        let current = self.current.as_mut().ok_or(Refusal::NoGame)?;
        let events = current
            .game
            .apply(action, self.clock.now(self.now))
            .map_err(translate::refusal)?;
        self.sync_clock();
        if !events.is_empty() {
            self.publish();
        }
        Ok(events)
    }

    fn act(&mut self, action: Action) -> Result<Option<Payload>, Refusal> {
        if self.generating.is_some() {
            return Err(Refusal::Busy);
        }
        let events = self.apply(action)?;
        let events = events.into_iter().map(translate::event).collect();
        Ok(Some(Payload::Events(events)))
    }

    fn snapshot(&self) -> Result<Option<Payload>, Refusal> {
        if self.generating.is_some() {
            return Err(Refusal::BoardHidden);
        }
        let current = self.current.as_ref().ok_or(Refusal::NoGame)?;
        // The only thing that stops a session's game from being saved is that
        // it is paused, which hides the board.
        // The snapshot records the present, not the time of the latest action.
        let mut game = current.game.clone();
        if game.status() == Status::Playing {
            // Resuming while playing changes nothing but the game's latest time.
            // A supplied clock that is behind is refused, and the game's own
            // time stands.
            let _ = game.apply(Action::Resume, self.clock.now(self.now));
        }
        let snapshot = Snapshot::take(&game, current.par, current.puzzle.as_deref())
            .map_err(|_| Refusal::BoardHidden)?;
        Ok(Some(Payload::Snapshot(snapshot.to_string())))
    }

    /// The complete visible state.
    fn view(&self) -> Update {
        let mut update = Update {
            number: self.number,
            warnings: self.warnings.clone(),
            ..Update::default()
        };
        if self.generating.is_some() {
            update.status = netwalk_protocol::Status::Generating;
        }
        let Some(current) = &self.current else {
            return update;
        };
        let game = &current.game;
        if self.generating.is_none() {
            update.status = translate::status(game.status());
            update.board = (game.status() != Status::Paused).then(|| translate::board(game));
        }
        update.moves = Some(game.moves());
        // A won game's time is final. Otherwise the clock may be past the
        // latest action.
        let elapsed = if game.status() == Status::Won {
            game.elapsed()
        } else {
            game.elapsed().max(self.clock.now(self.now))
        };
        update.elapsed_ms = Some(elapsed.as_millis());
        update.clock_running = self.clock.is_running();
        update.level.clone_from(&current.level);
        update.par = current.par;
        update.puzzle.clone_from(&current.puzzle);
        let won = self.generating.is_none() && game.status() == Status::Won;
        update.result = won.then(|| {
            let score = Score::calculate(game, current.par).filter(|_| !current.solved_on_load);
            GameResult {
                score: score.map(|score| score.score),
                efficiency_thousandths: score.map(|score| score.efficiency_thousandths),
                speed_thousandths: score.map(|score| score.speed_thousandths),
                rank: None,
            }
        });
        update
    }

    /// Numbers a new update and offers it to every client that has greeted.
    fn publish(&mut self) {
        self.number += 1;
        self.published = self.now;
        let update = self.view();
        for client in self.clients.values().filter(|client| client.greeted) {
            client.outbox.publish(update.clone());
        }
    }

    /// Plays a step. On a pass, says where the game's own time now stands,
    /// which is where an untimed action that follows belongs.
    fn step(&mut self, line: usize, step: Step) -> Result<PlayTime, Failure> {
        // Playback sessions always hold a game.
        let Some(current) = self.current.as_mut() else {
            return Ok(PlayTime::ZERO);
        };
        let kind = match step {
            Step::Action {
                action,
                at,
                expect_refused,
            } => {
                self.clock.advance_to(at);
                let at = self.clock.now(self.now);
                match (current.game.apply(action, at), expect_refused) {
                    (Ok(_), false) | (Err(_), true) => {
                        let now = current.game.elapsed();
                        self.publish();
                        return Ok(now);
                    }
                    (Ok(_), true) => FailureKind::NotRefused,
                    (Err(refusal), false) => FailureKind::Refused(refusal),
                }
            }
            Step::Expect(expectation) => match expectation.check(&current.game) {
                Ok(()) => return Ok(current.game.elapsed()),
                Err(mismatch) => FailureKind::Expectation(mismatch),
            },
        };
        Err(Failure {
            line,
            kind,
            snapshot: describe(current),
        })
    }
}

/// The game as a snapshot, for a failure report.
///
/// A paused game cannot be saved, because it hides its board from a player. A
/// failure report is for the script's author, so it shows a resumed copy
/// instead, and says so.
fn describe(current: &Current) -> String {
    let paused = current.game.status() == Status::Paused;
    let mut shown = current.game.clone();
    if paused {
        // Resuming at the game's own time cannot be refused, so a failed
        // resume would only mean the report has no snapshot.
        let _ = shown.apply(Action::Resume, shown.elapsed());
    }
    let text = match Snapshot::take(&shown, current.par, current.puzzle.as_deref()) {
        Ok(snapshot) => snapshot.to_string(),
        Err(error) => format!("(no snapshot: {error})\n"),
    };
    if paused {
        format!("(the game is paused; its board is shown as if resumed)\n{text}")
    } else {
        text
    }
}
