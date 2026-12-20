//! Helpers shared by the tests of several modules.

use crate::board::{Board, BoardError, Pos};
use crate::piece::{Piece, Turn};
use alloc::vec::Vec;
use proptest::prelude::*;

/// Builds a board from rows of glyphs, where `·` is an empty cell.
pub fn board_from_glyphs(wrap: bool, server: (u8, u8), rows: &[&str]) -> Result<Board, BoardError> {
    let cells: Vec<Option<Piece>> = rows
        .iter()
        .flat_map(|row| row.chars().map(Piece::from_glyph))
        .collect();
    let width = rows.first().map_or(0, |row| row.chars().count());
    Board::new(width, rows.len(), wrap, Pos::new(server.0, server.1), cells)
}

/// A small deterministic mixer, so that one seed can drive many choices.
fn mix(seed: u64, salt: u64) -> u64 {
    let mut x = seed ^ salt.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    x ^= x >> 30;
    x = x.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^= x >> 27;
    x = x.wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

fn find(parents: &mut [usize], mut x: usize) -> usize {
    while parents[x] != x {
        parents[x] = parents[parents[x]];
        x = parents[x];
    }
    x
}

/// A full spanning-tree board, optionally with every piece turned at random.
///
/// Every cell holds a piece, and the open-side total is exactly right, so the
/// board is valid. Unscrambled, it is solved.
pub fn tree_board(width: usize, height: usize, wrap: bool, seed: u64, scramble: bool) -> Board {
    let index = |col: usize, row: usize| row * width + col;
    // Each cell may link east and south, wrapping if allowed.
    let mut edges: Vec<(usize, usize, u8, u8)> = Vec::new();
    for row in 0..height {
        for col in 0..width {
            if col + 1 < width || wrap {
                edges.push((
                    index(col, row),
                    index((col + 1) % width, row),
                    0b0010,
                    0b1000,
                ));
            }
            if row + 1 < height || wrap {
                edges.push((
                    index(col, row),
                    index(col, (row + 1) % height),
                    0b0100,
                    0b0001,
                ));
            }
        }
    }
    edges.sort_by_key(|&(a, b, _, _)| mix(seed, (a * 4096 + b) as u64));
    let mut parents: Vec<usize> = (0..width * height).collect();
    let mut bits = alloc::vec![0u8; width * height];
    for (a, b, out, back) in edges {
        let (ra, rb) = (find(&mut parents, a), find(&mut parents, b));
        if ra != rb {
            parents[ra] = rb;
            bits[a] |= out;
            bits[b] |= back;
        }
    }
    let cells = bits
        .iter()
        .enumerate()
        .map(|(i, &b)| {
            let mut piece = Piece::from_bits(b).unwrap();
            if scramble {
                for _ in 0..mix(seed, 1_000_000 + i as u64) % 4 {
                    piece = piece.rotated(Turn::Clockwise);
                }
            }
            Some(piece)
        })
        .collect();
    // The server avoids every edge, so it lands among the inner cells.
    let inner = |salt: u64, size: usize| {
        let choices = u64::try_from(size - 2).unwrap();
        1 + u8::try_from(mix(seed, salt) % choices).unwrap()
    };
    let (col, row) = (inner(7, width), inner(8, height));
    Board::new(width, height, wrap, Pos::new(col, row), cells).unwrap()
}

/// Strategy for valid boards of 3x3 to 8x8, scrambled or solved.
pub fn arb_board(scramble: bool) -> impl Strategy<Value = Board> {
    (3usize..=8, 3usize..=8, any::<bool>(), any::<u64>())
        .prop_map(move |(w, h, wrap, seed)| tree_board(w, h, wrap, seed, scramble))
}
