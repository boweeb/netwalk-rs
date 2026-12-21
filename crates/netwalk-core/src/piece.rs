//! Pieces: a fixed set of open sides that can only be turned.

use core::fmt;

/// One of the four sides of a cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Side {
    /// Toward row zero.
    North,
    /// Toward the last column.
    East,
    /// Toward the last row.
    South,
    /// Toward column zero.
    West,
}

impl Side {
    /// Every side, clockwise from north.
    pub const ALL: [Side; 4] = [Side::North, Side::East, Side::South, Side::West];

    /// The side of the neighboring cell that faces this one.
    #[must_use]
    pub const fn opposite(self) -> Side {
        match self {
            Side::North => Side::South,
            Side::East => Side::West,
            Side::South => Side::North,
            Side::West => Side::East,
        }
    }

    const fn bit(self) -> u8 {
        match self {
            Side::North => 0b0001,
            Side::East => 0b0010,
            Side::South => 0b0100,
            Side::West => 0b1000,
        }
    }
}

/// A quarter-turn.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Turn {
    /// North becomes east. Scripts call this "right".
    Clockwise,
    /// North becomes west. Scripts call this "left".
    CounterClockwise,
}

impl Turn {
    /// The turn that cancels this one.
    #[must_use]
    pub const fn inverse(self) -> Turn {
        match self {
            Turn::Clockwise => Turn::CounterClockwise,
            Turn::CounterClockwise => Turn::Clockwise,
        }
    }
}

/// Why a piece could not be constructed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PieceError {
    /// A piece needs at least one open side.
    NoOpenSides,
    /// Only the low four bits name sides.
    UnknownBits(u8),
}

impl fmt::Display for PieceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PieceError::NoOpenSides => write!(f, "a piece needs at least one open side"),
            PieceError::UnknownBits(bits) => {
                write!(f, "{bits:#010b} names more than four sides")
            }
        }
    }
}

impl core::error::Error for PieceError {}

/// A non-empty set of open sides.
///
/// The set lives in the low four bits of a byte, so turning a piece is a
/// four-bit rotation. Construction rejects the empty set, which is why no
/// code elsewhere has to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Piece(u8);

/// Glyphs indexed by the side bits, so index 1 is a lone north side.
/// Index 0 is unused, because no piece has zero open sides.
const GLYPHS: [char; 16] = [
    ' ', '╵', '╶', '└', '╷', '│', '┌', '├', '╴', '┘', '─', '┴', '┐', '┤', '┬', '┼',
];

impl Piece {
    /// Builds a piece from side bits: north is 1, east 2, south 4, west 8.
    ///
    /// # Errors
    ///
    /// Fails when no side is open or when a bit above the low four is set.
    pub const fn from_bits(bits: u8) -> Result<Piece, PieceError> {
        if bits == 0 {
            Err(PieceError::NoOpenSides)
        } else if bits > 0b1111 {
            Err(PieceError::UnknownBits(bits))
        } else {
            Ok(Piece(bits))
        }
    }

    /// Builds a piece from the listed sides. Repeats are harmless.
    ///
    /// # Errors
    ///
    /// Fails when the list is empty.
    pub fn from_sides(sides: &[Side]) -> Result<Piece, PieceError> {
        let bits = sides.iter().fold(0, |bits, side| bits | side.bit());
        Piece::from_bits(bits)
    }

    /// The side bits, between 1 and 15.
    #[must_use]
    pub const fn bits(self) -> u8 {
        self.0
    }

    /// Whether the given side is open.
    #[must_use]
    pub const fn is_open(self, side: Side) -> bool {
        self.0 & side.bit() != 0
    }

    /// How many sides are open, between 1 and 4.
    #[must_use]
    pub const fn open_count(self) -> u32 {
        self.0.count_ones()
    }

    /// A terminal has exactly one open side. It is a shape, not a type.
    #[must_use]
    pub const fn is_terminal(self) -> bool {
        self.open_count() == 1
    }

    /// A four-way piece looks the same in every orientation.
    #[must_use]
    pub const fn is_four_way(self) -> bool {
        self.open_count() == 4
    }

    /// The piece after one quarter-turn.
    #[must_use]
    pub const fn rotated(self, turn: Turn) -> Piece {
        let bits = self.0;
        let turned = match turn {
            Turn::Clockwise => (bits << 1 | bits >> 3) & 0b1111,
            Turn::CounterClockwise => (bits >> 1 | bits << 3) & 0b1111,
        };
        Piece(turned)
    }

    /// The fewest quarter-turns that make this piece look like `target`, and
    /// which way to turn. Pieces that look the same in several orientations
    /// take the cheapest. `None` when the shapes differ.
    #[must_use]
    pub fn turns_to(self, target: Piece) -> Option<(Turn, u8)> {
        let mut clockwise = self;
        let mut counter = self;
        for count in 0..=2 {
            if clockwise == target {
                return Some((Turn::Clockwise, count));
            }
            if counter == target {
                return Some((Turn::CounterClockwise, count));
            }
            clockwise = clockwise.rotated(Turn::Clockwise);
            counter = counter.rotated(Turn::CounterClockwise);
        }
        None
    }

    /// The line-drawing character that shows this piece.
    #[must_use]
    pub const fn glyph(self) -> char {
        GLYPHS[self.0 as usize]
    }

    /// The piece that a line-drawing character shows, if any.
    #[must_use]
    pub fn from_glyph(glyph: char) -> Option<Piece> {
        let index = GLYPHS.iter().skip(1).position(|&known| known == glyph)?;
        // The skipped unused entry shifts every index down by one.
        u8::try_from(index + 1).ok().map(Piece)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn a_piece_needs_an_open_side() {
        assert_eq!(Piece::from_bits(0), Err(PieceError::NoOpenSides));
        assert_eq!(Piece::from_sides(&[]), Err(PieceError::NoOpenSides));
        assert_eq!(Piece::from_bits(16), Err(PieceError::UnknownBits(16)));
    }

    #[test]
    fn a_quarter_turn_moves_each_side_clockwise() {
        let corner = Piece::from_sides(&[Side::North, Side::East]).unwrap();

        let turned = corner.rotated(Turn::Clockwise);

        assert_eq!(
            turned,
            Piece::from_sides(&[Side::East, Side::South]).unwrap()
        );
        assert_eq!(corner.rotated(Turn::CounterClockwise).bits(), 0b1001);
    }

    #[test]
    fn every_glyph_reads_back_as_its_piece() {
        for bits in 1..=15 {
            let piece = Piece::from_bits(bits).unwrap();

            assert_eq!(Piece::from_glyph(piece.glyph()), Some(piece));
        }
        assert_eq!(Piece::from_glyph('x'), None);
    }

    proptest! {
        #[test]
        fn construction_accepts_exactly_the_non_empty_four_bit_sets(bits in any::<u8>()) {
            prop_assert_eq!(Piece::from_bits(bits).is_ok(), (1..=15).contains(&bits));
        }

        #[test]
        fn rotation_preserves_the_number_of_open_sides(bits in 1u8..=15, turns in 0..8) {
            let mut piece = Piece::from_bits(bits).unwrap();
            for _ in 0..turns {
                piece = piece.rotated(Turn::Clockwise);
                prop_assert_eq!(piece.open_count(), bits.count_ones());
                prop_assert!(piece.bits() >= 1);
            }
        }

        #[test]
        fn opposite_turns_cancel_and_four_turns_return(bits in 1u8..=15) {
            let piece = Piece::from_bits(bits).unwrap();
            let back = piece.rotated(Turn::Clockwise).rotated(Turn::CounterClockwise);
            let around = (0..4).fold(piece, |p, _| p.rotated(Turn::Clockwise));

            prop_assert_eq!(back, piece);
            prop_assert_eq!(around, piece);
        }
    }
}
