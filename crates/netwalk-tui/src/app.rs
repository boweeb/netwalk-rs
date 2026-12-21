//! What the frontend knows, and what each message does to it.
//!
//! Nothing here touches the terminal or the session, so tests drive it with
//! messages and look at what comes back.

use crate::Exit;
use crate::board::{self, At, Size, Viewport};
use crate::controls::{self, Command, Direction};
use crate::theme::Theme;
use crate::view;
use netwalk_protocol::{
    BoardView, Cell, ClientMessage, PROTOCOL_VERSION, Rejection, Role, ServerMessage, Status,
    Update,
};
use ratatui::crossterm::event::{Event, KeyEventKind};
use ratatui::layout::Rect;
use std::time::{Duration, Instant};

/// Something the loop must do.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Action {
    Send(ClientMessage),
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
    /// The session has welcomed the present connection.
    welcomed: bool,
    /// The identifier of the latest request.
    requests: u64,
    /// The identifier of the quit request still unanswered.
    quitting: Option<u64>,
    pub(crate) theme: Theme,
    /// The whole terminal.
    area: Rect,
    pub(crate) cursor: Cursor,
    board: Option<Identity>,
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

    fn run(&mut self, command: Command) -> Effect {
        match command {
            Command::Select(direction) => self.step(direction),
            Command::SwitchSize => self.switch_size(),
            Command::Quit => self.quit(),
        }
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
        let (x, y) = self.cursor.selected;
        self.cursor.selected = match direction {
            Direction::Up => (x, along(y, false, height)),
            Direction::Down => (x, along(y, true, height)),
            Direction::Left => (along(x, false, width), y),
            Direction::Right => (along(x, true, width), y),
        };
        self.follow();
        Effect::REDRAW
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

    pub(crate) fn message(&self) -> Option<&str> {
        self.notice.as_deref()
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
    }

    /// How long until the visible clock changes, if it is going to.
    pub(crate) fn next_tick(&self, now: Instant) -> Option<Duration> {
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
    pub(crate) fn tick(&self, now: Instant) -> Effect {
        let seconds = self.elapsed(now).map(|elapsed| elapsed.as_secs());
        Effect {
            redraw: seconds != self.shown_seconds,
            action: None,
        }
    }

    pub(crate) fn input(&mut self, event: &Event) -> Effect {
        match event {
            Event::Key(key) if key.kind != KeyEventKind::Release => {
                controls::command(*key).map_or(Effect::NONE, |command| self.run(command))
            }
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
                Effect::NONE
            }
            ServerMessage::Rejected { reason, .. } => Effect::action(Action::Reject(reason)),
            ServerMessage::Accepted { id, .. } if self.quitting == Some(id) => {
                Effect::action(Action::Exit(Exit::Quit))
            }
            ServerMessage::Accepted { .. } => Effect::NONE,
            ServerMessage::Refused { id, refusal } => {
                if self.quitting == Some(id) {
                    self.quitting = None;
                }
                self.notice(format!("refused: {refusal:?}"));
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
        let started = update.board.as_ref().and_then(|board| {
            let identity = identity(&update, board);
            (self.board.as_ref() != Some(&identity)).then_some((identity, board.server))
        });
        // Only a board that was not there before is scrolled to the
        // selection, so that an update leaves a wheel scroll alone.
        let appeared =
            update.board.is_some() && self.update().is_none_or(|old| old.board.is_none());
        self.update = Some((update, now));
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
            redraw: !same || seconds != self.shown_seconds,
            action: None,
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
    use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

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
        let effect = app.input(&key(KeyCode::Char('q')));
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
            app.input(&interrupt).action,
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
        app.input(&key(code))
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
        // The board gets 30 columns by 7 rows.
        app.resize(30, 10);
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

    #[test]
    fn a_lost_connection_is_reopened_and_an_ended_session_is_not() {
        let mut app = App::default();
        let welcome = ServerMessage::Welcome {
            protocol: PROTOCOL_VERSION,
            session: "s".to_string(),
        };
        app.server(welcome, Instant::now());

        assert_eq!(app.closed().action, Some(Action::Reconnect));
        // The new connection closes without a welcome.
        assert_eq!(app.closed().action, Some(Action::Exit(Exit::SessionEnded)));
    }
}
