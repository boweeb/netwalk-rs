//! What each screen says, as rows of text. Drawing and finding what the mouse
//! is over use the same rows, so they cannot disagree.

use crate::app::{App, Kind, Overlay};
use crate::controls::Command;
use crate::status;
use netwalk_protocol::{ScoreEntry, Update};
use ratatui::buffer::Buffer;
use ratatui::layout::{Position, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::Line;
use ratatui::widgets::Widget;
use std::time::Duration;

/// How many places of a table are listed.
const PLACES: usize = 10;

/// One line of a screen.
struct Row {
    text: String,
    /// Which entry of a list this is, so that it can be chosen.
    item: Option<usize>,
    bold: bool,
}

fn plain(text: impl Into<String>) -> Row {
    Row {
        text: text.into(),
        item: None,
        bold: false,
    }
}

fn title(text: impl Into<String>) -> Row {
    Row {
        bold: true,
        ..plain(text)
    }
}

/// The footer buttons of a screen.
pub(crate) fn buttons(overlay: &Overlay) -> Vec<(Command, &'static str)> {
    let close = (Command::Escape, " Esc close ");
    match overlay {
        Overlay::Choose { .. } => vec![
            (Command::Enter, " Enter start "),
            close,
            (Command::Quit, " q quit "),
        ],
        Overlay::Entry { .. } => vec![
            (Command::Enter, " Enter start "),
            (Command::Escape, " Esc back "),
        ],
        Overlay::Replace(_) | Overlay::Discard => {
            vec![(Command::Yes, " y yes "), (Command::Escape, " n no ")]
        }
        Overlay::Results => vec![
            (Command::NewGame, " n new "),
            (Command::Scores, " H scores "),
            close,
            (Command::Quit, " q quit "),
        ],
        Overlay::Scores { .. } => vec![
            (
                Command::Select(crate::controls::Direction::Left),
                " < level ",
            ),
            (
                Command::Select(crate::controls::Direction::Right),
                " level > ",
            ),
            close,
        ],
        Overlay::Help => vec![close],
    }
}

const HELP: &[&str] = &[
    "arrows, h j k l, or point   select a piece",
    "a, d, or left, right click  rotate left, right",
    "Space                       lock or unlock",
    "t                           tentative mark",
    "middle click                step the mark",
    "L, T                        lock, clear all tentative",
    "X                           clear all marks",
    "u, p                        undo, pause or resume",
    "z, or wheel                 switch size, scroll",
    "n, H                        new game, high scores",
    "s, r                        save a snapshot, record",
    "Esc                         cancel, close, dismiss",
    "q                           save and quit",
];

fn chooser(app: &App, selected: usize) -> Vec<Row> {
    let levels = app.levels().iter().map(|level| {
        let wrap = if level.rules.wrap { ", wraps" } else { "" };
        format!(
            "{}  {}×{}{wrap}",
            level.name, level.rules.width, level.rules.height
        )
    });
    let fields = ["Puzzle code…", "Snapshot file…"]
        .into_iter()
        .map(str::to_string);
    let items: Vec<String> = levels.chain(fields).collect();
    let mut rows = vec![title("New game")];
    rows.extend(items.into_iter().enumerate().map(|(index, text)| {
        let pointer = if index == selected { '>' } else { ' ' };
        Row {
            item: Some(index),
            bold: index == selected,
            ..plain(format!("{pointer} {text}"))
        }
    }));
    if let Some(level) = app.levels().get(selected) {
        rows.push(plain(level.description.clone()));
    }
    rows
}

/// Thousandths as a number with two decimals.
fn ratio(thousandths: u64) -> String {
    format!("{}.{:02}", thousandths / 1000, thousandths % 1000 / 10)
}

/// How a won game went, leaving out whatever does not apply.
fn results(update: &Update) -> Vec<Row> {
    let mut rows = vec![title("Solved!")];
    let mut line = |name: &str, value: Option<String>| {
        rows.extend(value.map(|value| plain(format!("{name:<12}{value}"))));
    };
    let result = update.result.unwrap_or_default();
    let elapsed = update.elapsed_ms.map(Duration::from_millis);
    line("Time", elapsed.map(status::clock));
    line("Moves", update.moves.map(|moves| moves.to_string()));
    line("Par", update.par.map(|par| par.to_string()));
    line("Score", result.score.map(|score| score.to_string()));
    line("Efficiency", result.efficiency_thousandths.map(ratio));
    line("Speed", result.speed_thousandths.map(ratio));
    line("Rank", result.rank.map(|rank| rank.to_string()));
    line("Puzzle", update.puzzle.clone());
    rows
}

fn scores(app: &App, level: usize, entries: Option<&[ScoreEntry]>) -> Vec<Row> {
    let name = app.levels().get(level).map_or("", |level| &level.name);
    let mut rows = vec![title(format!("High scores: {name}"))];
    match entries {
        None => rows.push(plain("Loading")),
        Some([]) => rows.push(plain("No scores yet")),
        Some(entries) => {
            rows.push(plain(
                "    name              score    time  moves  par  date",
            ));
            rows.extend(entries.iter().take(PLACES).zip(1..).map(|(entry, place)| {
                let time = status::clock(Duration::from_millis(entry.time_ms));
                let name: String = entry.name.chars().take(16).collect();
                plain(format!(
                    "{place:>2}  {name:<16} {:>6} {time:>7} {:>6} {:>4}  {}",
                    entry.score, entry.moves, entry.par, entry.date
                ))
            }));
        }
    }
    rows
}

fn rows(app: &App, overlay: &Overlay) -> Vec<Row> {
    match overlay {
        Overlay::Choose { selected } => chooser(app, *selected),
        Overlay::Entry { kind, text } => {
            let name = match kind {
                Kind::PuzzleCode => "Puzzle code",
                Kind::SnapshotFile => "Path of the snapshot file",
            };
            vec![title(name), plain(format!("> {text}_"))]
        }
        Overlay::Replace(_) => vec![
            title("Replace the unfinished game?"),
            plain("It will be lost."),
        ],
        Overlay::Discard => vec![
            title("Quit without saving?"),
            plain("The game cannot be saved. An earlier save of it, if any, is kept."),
        ],
        Overlay::Results => app.update().map_or_default(results),
        Overlay::Scores { level, entries, .. } => scores(app, *level, entries.as_deref()),
        Overlay::Help => {
            let mut rows = vec![title("Controls")];
            rows.extend(HELP.iter().map(|&line| plain(line)));
            rows
        }
    }
}

/// The rows that fit, and where each is drawn. A list that does not fit
/// scrolls to keep its selection in view.
fn placed(app: &App, area: Rect) -> Vec<(Rect, Row)> {
    let Some(overlay) = app.overlay() else {
        return Vec::new();
    };
    let rows = rows(app, overlay);
    let room = usize::from(area.height);
    let skip = match overlay {
        Overlay::Choose { selected } => {
            // The title is above the list.
            (selected + 2).saturating_sub(room).min(rows.len())
        }
        // The end of what is typed is what matters, and it is one row.
        _ => 0,
    };
    let entry = matches!(overlay, Overlay::Entry { .. });
    rows.into_iter()
        .skip(skip)
        .zip(area.y..area.y.saturating_add(area.height))
        .map(|(mut row, y)| {
            let width = usize::from(area.width);
            let length = row.text.chars().count();
            if entry && length > width {
                row.text = row.text.chars().skip(length - width).collect();
            }
            let place = Rect::new(area.x, y, area.width, 1);
            (place, row)
        })
        .collect()
}

pub(crate) fn draw(app: &App, area: Rect, buffer: &mut Buffer) {
    for (place, row) in placed(app, area) {
        let style = if row.bold {
            Style::new().add_modifier(Modifier::BOLD)
        } else {
            Style::new()
        };
        Line::styled(row.text, style).render(place, buffer);
    }
}

/// The list entry drawn at this screen position.
pub(crate) fn item_at(app: &App, area: Rect, position: Position) -> Option<usize> {
    placed(app, area)
        .into_iter()
        .find(|(place, _)| place.contains(position))
        .and_then(|(_, row)| row.item)
}
