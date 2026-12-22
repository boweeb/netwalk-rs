//! Draws the whole screen from the frontend's state, and says where each part
//! is, so that the mouse can find it.

use crate::app::App;
use crate::board::{self, Highlights};
use crate::controls::{BUTTONS, Command};
use crate::screens;
use crate::status;
use netwalk_protocol::Status;
use ratatui::Frame;
use ratatui::layout::{Position, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::Line;
use ratatui::widgets::Paragraph;
use std::time::Instant;

/// The game, the selected cell, and any message.
const STATUS_ROWS: u16 = 3;

/// The parts of the screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Panels {
    pub(crate) board: Rect,
    pub(crate) status: Rect,
    pub(crate) footer: Rect,
}

/// Divides the screen. The footer's height depends only on the width, so that
/// the board does not move when a button appears or changes its label.
pub(crate) fn panels(area: Rect) -> Panels {
    let labels = BUTTONS.iter().map(|&command| widest(command));
    let rows = flow(labels, area.width)
        .last()
        .map_or(0, |&(_, row)| row + 1);
    let footer = rows.min(area.height);
    let status = STATUS_ROWS.min(area.height - footer);
    let board = area.height - footer - status;
    let strip = |y: u16, height: u16| Rect { y, height, ..area };
    Panels {
        board: strip(area.y, board),
        status: strip(area.y + board, status),
        footer: strip(area.y + board + status, footer),
    }
}

/// Where each label starts, wrapping at `width`, with a space between.
fn flow(labels: impl Iterator<Item = &'static str>, width: u16) -> Vec<(u16, u16)> {
    let (mut column, mut row) = (0u16, 0u16);
    labels
        .map(|label| {
            let length = columns(label);
            if column > 0 && column.saturating_add(length) > width {
                (column, row) = (0, row + 1);
            }
            let start = (column, row);
            column = column.saturating_add(length + 1);
            start
        })
        .collect()
}

/// How wide a button is. Labels are plain ASCII.
fn columns(label: &str) -> u16 {
    u16::try_from(label.len()).unwrap_or(u16::MAX)
}

/// The longest label a button ever has.
fn widest(command: Command) -> &'static str {
    match command {
        Command::NewGame => " n new ",
        Command::Scores => " H scores ",
        Command::Help => " ? help ",
        Command::Undo => " u undo ",
        Command::Pause => " p resume ",
        Command::SwitchSize => " z size ",
        Command::LockTentative => " L lock tentative ",
        Command::ClearTentative => " T clear tentative ",
        Command::ClearMarks => " X clear marks ",
        Command::Snapshot => " s snapshot ",
        Command::Record => " r stop recording ",
        Command::Quit => " q quit ",
        Command::Escape => " Esc dismiss ",
        // These have a button only on a screen, which labels its own.
        Command::Enter
        | Command::Yes
        | Command::Select(_)
        | Command::Scroll(_)
        | Command::RotateLeft
        | Command::RotateRight
        | Command::ToggleLock
        | Command::ToggleTentative
        | Command::CycleMark => "",
    }
}

/// A button's label now, or `None` while it has nothing to do.
fn label(app: &App, command: Command) -> Option<&'static str> {
    let update = app.update();
    Some(match command {
        Command::Pause if app.status() != Status::Paused => " p pause ",
        Command::Record if !update.is_some_and(|update| update.recording) => " r record ",
        Command::Escape if app.status() == Status::Generating => " Esc cancel ",
        Command::Escape if app.message().is_none() => return None,
        command => widest(command),
    })
}

/// The footer's buttons now: the open screen's, or the game's.
fn offered(app: &App) -> Vec<(Command, &'static str)> {
    match app.overlay() {
        Some(overlay) => screens::buttons(overlay),
        None => BUTTONS
            .iter()
            .filter_map(|&command| label(app, command).map(|label| (command, label)))
            .collect(),
    }
}

/// The screen space a screen is drawn in: the board's.
pub(crate) fn screen_area(area: Rect) -> Rect {
    panels(area).board
}

/// The buttons on screen and where each one is.
pub(crate) fn buttons(app: &App, area: Rect) -> Vec<(Rect, Command, &'static str)> {
    let footer = panels(area).footer;
    let shown = offered(app);
    let places = flow(shown.iter().map(|&(_, label)| label), footer.width);
    shown
        .into_iter()
        .zip(places)
        .map(|((command, label), (column, row))| {
            let place = Rect::new(footer.x + column, footer.y + row, columns(label), 1);
            (place.intersection(footer), command, label)
        })
        .collect()
}

/// The button at this screen position.
pub(crate) fn button_at(app: &App, area: Rect, position: Position) -> Option<Command> {
    buttons(app, area)
        .into_iter()
        .find(|(place, ..)| place.contains(position))
        .map(|(_, command, _)| command)
}

pub(crate) fn draw(app: &App, frame: &mut Frame<'_>, now: Instant) {
    let area = frame.area();
    let view = app.update().and_then(|update| update.board.as_ref());
    if app.overlay().is_some() {
        screens::draw(app, screen_area(area), frame.buffer_mut());
    } else if let Some((view, viewport)) = view.zip(app.viewport(area)) {
        let hinted = board::counterparts(view, app.cursor.selected);
        let pulsing = app.pulses.lit(view, now);
        let highlights = Highlights {
            selected: Some(app.cursor.selected),
            hinted: &hinted,
            pulsing: &pulsing,
        };
        board::draw(view, &viewport, highlights, app.theme, frame.buffer_mut());
    }
    let lines = vec![
        Line::raw(status::game(app, app.elapsed(now))),
        // A screen hides the board, so there is no cell to describe.
        Line::raw(
            status::selection(app)
                .filter(|_| app.overlay().is_none())
                .unwrap_or_default(),
        ),
        Line::styled(
            app.message().unwrap_or_default(),
            Style::new().add_modifier(Modifier::BOLD),
        ),
    ];
    frame.render_widget(Paragraph::new(lines), panels(area).status);
    let reversed = Style::new().add_modifier(Modifier::REVERSED);
    for (place, _, label) in buttons(app, area) {
        frame.render_widget(Line::styled(label, reversed), place);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use netwalk_protocol::{BoardView, Cell, ServerMessage, Update};
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    fn screen(app: &App, width: u16, height: u16) -> Vec<String> {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal
            .draw(|frame| draw(app, frame, Instant::now()))
            .unwrap();
        let buffer = terminal.backend().buffer().clone();
        buffer
            .content()
            .chunks(usize::from(width).max(1))
            .map(|row| {
                let text: String = row.iter().map(ratatui::buffer::Cell::symbol).collect();
                text.trim_end().to_string()
            })
            .collect()
    }

    #[test]
    fn the_screen_shows_the_board_the_status_and_the_buttons() {
        let mut app = App::default();
        app.resize(80, 10);
        let update = Update {
            status: Status::Playing,
            board: Some(BoardView {
                wrap: false,
                server: Cell { x: 1, y: 0 },
                pieces: vec!["╶┬╴".to_string()],
                live: vec!["###".to_string()],
                marks: vec!["...".to_string()],
            }),
            moves: Some(1),
            elapsed_ms: Some(61_000),
            par: Some(7),
            warnings: vec!["scores are not being saved".to_string()],
            ..Update::default()
        };
        app.server(ServerMessage::Update(Box::new(update)), Instant::now());

        let shown = screen(&app, 80, 10);

        assert_eq!(
            shown[4..],
            [
                "1:01 · 1 move · par 7",
                "1,0: server, tee, open east, south, and west · live · unmarked",
                "! scores are not being saved",
                " n new   u undo   p pause   z size   L lock tentative   T clear tentative",
                " X clear marks   s snapshot   r record   H scores   ? help   q quit",
                " Esc dismiss",
            ]
        );
        assert!(
            shown[..4].iter().any(|row| row.contains('\u{f048b}')),
            "{shown:?}"
        );
    }

    #[test]
    fn a_tiny_terminal_is_still_divided() {
        for (width, height) in [(0, 0), (1, 1), (5, 3), (80, 4)] {
            let parts = panels(Rect::new(0, 0, width, height));
            assert_eq!(
                parts.board.height + parts.status.height + parts.footer.height,
                height
            );
            let _ = screen(&App::default(), width, height);
        }
    }
}
