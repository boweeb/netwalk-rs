//! Turns core values into protocol values and back, so that neither side
//! depends on the other.

use netwalk_core::{
    Action, Annotation, Event, Game, Level, Piece, Pos, Refusal, ServerPlacement, Status, Turn,
};
use netwalk_protocol as protocol;

pub(crate) fn action(action: protocol::Action) -> Action {
    match action {
        protocol::Action::Rotate { x, y, turn } => Action::Rotate {
            pos: Pos::new(x, y),
            turn: match turn {
                protocol::Turn::Left => Turn::CounterClockwise,
                protocol::Turn::Right => Turn::Clockwise,
            },
        },
        protocol::Action::Mark { x, y, mark } => Action::Mark {
            pos: Pos::new(x, y),
            annotation: match mark {
                protocol::Mark::None => Annotation::None,
                protocol::Mark::Tentative => Annotation::Tentative,
                protocol::Mark::Locked => Annotation::Locked,
            },
        },
        protocol::Action::LockTentative => Action::LockTentative,
        protocol::Action::ClearTentative => Action::ClearTentative,
        protocol::Action::ClearMarks => Action::ClearAnnotations,
        protocol::Action::Undo => Action::Undo,
        protocol::Action::Pause => Action::Pause,
        protocol::Action::Resume => Action::Resume,
    }
}

fn mark(annotation: Annotation) -> protocol::Mark {
    match annotation {
        Annotation::None => protocol::Mark::None,
        Annotation::Tentative => protocol::Mark::Tentative,
        Annotation::Locked => protocol::Mark::Locked,
    }
}

const fn cell(pos: Pos) -> protocol::Cell {
    protocol::Cell {
        x: pos.col,
        y: pos.row,
    }
}

pub(crate) fn event(event: Event) -> protocol::Event {
    let cells = |positions: Vec<Pos>| positions.into_iter().map(cell).collect();
    match event {
        Event::Rotated { pos, turn: _ } => protocol::Event::Rotated {
            x: pos.col,
            y: pos.row,
        },
        Event::Annotated { pos, annotation } => protocol::Event::Marked {
            x: pos.col,
            y: pos.row,
            mark: mark(annotation),
        },
        Event::AnnotationsChanged { positions } => protocol::Event::MarksChanged {
            cells: cells(positions),
        },
        Event::Undone => protocol::Event::Undone,
        Event::LivenessChanged { lit, unlit } => protocol::Event::PowerChanged {
            lit: cells(lit),
            unlit: cells(unlit),
        },
        Event::Won => protocol::Event::Won,
        Event::Paused => protocol::Event::Paused,
        Event::Resumed => protocol::Event::Resumed,
    }
}

pub(crate) fn refusal(refusal: Refusal) -> protocol::Refusal {
    match refusal {
        Refusal::GameOver => protocol::Refusal::GameOver,
        Refusal::Paused => protocol::Refusal::Paused,
        Refusal::OutsideBoard(pos) => protocol::Refusal::OutsideBoard {
            x: pos.col,
            y: pos.row,
        },
        Refusal::EmptyCell(pos) => protocol::Refusal::EmptyCell {
            x: pos.col,
            y: pos.row,
        },
        Refusal::Locked(pos) => protocol::Refusal::Locked {
            x: pos.col,
            y: pos.row,
        },
        // The session supplies every time from its own clock, which never
        // goes back, so a client cannot cause this.
        Refusal::TimeWentBackward { .. } => protocol::Refusal::Failed {
            message: refusal.to_string(),
        },
    }
}

pub(crate) const fn status(status: Status) -> protocol::Status {
    match status {
        Status::Playing => protocol::Status::Playing,
        Status::Paused => protocol::Status::Paused,
        Status::Won => protocol::Status::Won,
    }
}

/// The board as rows of text. The caller decides whether it may be shown.
pub(crate) fn board(game: &Game) -> protocol::BoardView {
    let board = game.board();
    let rows = |character: &dyn Fn(Pos) -> char| {
        let cells: Vec<char> = board.positions().map(character).collect();
        cells
            .chunks(board.width())
            .map(|row| row.iter().collect())
            .collect()
    };
    protocol::BoardView {
        wrap: board.wraps(),
        server: cell(board.server()),
        pieces: rows(&|pos| board.piece_at(pos).map_or('·', Piece::glyph)),
        live: rows(&|pos| {
            if game.liveness().is_live(pos) {
                '#'
            } else {
                '.'
            }
        }),
        marks: rows(&|pos| match game.annotation_at(pos) {
            Annotation::None => '.',
            Annotation::Tentative => '?',
            Annotation::Locked => 'L',
        }),
    }
}

pub(crate) fn level(level: &Level) -> protocol::LevelInfo {
    let rules = level.rules();
    // Board sizes are limited to far less than a byte holds.
    let size = |cells: usize| u8::try_from(cells).unwrap_or(u8::MAX);
    protocol::LevelInfo {
        id: level.id().to_string(),
        name: level.name().to_string(),
        description: level.description().to_string(),
        rules: protocol::Rules {
            width: size(rules.width()),
            height: size(rules.height()),
            wrap: rules.wraps(),
            four_way_tiles: rules.four_way_tiles(),
            four_way_server: rules.four_way_server(),
            server: match rules.server() {
                ServerPlacement::Centered => protocol::ServerPlacement::Centered,
                ServerPlacement::Random => protocol::ServerPlacement::Random,
            },
            unique: rules.unique(),
            empty_cells: rules.empty_cells(),
        },
    }
}
