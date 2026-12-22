//! The session thread: the one place that touches the game.
//!
//! Everything arrives in a single inbox and is handled in order, so the game
//! needs no locks. Playback steps are internal. They are not part of the
//! protocol, and nothing a client sends can become one, because a client may
//! not supply time.

use crate::client::{ClientReceiver, ClientSender, ConnectionId};
use crate::clock::Clock;
use crate::outbox::Outbox;
use crate::recording::Recording;
use crate::runner::{Failure, FailureKind};
use crate::scores;
use crate::settings::{Levels, Settings};
use crate::signals;
use crate::storage::{Locations, utc_date};
use crate::suspend::{Opened, Slot};
use crate::translate;
use netwalk_core::{
    Action, Event, Expectation, Game, GenerateError, Level, Limits, Origin, PlayTime, Puzzle,
    PuzzleCode, Score, Snapshot, Status,
};
use netwalk_protocol::{
    ClientMessage, GameResult, LevelRef, PROTOCOL_VERSION, Payload, Refusal, Rejection, Role,
    ScoreEntry, ServerMessage, Update,
};
use std::collections::BTreeMap;
use std::fmt;
use std::io;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime};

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

/// What a host gives a session. The default offers the built-in levels and
/// touches no files.
#[derive(Clone, Debug, Default)]
pub struct Config {
    /// The levels on offer. Their warnings are shown to the player.
    pub levels: Levels,
    /// The player's settings, after any command-line options.
    pub settings: Settings,
    /// Where the player's files live. Without it the session never restores
    /// or saves anything, as for playback and tests.
    pub locations: Option<Locations>,
}

/// The game being played, with what the core does not keep about it.
#[derive(Debug)]
pub(crate) struct Current {
    pub(crate) game: Game,
    pub(crate) par: Option<u32>,
    pub(crate) puzzle: Option<String>,
    pub(crate) level: Option<LevelRef>,
    /// The position the game's log starts from.
    pub(crate) start: Snapshot,
    /// Whether it began as a puzzle, which alone can be ranked.
    pub(crate) origin: Origin,
    /// The board was solved before anyone played it, so it earns no score.
    pub(crate) solved_on_load: bool,
    /// The place its score took in the level's table.
    pub(crate) rank: Option<u32>,
}

impl Current {
    /// A game started from a snapshot.
    pub(crate) fn from_snapshot(game: Game, start: &Snapshot) -> Current {
        Current {
            solved_on_load: game.status() == Status::Won,
            rank: None,
            game,
            par: start.par(),
            puzzle: start.puzzle().map(str::to_string),
            level: None,
            start: start.clone(),
            origin: Origin::Snapshot,
        }
    }

    fn is_unfinished(&self) -> bool {
        self.game.status() != Status::Won
    }

    fn score(&self) -> Option<Score> {
        Score::calculate(&self.game, self.par).filter(|_| !self.solved_on_load)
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
    /// What was wrong with the levels the host supplied.
    warnings: Vec<String>,
    /// The hold on the suspended game.
    slot: Slot,
    /// What is wrong with the suspended game, if anything.
    slot_warning: Option<String>,
    /// The high score file. Playback and test sessions have none.
    scores: Option<PathBuf>,
    /// Why the high scores cannot be read, if they cannot.
    scores_warning: Option<String>,
    /// Why the latest score was not written, if the file can still be read.
    unwritten_warning: Option<String>,
    /// The name high scores are recorded under.
    player: String,
    /// Where recordings go. Playback and test sessions have nowhere.
    recordings: Option<PathBuf>,
    /// Whether games are to be recorded.
    record: bool,
    /// The file of the game being played, while it is recorded.
    recording: Option<Recording>,
    /// Why recording stopped, if it did.
    recording_warning: Option<String>,
    /// Why the game could not be saved when the session was told to stop.
    unsaved: Option<String>,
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
    thread: Option<JoinHandle<Ended>>,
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

/// What the session thread hands back.
#[derive(Debug)]
struct Ended {
    current: Option<Current>,
    unsaved: Option<String>,
}

/// How a session that was asked to stop can have failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ShutdownError {
    /// The session thread stopped unexpectedly. That is a bug.
    Lost,
    /// There was an unfinished game, and it could not be saved.
    NotSaved(String),
}

impl fmt::Display for ShutdownError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ShutdownError::Lost => write!(f, "{SessionLost}"),
            ShutdownError::NotSaved(why) => write!(f, "the game was not saved: {why}"),
        }
    }
}

impl std::error::Error for ShutdownError {}

/// Starts a session. It restores the suspended game, paused, when it can hold
/// the slot, and has no game otherwise.
///
/// # Errors
///
/// Fails when the system cannot start a thread.
pub fn start(config: Config) -> io::Result<SessionHandle> {
    SessionHandle::spawn(None, Clock::real(PlayTime::ZERO), config)
}

impl SessionHandle {
    /// Starts the thread, which owns the game from now on.
    fn spawn(current: Option<Current>, clock: Clock, config: Config) -> io::Result<SessionHandle> {
        let (inbox, messages) = mpsc::channel();
        let session = Session::new(current, clock, config, inbox.clone());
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
        SessionHandle::spawn(Some(current), clock, Config::default())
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

    /// Makes a terminal hangup, interrupt, or termination signal shut the
    /// session down as [`SessionHandle::shutdown`] does. Clients see their
    /// connections close, and the host then calls `shutdown` to learn whether
    /// the game was saved.
    ///
    /// # Errors
    ///
    /// Fails when the signals cannot be watched.
    pub fn shut_down_on_signals(&self) -> io::Result<()> {
        signals::watch(&signals::TERMINATION, self.inbox.clone())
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
        let ended = self.join()?;
        ended.current.map(|current| current.game).ok_or(SessionLost)
    }

    /// Stops the session, which suspends an unfinished game, and waits for its
    /// thread. Dropping the handle also stops it, without waiting or saying
    /// how it went.
    ///
    /// # Errors
    ///
    /// Fails when the session thread panicked, at any time, or when the game
    /// could not be saved.
    pub fn shutdown(self) -> Result<(), ShutdownError> {
        let ended = self.join().map_err(|_| ShutdownError::Lost)?;
        match ended.unsaved {
            Some(why) => Err(ShutdownError::NotSaved(why)),
            None => Ok(()),
        }
    }

    fn join(mut self) -> Result<Ended, SessionLost> {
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
        config: Config,
        inbox: Sender<Message>,
    ) -> Session {
        let now = Instant::now();
        let Config {
            levels,
            settings,
            locations,
        } = config;
        let scores = locations.as_ref().map(Locations::scores_file);
        let recordings = locations.as_ref().map(Locations::recordings_dir);
        let opened = match locations {
            Some(locations) => Slot::open(locations.suspended_file(), &levels.levels),
            None => Opened {
                slot: Slot::Absent,
                game: None,
                warning: None,
            },
        };
        // A session that was given a game keeps it.
        let current = current.or(opened.game);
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
            slot: opened.slot,
            slot_warning: opened.warning,
            unsaved: None,
            scores,
            scores_warning: None,
            unwritten_warning: None,
            player: settings.player,
            record: settings.record && recordings.is_some(),
            recordings,
            recording: None,
            recording_warning: None,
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
        // A failure is left as a warning, which the player sees on connecting.
        let _ = session.begin_recording();
        if let Some(path) = &session.scores {
            let checked = scores::check(path);
            session.note_scores(checked);
        }
        session
    }

    /// Starts a file for the current game, when games are to be recorded.
    fn begin_recording(&mut self) -> Result<(), String> {
        self.recording = None;
        let (true, Some(directory), Some(current)) = (self.record, &self.recordings, &self.current)
        else {
            return Ok(());
        };
        match Recording::begin(directory, current, SystemTime::now()) {
            Ok(recording) => {
                self.recording = Some(recording);
                Ok(())
            }
            Err(error) => Err(self.stop_recording(&error)),
        }
    }

    /// Writes what the latest action added to the game.
    fn record_actions(&mut self) {
        let (Some(recording), Some(current)) = (&mut self.recording, &self.current) else {
            return;
        };
        if let Err(error) = recording.append(current.game.log()) {
            self.stop_recording(&error);
        }
    }

    /// Gives up on recording after a failure, and says so. The game goes on.
    fn stop_recording(&mut self, error: &io::Error) -> String {
        self.record = false;
        self.recording = None;
        let warning = format!("recording stopped: {error}");
        self.recording_warning = Some(warning.clone());
        warning
    }

    fn set_recording(&mut self, on: bool) -> Result<Option<Payload>, Refusal> {
        if self.recordings.is_none() {
            return Err(Refusal::Unsupported);
        }
        if on == self.record {
            return Ok(None);
        }
        self.record = on;
        self.recording_warning = None;
        let begun = self.begin_recording();
        self.publish();
        match begun {
            Ok(()) => Ok(None),
            Err(message) => Err(Refusal::Failed { message }),
        }
    }

    /// Keeps the warning about an unreadable file up to date with the latest
    /// attempt to read it.
    fn note_scores<T>(&mut self, result: Result<T, String>) -> Option<T> {
        match result {
            Ok(value) => {
                self.scores_warning = None;
                Some(value)
            }
            Err(why) => {
                self.scores_warning = Some(not_saved(&why));
                None
            }
        }
    }

    /// Enters a game just won in its level's table, when it may be ranked.
    fn rank(&mut self) {
        let (Some(path), Some(current)) = (&self.scores, &self.current) else {
            return;
        };
        // A snapshot can be edited, so only a puzzle is ranked.
        if current.origin != Origin::Puzzle {
            return;
        }
        let (Some(level), Some(par), Some(score), Some(puzzle)) = (
            &current.level,
            current.par,
            current.score(),
            &current.puzzle,
        ) else {
            return;
        };
        // The code carries the rules the puzzle was made with.
        let Ok(code) = PuzzleCode::parse(puzzle) else {
            return;
        };
        let entry = ScoreEntry {
            name: self.player.clone(),
            score: score.score,
            time_ms: current.game.elapsed().as_millis(),
            moves: current.game.moves(),
            par,
            puzzle: puzzle.clone(),
            date: utc_date(SystemTime::now()),
        };
        let rank = match scores::record(path, &level.id, code.rules().packed(), entry) {
            Ok(rank) => {
                self.scores_warning = None;
                self.unwritten_warning = None;
                Some(rank)
            }
            // Reading does not show that writing works again, so a failed
            // write has a warning that only a later write removes.
            Err(why) => {
                // A held lock would only be waited for again.
                if why == scores::HELD || scores::check(path).is_ok() {
                    self.unwritten_warning = Some(not_saved(&why));
                } else {
                    self.scores_warning = Some(not_saved(&why));
                }
                None
            }
        };
        if let Some(current) = &mut self.current {
            current.rank = rank;
        }
    }

    /// The table of a level as it is defined now.
    fn high_scores(&mut self, id: &str) -> Result<Option<Payload>, Refusal> {
        let path = self.scores.as_ref().ok_or(Refusal::Unsupported)?;
        let rules = self.level(id)?.rules().packed();
        let read = scores::read(path, id, rules);
        let warned = self.scores_warning.clone();
        let failed = read.as_ref().err().cloned();
        let entries = self.note_scores(read);
        if self.scores_warning != warned {
            self.publish();
        }
        match entries {
            Some(entries) => Ok(Some(Payload::Scores(entries))),
            None => Err(Refusal::Failed {
                message: failed.unwrap_or_default(),
            }),
        }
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

    /// The play time now. A won game's is final. Otherwise the clock may be
    /// past the latest action.
    fn play_time(&self, game: &Game) -> PlayTime {
        if game.status() == Status::Won {
            game.elapsed()
        } else {
            game.elapsed().max(self.clock.now(self.now))
        }
    }

    /// Saves an unfinished game to the suspended slot.
    fn suspend(&self) -> Result<(), String> {
        match &self.current {
            Some(current) if current.is_unfinished() => {
                self.slot.save(current, self.play_time(&current.game))
            }
            _ => Ok(()),
        }
    }

    /// Forgets the saved game, which the one being played has outlived.
    fn clear_slot(&mut self) {
        if let Err(why) = self.slot.clear() {
            self.slot_warning = Some(why);
        }
    }

    fn run(mut self, messages: &Receiver<Message>) -> Ended {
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
        Ended {
            current: self.current.take(),
            unsaved: self.unsaved.take(),
        }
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
            Message::Shutdown => {
                // Saved first, so that a generation changes nothing.
                self.unsaved = self.suspend().err();
                self.abandon();
                self.quit = true;
            }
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
            ClientMessage::Quit { id, discard } => (id, self.leave(discard)),
            ClientMessage::Scores { id, ref level } => (id, self.high_scores(level)),
            ClientMessage::Recording { id, on } => (id, self.set_recording(on)),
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

    /// Ends the session at a client's request. It saves first, so that a
    /// refusal leaves everything as it was, a generation included.
    fn leave(&mut self, discard: bool) -> Result<Option<Payload>, Refusal> {
        if !discard {
            self.suspend()
                .map_err(|message| Refusal::Failed { message })?;
        }
        self.abandon();
        self.quit = true;
        Ok(None)
    }

    /// Applies an action at the clock's time, and publishes what it changed.
    fn apply(&mut self, action: Action) -> Result<Vec<Event>, Refusal> {
        let current = self.current.as_mut().ok_or(Refusal::NoGame)?;
        let events = current
            .game
            .apply(action, self.clock.now(self.now))
            .map_err(translate::refusal)?;
        self.sync_clock();
        if !events.is_empty() {
            // Before anything else, because the write is what keeps the action.
            self.record_actions();
        }
        if events.contains(&Event::Won) {
            self.clear_slot();
            // Before publishing, so that the result carries the rank.
            self.rank();
        }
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
            warnings: self
                .warnings
                .iter()
                .chain(&self.slot_warning)
                .chain(&self.unwritten_warning)
                .chain(&self.scores_warning)
                .chain(&self.recording_warning)
                .cloned()
                .collect(),
            recording: self.record,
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
        update.elapsed_ms = Some(self.play_time(game).as_millis());
        update.clock_running = self.clock.is_running();
        update.level.clone_from(&current.level);
        update.par = current.par;
        update.puzzle.clone_from(&current.puzzle);
        let won = self.generating.is_none() && game.status() == Status::Won;
        update.result = won.then(|| {
            let score = current.score();
            GameResult {
                score: score.map(|score| score.score),
                efficiency_thousandths: score.map(|score| score.efficiency_thousandths),
                speed_thousandths: score.map(|score| score.speed_thousandths),
                rank: current.rank,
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

fn not_saved(why: &str) -> String {
    format!("high scores are not being saved: {why}")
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
