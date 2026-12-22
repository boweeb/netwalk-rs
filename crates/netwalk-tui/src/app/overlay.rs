//! The screens drawn over the board, and what keys and clicks do on them.

use super::{Action, App, Effect};
use crate::controls::{Command, Direction};
use crate::screens;
use crate::view;
use netwalk_protocol::{ClientMessage, ScoreEntry, StartSource, Status};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEventKind};
use ratatui::layout::Position;
use std::io;
use std::time::Instant;

/// The most that can be typed or pasted into a field.
const MAX_ENTRY: usize = 1024;

/// What the player is typing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    PuzzleCode,
    SnapshotFile,
}

/// A screen over the board. At most one is open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Overlay {
    /// Choosing what to start: a level, or one of the two fields.
    Choose {
        selected: usize,
    },
    /// Typing a puzzle code or the path of a snapshot.
    Entry {
        kind: Kind,
        text: String,
    },
    /// Asking before an unfinished game is replaced.
    Replace(StartSource),
    /// Asking before quitting without saving.
    Discard,
    /// How the game just won went.
    Results,
    /// A level's high scores. No entries means that they have not arrived.
    Scores {
        level: usize,
        request: u64,
        entries: Option<Vec<ScoreEntry>>,
    },
    Help,
}

impl App {
    pub(crate) fn overlay(&self) -> Option<&Overlay> {
        self.overlay.as_ref()
    }

    pub(crate) fn levels(&self) -> &[netwalk_protocol::LevelInfo] {
        &self.levels
    }

    pub(super) fn show(&mut self, overlay: Overlay) -> Effect {
        self.overlay = Some(overlay);
        Effect::REDRAW
    }

    fn close(&mut self) -> Effect {
        self.overlay = None;
        // The board may have changed or the terminal been resized meanwhile.
        self.follow();
        Effect::REDRAW
    }

    /// Opens the list to start from, at the level being played.
    pub(super) fn choose(&mut self) -> Effect {
        let selected = self.current_level().unwrap_or(0);
        self.show(Overlay::Choose { selected })
    }

    /// Where the game's level is in the list.
    fn current_level(&self) -> Option<usize> {
        let id = &self.update()?.level.as_ref()?.id;
        self.levels.iter().position(|level| &level.id == id)
    }

    pub(super) fn show_scores(&mut self) -> Effect {
        self.scores_of(self.current_level().unwrap_or(0))
    }

    /// Asks for a level's table and shows it as empty until it arrives.
    fn scores_of(&mut self, level: usize) -> Effect {
        let Some(id) = self.levels.get(level).map(|level| level.id.clone()) else {
            return Effect::NONE;
        };
        let request = self.next_id();
        self.overlay = Some(Overlay::Scores {
            level,
            request,
            entries: None,
        });
        Effect {
            redraw: true,
            action: Some(Action::Send(ClientMessage::Scores {
                id: request,
                level: id,
            })),
        }
    }

    /// Closes the high score screen when its table will not arrive: the one
    /// asked for by `id`, or any still waiting. Says whether it did.
    pub(super) fn abandon_scores(&mut self, id: Option<u64>) -> bool {
        let waiting = matches!(
            &self.overlay,
            Some(Overlay::Scores { request, entries: None, .. })
                if id.is_none_or(|id| id == *request)
        );
        if waiting {
            self.close();
        }
        waiting
    }

    pub(super) fn scored(&mut self, id: u64, scores: Vec<ScoreEntry>) -> Effect {
        match &mut self.overlay {
            Some(Overlay::Scores {
                request, entries, ..
            }) if *request == id => {
                *entries = Some(scores);
                Effect::REDRAW
            }
            // The player has moved on.
            _ => Effect::NONE,
        }
    }

    /// Asks to start a game. The session refuses when that would lose one.
    fn start(&mut self, source: StartSource, discard: bool) -> Effect {
        let message = self.start_message(source, discard);
        let mut effect = self.close();
        effect.action = Some(Action::Send(message));
        effect
    }

    pub(super) fn start_message(&mut self, source: StartSource, discard: bool) -> ClientMessage {
        let id = self.next_id();
        self.starting = Some((id, source.clone()));
        ClientMessage::Start {
            id,
            source,
            discard,
        }
    }

    /// The source of the start request with this identifier, which is now
    /// answered.
    pub(super) fn start_answered(&mut self, id: u64) -> Option<StartSource> {
        self.starting
            .take_if(|(starting, _)| *starting == id)
            .map(|(_, source)| source)
    }

    /// Takes what was read from a snapshot file, and says what to send.
    pub(crate) fn loaded(&mut self, result: io::Result<String>) -> Option<ClientMessage> {
        match result {
            Ok(text) => Some(self.start_message(StartSource::Snapshot(text), false)),
            Err(error) => {
                self.notice(format!("snapshot not read: {error}"));
                if self.status() == Status::NoGame {
                    self.choose();
                }
                None
            }
        }
    }

    /// Opens or closes screens as the session's state moves on. Says whether
    /// it did either.
    pub(super) fn follow_status(
        &mut self,
        before: Option<Status>,
        now: Status,
        at: Instant,
    ) -> bool {
        if before == Some(now) {
            return false;
        }
        if now != Status::Won {
            self.pulses.clear();
            self.results_due = false;
        }
        match now {
            // Nothing to play, so offer something.
            Status::NoGame if self.starting.is_none() => {
                self.choose();
                true
            }
            // A pulse crosses the board first, and then the results cover it.
            Status::Won => {
                self.overlay = None;
                self.pulses.launch(at);
                self.results_due = true;
                true
            }
            _ if self.overlay == Some(Overlay::Results) => {
                self.close();
                true
            }
            _ => false,
        }
    }

    /// What a command means while a screen is open.
    pub(super) fn on_overlay(&mut self, command: Command) -> Effect {
        match command {
            Command::Quit => return self.quit(),
            Command::Escape => return self.close(),
            _ => {}
        }
        let Some(overlay) = self.overlay.clone() else {
            return Effect::NONE;
        };
        match (overlay, command) {
            (Overlay::Choose { selected }, Command::Select(Direction::Up)) => {
                let selected = selected.saturating_sub(1);
                self.show(Overlay::Choose { selected })
            }
            (Overlay::Choose { selected }, Command::Select(Direction::Down)) => {
                // The two fields follow the levels.
                let selected = (selected + 1).min(self.levels.len() + 1);
                self.show(Overlay::Choose { selected })
            }
            (Overlay::Choose { selected }, Command::Enter) => self.pick(selected),
            (Overlay::Replace(source), Command::Yes) => self.start(source, true),
            // "n" is otherwise a new game.
            (Overlay::Replace(_) | Overlay::Discard, Command::NewGame)
            | (Overlay::Results, Command::Enter) => self.close(),
            (Overlay::Discard, Command::Yes) => {
                self.overlay = None;
                let id = self.next_id();
                self.quitting = Some(id);
                Effect {
                    redraw: true,
                    action: Some(Action::Send(ClientMessage::Quit { id, discard: true })),
                }
            }
            (Overlay::Results, Command::NewGame) => self.choose(),
            (Overlay::Results, Command::Scores) => self.show_scores(),
            (Overlay::Scores { level, .. }, Command::Select(Direction::Left)) => {
                self.scores_of(level.saturating_sub(1))
            }
            (Overlay::Scores { level, .. }, Command::Select(Direction::Right)) => {
                let last = self.levels.len().saturating_sub(1);
                self.scores_of((level + 1).min(last))
            }
            _ => Effect::NONE,
        }
    }

    /// Takes the row of the list that was chosen.
    fn pick(&mut self, row: usize) -> Effect {
        if let Some(level) = self.levels.get(row) {
            let source = StartSource::Level(level.id.clone());
            return self.start(source, false);
        }
        let kind = match row - self.levels.len() {
            0 => Kind::PuzzleCode,
            _ => Kind::SnapshotFile,
        };
        self.show(Overlay::Entry {
            kind,
            text: String::new(),
        })
    }

    /// A key while typing, when letters are text and not commands.
    pub(super) fn type_key(&mut self, key: KeyEvent, now: Instant) -> Effect {
        if key
            .modifiers
            .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
        {
            // Only Ctrl-C means anything, and it must still quit.
            return crate::controls::command(key)
                .map_or(Effect::NONE, |command| self.run(command, now));
        }
        self.notice = None;
        let Some(Overlay::Entry { kind, text }) = &mut self.overlay else {
            return Effect::NONE;
        };
        match key.code {
            KeyCode::Char(character) if text.len() < MAX_ENTRY => text.push(character),
            KeyCode::Backspace => {
                text.pop();
            }
            KeyCode::Enter => {
                let (kind, text) = (*kind, text.trim().to_string());
                return self.submit(kind, text);
            }
            KeyCode::Esc => return self.choose(),
            _ => return Effect::NONE,
        }
        Effect::REDRAW
    }

    fn submit(&mut self, kind: Kind, text: String) -> Effect {
        if text.is_empty() {
            return Effect::NONE;
        }
        match kind {
            Kind::PuzzleCode => self.start(StartSource::Puzzle(text), false),
            Kind::SnapshotFile => {
                let mut effect = self.close();
                effect.action = Some(Action::Load(text));
                effect
            }
        }
    }

    /// Pointing selects a row of the list, and a click takes it.
    pub(super) fn overlay_mouse(
        &mut self,
        kind: MouseEventKind,
        position: Position,
        now: Instant,
    ) -> Effect {
        if kind == MouseEventKind::Down(MouseButton::Left)
            && let Some(command) = view::button_at(self, self.area, position)
        {
            // While typing, the buttons stand for their keys.
            return match (&self.overlay, command) {
                (Some(Overlay::Entry { .. }), Command::Enter) => {
                    self.type_key(KeyEvent::from(KeyCode::Enter), now)
                }
                (Some(Overlay::Entry { .. }), Command::Escape) => {
                    self.type_key(KeyEvent::from(KeyCode::Esc), now)
                }
                _ => self.run(command, now),
            };
        }
        let Some(Overlay::Choose { selected }) = self.overlay else {
            return Effect::NONE;
        };
        let Some(row) = screens::item_at(self, view::screen_area(self.area), position) else {
            return Effect::NONE;
        };
        match kind {
            MouseEventKind::Down(MouseButton::Left) => {
                self.notice = None;
                self.pick(row)
            }
            MouseEventKind::Moved if row != selected => {
                self.show(Overlay::Choose { selected: row })
            }
            _ => Effect::NONE,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use netwalk_protocol::{
        BoardView, Cell, GameResult, LevelInfo, LevelRef, Payload, Refusal, Rules, ServerMessage,
        ServerPlacement, Update,
    };
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use ratatui::crossterm::event::{Event, MouseEvent};
    use std::time::Duration;

    fn level(id: &str, name: &str) -> LevelInfo {
        LevelInfo {
            id: id.to_string(),
            name: name.to_string(),
            description: format!("The {name} level"),
            rules: Rules {
                width: 5,
                height: 5,
                wrap: false,
                four_way_tiles: true,
                four_way_server: true,
                server: ServerPlacement::Centered,
                unique: true,
                empty_cells: false,
            },
        }
    }

    fn send(app: &mut App, message: ServerMessage) -> Effect {
        app.server(message, Instant::now())
    }

    fn state(app: &mut App, update: Update) -> Effect {
        send(app, ServerMessage::Update(Box::new(update)))
    }

    fn accepted(app: &mut App, id: u64, payload: Option<Payload>) -> Effect {
        send(
            app,
            ServerMessage::Accepted {
                id,
                update: 1,
                payload,
            },
        )
    }

    fn refused(app: &mut App, id: u64, refusal: Refusal) -> Effect {
        send(app, ServerMessage::Refused { id, refusal })
    }

    /// A connected app that knows two levels.
    fn app() -> App {
        let mut app = App::default();
        app.resize(80, 24);
        let levels = vec![level("newbie", "Newbie"), level("normal", "Normal")];
        accepted(&mut app, 0, Some(Payload::Levels(levels)));
        app
    }

    fn playing(status: Status) -> Update {
        Update {
            status,
            board: Some(BoardView {
                wrap: false,
                server: Cell { x: 1, y: 0 },
                pieces: vec!["╶┬╴".to_string()],
                live: vec!["###".to_string()],
                marks: vec!["...".to_string()],
            }),
            level: Some(LevelRef {
                id: "normal".to_string(),
                name: "Normal".to_string(),
            }),
            ..Update::default()
        }
    }

    fn press(app: &mut App, code: KeyCode) -> Effect {
        app.input(&Event::Key(KeyEvent::from(code)), Instant::now())
    }

    fn sent(effect: Effect) -> ClientMessage {
        match effect.action {
            Some(Action::Send(message)) => message,
            other => panic!("expected a request, not {other:?}"),
        }
    }

    fn screen(app: &App) -> Vec<String> {
        let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
        terminal
            .draw(|frame| view::draw(app, frame, Instant::now()))
            .unwrap();
        let buffer = terminal.backend().buffer().clone();
        buffer
            .content()
            .chunks(80)
            .map(|row| {
                let text: String = row.iter().map(ratatui::buffer::Cell::symbol).collect();
                text.trim_end().to_string()
            })
            .collect()
    }

    /// Clicks the first place this text is drawn.
    fn click(app: &mut App, text: &str) -> Effect {
        let shown = screen(app);
        let (row, line) = shown
            .iter()
            .enumerate()
            .find(|(_, line)| line.contains(text))
            .unwrap_or_else(|| panic!("no {text:?} in {shown:#?}"));
        let column = line[..line.find(text).unwrap()].chars().count();
        let press = Event::Mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: u16::try_from(column).unwrap(),
            row: u16::try_from(row).unwrap(),
            modifiers: KeyModifiers::NONE,
        });
        app.input(&press, Instant::now())
    }

    fn finish_pulses(app: &mut App) {
        // As the loop does after a launch.
        app.drawn(Instant::now());
        let later = Instant::now() + Duration::from_secs(60);
        assert!(app.tick(later).redraw);
        app.drawn(later);
        assert_eq!(app.next_tick(later), None, "nothing is moving");
    }

    fn start(source: StartSource, discard: bool, id: u64) -> ClientMessage {
        ClientMessage::Start {
            id,
            source,
            discard,
        }
    }

    fn newbie() -> StartSource {
        StartSource::Level("newbie".to_string())
    }

    #[test]
    fn without_a_game_the_levels_are_offered() {
        let mut app = app();
        state(&mut app, Update::default());

        assert_eq!(
            screen(&app)[..6],
            [
                "New game",
                "> Newbie  5×5",
                "  Normal  5×5",
                "  Puzzle code…",
                "  Snapshot file…",
                "The Newbie level",
            ]
        );
        assert_eq!(
            sent(press(&mut app, KeyCode::Enter)),
            start(newbie(), false, 1)
        );
        assert_eq!(app.overlay(), None);
    }

    #[test]
    fn a_level_can_be_chosen_by_key_or_by_click() {
        let normal = StartSource::Level("normal".to_string());
        let mut app = app();
        state(&mut app, playing(Status::Playing));

        press(&mut app, KeyCode::Char('n'));
        // The list opens at the level being played.
        assert_eq!(app.overlay(), Some(&Overlay::Choose { selected: 1 }));
        assert_eq!(
            sent(press(&mut app, KeyCode::Enter)),
            start(normal.clone(), false, 1)
        );

        click(&mut app, " n new ");
        assert_eq!(
            sent(click(&mut app, "Normal  5×5")),
            start(normal, false, 2)
        );
    }

    #[test]
    fn replacing_an_unfinished_game_asks_first() {
        let mut app = app();
        state(&mut app, playing(Status::Playing));
        for agree in [false, true] {
            press(&mut app, KeyCode::Char('n'));
            press(&mut app, KeyCode::Up);
            let ClientMessage::Start { id, .. } = sent(press(&mut app, KeyCode::Enter)) else {
                panic!("not a start");
            };
            refused(&mut app, id, Refusal::UnfinishedGame);
            assert_eq!(screen(&app)[0], "Replace the unfinished game?");
            if agree {
                let effect = click(&mut app, " y yes ");
                assert_eq!(sent(effect), start(newbie(), true, id + 1));
            } else {
                assert_eq!(press(&mut app, KeyCode::Char('n')).action, None);
            }
            assert_eq!(app.overlay(), None);
        }
    }

    #[test]
    fn a_puzzle_code_is_typed_with_any_letter() {
        let mut app = app();
        state(&mut app, Update::default());
        for _ in 0..2 {
            press(&mut app, KeyCode::Down);
        }
        press(&mut app, KeyCode::Enter);

        for character in " nqx".chars() {
            assert_eq!(press(&mut app, KeyCode::Char(character)).action, None);
        }
        press(&mut app, KeyCode::Backspace);
        let effect = click(&mut app, " Enter start ");

        let code = StartSource::Puzzle("nq".to_string());
        assert_eq!(sent(effect), start(code, false, 1));
    }

    #[test]
    fn a_snapshot_file_is_read_and_then_started() {
        let mut app = app();
        state(&mut app, Update::default());
        click(&mut app, "Snapshot file…");
        for character in "a.snapshot".chars() {
            press(&mut app, KeyCode::Char(character));
        }

        let effect = press(&mut app, KeyCode::Enter);
        assert_eq!(effect.action, Some(Action::Load("a.snapshot".to_string())));
        let message = app.loaded(Ok("text".to_string()));
        let source = StartSource::Snapshot("text".to_string());
        assert_eq!(message, Some(start(source, false, 1)));

        assert_eq!(app.loaded(Err(io::Error::other("gone"))), None);
        assert_eq!(app.message().as_deref(), Some("snapshot not read: gone"));
    }

    #[test]
    fn a_table_that_will_not_arrive_closes_its_screen() {
        let mut app = app();
        state(&mut app, playing(Status::Playing));
        press(&mut app, KeyCode::Char('H'));
        let why = Refusal::Failed {
            message: "bad file".to_string(),
        };
        refused(&mut app, 1, why);
        assert_eq!(app.overlay(), None);
        assert_eq!(app.message().as_deref(), Some("bad file"));

        press(&mut app, KeyCode::Char('H'));
        send(
            &mut app,
            ServerMessage::Welcome {
                protocol: netwalk_protocol::PROTOCOL_VERSION,
                session: "s".to_string(),
            },
        );
        app.closed();
        assert_eq!(app.overlay(), None);
    }

    #[test]
    fn a_snapshot_that_cannot_be_read_offers_the_list_again() {
        let mut app = app();
        state(&mut app, Update::default());
        click(&mut app, "Snapshot file…");
        press(&mut app, KeyCode::Char('x'));
        press(&mut app, KeyCode::Enter);

        app.loaded(Err(io::Error::other("gone")));

        assert_eq!(app.overlay(), Some(&Overlay::Choose { selected: 0 }));
    }

    #[test]
    fn a_failed_generation_shows_why_and_offers_the_levels_again() {
        let mut app = app();
        state(&mut app, Update::default());
        press(&mut app, KeyCode::Enter);
        state(
            &mut app,
            Update {
                status: Status::Generating,
                ..Update::default()
            },
        );
        assert_eq!(app.overlay(), None);
        assert!(screen(&app).iter().any(|row| row.contains("Generating")));

        let failed = Refusal::Failed {
            message: "out of attempts".to_string(),
        };
        refused(&mut app, 1, failed);
        state(&mut app, Update::default());

        assert_eq!(app.overlay(), Some(&Overlay::Choose { selected: 0 }));
        assert_eq!(app.message().as_deref(), Some("out of attempts"));
    }

    #[test]
    fn a_game_that_cannot_be_saved_can_be_discarded() {
        let mut app = app();
        state(&mut app, playing(Status::Playing));
        let ClientMessage::Quit { id, .. } = sent(press(&mut app, KeyCode::Char('q'))) else {
            panic!("not a quit");
        };
        let why = Refusal::Failed {
            message: "disk full".to_string(),
        };
        refused(&mut app, id, why);
        assert_eq!(screen(&app)[0], "Quit without saving?");
        assert_eq!(app.message().as_deref(), Some("not quitting: disk full"));

        let effect = press(&mut app, KeyCode::Char('y'));
        let next = id + 1;
        assert_eq!(
            sent(effect),
            ClientMessage::Quit {
                id: next,
                discard: true
            }
        );
        assert_eq!(
            accepted(&mut app, next, None).action,
            Some(Action::Exit(crate::Exit::Quit))
        );
    }

    #[test]
    fn a_win_shows_how_it_went() {
        let mut app = app();
        state(&mut app, playing(Status::Playing));
        let won = Update {
            elapsed_ms: Some(62_000),
            moves: Some(9),
            par: Some(8),
            puzzle: Some("ABCD".to_string()),
            result: Some(GameResult {
                score: Some(960),
                efficiency_thousandths: Some(888),
                speed_thousandths: Some(1_205),
                rank: None,
            }),
            ..playing(Status::Won)
        };
        state(&mut app, won.clone());
        // The pulse has the board to itself first.
        assert_eq!(app.overlay(), None);
        finish_pulses(&mut app);

        assert_eq!(
            screen(&app)[..9],
            [
                "Solved!",
                "Time        1:02",
                "Moves       9",
                "Par         8",
                "Score       960",
                "Efficiency  0.88",
                "Speed       1.20",
                "Puzzle      ABCD",
                "",
            ]
        );
        press(&mut app, KeyCode::Esc);
        assert_eq!(app.overlay(), None);
        // The same state again does not bring it back.
        state(&mut app, won);
        assert_eq!(app.overlay(), None);
    }

    #[test]
    fn selecting_a_piece_of_a_won_board_launches_a_pulse() {
        let mut app = app();
        state(&mut app, playing(Status::Playing));
        state(&mut app, playing(Status::Won));
        finish_pulses(&mut app);
        press(&mut app, KeyCode::Enter);
        assert_eq!(app.overlay(), None);

        for code in [KeyCode::Enter, KeyCode::Char(' ')] {
            assert_eq!(press(&mut app, code), Effect::REDRAW);
            assert!(app.next_tick(Instant::now()).is_some(), "{code:?}");
            app.pulses.clear();
        }
        // The results do not come back by themselves.
        press(&mut app, KeyCode::Enter);
        finish_pulses(&mut app);
        assert_eq!(app.overlay(), None);
    }

    #[test]
    fn opening_a_screen_during_the_pulse_drops_the_results() {
        let mut app = app();
        state(&mut app, playing(Status::Playing));
        state(&mut app, playing(Status::Won));

        press(&mut app, KeyCode::Char('?'));

        assert_eq!(app.next_tick(Instant::now()), None);
        press(&mut app, KeyCode::Esc);
        app.tick(Instant::now());
        assert_eq!(app.overlay(), None);
    }

    #[test]
    fn high_scores_are_listed_for_each_level() {
        let mut app = app();
        state(&mut app, playing(Status::Playing));
        let asked = |level: &str, id| ClientMessage::Scores {
            id,
            level: level.to_string(),
        };

        assert_eq!(
            sent(press(&mut app, KeyCode::Char('H'))),
            asked("normal", 1)
        );
        assert_eq!(sent(click(&mut app, " < level ")), asked("newbie", 2));
        let entry = ScoreEntry {
            name: "ann".to_string(),
            score: 1_200,
            time_ms: 61_000,
            moves: 7,
            par: 8,
            puzzle: "ABCD".to_string(),
            date: "2026-12-21".to_string(),
        };
        // A late answer for the level left behind changes nothing.
        accepted(&mut app, 1, Some(Payload::Scores(Vec::new())));
        assert_eq!(screen(&app)[1], "Loading");
        accepted(&mut app, 2, Some(Payload::Scores(vec![entry])));

        assert_eq!(
            screen(&app)[..3],
            [
                "High scores: Newbie",
                "    name              score    time  moves  par  date",
                " 1  ann                1200    1:01      7    8  2026-12-21",
            ]
        );
    }

    #[test]
    fn help_lists_the_controls_and_closes() {
        let mut app = app();
        state(&mut app, playing(Status::Playing));

        click(&mut app, " ? help ");
        let shown = screen(&app);
        assert!(shown.iter().any(|row| row.ends_with("save and quit")));
        // The hidden board takes no clicks.
        assert_eq!(click(&mut app, "arrows").action, None);
        click(&mut app, " Esc close");
        assert_eq!(app.overlay(), None);
    }

    #[test]
    fn the_game_the_host_asked_for_replaces_only_with_consent() {
        let mut app = app();
        app.start_with(Some(newbie()));

        let effect = state(&mut app, playing(Status::Paused));
        assert_eq!(sent(effect), start(newbie(), false, 1));
        assert_eq!(state(&mut app, playing(Status::Paused)).action, None);
        refused(&mut app, 1, Refusal::UnfinishedGame);

        assert_eq!(app.overlay(), Some(&Overlay::Replace(newbie())));
    }

    #[test]
    fn a_refused_start_without_a_game_offers_the_levels() {
        let mut app = app();
        app.start_with(Some(newbie()));
        state(&mut app, Update::default());
        assert_eq!(app.overlay(), None);

        let why = Refusal::Invalid {
            message: "no".to_string(),
        };
        refused(&mut app, 1, why);

        assert_eq!(app.overlay(), Some(&Overlay::Choose { selected: 0 }));
        assert_eq!(app.message().as_deref(), Some("no"));
    }
}
