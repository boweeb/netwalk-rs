//! What the lines under the board say.

use crate::app::App;
use crate::board::{self, At, Piece};
use netwalk_protocol::{Mark, Refusal, Status, Update};
use std::time::Duration;

/// Minutes and seconds, with hours when there are any.
pub(crate) fn clock(elapsed: Duration) -> String {
    let seconds = elapsed.as_secs();
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours == 0 {
        format!("{minutes}:{seconds:02}")
    } else {
        format!("{hours}:{minutes:02}:{seconds:02}")
    }
}

/// The level, time, moves, and where the game stands.
pub(crate) fn game(app: &App, elapsed: Option<Duration>) -> String {
    let Some(update) = app.update() else {
        return "Connecting".to_string();
    };
    let mut parts: Vec<String> = Vec::new();
    parts.extend(update.level.as_ref().map(|level| level.name.clone()));
    parts.extend(elapsed.map(clock));
    parts.extend(update.moves.map(|moves| match moves {
        1 => "1 move".to_string(),
        moves => format!("{moves} moves"),
    }));
    parts.extend(update.par.map(|par| format!("par {par}")));
    parts.extend(state(update).map(str::to_string));
    if update.recording {
        parts.push("recording".to_string());
    }
    parts.join(" · ")
}

/// What needs saying beyond the numbers.
fn state(update: &Update) -> Option<&'static str> {
    match update.status {
        Status::NoGame => Some("No game"),
        Status::Generating => Some("Generating a puzzle (Esc cancels)"),
        Status::Playing => None,
        Status::Paused => Some("Paused (p resumes)"),
        Status::Won => Some("Solved!"),
    }
}

/// Lists the way prose does: "north, east, and south".
fn listed(words: &[&str]) -> String {
    match words {
        [] => String::new(),
        [one] => (*one).to_string(),
        [one, two] => format!("{one} and {two}"),
        [rest @ .., last] => format!("{}, and {last}", rest.join(", ")),
    }
}

fn shape(sides: u8) -> &'static str {
    match (sides.count_ones(), sides) {
        (1, _) => "terminal",
        // North and south, or east and west.
        (2, 0b0101 | 0b1010) => "straight",
        (2, _) => "corner",
        (3, _) => "tee",
        _ => "cross",
    }
}

/// One cell in words.
fn words((x, y): At, piece: Piece) -> String {
    if piece.sides == 0 {
        return format!("{x},{y}: empty");
    }
    let open: Vec<&str> = [(1, "north"), (2, "east"), (4, "south"), (8, "west")]
        .into_iter()
        .filter(|&(side, _)| piece.sides & side != 0)
        .map(|(_, name)| name)
        .collect();
    let server = if piece.server { "server, " } else { "" };
    let live = if piece.live { "live" } else { "not live" };
    let mark = match piece.mark {
        Mark::None => "unmarked",
        Mark::Tentative => "tentative",
        Mark::Locked => "locked",
    };
    format!(
        "{x},{y}: {server}{}, open {} · {live} · {mark}",
        shape(piece.sides),
        listed(&open)
    )
}

/// The selected cell in words, when there is a board.
pub(crate) fn selection(app: &App) -> Option<String> {
    let view = app.update()?.board.as_ref()?;
    let at = app.cursor.selected;
    Some(words(at, board::piece(view, at)))
}

/// Why a request was turned down, for the player.
pub(crate) fn refusal(refusal: &Refusal) -> String {
    match refusal {
        Refusal::Busy => "a puzzle is being generated".to_string(),
        Refusal::NoGame => "there is no game".to_string(),
        Refusal::UnfinishedGame => "the game is unfinished".to_string(),
        Refusal::NotGenerating => "there is nothing to cancel".to_string(),
        Refusal::Canceled => "canceled".to_string(),
        Refusal::Paused => "the game is paused".to_string(),
        Refusal::GameOver => "the game is over".to_string(),
        Refusal::OutsideBoard { .. } => "that is not on the board".to_string(),
        Refusal::EmptyCell { .. } => "that cell is empty".to_string(),
        Refusal::Locked { .. } => "that piece is locked".to_string(),
        Refusal::BoardHidden => "the board is hidden".to_string(),
        Refusal::Unsupported => "this session cannot do that".to_string(),
        Refusal::Invalid { message } | Refusal::Failed { message } => message.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_show_hours_only_when_there_are_any() {
        assert_eq!(clock(Duration::from_millis(999)), "0:00");
        assert_eq!(clock(Duration::from_secs(605)), "10:05");
        assert_eq!(clock(Duration::from_secs(3_661)), "1:01:01");
    }

    #[test]
    fn a_cell_is_described_in_words() {
        let piece = |sides, server, mark| Piece {
            sides,
            live: server,
            server,
            mark,
        };

        assert_eq!(
            words((3, 2), piece(0b0111, true, Mark::Locked)),
            "3,2: server, tee, open north, east, and south · live · locked"
        );
        assert_eq!(
            words((0, 0), piece(0b0011, false, Mark::Tentative)),
            "0,0: corner, open north and east · not live · tentative"
        );
        assert_eq!(
            words((0, 1), piece(0b1000, false, Mark::None)),
            "0,1: terminal, open west · not live · unmarked"
        );
        assert_eq!(words((1, 1), piece(0, false, Mark::None)), "1,1: empty");
        assert_eq!(shape(0b1010), "straight");
        assert_eq!(shape(0b1111), "cross");
    }
}
