//! Draws the whole screen from the frontend's state.

use crate::app::App;
use ratatui::Frame;
use ratatui::text::Line;
use std::time::Instant;

pub(crate) fn draw(app: &App, frame: &mut Frame<'_>, now: Instant) {
    let seconds = app.elapsed(now).map_or(0, |elapsed| elapsed.as_secs());
    let mut lines = vec![Line::raw(format!("{:?}  {seconds}s", app.status()))];
    if let Some(message) = app.message() {
        lines.push(Line::raw(message.to_string()));
    }
    frame.render_widget(ratatui::widgets::Paragraph::new(lines), frame.area());
}
