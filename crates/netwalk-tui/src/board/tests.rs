//! The board is compared with stored drawings. Each has the symbols, then what
//! each background says, then what each line's color says.
//!
//! `NETWALK_UPDATE_GOLDEN=1 cargo test -p netwalk-tui` rewrites them. Read
//! the difference before keeping it.

use super::*;
use crate::theme::Depth;
use netwalk_protocol::Cell;
use std::fs;
use std::path::Path;

/// Every shape of state at once: the server is locked, live and dead
/// terminals, both marks, and empty cells.
fn board() -> BoardView {
    let rows = |rows: [&str; 4]| rows.map(str::to_string).to_vec();
    BoardView {
        wrap: true,
        server: Cell { x: 1, y: 1 },
        pieces: rows(["╷┌┬╴·", "└┼─┐│", "╶┴┘╵╷", "╶─╴╷╵"]),
        live: rows([".##..", ".###.", "..#.#", "#...."]),
        marks: rows(["?....", ".L?L.", "L...?", "....."]),
    }
}

const THEME: Theme = Theme::new(Depth::TrueColor);

/// A letter for each background: the kind, in three brightnesses.
fn ground_letter(color: Color) -> char {
    let kinds = [
        (Ground::Plain, ['.', ':', '#']),
        (Ground::Locked, ['l', 'm', 'L']),
        (Ground::Tentative, ['t', 'u', 'T']),
        (Ground::Server, ['s', 'r', 'S']),
    ];
    let glows = [Glow::None, Glow::Hint, Glow::Selected];
    for (kind, letters) in kinds {
        for (glow, letter) in glows.into_iter().zip(letters) {
            if THEME.ground(kind, glow) == color {
                return letter;
            }
        }
    }
    '~'
}

fn ink_letter(color: Color) -> char {
    [
        (Ink::Dead, 'd'),
        (Ink::Live, 'v'),
        (Ink::Server, 's'),
        (Ink::Mark, 'm'),
    ]
    .into_iter()
    .find(|&(ink, _)| THEME.ink(ink) == color)
    .map_or('~', |(_, letter)| letter)
}

fn picture(buffer: &Buffer) -> String {
    let area = buffer.area;
    let layer = |of: &dyn Fn(&ratatui::buffer::Cell) -> char| -> String {
        let mut layer = String::new();
        for y in area.top()..area.bottom() {
            layer.push('|');
            layer.extend((area.left()..area.right()).map(|x| of(&buffer[(x, y)])));
            layer.push_str("|\n");
        }
        layer
    };
    let symbols = layer(&|cell| cell.symbol().chars().next().unwrap_or(' '));
    let grounds = layer(&|cell| ground_letter(cell.bg));
    let inks = layer(&|cell| {
        if cell.symbol() == " " {
            ' '
        } else {
            ink_letter(cell.fg)
        }
    });
    format!("{symbols}\n{grounds}\n{inks}")
}

fn drawn(view: &BoardView, size: Size, highlights: Highlights<'_>) -> Buffer {
    let (width, height) = dimensions(view);
    let (across, down) = size.cell();
    let space = Rect::new(0, 0, u16::from(width) * across, u16::from(height) * down);
    let mut buffer = Buffer::empty(space);
    let viewport = Viewport::new(view, space, Some(size), (0, 0));
    draw(view, &viewport, highlights, THEME, &mut buffer);
    buffer
}

fn compare(name: &str, expected: &str, actual: &str) {
    if std::env::var_os("NETWALK_UPDATE_GOLDEN").is_some() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("src/board/golden")
            .join(name);
        fs::write(path, actual).unwrap();
        return;
    }
    assert_eq!(actual, expected, "{name}:\n{actual}");
}

/// The server selected while locked, and a locked, a tentative, and a plain
/// cell under the wrap hint.
const HIGHLIGHTS: Highlights<'static> = Highlights {
    selected: Some((1, 1)),
    hinted: &[(0, 2), (4, 2), (0, 3)],
    pulsing: &[],
};

#[test]
fn compact_drawing_matches() {
    let buffer = drawn(&board(), Size::Compact, HIGHLIGHTS);
    compare(
        "compact.txt",
        include_str!("golden/compact.txt"),
        &picture(&buffer),
    );
}

#[test]
fn full_drawing_matches() {
    let buffer = drawn(&board(), Size::Full, HIGHLIGHTS);
    compare(
        "full.txt",
        include_str!("golden/full.txt"),
        &picture(&buffer),
    );
}

#[test]
fn a_selected_tentative_cell_and_a_dead_single_sided_server_match() {
    let mut view = board();
    // The server with one open side, facing north.
    view.server = Cell { x: 3, y: 2 };
    for (size, name, expected) in [
        (
            Size::Compact,
            "server-compact.txt",
            include_str!("golden/server-compact.txt"),
        ),
        (
            Size::Full,
            "server-full.txt",
            include_str!("golden/server-full.txt"),
        ),
    ] {
        let highlights = Highlights {
            selected: Some((2, 1)),
            hinted: &[],
            pulsing: &[],
        };
        compare(name, expected, &picture(&drawn(&view, size, highlights)));
    }
}

/// The symbols of one cell, without any color.
fn symbols(sides: u8, live: bool, server: bool, size: Size) -> String {
    let glyph = |character: char| vec![character.to_string()];
    let view = BoardView {
        wrap: false,
        server: if server {
            Cell { x: 0, y: 0 }
        } else {
            Cell { x: 9, y: 9 }
        },
        pieces: glyph(LIGHT[usize::from(sides)]),
        live: glyph(if live { '#' } else { '.' }),
        marks: glyph('.'),
    };
    let buffer = drawn(&view, size, Highlights::default());
    buffer
        .content()
        .iter()
        .map(ratatui::buffer::Cell::symbol)
        .collect()
}

#[test]
fn power_terminals_and_the_server_read_without_color() {
    for size in [Size::Compact, Size::Full] {
        let mut seen = std::collections::HashSet::new();
        for sides in 1..16 {
            for (live, server) in [(false, false), (true, false), (true, true)] {
                let drawing = symbols(sides, live, server, size);
                assert!(
                    seen.insert(drawing.clone()),
                    "{size:?} {sides} {live} {server}: {drawing:?} is not unique"
                );
            }
        }
    }
}

#[test]
fn the_larger_size_is_used_when_the_whole_board_fits() {
    let view = board();
    let fitted = |width, height| Viewport::new(&view, Rect::new(0, 0, width, height), None, (0, 0));

    assert_eq!(fitted(25, 12).size, Size::Full);
    assert_eq!(fitted(24, 12).size, Size::Compact);
    assert_eq!(fitted(25, 11).size, Size::Compact);
    // It is centered in the space it gets.
    assert_eq!(fitted(29, 14).area, Rect::new(2, 1, 25, 12));
}

#[test]
fn a_board_that_does_not_fit_shows_a_window_that_follows_a_cell() {
    let view = board();
    let space = Rect::new(0, 0, 9, 2);
    let viewport = Viewport::new(&view, space, None, (0, 0));
    assert_eq!((viewport.size, viewport.shown), (Size::Compact, (3, 2)));

    assert_eq!(viewport.revealing((2, 1)), (0, 0));
    assert_eq!(viewport.revealing((4, 3)), (2, 2));
    let moved = Viewport::new(&view, space, None, (2, 2));
    assert_eq!(moved.revealing((1, 0)), (1, 0));
    // An offset past the end is brought back.
    assert_eq!(Viewport::new(&view, space, None, (9, 9)).offset, (2, 2));

    assert_eq!(moved.cell_at(Position::new(0, 0)), Some((2, 2)));
    assert_eq!(moved.cell_at(Position::new(8, 1)), Some((4, 3)));
    assert_eq!(moved.cell_at(Position::new(9, 0)), None);
}

#[test]
fn a_space_too_small_for_one_cell_draws_nothing() {
    let view = board();
    let space = Rect::new(0, 0, 2, 0);
    let viewport = Viewport::new(&view, space, None, (0, 0));
    let mut buffer = Buffer::empty(Rect::new(0, 0, 2, 1));

    draw(&view, &viewport, Highlights::default(), THEME, &mut buffer);

    assert_eq!(viewport.shown, (0, 0));
    assert_eq!(viewport.revealing((3, 3)), (0, 0));
}

#[test]
fn cells_are_read_from_the_three_layers() {
    let view = board();

    let locked = piece(&view, (1, 1));
    assert_eq!(locked.sides, NORTH | EAST | SOUTH | WEST);
    assert!(locked.live && locked.server);
    assert_eq!(locked.mark, Mark::Locked);
    assert_eq!(piece(&view, (4, 0)).sides, 0);
    assert_eq!(piece(&view, (9, 9)).sides, 0);
}

#[test]
fn an_edge_cell_of_a_wrapping_board_has_counterparts() {
    let mut view = board();

    assert_eq!(counterparts(&view, (0, 0)), [(4, 0), (0, 3)]);
    assert_eq!(counterparts(&view, (4, 2)), [(0, 2)]);
    assert_eq!(counterparts(&view, (2, 3)), [(2, 0)]);
    assert_eq!(counterparts(&view, (2, 2)), []);

    view.wrap = false;
    assert_eq!(counterparts(&view, (0, 0)), []);
}
