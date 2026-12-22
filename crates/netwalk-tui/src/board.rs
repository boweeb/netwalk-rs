//! Drawing the board: two cell sizes, and a window onto a board that does not
//! fit.

use crate::theme::{
    BULB_DARK, BULB_LIT, Glow, Ground, HEAVY, Ink, LIGHT, LOCK_ICON, SERVER_COMPACT, SERVER_ICON,
    TENTATIVE_ICON, Theme,
};
use netwalk_protocol::{BoardView, Mark};
use ratatui::buffer::Buffer;
use ratatui::layout::{Position, Rect};
use ratatui::style::Color;

const NORTH: u8 = 1;
const EAST: u8 = 2;
const SOUTH: u8 = 4;
const WEST: u8 = 8;

/// A cell position, column first.
pub(crate) type At = (u8, u8);

/// How large cells are drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Size {
    /// Five columns by three rows, with icons.
    Full,
    /// Three columns by one row.
    Compact,
}

impl Size {
    const fn cell(self) -> (u16, u16) {
        match self {
            Size::Full => (5, 3),
            Size::Compact => (3, 1),
        }
    }
}

/// What the protocol says about one cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Piece {
    /// The open sides, or none for an empty cell.
    pub(crate) sides: u8,
    pub(crate) live: bool,
    pub(crate) server: bool,
    pub(crate) mark: Mark,
}

/// The board's width and height in cells.
pub(crate) fn dimensions(view: &BoardView) -> (u8, u8) {
    let count = |cells: usize| u8::try_from(cells).unwrap_or(u8::MAX);
    let width = view.pieces.first().map_or(0, |row| row.chars().count());
    (count(width), count(view.pieces.len()))
}

/// Reads one cell. A position the rows do not cover is an empty cell.
pub(crate) fn piece(view: &BoardView, (x, y): At) -> Piece {
    let character = |rows: &[String]| {
        rows.get(usize::from(y))
            .and_then(|row| row.chars().nth(usize::from(x)))
    };
    let sides = character(&view.pieces)
        .and_then(|glyph| LIGHT.iter().skip(1).position(|&light| light == glyph))
        .and_then(|index| u8::try_from(index + 1).ok())
        .unwrap_or(0);
    Piece {
        sides,
        live: character(&view.live) == Some('#'),
        server: (view.server.x, view.server.y) == (x, y),
        mark: match character(&view.marks) {
            Some('L') => Mark::Locked,
            Some('?') => Mark::Tentative,
            _ => Mark::None,
        },
    }
}

/// Which part of the board is on screen, and where.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Viewport {
    pub(crate) size: Size,
    /// The first cell shown.
    pub(crate) offset: At,
    /// How many cells are shown across and down.
    pub(crate) shown: At,
    /// The screen space those cells cover.
    pub(crate) area: Rect,
}

impl Viewport {
    /// Fits the board into `space`. Without a preference the full size is used
    /// when the whole board fits at it.
    pub(crate) fn new(
        view: &BoardView,
        space: Rect,
        preference: Option<Size>,
        offset: At,
    ) -> Viewport {
        let (width, height) = dimensions(view);
        let fits = |size: Size| {
            let (across, down) = size.cell();
            u16::from(width) * across <= space.width && u16::from(height) * down <= space.height
        };
        let size = preference.unwrap_or(if fits(Size::Full) {
            Size::Full
        } else {
            Size::Compact
        });
        let (across, down) = size.cell();
        let limit = |room: u16, cells: u8| u8::try_from(room).map_or(cells, |room| room.min(cells));
        let shown = (
            limit(space.width / across, width),
            limit(space.height / down, height),
        );
        let offset = (
            offset.0.min(width - shown.0),
            offset.1.min(height - shown.1),
        );
        let covered = (u16::from(shown.0) * across, u16::from(shown.1) * down);
        let area = Rect::new(
            space.x + (space.width - covered.0) / 2,
            space.y + (space.height - covered.1) / 2,
            covered.0,
            covered.1,
        );
        Viewport {
            size,
            offset,
            shown,
            area,
        }
    }

    /// The offset that brings `cell` into view, moving as little as it can.
    pub(crate) fn revealing(&self, (x, y): At) -> At {
        let along = |cell: u8, offset: u8, shown: u8| {
            if cell < offset {
                cell
            } else if shown > 0 && cell - offset >= shown {
                cell - (shown - 1)
            } else {
                offset
            }
        };
        (
            along(x, self.offset.0, self.shown.0),
            along(y, self.offset.1, self.shown.1),
        )
    }

    /// The cell drawn at this screen position.
    pub(crate) fn cell_at(&self, position: Position) -> Option<At> {
        if !self.area.contains(position) {
            return None;
        }
        let (across, down) = self.size.cell();
        let along = |screen: u16, cell: u16, offset: u8| {
            u8::try_from(screen / cell)
                .ok()
                .and_then(|cells| cells.checked_add(offset))
        };
        Some((
            along(position.x - self.area.x, across, self.offset.0)?,
            along(position.y - self.area.y, down, self.offset.1)?,
        ))
    }
}

/// The cells on the far side of a wrapping board from an edge cell: one for
/// each edge it is on.
pub(crate) fn counterparts(view: &BoardView, (x, y): At) -> Vec<At> {
    if !view.wrap {
        return Vec::new();
    }
    let (width, height) = dimensions(view);
    let opposite = |at: u8, length: u8| {
        let last = length.saturating_sub(1);
        match at {
            0 => Some(last),
            at if at == last => Some(0),
            _ => None,
        }
    };
    let across = opposite(x, width).map(|x| (x, y));
    let down = opposite(y, height).map(|y| (x, y));
    across.into_iter().chain(down).collect()
}

/// What to brighten.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Highlights<'a> {
    pub(crate) selected: Option<At>,
    pub(crate) hinted: &'a [At],
    /// The cells a pulse is on.
    pub(crate) pulsing: &'a [At],
}

impl Highlights<'_> {
    fn glow(&self, at: At) -> Glow {
        if self.selected == Some(at) {
            Glow::Selected
        } else if self.hinted.contains(&at) {
            Glow::Hint
        } else {
            Glow::None
        }
    }
}

/// Draws the cells the viewport shows.
pub(crate) fn draw(
    view: &BoardView,
    viewport: &Viewport,
    highlights: Highlights<'_>,
    theme: Theme,
    buffer: &mut Buffer,
) {
    let (across, down) = viewport.size.cell();
    for row in 0..viewport.shown.1 {
        for column in 0..viewport.shown.0 {
            let at = (viewport.offset.0 + column, viewport.offset.1 + row);
            let corner = Position::new(
                viewport.area.x + u16::from(column) * across,
                viewport.area.y + u16::from(row) * down,
            );
            let mut cell = Canvas {
                buffer: &mut *buffer,
                corner,
                theme,
                glow: highlights.glow(at),
                pulsing: highlights.pulsing.contains(&at),
            };
            match viewport.size {
                Size::Full => full(&mut cell, piece(view, at)),
                Size::Compact => compact(&mut cell, piece(view, at)),
            }
        }
    }
}

/// One cell's patch of the screen.
struct Canvas<'a> {
    buffer: &'a mut Buffer,
    corner: Position,
    theme: Theme,
    glow: Glow,
    pulsing: bool,
}

impl Canvas<'_> {
    fn put(&mut self, column: u16, row: u16, symbol: char, ink: Color, ground: Ground) {
        let position = Position::new(self.corner.x + column, self.corner.y + row);
        let ground = self.theme.ground(ground, self.glow);
        let ink = if self.pulsing {
            self.theme.ink(Ink::Pulse)
        } else {
            ink
        };
        if let Some(cell) = self.buffer.cell_mut(position) {
            cell.reset();
            cell.set_char(symbol).set_fg(ink).set_bg(ground);
        }
    }
}

fn ground(mark: Mark) -> Ground {
    match mark {
        Mark::None => Ground::Plain,
        Mark::Tentative => Ground::Tentative,
        Mark::Locked => Ground::Locked,
    }
}

/// The color and glyphs of a piece's cable.
fn cable(piece: Piece, theme: Theme) -> (Color, &'static [char; 16]) {
    if piece.server {
        (theme.ink(Ink::Server), &HEAVY)
    } else if piece.live {
        (theme.ink(Ink::Live), &HEAVY)
    } else {
        (theme.ink(Ink::Dead), &LIGHT)
    }
}

/// `symbol` when the piece is open on this side.
fn toward(piece: Piece, side: u8, symbol: char) -> char {
    if piece.sides & side == 0 { ' ' } else { symbol }
}

fn compact(canvas: &mut Canvas<'_>, piece: Piece) {
    let (ink, glyphs) = cable(piece, canvas.theme);
    let (center, across) = if piece.server {
        (SERVER_COMPACT[usize::from(piece.sides & 15)], '═')
    } else {
        (glyphs[usize::from(piece.sides & 15)], glyphs[10])
    };
    let symbols = [
        toward(piece, WEST, across),
        center,
        toward(piece, EAST, across),
    ];
    for (column, symbol) in (0..).zip(symbols) {
        canvas.put(column, 0, symbol, ink, ground(piece.mark));
    }
}

fn full(canvas: &mut Canvas<'_>, piece: Piece) {
    let (ink, glyphs) = cable(piece, canvas.theme);
    let (down, across) = (glyphs[5], glyphs[10]);
    let ground = ground(piece.mark);
    for row in 0..3 {
        for column in 0..5 {
            canvas.put(column, row, ' ', ink, ground);
        }
    }
    canvas.put(2, 0, toward(piece, NORTH, down), ink, ground);
    canvas.put(2, 2, toward(piece, SOUTH, down), ink, ground);
    for column in [0, 1] {
        canvas.put(column, 1, toward(piece, WEST, across), ink, ground);
    }
    for column in [3, 4] {
        canvas.put(column, 1, toward(piece, EAST, across), ink, ground);
    }
    let terminal = piece.sides.is_power_of_two();
    let center = if terminal && piece.live {
        BULB_LIT
    } else if terminal {
        BULB_DARK
    } else {
        glyphs[usize::from(piece.sides & 15)]
    };
    canvas.put(2, 1, center, ink, ground);
    if piece.server {
        // A block three columns wide, which leaves the icon its spare column.
        for (column, symbol) in [(1, ' '), (2, SERVER_ICON), (3, ' ')] {
            canvas.put(column, 1, symbol, ink, Ground::Server);
        }
    }
    let icon = match piece.mark {
        Mark::None => return,
        Mark::Tentative => TENTATIVE_ICON,
        Mark::Locked => LOCK_ICON,
    };
    let color = canvas.theme.ink(Ink::Mark);
    canvas.put(0, 0, icon, color, ground);
}

#[cfg(test)]
mod tests;
