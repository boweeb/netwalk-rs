//! What the frontend knows, and what each message does to it.
//!
//! Nothing here touches the terminal or the session, so tests drive it with
//! messages and look at what comes back.

use crate::Exit;
use netwalk_protocol::{
    ClientMessage, PROTOCOL_VERSION, Rejection, Role, ServerMessage, Status, Update,
};
use ratatui::crossterm::event::{Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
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
}

impl App {
    /// The first message of every connection.
    pub(crate) const fn greeting() -> ClientMessage {
        ClientMessage::Hello {
            protocol: PROTOCOL_VERSION,
            role: Role::Interactive,
        }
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
            Event::Key(key) if key.kind != KeyEventKind::Release => self.key(*key),
            Event::Resize(..) => Effect::REDRAW,
            _ => Effect::NONE,
        }
    }

    fn key(&mut self, key: KeyEvent) -> Effect {
        // Raw mode turns Ctrl-C into a key, so it has to be honored here.
        let interrupt = key.code == KeyCode::Char('c') && key.modifiers == KeyModifiers::CONTROL;
        if interrupt || key.code == KeyCode::Char('q') {
            return self.quit();
        }
        Effect::NONE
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
        self.update = Some((update, now));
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
