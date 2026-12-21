//! Draws the whole screen from the frontend's state.

use crate::app::App;
use crate::board::{self, Highlights};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::Line;
use ratatui::widgets::Paragraph;
use std::time::Instant;

/// The rows below the board.
const BELOW: u16 = 3;

/// The parts of the screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Panels {
    pub(crate) board: Rect,
    pub(crate) status: Rect,
}

pub(crate) fn panels(area: Rect) -> Panels {
    let below = BELOW.min(area.height);
    Panels {
        board: Rect {
            height: area.height - below,
            ..area
        },
        status: Rect {
            y: area.y + area.height - below,
            height: below,
            ..area
        },
    }
}

pub(crate) fn draw(app: &App, frame: &mut Frame<'_>, now: Instant) {
    let area = frame.area();
    let view = app.update().and_then(|update| update.board.as_ref());
    if let Some((view, viewport)) = view.zip(app.viewport(area)) {
        let highlights = Highlights {
            selected: Some(app.cursor.selected),
            hinted: &[],
        };
        board::draw(view, &viewport, highlights, app.theme, frame.buffer_mut());
    }
    let seconds = app.elapsed(now).map_or(0, |elapsed| elapsed.as_secs());
    let mut lines = vec![Line::raw(format!("{:?}  {seconds}s", app.status()))];
    if let Some(message) = app.message() {
        lines.push(Line::raw(message.to_string()));
    }
    frame.render_widget(Paragraph::new(lines), panels(area).status);
}
