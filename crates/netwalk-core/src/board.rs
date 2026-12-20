//! The board: a validated grid of pieces, and the power flowing through it.

use crate::piece::{Piece, Side, Turn};
use alloc::vec;
use alloc::vec::Vec;
use core::fmt;

/// The smallest board edge. Anything less leaves no cell off the edge for the server.
pub const MIN_SIZE: usize = 3;
/// The largest board edge. Raising it later breaks nothing, but lowering it would.
pub const MAX_SIZE: usize = 64;

/// A position, counting from zero at the top left.
///
/// Any pair is a legal coordinate. Whether it lies on a particular board is
/// for that board to say.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Pos {
    /// Distance from the left edge.
    pub col: u8,
    /// Distance from the top edge.
    pub row: u8,
}

impl Pos {
    /// A position from its column and row.
    #[must_use]
    pub const fn new(col: u8, row: u8) -> Pos {
        Pos { col, row }
    }
}

impl fmt::Display for Pos {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{},{}", self.col, self.row)
    }
}

/// Why a board could not be constructed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BoardError {
    /// Width or height is outside [`MIN_SIZE`] to [`MAX_SIZE`].
    SizeOutOfRange {
        /// The width asked for.
        width: usize,
        /// The height asked for.
        height: usize,
    },
    /// The number of cells is not width times height.
    CellCount {
        /// Width times height.
        expected: usize,
        /// The cells supplied.
        actual: usize,
    },
    /// The server's position is not on the board.
    ServerOutsideBoard(Pos),
    /// The server's position is on an edge, even when the board wraps.
    ServerOnEdge(Pos),
    /// The cell at the server's position holds no piece.
    ServerMissing(Pos),
    /// The open sides do not total twice the number of connections a tree needs.
    OpenSideTotal {
        /// `2 × (pieces − 1)`.
        expected: usize,
        /// The open sides found.
        actual: usize,
    },
}

impl fmt::Display for BoardError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            BoardError::SizeOutOfRange { width, height } => write!(
                f,
                "a {width}x{height} board is outside {MIN_SIZE}x{MIN_SIZE} to {MAX_SIZE}x{MAX_SIZE}"
            ),
            BoardError::CellCount { expected, actual } => {
                write!(f, "expected {expected} cells, found {actual}")
            }
            BoardError::ServerOutsideBoard(pos) => {
                write!(f, "the server at {pos} is off the board")
            }
            BoardError::ServerOnEdge(pos) => write!(f, "the server at {pos} is on an edge"),
            BoardError::ServerMissing(pos) => {
                write!(f, "there is no piece at the server position {pos}")
            }
            BoardError::OpenSideTotal { expected, actual } => write!(
                f,
                "the open sides total {actual}, but a solvable board has exactly {expected}"
            ),
        }
    }
}

impl core::error::Error for BoardError {}

/// A grid of optional pieces with one server.
///
/// Construction validates everything, so a `Board` in hand is always a legal
/// one. The only change allowed afterward is turning a piece, which keeps
/// every rule intact.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Board {
    width: u8,
    height: u8,
    wrap: bool,
    server: Pos,
    cells: Vec<Option<Piece>>,
}

impl Board {
    /// Builds a board from cells in row-major order.
    ///
    /// # Errors
    ///
    /// Reports the first rule broken: size, cell count, server placement, then
    /// the open-side total. The total being right does not mean the board can
    /// be solved.
    pub fn new(
        width: usize,
        height: usize,
        wrap: bool,
        server: Pos,
        cells: Vec<Option<Piece>>,
    ) -> Result<Board, BoardError> {
        let size = MIN_SIZE..=MAX_SIZE;
        let (Some(w), Some(h)) = (
            size.contains(&width)
                .then(|| u8::try_from(width).ok())
                .flatten(),
            size.contains(&height)
                .then(|| u8::try_from(height).ok())
                .flatten(),
        ) else {
            return Err(BoardError::SizeOutOfRange { width, height });
        };
        let expected = width * height;
        if cells.len() != expected {
            return Err(BoardError::CellCount {
                expected,
                actual: cells.len(),
            });
        }
        if server.col >= w || server.row >= h {
            return Err(BoardError::ServerOutsideBoard(server));
        }
        if server.col == 0 || server.row == 0 || server.col == w - 1 || server.row == h - 1 {
            return Err(BoardError::ServerOnEdge(server));
        }
        let board = Board {
            width: w,
            height: h,
            wrap,
            server,
            cells,
        };
        if board.piece_at(server).is_none() {
            return Err(BoardError::ServerMissing(server));
        }
        let actual: usize = board
            .pieces()
            .map(|(_, piece)| piece.open_count() as usize)
            .sum();
        let expected = 2 * (board.piece_count() - 1);
        if actual != expected {
            return Err(BoardError::OpenSideTotal { expected, actual });
        }
        Ok(board)
    }

    /// Columns.
    #[must_use]
    pub const fn width(&self) -> usize {
        self.width as usize
    }

    /// Rows.
    #[must_use]
    pub const fn height(&self) -> usize {
        self.height as usize
    }

    /// Whether opposite edges are adjacent.
    #[must_use]
    pub const fn wraps(&self) -> bool {
        self.wrap
    }

    /// Where the server is.
    #[must_use]
    pub const fn server(&self) -> Pos {
        self.server
    }

    /// Whether the position lies on the board.
    #[must_use]
    pub const fn contains(&self, pos: Pos) -> bool {
        pos.col < self.width && pos.row < self.height
    }

    /// The piece at a position. Empty cells and positions off the board give `None`.
    #[must_use]
    pub fn piece_at(&self, pos: Pos) -> Option<Piece> {
        self.index(pos)
            .and_then(|index| self.cells.get(index).copied().flatten())
    }

    /// Every position, row by row.
    pub fn positions(&self) -> impl Iterator<Item = Pos> + use<> {
        let (width, height) = (self.width, self.height);
        (0..height).flat_map(move |row| (0..width).map(move |col| Pos::new(col, row)))
    }

    /// Every piece with its position, row by row.
    pub fn pieces(&self) -> impl Iterator<Item = (Pos, Piece)> + '_ {
        self.positions()
            .filter_map(|pos| self.piece_at(pos).map(|piece| (pos, piece)))
    }

    /// How many cells hold a piece, the server included.
    #[must_use]
    pub fn piece_count(&self) -> usize {
        self.cells.iter().flatten().count()
    }

    /// The cell that lies beyond one side, honoring the wrap setting.
    #[must_use]
    pub fn neighbor(&self, pos: Pos, side: Side) -> Option<Pos> {
        let step = |value: u8, limit: u8, backward: bool, forward: bool| -> Option<u8> {
            if backward {
                match value.checked_sub(1) {
                    Some(previous) => Some(previous),
                    None => self.wrap.then_some(limit - 1),
                }
            } else if forward {
                let next = value + 1;
                if next < limit {
                    Some(next)
                } else {
                    self.wrap.then_some(0)
                }
            } else {
                Some(value)
            }
        };
        if !self.contains(pos) {
            return None;
        }
        let col = step(pos.col, self.width, side == Side::West, side == Side::East)?;
        let row = step(
            pos.row,
            self.height,
            side == Side::North,
            side == Side::South,
        )?;
        Some(Pos::new(col, row))
    }

    /// The piece connected through one side. A connection exists only when
    /// both pieces have a side open toward each other.
    #[must_use]
    pub fn connection(&self, pos: Pos, side: Side) -> Option<Pos> {
        if !self.piece_at(pos)?.is_open(side) {
            return None;
        }
        let neighbor = self.neighbor(pos, side)?;
        self.piece_at(neighbor)?
            .is_open(side.opposite())
            .then_some(neighbor)
    }

    /// Everything reachable from the server through connections.
    ///
    /// Liveness is always derived here and never accepted from a caller.
    #[must_use]
    pub fn liveness(&self) -> Liveness {
        let mut live = vec![false; self.cells.len()];
        let mut stack = vec![self.server];
        let mut count = 0;
        while let Some(pos) = stack.pop() {
            let Some(index) = self.index(pos) else {
                continue;
            };
            if live[index] {
                continue;
            }
            live[index] = true;
            count += 1;
            stack.extend(
                Side::ALL
                    .iter()
                    .filter_map(|&side| self.connection(pos, side)),
            );
        }
        Liveness {
            width: self.width,
            live,
            count,
        }
    }

    /// Turns the piece at a position. Returns whether there was a piece to turn.
    ///
    /// Turning keeps every rule intact: the open-side total, the server, and
    /// the size are all unchanged.
    pub fn rotate(&mut self, pos: Pos, turn: Turn) -> bool {
        let Some(index) = self.index(pos) else {
            return false;
        };
        match self.cells.get_mut(index) {
            Some(Some(piece)) => {
                *piece = piece.rotated(turn);
                true
            }
            _ => false,
        }
    }

    pub(crate) fn index(&self, pos: Pos) -> Option<usize> {
        self.contains(pos)
            .then(|| usize::from(pos.row) * self.width() + usize::from(pos.col))
    }
}

/// Which pieces power reaches. Only [`Board::liveness`] can make one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Liveness {
    width: u8,
    live: Vec<bool>,
    count: usize,
}

impl Liveness {
    /// Whether power reaches this position. Empty cells and positions off the board are not live.
    #[must_use]
    pub fn is_live(&self, pos: Pos) -> bool {
        pos.col < self.width
            && self
                .live
                .get(usize::from(pos.row) * usize::from(self.width) + usize::from(pos.col))
                .copied()
                .unwrap_or(false)
    }

    /// How many pieces power reaches.
    #[must_use]
    pub const fn count(&self) -> usize {
        self.count
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{arb_board, board_from_glyphs};
    use proptest::prelude::*;

    fn cells(width: usize, height: usize, piece: Option<Piece>) -> Vec<Option<Piece>> {
        vec![piece; width * height]
    }

    #[test]
    fn sizes_outside_the_limits_are_rejected() {
        let server = Pos::new(1, 1);
        for (width, height) in [(2, 3), (3, 2), (65, 3), (3, 65), (0, 0)] {
            let result = Board::new(width, height, false, server, Vec::new());

            assert_eq!(result, Err(BoardError::SizeOutOfRange { width, height }));
        }
    }

    #[test]
    fn the_cell_count_must_match_the_size() {
        let result = Board::new(3, 3, false, Pos::new(1, 1), cells(3, 2, None));

        assert_eq!(
            result,
            Err(BoardError::CellCount {
                expected: 9,
                actual: 6
            })
        );
    }

    #[test]
    fn the_server_must_be_on_the_board_off_the_edge_and_present() {
        let four_way = Piece::from_bits(15).ok();
        let build = |server| Board::new(3, 3, true, server, cells(3, 3, four_way));

        assert_eq!(
            build(Pos::new(3, 1)),
            Err(BoardError::ServerOutsideBoard(Pos::new(3, 1)))
        );
        assert_eq!(
            build(Pos::new(0, 1)),
            Err(BoardError::ServerOnEdge(Pos::new(0, 1)))
        );
        assert_eq!(
            build(Pos::new(1, 2)),
            Err(BoardError::ServerOnEdge(Pos::new(1, 2)))
        );
        assert_eq!(
            Board::new(3, 3, true, Pos::new(1, 1), cells(3, 3, None)),
            Err(BoardError::ServerMissing(Pos::new(1, 1)))
        );
    }

    #[test]
    fn the_open_side_total_must_be_twice_the_connections_needed() {
        let four_way = Piece::from_bits(15).ok();

        let result = Board::new(3, 3, false, Pos::new(1, 1), cells(3, 3, four_way));

        assert_eq!(
            result,
            Err(BoardError::OpenSideTotal {
                expected: 16,
                actual: 36
            })
        );
    }

    /// The server with four terminals, all facing away from it.
    fn outward_plus(wrap: bool) -> Board {
        board_from_glyphs(wrap, (1, 1), &["·╵·", "╴┼╶", "·╷·"]).unwrap()
    }

    #[test]
    fn a_solved_board_is_live_everywhere() {
        let board = board_from_glyphs(false, (1, 1), &["╶┐╷", "┌┼┘", "╵└╴"]).unwrap();

        assert_eq!(board.liveness().count(), board.piece_count());
    }

    #[test]
    fn connections_need_both_sides_open() {
        let board = board_from_glyphs(false, (1, 1), &["╷┘╷", "┌┼┘", "╵└╴"]).unwrap();

        // The server opens north, but the piece above has no south side.
        assert_eq!(board.connection(Pos::new(1, 1), Side::North), None);
        assert_eq!(
            board.connection(Pos::new(1, 1), Side::East),
            Some(Pos::new(2, 1))
        );
        assert_eq!(
            board.connection(Pos::new(2, 1), Side::North),
            Some(Pos::new(2, 0))
        );
    }

    #[test]
    fn bounded_edges_have_no_neighbors() {
        let board = outward_plus(false);

        assert_eq!(board.neighbor(Pos::new(0, 0), Side::North), None);
        assert_eq!(board.neighbor(Pos::new(0, 0), Side::West), None);
        assert_eq!(board.neighbor(Pos::new(2, 2), Side::East), None);
        assert_eq!(board.neighbor(Pos::new(2, 2), Side::South), None);
        assert_eq!(
            board.neighbor(Pos::new(0, 0), Side::East),
            Some(Pos::new(1, 0))
        );
        assert_eq!(board.connection(Pos::new(1, 0), Side::North), None);
    }

    #[test]
    fn wrapping_joins_opposite_edges() {
        let board = outward_plus(true);

        assert_eq!(
            board.neighbor(Pos::new(0, 0), Side::North),
            Some(Pos::new(0, 2))
        );
        assert_eq!(
            board.neighbor(Pos::new(0, 0), Side::West),
            Some(Pos::new(2, 0))
        );
        assert_eq!(
            board.neighbor(Pos::new(2, 2), Side::East),
            Some(Pos::new(0, 2))
        );
        assert_eq!(
            board.neighbor(Pos::new(2, 2), Side::South),
            Some(Pos::new(2, 0))
        );
        assert_eq!(board.neighbor(Pos::new(5, 5), Side::North), None);
    }

    #[test]
    fn a_wrapped_connection_joins_pieces_across_the_edge() {
        let board = outward_plus(true);

        assert_eq!(
            board.connection(Pos::new(0, 1), Side::West),
            Some(Pos::new(2, 1))
        );
        assert_eq!(
            board.connection(Pos::new(1, 0), Side::North),
            Some(Pos::new(1, 2))
        );
        assert_eq!(
            outward_plus(false).connection(Pos::new(0, 1), Side::West),
            None
        );
    }

    #[test]
    fn only_the_server_is_live_when_every_terminal_faces_away() {
        let liveness = outward_plus(true).liveness();

        assert_eq!(liveness.count(), 1);
        assert!(liveness.is_live(Pos::new(1, 1)));
        assert!(!liveness.is_live(Pos::new(1, 0)));
        assert!(!liveness.is_live(Pos::new(9, 9)));
    }

    #[test]
    fn empty_cells_are_never_live() {
        let board = board_from_glyphs(false, (1, 1), &["···", "·╷·", "·╵·"]).unwrap();
        let liveness = board.liveness();

        assert_eq!(board.piece_count(), 2);
        assert_eq!(liveness.count(), 2);
        assert!(!liveness.is_live(Pos::new(0, 0)));
    }

    proptest! {
        #[test]
        fn a_tree_board_is_live_everywhere_before_scrambling(board in arb_board(false)) {
            prop_assert_eq!(board.liveness().count(), board.piece_count());
        }

        #[test]
        fn turning_keeps_the_board_valid(board in arb_board(true), index in any::<usize>(), cw in any::<bool>()) {
            let pieces: Vec<_> = board.pieces().collect();
            let (pos, _) = pieces[index % pieces.len()];
            let turn = if cw { Turn::Clockwise } else { Turn::CounterClockwise };
            let mut turned = board.clone();

            prop_assert!(turned.rotate(pos, turn));

            let total = |b: &Board| b.pieces().map(|(_, p)| p.open_count()).sum::<u32>();
            prop_assert_eq!(total(&turned), total(&board));
            prop_assert_eq!(turned.piece_count(), board.piece_count());
            prop_assert_eq!(turned.server(), board.server());
        }

        #[test]
        fn connections_are_symmetric(board in arb_board(true)) {
            for pos in board.positions() {
                for side in Side::ALL {
                    if let Some(other) = board.connection(pos, side) {
                        prop_assert_eq!(board.connection(other, side.opposite()), Some(pos));
                    }
                }
            }
        }

        #[test]
        fn neighbors_stay_on_the_board_and_come_back(board in arb_board(true)) {
            for pos in board.positions() {
                for side in Side::ALL {
                    if let Some(other) = board.neighbor(pos, side) {
                        prop_assert!(board.contains(other));
                        prop_assert_eq!(board.neighbor(other, side.opposite()), Some(pos));
                    } else {
                        prop_assert!(!board.wraps());
                    }
                }
            }
        }
    }
}
