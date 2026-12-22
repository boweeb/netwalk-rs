//! What the frontend knows, and what each message does to it.
//!
//! Nothing here touches the terminal or the session, so tests drive it with
//! messages and look at what comes back.

mod overlay;

pub(crate) use overlay::{Kind, Overlay};

use crate::Exit;
use crate::board::{self, At, Size, Viewport};
use crate::controls::{self, Command, Direction};
use crate::pulse::Pulses;
use crate::status;
use crate::theme::Theme;
use crate::view;
use netwalk_protocol::{
    Action as Move, BoardView, Cell, ClientMessage, LevelInfo, Mark, PROTOCOL_VERSION, Payload,
    Refusal, Rejection, Role, ServerMessage, StartSource, Status, Turn, Update,
};
use ratatui::crossterm::event::{
    Event, KeyEventKind, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use ratatui::layout::{Position, Rect};
use std::collections::BTreeSet;
use std::io;
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// Something the loop must do.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Action {
    Send(ClientMessage),
    /// Keep this snapshot text.
    Save(String),
    /// Read the snapshot in this file.
    Load(String),
    Reconnect,
    Exit(Exit),
    Reject(Rejection),
}

/// What handling a message led to.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Effect {
    /// What is on screen is out of date.
    pub(crate) redraw: bool,
    pub(crate) action: Option<Action>,
}

impl Effect {
    pub(crate) const NONE: Effect = Effect {
        redraw: false,
        action: None,
    };
    pub(crate) const REDRAW: Effect = Effect {
        redraw: true,
        action: None,
    };

    fn action(action: Action) -> Effect {
        Effect {
            redraw: false,
            action: Some(action),
        }
    }
}

/// What tells one game's board from another's. It outlasts a pause, which
/// hides the board.
type Identity = ((u8, u8), bool, Cell, Option<String>, Option<String>);

fn identity(update: &Update, board: &BoardView) -> Identity {
    (
        board::dimensions(board),
        board.wrap,
        board.server,
        update.puzzle.clone(),
        update.level.as_ref().map(|level| level.id.clone()),
    )
}

/// Where the player is looking.
#[derive(Debug, Default)]
pub(crate) struct Cursor {
    pub(crate) selected: At,
    /// The first cell shown of a board that does not fit.
    pub(crate) offset: At,
    /// The size the player chose, if they have.
    pub(crate) size: Option<Size>,
}

/// The frontend's state.
#[derive(Debug, Default)]
pub(crate) struct App {
    /// The latest update, and when it arrived.
    update: Option<(Update, Instant)>,
    /// The play time on screen, in whole seconds.
    shown_seconds: Option<u64>,
    /// Something of the frontend's own to tell the player.
    notice: Option<String>,
    /// Warnings the player has dismissed, while the session still has them.
    dismissed: BTreeSet<String>,
    /// The session has welcomed the present connection.
    welcomed: bool,
    /// The identifier of the latest request.
    requests: u64,
    /// The identifier of the quit request still unanswered.
    quitting: Option<u64>,
    /// The screen drawn over the board.
    overlay: Option<Overlay>,
    /// The levels on offer, as the session listed them.
    levels: Vec<LevelInfo>,
    /// The start request still unanswered, kept to ask again with.
    starting: Option<(u64, StartSource)>,
    /// A game the host asked for, until it has been requested.
    wanted: Option<StartSource>,
    pub(crate) theme: Theme,
    /// The whole terminal.
    area: Rect,
    pub(crate) cursor: Cursor,
    board: Option<Identity>,
    pub(crate) pulses: Pulses,
    /// The results wait for the first pulse of a win to end.
    results_due: bool,
}

impl App {
    /// The first message of every connection.
    pub(crate) const fn greeting() -> ClientMessage {
        ClientMessage::Hello {
            protocol: PROTOCOL_VERSION,
            role: Role::Interactive,
        }
    }

    pub(crate) fn new(theme: Theme) -> App {
        App {
            theme,
            ..App::default()
        }
    }

    /// Asks for this game as soon as the session's state is known.
    pub(crate) fn start_with(&mut self, source: Option<StartSource>) {
        self.wanted = source;
    }

    /// Notes the size of the terminal, and keeps the selection in view.
    pub(crate) fn resize(&mut self, width: u16, height: u16) {
        self.area = Rect::new(0, 0, width, height);
        self.follow();
    }

    /// The window onto the board, when there is a board to show.
    pub(crate) fn viewport(&self, area: Rect) -> Option<Viewport> {
        let board = self.update()?.board.as_ref()?;
        let space = view::panels(area).board;
        Some(Viewport::new(
            board,
            space,
            self.cursor.size,
            self.cursor.offset,
        ))
    }

    /// Scrolls as little as brings the selection into view.
    fn follow(&mut self) {
        if let Some(viewport) = self.viewport(self.area) {
            self.cursor.offset = viewport.revealing(self.cursor.selected);
        }
    }

    fn run(&mut self, command: Command, now: Instant) -> Effect {
        // A new command makes the answer to the last one stale.
        let stale = command != Command::Escape
            && !matches!(command, Command::Select(_) | Command::Scroll(_))
            && self.notice.take().is_some();
        let mut effect = if self.overlay.is_some() {
            self.on_overlay(command)
        } else if self.launches(command) {
            self.pulses.launch(now);
            Effect::REDRAW
        } else {
            self.perform(command)
        };
        if self.overlay.is_some() {
            // The board is hidden, and the player has moved on.
            self.pulses.clear();
            self.results_due = false;
        }
        effect.redraw |= stale;
        effect
    }

    /// Whether this selects a piece of a won board, which launches a pulse.
    fn launches(&self, command: Command) -> bool {
        matches!(
            command,
            Command::RotateLeft
                | Command::RotateRight
                | Command::ToggleLock
                | Command::CycleMark
                | Command::Enter
        ) && self.status() == Status::Won
            && self
                .update()
                .and_then(|update| update.board.as_ref())
                .is_some_and(|view| board::piece(view, self.cursor.selected).sides != 0)
    }

    /// Only sends what the player asked for. The session decides whether it
    /// is allowed.
    fn perform(&mut self, command: Command) -> Effect {
        let (x, y) = self.cursor.selected;
        let rotate = |turn| Move::Rotate { x, y, turn };
        let mark = |mark| Move::Mark { x, y, mark };
        let marked = self.selected_mark();
        match command {
            Command::Select(direction) => self.step(direction),
            Command::Scroll(direction) => self.scroll(direction),
            Command::RotateLeft => self.act(rotate(Turn::Left)),
            Command::RotateRight => self.act(rotate(Turn::Right)),
            Command::ToggleLock => self.act(mark(if marked == Mark::Locked {
                Mark::None
            } else {
                Mark::Locked
            })),
            Command::ToggleTentative => self.act(mark(if marked == Mark::Tentative {
                Mark::None
            } else {
                Mark::Tentative
            })),
            Command::CycleMark => self.act(mark(match marked {
                Mark::None => Mark::Tentative,
                Mark::Tentative => Mark::Locked,
                Mark::Locked => Mark::None,
            })),
            Command::LockTentative => self.act(Move::LockTentative),
            Command::ClearTentative => self.act(Move::ClearTentative),
            Command::ClearMarks => self.act(Move::ClearMarks),
            Command::Undo => self.act(Move::Undo),
            Command::Pause if self.status() == Status::Paused => self.act(Move::Resume),
            Command::Pause => self.act(Move::Pause),
            Command::SwitchSize => self.switch_size(),
            Command::Snapshot => self.request(|id| ClientMessage::Snapshot { id }),
            Command::Record => {
                let on = !self.update().is_some_and(|update| update.recording);
                self.request(|id| ClientMessage::Recording { id, on })
            }
            Command::NewGame => self.choose(),
            Command::Scores => self.show_scores(),
            Command::Help => self.show(Overlay::Help),
            Command::Enter | Command::Yes => Effect::NONE,
            Command::Escape => self.escape(),
            Command::Quit => self.quit(),
        }
    }

    fn request(&mut self, message: impl FnOnce(u64) -> ClientMessage) -> Effect {
        let id = self.next_id();
        Effect::action(Action::Send(message(id)))
    }

    fn act(&mut self, action: Move) -> Effect {
        self.request(|id| ClientMessage::Action { id, action })
    }

    fn escape(&mut self) -> Effect {
        if self.status() == Status::Generating {
            return self.request(|id| ClientMessage::Cancel { id });
        }
        if self.notice.take().is_some() {
            return Effect::REDRAW;
        }
        match self.warning().map(str::to_string) {
            Some(warning) => {
                self.dismissed.insert(warning);
                Effect::REDRAW
            }
            None => Effect::NONE,
        }
    }

    fn selected_mark(&self) -> Mark {
        self.update()
            .and_then(|update| update.board.as_ref())
            .map_or(Mark::None, |view| {
                board::piece(view, self.cursor.selected).mark
            })
    }

    /// Moves the view by one cell, leaving the selection where it is.
    fn scroll(&mut self, direction: Direction) -> Effect {
        let Some(viewport) = self.viewport(self.area) else {
            return Effect::NONE;
        };
        let (x, y) = viewport.offset;
        let offset = match direction {
            Direction::Up => (x, y.saturating_sub(1)),
            Direction::Down => (x, y.saturating_add(1)),
            Direction::Left => (x.saturating_sub(1), y),
            Direction::Right => (x.saturating_add(1), y),
        };
        self.cursor.offset = offset;
        // The viewport stops the offset at the far edge.
        if let Some(moved) = self.viewport(self.area) {
            self.cursor.offset = moved.offset;
        }
        Effect {
            redraw: self.cursor.offset != viewport.offset,
            action: None,
        }
    }

    /// Selects the cell under the mouse, and says whether there is one.
    fn point(&mut self, position: Position) -> (bool, bool) {
        let at = self
            .viewport(self.area)
            .and_then(|viewport| viewport.cell_at(position));
        match at {
            Some(at) => (true, std::mem::replace(&mut self.cursor.selected, at) != at),
            None => (false, false),
        }
    }

    fn mouse(&mut self, mouse: MouseEvent, now: Instant) -> Effect {
        let position = Position::new(mouse.column, mouse.row);
        if self.overlay.is_some() {
            return self.overlay_mouse(mouse.kind, position, now);
        }
        let sideways = mouse.modifiers.contains(KeyModifiers::SHIFT);
        let wheel = |plain, shifted| Command::Scroll(if sideways { shifted } else { plain });
        let click = match mouse.kind {
            MouseEventKind::Moved | MouseEventKind::Drag(_) => {
                return Effect {
                    redraw: self.point(position).1,
                    action: None,
                };
            }
            MouseEventKind::ScrollUp => {
                return self.run(wheel(Direction::Up, Direction::Left), now);
            }
            MouseEventKind::ScrollDown => {
                return self.run(wheel(Direction::Down, Direction::Right), now);
            }
            MouseEventKind::ScrollLeft => return self.run(Command::Scroll(Direction::Left), now),
            MouseEventKind::ScrollRight => return self.run(Command::Scroll(Direction::Right), now),
            MouseEventKind::Down(button) => button,
            MouseEventKind::Up(_) => return Effect::NONE,
        };
        if click == MouseButton::Left
            && let Some(command) = view::button_at(self, self.area, position)
        {
            return self.run(command, now);
        }
        let (on_cell, moved) = self.point(position);
        if !on_cell {
            return Effect::NONE;
        }
        let command = match click {
            MouseButton::Left => Command::RotateLeft,
            MouseButton::Right => Command::RotateRight,
            MouseButton::Middle => Command::CycleMark,
        };
        let mut effect = self.run(command, now);
        effect.redraw |= moved;
        effect
    }

    /// Moves the selection one cell. A wrapping board has no edge to stop at.
    fn step(&mut self, direction: Direction) -> Effect {
        let Some(board) = self.update().and_then(|update| update.board.as_ref()) else {
            return Effect::NONE;
        };
        let (width, height) = board::dimensions(board);
        let wrap = board.wrap;
        let along = |at: u8, forward: bool, length: u8| {
            let last = length.saturating_sub(1);
            match (forward, at) {
                (true, at) if at < last => at + 1,
                (true, _) if wrap => 0,
                (false, 0) if wrap => last,
                (false, at) => at.saturating_sub(1),
                (true, at) => at,
            }
        };
        let before = (self.cursor.selected, self.cursor.offset);
        let (x, y) = self.cursor.selected;
        self.cursor.selected = match direction {
            Direction::Up => (x, along(y, false, height)),
            Direction::Down => (x, along(y, true, height)),
            Direction::Left => (along(x, false, width), y),
            Direction::Right => (along(x, true, width), y),
        };
        self.follow();
        Effect {
            redraw: (self.cursor.selected, self.cursor.offset) != before,
            action: None,
        }
    }

    fn switch_size(&mut self) -> Effect {
        let Some(viewport) = self.viewport(self.area) else {
            return Effect::NONE;
        };
        self.cursor.size = Some(match viewport.size {
            Size::Full => Size::Compact,
            Size::Compact => Size::Full,
        });
        self.follow();
        Effect::REDRAW
    }

    pub(crate) fn update(&self) -> Option<&Update> {
        self.update.as_ref().map(|(update, _)| update)
    }

    /// The first warning the player has not dismissed.
    fn warning(&self) -> Option<&str> {
        self.update()?
            .warnings
            .iter()
            .map(String::as_str)
            .find(|warning| !self.dismissed.contains(*warning))
    }

    /// What the message line says. An answer to the player comes first, then
    /// the warnings, one at a time.
    pub(crate) fn message(&self) -> Option<String> {
        match &self.notice {
            Some(notice) => Some(notice.clone()),
            None => self.warning().map(|warning| format!("! {warning}")),
        }
    }

    /// Says how keeping a snapshot went.
    pub(crate) fn saved(&mut self, result: io::Result<PathBuf>) {
        match result {
            Ok(path) => self.notice = Some(format!("saved {}", path.display())),
            Err(error) => self.notice(format!("snapshot not saved: {error}")),
        }
    }

    pub(crate) fn notice(&mut self, text: String) {
        tracing::warn!("{text}");
        self.notice = Some(text);
    }

    fn next_id(&mut self) -> u64 {
        self.requests += 1;
        self.requests
    }

    /// Play time now. The session sends it about once a second, so between
    /// updates the frontend counts for itself, and only while the session
    /// says the clock is running.
    pub(crate) fn elapsed(&self, now: Instant) -> Option<Duration> {
        let (update, received) = self.update.as_ref()?;
        let elapsed = Duration::from_millis(update.elapsed_ms?);
        if update.clock_running {
            Some(elapsed + now.saturating_duration_since(*received))
        } else {
            Some(elapsed)
        }
    }

    /// Notes that the screen now shows the state as of `now`.
    pub(crate) fn drawn(&mut self, now: Instant) {
        self.shown_seconds = self.elapsed(now).map(|elapsed| elapsed.as_secs());
        self.pulses.drawn(now);
    }

    /// How long until the screen changes by itself, if it is going to.
    pub(crate) fn next_tick(&self, now: Instant) -> Option<Duration> {
        let frame = self
            .pulses
            .is_moving()
            .then(|| self.pulses.next_frame(now))
            .flatten();
        self.next_second(now).into_iter().chain(frame).min()
    }

    /// How long until the visible clock changes, while it is running.
    fn next_second(&self, now: Instant) -> Option<Duration> {
        if !self.update()?.clock_running {
            return None;
        }
        let elapsed = self.elapsed(now)?;
        if Some(elapsed.as_secs()) != self.shown_seconds {
            return Some(Duration::ZERO);
        }
        let past = Duration::from_nanos(u64::from(elapsed.subsec_nanos()));
        Some(Duration::from_secs(1).saturating_sub(past))
    }

    /// Nothing arrived in the time [`App::next_tick`] gave.
    pub(crate) fn tick(&mut self, now: Instant) -> Effect {
        let seconds = self.elapsed(now).map(|elapsed| elapsed.as_secs());
        let mut redraw = seconds != self.shown_seconds;
        if let Some(view) = self
            .update
            .as_ref()
            .and_then(|(update, _)| update.board.as_ref())
        {
            redraw |= self.pulses.advance(view, now);
        }
        if !self.pulses.is_moving() && std::mem::take(&mut self.results_due) {
            self.overlay = Some(Overlay::Results);
            redraw = true;
        }
        Effect {
            redraw,
            action: None,
        }
    }

    pub(crate) fn input(&mut self, event: &Event, now: Instant) -> Effect {
        match event {
            Event::Key(key) if key.kind != KeyEventKind::Release => {
                if matches!(self.overlay, Some(Overlay::Entry { .. })) {
                    self.type_key(*key, now)
                } else {
                    controls::command(*key).map_or(Effect::NONE, |command| self.run(command, now))
                }
            }
            Event::Mouse(mouse) => self.mouse(*mouse, now),
            Event::Resize(width, height) => {
                self.resize(*width, *height);
                Effect::REDRAW
            }
            _ => Effect::NONE,
        }
    }

    fn quit(&mut self) -> Effect {
        // A second request would hide the answer to the first.
        if self.quitting.is_some() {
            return Effect::NONE;
        }
        let id = self.next_id();
        self.quitting = Some(id);
        Effect::action(Action::Send(ClientMessage::Quit { id, discard: false }))
    }

    pub(crate) fn server(&mut self, message: ServerMessage, now: Instant) -> Effect {
        match message {
            ServerMessage::Welcome { .. } => {
                self.welcomed = true;
                self.request(|id| ClientMessage::Levels { id })
            }
            ServerMessage::Rejected { reason, .. } => Effect::action(Action::Reject(reason)),
            ServerMessage::Accepted { id, .. } if self.quitting == Some(id) => {
                Effect::action(Action::Exit(Exit::Quit))
            }
            ServerMessage::Accepted {
                payload: Some(Payload::Snapshot(text)),
                ..
            } => Effect::action(Action::Save(text)),
            ServerMessage::Accepted {
                payload: Some(Payload::Levels(levels)),
                ..
            } => {
                self.levels = levels;
                Effect::REDRAW
            }
            ServerMessage::Accepted {
                id,
                payload: Some(Payload::Scores(entries)),
                ..
            } => self.scored(id, entries),
            ServerMessage::Accepted { id, .. } if self.start_answered(id).is_some() => {
                Effect::REDRAW
            }
            ServerMessage::Accepted { .. } => Effect::NONE,
            ServerMessage::Refused { id, refusal } => {
                let why = status::refusal(&refusal);
                if self.quitting == Some(id) {
                    self.quitting = None;
                    self.notice(format!("not quitting: {why}"));
                    self.overlay = Some(Overlay::Discard);
                } else if self.abandon_scores(Some(id)) {
                    self.notice = Some(why);
                } else {
                    match self.start_answered(id) {
                        Some(source) if refusal == Refusal::UnfinishedGame => {
                            self.overlay = Some(Overlay::Replace(source));
                        }
                        refused => {
                            self.notice = Some(why);
                            // With nothing to play, offer the list again.
                            if refused.is_some() && self.status() == Status::NoGame {
                                self.choose();
                            }
                        }
                    }
                }
                Effect::REDRAW
            }
            ServerMessage::Update(update) => self.updated(*update, now),
        }
    }

    /// Takes the newer state. The session repeats it every second, so most
    /// updates change nothing on screen.
    fn updated(&mut self, update: Update, now: Instant) -> Effect {
        let same = self.update().is_some_and(|old| {
            let unchanged = Update {
                number: old.number,
                elapsed_ms: old.elapsed_ms,
                ..update.clone()
            };
            *old == unchanged
        });
        // A warning that goes away and comes back is news again.
        self.dismissed
            .retain(|warning| update.warnings.contains(warning));
        let started = update.board.as_ref().and_then(|board| {
            let identity = identity(&update, board);
            (self.board.as_ref() != Some(&identity)).then_some((identity, board.server))
        });
        // Only a board that was not there before is scrolled to the
        // selection, so that an update leaves a wheel scroll alone.
        let appeared =
            update.board.is_some() && self.update().is_none_or(|old| old.board.is_none());
        let before = self.update().map(|old| old.status);
        let status = update.status;
        self.update = Some((update, now));
        // Asked for before the screens follow, so that the list of levels
        // does not open in front of it.
        let wanted = self
            .wanted
            .take()
            .map(|source| self.start_message(source, false));
        let screened = self.follow_status(before, status, now);
        if let Some((identity, server)) = started {
            self.board = Some(identity);
            self.cursor.selected = (server.x, server.y);
            self.cursor.offset = (0, 0);
            self.follow();
        }
        if appeared {
            self.follow();
        }
        let seconds = self.elapsed(now).map(|elapsed| elapsed.as_secs());
        Effect {
            redraw: screened || !same || seconds != self.shown_seconds,
            action: wanted.map(Action::Send),
        }
    }

    /// A lost connection is opened again once. One that closes before its
    /// welcome means that the session has ended.
    pub(crate) fn closed(&mut self) -> Effect {
        if !std::mem::take(&mut self.welcomed) {
            return Effect::action(Action::Exit(Exit::SessionEnded));
        }
        tracing::warn!("the connection closed; connecting again");
        self.quitting = None;
        self.starting = None;
        // The answer to a table asked for is lost with the connection.
        self.abandon_scores(None);
        Effect::action(Action::Reconnect)
    }

    /// Where the session stands, as far as the frontend has heard.
    pub(crate) fn status(&self) -> Status {
        self.update().map_or(Status::NoGame, |update| update.status)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use ratatui::crossterm::event::{KeyCode, KeyEvent};

    fn key(code: KeyCode) -> Event {
        Event::Key(KeyEvent::new(code, KeyModifiers::NONE))
    }

    fn playing(elapsed_ms: u64) -> Update {
        Update {
            number: 1,
            status: Status::Playing,
            elapsed_ms: Some(elapsed_ms),
            clock_running: true,
            ..Update::default()
        }
    }

    fn receive(app: &mut App, update: Update, now: Instant) -> Effect {
        app.server(ServerMessage::Update(Box::new(update)), now)
    }

    #[test]
    fn a_repeated_state_is_not_drawn_again() {
        let mut app = App::default();
        let start = Instant::now();
        assert!(receive(&mut app, playing(100), start).redraw);
        app.drawn(start);

        let mut repeat = playing(600);
        repeat.number = 2;
        assert!(!receive(&mut app, repeat, start + Duration::from_millis(500)).redraw);

        let mut moved = playing(700);
        moved.moves = Some(1);
        assert!(receive(&mut app, moved, start + Duration::from_millis(600)).redraw);
    }

    #[test]
    fn the_clock_advances_between_updates_only_while_running() {
        let mut app = App::default();
        let start = Instant::now();
        receive(&mut app, playing(2_400), start);
        app.drawn(start);

        assert_eq!(app.next_tick(start), Some(Duration::from_millis(600)));
        let later = start + Duration::from_millis(600);
        assert!(app.tick(later).redraw);
        assert_eq!(app.elapsed(later), Some(Duration::from_secs(3)));

        let stopped = Update {
            clock_running: false,
            status: Status::Paused,
            ..playing(3_000)
        };
        receive(&mut app, stopped, later);
        app.drawn(later);
        assert_eq!(app.next_tick(later), None);
        let much_later = later + Duration::from_secs(60);
        assert_eq!(app.elapsed(much_later), Some(Duration::from_secs(3)));
    }

    #[test]
    fn quitting_waits_for_the_session_to_agree() {
        let mut app = App::default();
        let effect = app.input(&key(KeyCode::Char('q')), Instant::now());
        assert_eq!(
            effect.action,
            Some(Action::Send(ClientMessage::Quit {
                id: 1,
                discard: false
            }))
        );

        let accepted = ServerMessage::Accepted {
            id: 1,
            update: 1,
            payload: None,
        };
        let effect = app.server(accepted, Instant::now());
        assert_eq!(effect.action, Some(Action::Exit(Exit::Quit)));
    }

    #[test]
    fn control_c_quits() {
        let mut app = App::default();
        let interrupt = Event::Key(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL));

        assert!(matches!(
            app.input(&interrupt, Instant::now()).action,
            Some(Action::Send(ClientMessage::Quit { .. }))
        ));
    }

    /// A game on an empty board of this size.
    fn game(width: usize, height: usize, wrap: bool) -> Update {
        let rows = |character: char| vec![character.to_string().repeat(width); height];
        Update {
            board: Some(BoardView {
                wrap,
                server: Cell { x: 1, y: 1 },
                pieces: rows('─'),
                live: rows('.'),
                marks: rows('.'),
            }),
            ..playing(0)
        }
    }

    fn press(app: &mut App, code: KeyCode) -> Effect {
        app.input(&key(code), Instant::now())
    }

    #[test]
    fn a_new_board_selects_its_server_and_moves_stop_at_the_edges() {
        let mut app = App::default();
        app.resize(80, 24);
        receive(&mut app, game(3, 3, false), Instant::now());
        assert_eq!(app.cursor.selected, (1, 1));

        for _ in 0..3 {
            press(&mut app, KeyCode::Left);
            press(&mut app, KeyCode::Char('k'));
        }
        assert_eq!(app.cursor.selected, (0, 0));
        for _ in 0..3 {
            press(&mut app, KeyCode::Char('l'));
            press(&mut app, KeyCode::Down);
        }
        assert_eq!(app.cursor.selected, (2, 2));
    }

    #[test]
    fn moves_go_around_a_wrapping_board() {
        let mut app = App::default();
        app.resize(80, 24);
        receive(&mut app, game(3, 4, true), Instant::now());

        press(&mut app, KeyCode::Up);
        press(&mut app, KeyCode::Up);
        press(&mut app, KeyCode::Right);
        press(&mut app, KeyCode::Right);

        assert_eq!(app.cursor.selected, (0, 3));
    }

    #[test]
    fn a_pause_keeps_the_selection_and_a_new_board_does_not() {
        let mut app = App::default();
        app.resize(80, 24);
        let now = Instant::now();
        receive(&mut app, game(3, 3, false), now);
        press(&mut app, KeyCode::Right);

        let paused = Update {
            board: None,
            status: Status::Paused,
            ..game(3, 3, false)
        };
        receive(&mut app, paused, now);
        receive(&mut app, game(3, 3, false), now);
        assert_eq!(app.cursor.selected, (2, 1));

        receive(&mut app, game(4, 3, false), now);
        assert_eq!(app.cursor.selected, (1, 1));
    }

    #[test]
    fn the_view_follows_the_selection_and_the_size_switches() {
        let mut app = App::default();
        // The board gets 30 columns by 7 rows, above the status and seven rows
        // of buttons.
        app.resize(30, 17);
        receive(&mut app, game(20, 20, false), Instant::now());

        for _ in 0..15 {
            press(&mut app, KeyCode::Right);
            press(&mut app, KeyCode::Down);
        }
        assert_eq!(app.cursor.selected, (16, 16));
        assert_eq!(app.cursor.offset, (7, 10));

        assert!(press(&mut app, KeyCode::Char('z')).redraw);
        assert_eq!(app.cursor.size, Some(Size::Full));
        assert_eq!(app.cursor.offset, (11, 15));
    }

    fn request(effect: Effect) -> ClientMessage {
        match effect.action {
            Some(Action::Send(message)) => message,
            other => panic!("expected a request, not {other:?}"),
        }
    }

    fn sent(effect: Effect) -> Move {
        match request(effect) {
            ClientMessage::Action { action, .. } => action,
            other => panic!("expected an action, not {other:?}"),
        }
    }

    /// A 3x3 wrapping game with its middle cell selected and marked this way.
    fn marked(mark: char) -> App {
        let mut app = App::default();
        app.resize(80, 24);
        let mut update = game(3, 3, true);
        update.board.as_mut().unwrap().marks[1] = format!(".{mark}.");
        receive(&mut app, update, Instant::now());
        app
    }

    fn mouse(kind: MouseEventKind, column: u16, row: u16, modifiers: KeyModifiers) -> Event {
        Event::Mouse(MouseEvent {
            kind,
            column,
            row,
            modifiers,
        })
    }

    /// The screen position of the middle of a cell.
    fn over(app: &App, (x, y): At) -> (u16, u16) {
        let area = app.viewport(app.area).unwrap().area;
        let viewport = app.viewport(app.area).unwrap();
        let (across, down) = match viewport.size {
            Size::Full => (5, 3),
            Size::Compact => (3, 1),
        };
        (
            area.x + u16::from(x - viewport.offset.0) * across + across / 2,
            area.y + u16::from(y - viewport.offset.1) * down + down / 2,
        )
    }

    fn click(app: &mut App, button: MouseButton, at: At) -> Effect {
        let (column, row) = over(app, at);
        app.input(
            &mouse(
                MouseEventKind::Down(button),
                column,
                row,
                KeyModifiers::NONE,
            ),
            Instant::now(),
        )
    }

    #[test]
    fn keys_send_board_actions_for_the_selected_cell() {
        let (x, y) = (1, 1);
        let turn = |turn| Move::Rotate { x, y, turn };
        let set = |mark| Move::Mark { x, y, mark };
        for (mark, code, action) in [
            ('.', KeyCode::Char('a'), turn(Turn::Left)),
            ('.', KeyCode::Char('d'), turn(Turn::Right)),
            ('.', KeyCode::Char(' '), set(Mark::Locked)),
            ('?', KeyCode::Char(' '), set(Mark::Locked)),
            ('L', KeyCode::Char(' '), set(Mark::None)),
            ('.', KeyCode::Char('t'), set(Mark::Tentative)),
            ('?', KeyCode::Char('t'), set(Mark::None)),
            ('.', KeyCode::Char('L'), Move::LockTentative),
            ('.', KeyCode::Char('T'), Move::ClearTentative),
            ('.', KeyCode::Char('X'), Move::ClearMarks),
            ('.', KeyCode::Char('u'), Move::Undo),
            ('.', KeyCode::Char('p'), Move::Pause),
        ] {
            let mut app = marked(mark);
            assert_eq!(sent(press(&mut app, code)), action, "{code:?} on {mark}");
        }
    }

    #[test]
    fn pause_resumes_a_paused_game() {
        let mut app = App::default();
        let paused = Update {
            status: Status::Paused,
            ..Update::default()
        };
        receive(&mut app, paused, Instant::now());

        assert_eq!(sent(press(&mut app, KeyCode::Char('p'))), Move::Resume);
    }

    #[test]
    fn clicks_select_a_cell_and_act_on_it() {
        let mut app = marked('?');

        let left = sent(click(&mut app, MouseButton::Left, (2, 0)));
        assert_eq!(
            left,
            Move::Rotate {
                x: 2,
                y: 0,
                turn: Turn::Left
            }
        );
        let right = sent(click(&mut app, MouseButton::Right, (0, 2)));
        assert_eq!(
            right,
            Move::Rotate {
                x: 0,
                y: 2,
                turn: Turn::Right
            }
        );
        assert_eq!(app.cursor.selected, (0, 2));
        // The middle cell is tentative, so the next step locks it.
        let middle = sent(click(&mut app, MouseButton::Middle, (1, 1)));
        assert_eq!(
            middle,
            Move::Mark {
                x: 1,
                y: 1,
                mark: Mark::Locked
            }
        );
    }

    #[test]
    fn pointing_selects_and_redraws_only_on_a_change() {
        let mut app = marked('.');
        let (column, row) = over(&app, (2, 2));
        let moved = mouse(MouseEventKind::Moved, column, row, KeyModifiers::NONE);

        assert_eq!(app.input(&moved, Instant::now()), Effect::REDRAW);
        assert_eq!(app.cursor.selected, (2, 2));
        assert_eq!(app.input(&moved, Instant::now()), Effect::NONE);
        let outside = mouse(MouseEventKind::Moved, 0, 0, KeyModifiers::NONE);
        assert_eq!(app.input(&outside, Instant::now()), Effect::NONE);
        assert_eq!(app.cursor.selected, (2, 2));
    }

    #[test]
    fn the_wheel_scrolls_a_board_that_does_not_fit() {
        let mut app = App::default();
        app.resize(30, 16);
        receive(&mut app, game(20, 20, false), Instant::now());
        let start = app.viewport(app.area).unwrap().offset;
        let wheel = |app: &mut App, kind, modifiers| {
            app.input(&mouse(kind, 0, 0, modifiers), Instant::now())
        };

        assert!(wheel(&mut app, MouseEventKind::ScrollDown, KeyModifiers::NONE).redraw);
        assert!(wheel(&mut app, MouseEventKind::ScrollDown, KeyModifiers::SHIFT).redraw);
        assert_eq!(app.cursor.offset, (start.0 + 1, start.1 + 1));
        wheel(&mut app, MouseEventKind::ScrollUp, KeyModifiers::NONE);
        wheel(&mut app, MouseEventKind::ScrollLeft, KeyModifiers::NONE);
        assert_eq!(app.cursor.offset, start);
        for _ in 0..30 {
            wheel(&mut app, MouseEventKind::ScrollRight, KeyModifiers::NONE);
        }
        assert_eq!(app.cursor.offset.0, 10, "it stops at the edge");
        assert_eq!(app.cursor.selected, (1, 1));
    }

    #[test]
    fn an_update_leaves_a_scrolled_view_where_it_is() {
        let mut app = App::default();
        app.resize(30, 16);
        let now = Instant::now();
        receive(&mut app, game(20, 20, false), now);
        for _ in 0..5 {
            app.input(
                &mouse(MouseEventKind::ScrollDown, 0, 0, KeyModifiers::NONE),
                Instant::now(),
            );
        }
        let scrolled = app.cursor.offset;
        assert!(
            scrolled.1 > app.cursor.selected.1,
            "the selection is off screen"
        );

        receive(&mut app, game(20, 20, false), now);
        let mut moved = game(20, 20, false);
        moved.moves = Some(1);
        receive(&mut app, moved, now);

        assert_eq!(app.cursor.offset, scrolled);
    }

    #[test]
    fn a_second_quit_waits_for_the_first() {
        let mut app = App::default();
        press(&mut app, KeyCode::Char('q'));

        assert_eq!(press(&mut app, KeyCode::Char('q')), Effect::NONE);
    }

    #[test]
    fn every_footer_button_does_what_its_key_does() {
        let mut app = marked('.');
        let places = view::buttons(&app, app.area);
        let mut find = |command: Command| {
            let (place, ..) = places.iter().find(|(_, c, _)| *c == command).unwrap();
            app.input(
                &mouse(
                    MouseEventKind::Down(MouseButton::Left),
                    place.x,
                    place.y,
                    KeyModifiers::NONE,
                ),
                Instant::now(),
            )
        };

        assert_eq!(sent(find(Command::Undo)), Move::Undo);
        assert_eq!(sent(find(Command::Pause)), Move::Pause);
        assert_eq!(sent(find(Command::LockTentative)), Move::LockTentative);
        assert_eq!(sent(find(Command::ClearTentative)), Move::ClearTentative);
        assert_eq!(sent(find(Command::ClearMarks)), Move::ClearMarks);
        assert!(matches!(
            request(find(Command::Snapshot)),
            ClientMessage::Snapshot { .. }
        ));
        assert!(matches!(
            request(find(Command::Record)),
            ClientMessage::Recording { on: true, .. }
        ));
        assert!(matches!(
            request(find(Command::Quit)),
            ClientMessage::Quit { discard: false, .. }
        ));
        assert!(find(Command::SwitchSize).redraw);
        assert_eq!(app.cursor.size, Some(Size::Compact));
    }

    #[test]
    fn escape_cancels_a_generation() {
        let mut app = App::default();
        let generating = Update {
            status: Status::Generating,
            ..Update::default()
        };
        receive(&mut app, generating, Instant::now());

        assert!(matches!(
            request(press(&mut app, KeyCode::Esc)),
            ClientMessage::Cancel { .. }
        ));
    }

    #[test]
    fn answers_and_warnings_show_until_dismissed() {
        let mut app = marked('.');
        let warned = |warnings: &[&str]| Update {
            warnings: warnings.iter().map(ToString::to_string).collect(),
            ..game(3, 3, true)
        };
        let now = Instant::now();
        receive(&mut app, warned(&["one", "two"]), now);
        assert_eq!(app.message().as_deref(), Some("! one"));

        let refused = ServerMessage::Refused {
            id: 9,
            refusal: netwalk_protocol::Refusal::Locked { x: 1, y: 1 },
        };
        app.server(refused, now);
        assert_eq!(app.message().as_deref(), Some("that piece is locked"));
        assert!(press(&mut app, KeyCode::Esc).redraw);
        assert_eq!(app.message().as_deref(), Some("! one"));
        press(&mut app, KeyCode::Esc);
        assert_eq!(app.message().as_deref(), Some("! two"));
        press(&mut app, KeyCode::Esc);
        assert_eq!(app.message(), None);

        receive(&mut app, warned(&["two"]), now);
        receive(&mut app, warned(&["one", "two"]), now);
        assert_eq!(app.message().as_deref(), Some("! one"), "it came back");
    }

    #[test]
    fn a_snapshot_reply_is_kept_and_reported() {
        let mut app = App::default();
        let reply = ServerMessage::Accepted {
            id: 1,
            update: 1,
            payload: Some(Payload::Snapshot("text".to_string())),
        };

        let effect = app.server(reply, Instant::now());
        assert_eq!(effect.action, Some(Action::Save("text".to_string())));

        app.saved(Ok(PathBuf::from("/x/y.snapshot")));
        assert_eq!(app.message().as_deref(), Some("saved /x/y.snapshot"));
        app.saved(Err(io::Error::other("disk full")));
        assert_eq!(
            app.message().as_deref(),
            Some("snapshot not saved: disk full")
        );
    }

    #[test]
    fn a_lost_connection_is_reopened_and_an_ended_session_is_not() {
        let mut app = App::default();
        let welcome = ServerMessage::Welcome {
            protocol: PROTOCOL_VERSION,
            session: "s".to_string(),
        };
        assert!(matches!(
            request(app.server(welcome, Instant::now())),
            ClientMessage::Levels { .. }
        ));

        assert_eq!(app.closed().action, Some(Action::Reconnect));
        // The new connection closes without a welcome.
        assert_eq!(app.closed().action, Some(Action::Exit(Exit::SessionEnded)));
    }
}
