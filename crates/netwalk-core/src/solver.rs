//! The solver: deduction first, and search only when deduction runs out.
//!
//! It takes the board's shapes and ignores their current orientation. Each
//! cell starts with the set of orientations its shape allows, with those that
//! look identical counted once, and the rules below remove the impossible ones.
//!
//! # Steps
//!
//! Work is counted in steps, so that a limit never depends on the machine:
//!
//! - one each time the side-agreement rule examines a cell, whether or not
//!   that narrows it,
//! - one for each piece, every time the loop and sealed-group rules are run
//!   over the whole board,
//! - one for each orientation assumed by the try-each-orientation rule,
//! - one for each node the search visits.
//!
//! The queue is first in, first out. It starts with every cell in row-major
//! order. A narrowed cell then queues its neighbors in north, east, south,
//! west order, skipping any already queued.
//!
//! **Changing any rule, the order of deduction, or what counts as a step can
//! change which boards reach the limit, and so which puzzles a seed produces.
//! That requires a new generator version.** See `generator::GENERATOR_VERSION`.

use crate::board::{Board, Pos};
use crate::piece::{Piece, Side, Turn};
use alloc::collections::VecDeque;
use alloc::vec;
use alloc::vec::Vec;

/// A board with every piece turned so that all of them are live.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Solution(Board);

impl Solution {
    /// The solved board.
    #[must_use]
    pub const fn board(&self) -> &Board {
        &self.0
    }
}

/// What the solver found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// No arrangement of the pieces connects them all.
    NoSolution,
    /// Exactly one arrangement does.
    Unique(Solution),
    /// At least two do. These are the first two found.
    Multiple(Solution, Solution),
    /// The step limit was reached first. This is not an answer: it holds the
    /// first solution if one was found, but says nothing about uniqueness.
    LimitReached(Option<Solution>),
}

/// An outcome and the work it took.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Report {
    /// What was found.
    pub outcome: Outcome,
    /// How many steps were taken, counted as described in the module docs.
    pub steps: u64,
}

/// Solves a board, giving up after `step_limit` steps.
#[must_use]
pub fn solve(board: &Board, step_limit: u64) -> Outcome {
    solve_with_report(board, step_limit).outcome
}

/// Solves a board and also reports the steps taken.
#[must_use]
pub fn solve_with_report(board: &Board, step_limit: u64) -> Report {
    let grid = Grid::new(board);
    let mut budget = Budget {
        steps: 0,
        limit: step_limit,
    };
    let mut found = Vec::new();
    let finished = search(&grid, &mut budget, &mut found);
    let mut found = found.into_iter();
    let outcome = match (finished, found.next(), found.next()) {
        (Err(Halt::Limit), first, _) => Outcome::LimitReached(first),
        (_, Some(first), Some(second)) => Outcome::Multiple(first, second),
        (_, Some(first), None) => Outcome::Unique(first),
        (_, None, _) => Outcome::NoSolution,
    };
    Report {
        outcome,
        steps: budget.steps,
    }
}

/// Which of the later rules are in use. Side agreement is always on, because
/// every other rule builds on it.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Rules {
    /// Two pieces already connected cannot gain another connection.
    pub loops: bool,
    /// A group with no way out must be the whole network.
    pub sealed: bool,
    /// Assume each remaining orientation and reject those that fail.
    pub probe: bool,
}

impl Rules {
    pub(crate) const ALL: Rules = Rules {
        loops: true,
        sealed: true,
        probe: true,
    };
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Halt {
    Contradiction,
    Limit,
}

struct Budget {
    steps: u64,
    limit: u64,
}

impl Budget {
    fn spend(&mut self, steps: u64) -> Result<(), Halt> {
        self.steps += steps;
        if self.steps > self.limit {
            Err(Halt::Limit)
        } else {
            Ok(())
        }
    }
}

/// No neighbor: the edge of a bounded board.
const NONE: usize = usize::MAX;

/// The side across from a side index.
const fn across(side: usize) -> usize {
    (side + 2) % 4
}

/// Everything about the board that deduction does not change.
struct Grid {
    width: usize,
    height: usize,
    wrap: bool,
    server: Pos,
    shapes: Vec<Option<Piece>>,
    /// The neighbor beyond each side, in north, east, south, west order.
    neighbors: Vec<[usize; 4]>,
    /// For each cell and side, the orientations that leave the side open.
    /// Orientation `r` is the shape turned `r` quarter-turns clockwise.
    opens: Vec<[u8; 4]>,
    /// The orientations that look different, which is all of them for a
    /// piece that has no symmetry. An empty cell has one.
    initial: Vec<u8>,
    pieces: usize,
}

impl Grid {
    fn new(board: &Board) -> Grid {
        let (width, height) = (board.width(), board.height());
        let cells = width * height;
        let mut shapes = Vec::with_capacity(cells);
        let mut neighbors = Vec::with_capacity(cells);
        let mut opens = Vec::with_capacity(cells);
        let mut initial = Vec::with_capacity(cells);
        for pos in board.positions() {
            let shape = board.piece_at(pos);
            neighbors.push(Side::ALL.map(|side| {
                board
                    .neighbor(pos, side)
                    .and_then(|n| board.index(n))
                    .unwrap_or(NONE)
            }));
            let mut cell_opens = [0u8; 4];
            let mut distinct = 0u8;
            if let Some(shape) = shape {
                let mut turned = shape;
                let mut seen: Vec<Piece> = Vec::new();
                for r in 0..4 {
                    for (index, side) in Side::ALL.iter().enumerate() {
                        if turned.is_open(*side) {
                            cell_opens[index] |= 1 << r;
                        }
                    }
                    if !seen.contains(&turned) {
                        seen.push(turned);
                        distinct |= 1 << r;
                    }
                    turned = turned.rotated(Turn::Clockwise);
                }
            } else {
                distinct = 1;
            }
            shapes.push(shape);
            opens.push(cell_opens);
            initial.push(distinct);
        }
        Grid {
            width,
            height,
            wrap: board.wraps(),
            server: board.server(),
            pieces: board.piece_count(),
            shapes,
            neighbors,
            opens,
            initial,
        }
    }

    const fn cells(&self) -> usize {
        self.width * self.height
    }

    /// Whether some remaining orientation of `cell` opens `side`.
    fn can_open(&self, cand: &[u8], cell: usize, side: usize) -> bool {
        cand[cell] & self.opens[cell][side] != 0
    }

    /// Whether some remaining orientation of `cell` closes `side`.
    fn can_close(&self, cand: &[u8], cell: usize, side: usize) -> bool {
        cand[cell] & !self.opens[cell][side] != 0
    }

    /// Whether every remaining orientation of `cell` opens `side`.
    fn must_open(&self, cand: &[u8], cell: usize, side: usize) -> bool {
        !self.can_close(cand, cell, side)
    }

    /// The board with every cell turned to its only remaining orientation,
    /// when that board really connects everything.
    fn solution(&self, cand: &[u8]) -> Option<Solution> {
        let cells = self
            .shapes
            .iter()
            .zip(cand)
            .map(|(shape, mask)| {
                shape.map(|piece| {
                    (0..mask.trailing_zeros()).fold(piece, |p, _| p.rotated(Turn::Clockwise))
                })
            })
            .collect();
        let board = Board::new(self.width, self.height, self.wrap, self.server, cells).ok()?;
        (board.liveness().count() == self.pieces).then_some(Solution(board))
    }
}

/// Repeats side agreement and the global rules until nothing changes.
///
/// `changed` names the cells whose possibilities were just narrowed, so that
/// they and their neighbors are looked at again.
fn propagate(
    grid: &Grid,
    cand: &mut [u8],
    changed: &[usize],
    rules: Rules,
    budget: &mut Budget,
) -> Result<(), Halt> {
    let mut queue = VecDeque::new();
    let mut queued = vec![false; grid.cells()];
    let enqueue = |cell: usize, queue: &mut VecDeque<usize>, queued: &mut [bool]| {
        if cell != NONE && !queued[cell] {
            queued[cell] = true;
            queue.push_back(cell);
        }
    };
    for &cell in changed {
        enqueue(cell, &mut queue, &mut queued);
        for &n in &grid.neighbors[cell] {
            enqueue(n, &mut queue, &mut queued);
        }
    }
    loop {
        while let Some(cell) = queue.pop_front() {
            queued[cell] = false;
            budget.spend(1)?;
            if agree(grid, cand, cell)? {
                for &n in &grid.neighbors[cell] {
                    enqueue(n, &mut queue, &mut queued);
                }
            }
        }
        if !(rules.loops || rules.sealed) {
            return Ok(());
        }
        let touched = global(grid, cand, rules, budget)?;
        if touched.is_empty() {
            return Ok(());
        }
        for cell in touched {
            enqueue(cell, &mut queue, &mut queued);
            for &n in &grid.neighbors[cell] {
                enqueue(n, &mut queue, &mut queued);
            }
        }
    }
}

/// Side agreement for one cell: an orientation stays only if every neighbor
/// has an orientation that matches it across the border. Grid edges that do
/// not wrap, and empty cells, are always closed.
fn agree(grid: &Grid, cand: &mut [u8], cell: usize) -> Result<bool, Halt> {
    let before = cand[cell];
    let mut now = before;
    for side in 0..4 {
        let opens = grid.opens[cell][side];
        let neighbor = grid.neighbors[cell][side];
        if neighbor == NONE {
            now &= !opens;
            continue;
        }
        let facing = across(side);
        if !grid.can_open(cand, neighbor, facing) {
            now &= !opens;
        }
        if !grid.can_close(cand, neighbor, facing) {
            now &= opens;
        }
    }
    if now == 0 {
        return Err(Halt::Contradiction);
    }
    cand[cell] = now;
    Ok(now != before)
}

struct Groups {
    parent: Vec<usize>,
    size: Vec<usize>,
}

impl Groups {
    fn new(cells: usize) -> Groups {
        Groups {
            parent: (0..cells).collect(),
            size: vec![1; cells],
        }
    }

    fn find(&mut self, mut cell: usize) -> usize {
        while self.parent[cell] != cell {
            self.parent[cell] = self.parent[self.parent[cell]];
            cell = self.parent[cell];
        }
        cell
    }

    /// Joins two groups. Returns false when they were one already.
    fn join(&mut self, a: usize, b: usize) -> bool {
        let (a, b) = (self.find(a), self.find(b));
        if a == b {
            return false;
        }
        self.parent[a] = b;
        self.size[b] += self.size[a];
        true
    }
}

/// One border between two pieces: the first cell's side, and the cell beyond.
struct Border {
    cell: usize,
    side: usize,
    other: usize,
}

/// Keeps only the orientations in `keep`, noting the cell if that removed any.
fn narrow(cand: &mut [u8], touched: &mut Vec<usize>, cell: usize, keep: u8) -> Result<(), Halt> {
    let now = cand[cell] & keep;
    if now == 0 {
        return Err(Halt::Contradiction);
    }
    if now != cand[cell] {
        cand[cell] = now;
        touched.push(cell);
    }
    Ok(())
}

/// The loop and sealed-group rules, over the whole board. Returns the cells
/// that were narrowed.
fn global(
    grid: &Grid,
    cand: &mut [u8],
    rules: Rules,
    budget: &mut Budget,
) -> Result<Vec<usize>, Halt> {
    budget.spend(grid.pieces as u64)?;
    // Every border between two pieces is seen once, from its west or north cell.
    let borders: Vec<Border> = (0..grid.cells())
        .filter(|&cell| grid.shapes[cell].is_some())
        .flat_map(|cell| [Side::East, Side::South].map(|side| (cell, side as usize)))
        .filter_map(|(cell, side)| {
            let other = grid.neighbors[cell][side];
            (other != NONE && grid.shapes[other].is_some()).then_some(Border { cell, side, other })
        })
        .collect();
    let mut groups = Groups::new(grid.cells());
    let mut possible = Vec::new();
    for border in &borders {
        let facing = across(border.side);
        if grid.must_open(cand, border.cell, border.side)
            && grid.must_open(cand, border.other, facing)
        {
            if !groups.join(border.cell, border.other) {
                return Err(Halt::Contradiction);
            }
        } else if grid.can_open(cand, border.cell, border.side)
            && grid.can_open(cand, border.other, facing)
        {
            possible.push(border);
        }
    }
    let mut touched = Vec::new();
    let close = |cand: &mut [u8], touched: &mut Vec<usize>, border: &Border| {
        narrow(
            cand,
            touched,
            border.cell,
            !grid.opens[border.cell][border.side],
        )?;
        narrow(
            cand,
            touched,
            border.other,
            !grid.opens[border.other][across(border.side)],
        )
    };
    if rules.loops {
        for border in &possible {
            if groups.find(border.cell) == groups.find(border.other) {
                close(cand, &mut touched, border)?;
            }
        }
    }
    if !touched.is_empty() || !rules.sealed {
        return Ok(touched);
    }
    // Count the ways out of each group.
    let mut ways = vec![0usize; grid.cells()];
    let mut only = vec![None; grid.cells()];
    for border in &possible {
        let (a, b) = (groups.find(border.cell), groups.find(border.other));
        if a != b {
            for root in [a, b] {
                ways[root] += 1;
                only[root] = Some(border);
            }
        }
    }
    for cell in 0..grid.cells() {
        if grid.shapes[cell].is_none() || groups.find(cell) != cell {
            continue;
        }
        if groups.size[cell] == grid.pieces {
            continue;
        }
        match (ways[cell], only[cell]) {
            (0, _) => return Err(Halt::Contradiction),
            (1, Some(border)) => {
                narrow(
                    cand,
                    &mut touched,
                    border.cell,
                    grid.opens[border.cell][border.side],
                )?;
                narrow(
                    cand,
                    &mut touched,
                    border.other,
                    grid.opens[border.other][across(border.side)],
                )?;
            }
            _ => {}
        }
    }
    Ok(touched)
}

/// Assumes each remaining orientation in turn and drops those that lead to a
/// contradiction. Returns whether anything was dropped.
fn probe(grid: &Grid, cand: &mut [u8], rules: Rules, budget: &mut Budget) -> Result<bool, Halt> {
    let mut dropped = false;
    for cell in 0..grid.cells() {
        for r in 0..4 {
            if cand[cell].count_ones() < 2 {
                break;
            }
            if cand[cell] >> r & 1 == 0 {
                continue;
            }
            budget.spend(1)?;
            let mut trial = cand.to_vec();
            trial[cell] = 1 << r;
            match propagate(grid, &mut trial, &[cell], rules, budget) {
                Err(Halt::Limit) => return Err(Halt::Limit),
                Err(Halt::Contradiction) => {
                    cand[cell] &= !(1 << r);
                    dropped = true;
                    propagate(grid, cand, &[cell], rules, budget)?;
                }
                Ok(()) => {}
            }
        }
    }
    Ok(dropped)
}

/// Deduction at its fullest: the rules, then trying orientations, until
/// nothing more is learned.
fn settle(
    grid: &Grid,
    cand: &mut [u8],
    changed: &[usize],
    rules: Rules,
    budget: &mut Budget,
) -> Result<(), Halt> {
    propagate(grid, cand, changed, rules, budget)?;
    if rules.probe {
        while probe(grid, cand, rules, budget)? {}
    }
    Ok(())
}

/// The undecided cell with the fewest orientations left, first in row-major
/// order among equals, and those orientations.
fn pick(cand: &[u8]) -> Option<(usize, u8)> {
    cand.iter()
        .enumerate()
        .filter(|(_, mask)| mask.count_ones() > 1)
        .min_by_key(|(cell, mask)| (mask.count_ones(), *cell))
        .map(|(cell, mask)| (cell, *mask))
}

struct Frame {
    cand: Vec<u8>,
    cell: usize,
    remaining: u8,
}

/// Depth-first search that stops at a second solution. It uses its own stack
/// instead of recursion, because a large board can need a deep one.
fn search(grid: &Grid, budget: &mut Budget, found: &mut Vec<Solution>) -> Result<(), Halt> {
    let everything: Vec<usize> = (0..grid.cells()).collect();
    let mut pending = Some((grid.initial.clone(), everything));
    let mut stack: Vec<Frame> = Vec::new();
    loop {
        if let Some((mut cand, changed)) = pending.take() {
            budget.spend(1)?;
            match settle(grid, &mut cand, &changed, Rules::ALL, budget) {
                Err(Halt::Limit) => return Err(Halt::Limit),
                Err(Halt::Contradiction) => {}
                Ok(()) => match pick(&cand) {
                    None => {
                        if let Some(solution) = grid.solution(&cand) {
                            found.push(solution);
                            if found.len() == 2 {
                                return Ok(());
                            }
                        }
                    }
                    Some((cell, remaining)) => stack.push(Frame {
                        cand,
                        cell,
                        remaining,
                    }),
                },
            }
        }
        let Some(frame) = stack.last_mut() else {
            return Ok(());
        };
        if frame.remaining == 0 {
            stack.pop();
            continue;
        }
        let r = frame.remaining.trailing_zeros();
        frame.remaining &= frame.remaining - 1;
        let mut child = frame.cand.clone();
        child[frame.cell] = 1 << r;
        pending = Some((child, vec![frame.cell]));
    }
}

/// What deduction alone settled, for tests: the orientations left per cell.
#[cfg(test)]
pub(crate) fn deduce(board: &Board, rules: Rules) -> Option<Vec<u8>> {
    let grid = Grid::new(board);
    let mut budget = Budget {
        steps: 0,
        limit: u64::MAX,
    };
    let mut cand = grid.initial.clone();
    let all: Vec<usize> = (0..grid.cells()).collect();
    settle(&grid, &mut cand, &all, rules, &mut budget)
        .ok()
        .map(|()| cand)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{arb_solver_board, board_from_glyphs, tree_board};
    use proptest::prelude::*;

    const NONE_ON: Rules = Rules {
        loops: false,
        sealed: false,
        probe: false,
    };

    fn board(wrap: bool, server: (u8, u8), rows: &[&str]) -> Board {
        board_from_glyphs(wrap, server, rows).unwrap()
    }

    fn decided(cand: &[u8]) -> bool {
        cand.iter().all(|mask| mask.is_power_of_two())
    }

    /// Every arrangement of the pieces that connects them all, found the slow
    /// way: try each orientation cell by cell, rejecting a mismatch across any
    /// border as soon as both cells are placed. Stops counting at two.
    fn brute_force(board: &Board) -> usize {
        struct Search<'a> {
            board: &'a Board,
            positions: Vec<Pos>,
            shapes: Vec<Option<Piece>>,
            placed: Vec<Option<Piece>>,
            found: usize,
        }
        impl Search<'_> {
            fn fits(&self, at: usize, piece: Option<Piece>) -> bool {
                let pos = self.positions[at];
                Side::ALL.iter().all(|&side| {
                    let open = piece.is_some_and(|p| p.is_open(side));
                    match self.board.neighbor(pos, side) {
                        None => !open,
                        Some(n) => {
                            let index = self.board.index(n).unwrap();
                            index >= at
                                || self.placed[index].is_some_and(|p| p.is_open(side.opposite()))
                                    == open
                        }
                    }
                })
            }

            fn run(&mut self, at: usize) {
                if self.found >= 2 {
                    return;
                }
                if at == self.positions.len() {
                    let cells = self.placed.clone();
                    let solved = Board::new(
                        self.board.width(),
                        self.board.height(),
                        self.board.wraps(),
                        self.board.server(),
                        cells,
                    )
                    .unwrap();
                    if solved.liveness().count() == self.board.piece_count() {
                        self.found += 1;
                    }
                    return;
                }
                let Some(shape) = self.shapes[at] else {
                    if self.fits(at, None) {
                        self.placed[at] = None;
                        self.run(at + 1);
                    }
                    return;
                };
                let mut seen = Vec::new();
                let mut turned = shape;
                for _ in 0..4 {
                    if !seen.contains(&turned) {
                        seen.push(turned);
                        if self.fits(at, Some(turned)) {
                            self.placed[at] = Some(turned);
                            self.run(at + 1);
                        }
                    }
                    turned = turned.rotated(Turn::Clockwise);
                }
            }
        }
        let positions: Vec<Pos> = board.positions().collect();
        let shapes: Vec<Option<Piece>> = positions.iter().map(|&p| board.piece_at(p)).collect();
        let mut search = Search {
            board,
            placed: vec![None; positions.len()],
            positions,
            shapes,
            found: 0,
        };
        search.run(0);
        search.found
    }

    fn is_solved(board: &Board) -> bool {
        board.liveness().count() == board.piece_count()
    }

    #[test]
    fn side_agreement_alone_settles_a_board_with_a_long_chain_of_forced_cells() {
        let board = board(false, (2, 1), &["╴┌│╶", "└├┐└", "╵├└╶"]);

        let cand = deduce(&board, NONE_ON).unwrap();

        assert!(decided(&cand));
        let Outcome::Unique(solution) = solve(&board, u64::MAX) else {
            panic!("expected a unique solution");
        };
        assert!(is_solved(solution.board()));
    }

    #[test]
    fn the_loop_rule_settles_what_side_agreement_cannot() {
        let board = board(false, (2, 1), &["┌│┤└╴", "│╶├├└", "╷╷└┤┌", "╷││┐╶"]);
        let loops_only = Rules {
            loops: true,
            ..NONE_ON
        };

        assert!(!decided(&deduce(&board, NONE_ON).unwrap()));
        assert!(decided(&deduce(&board, loops_only).unwrap()));
    }

    #[test]
    fn the_sealed_group_rule_rejects_a_board_that_the_loop_rule_cannot() {
        // Pieces were swapped on a solvable board. Two groups close in on
        // themselves, and only the sealed-group rule notices.
        let board = board(true, (1, 1), &["╵┬┼├┬", "├┐╵╷┤", "┴╷╴╴┐", "╷╵╴─╷"]);
        let loops_only = Rules {
            loops: true,
            ..NONE_ON
        };
        let with_sealed = Rules {
            sealed: true,
            ..loops_only
        };

        assert!(deduce(&board, loops_only).is_some());
        assert_eq!(deduce(&board, with_sealed), None);
        assert_eq!(solve(&board, u64::MAX), Outcome::NoSolution);
    }

    #[test]
    fn trying_each_orientation_settles_what_the_other_rules_cannot() {
        let board = board(true, (1, 2), &["┌╷╷", "┐─┐", "└┌│", "╴┘├"]);
        let without_probe = Rules {
            probe: false,
            ..Rules::ALL
        };

        assert!(!decided(&deduce(&board, without_probe).unwrap()));
        assert!(decided(&deduce(&board, Rules::ALL).unwrap()));
    }

    #[test]
    fn orientations_that_look_identical_count_once() {
        // A straight server turned half a circle is the same piece, so this
        // line has one solution, not two.
        let board = board(false, (1, 1), &["···", "╶─╴", "···"]);

        assert!(matches!(solve(&board, u64::MAX), Outcome::Unique(_)));
        assert_eq!(brute_force(&board), 1);
        let grid = Grid::new(&board);
        assert_eq!(grid.initial[4].count_ones(), 2, "a straight");
        assert_eq!(grid.initial[3].count_ones(), 4, "a terminal");
        assert_eq!(grid.initial[0].count_ones(), 1, "an empty cell");
    }

    #[test]
    fn a_four_way_piece_has_one_orientation() {
        let board = board(false, (1, 1), &["·╷·", "╴┼╶", "·╵·"]);

        let grid = Grid::new(&board);

        assert_eq!(grid.initial[4].count_ones(), 1);
        assert!(matches!(solve(&board, u64::MAX), Outcome::Unique(_)));
    }

    #[test]
    fn steps_are_counted_the_same_every_time() {
        let board = tree_board(5, 5, true, 99, true);

        let first = solve_with_report(&board, u64::MAX);
        let second = solve_with_report(&board, u64::MAX);

        assert_eq!(first, second);
        assert!(first.steps > 0);
    }

    #[test]
    fn the_orientation_a_board_is_given_in_does_not_matter() {
        let solved = tree_board(5, 4, false, 7, false);
        let scrambled = tree_board(5, 4, false, 7, true);

        assert_eq!(
            solve_with_report(&solved, u64::MAX),
            solve_with_report(&scrambled, u64::MAX)
        );
    }

    #[test]
    fn a_step_limit_of_zero_reaches_the_limit_at_once() {
        let board = tree_board(4, 4, false, 3, true);

        assert_eq!(solve(&board, 0), Outcome::LimitReached(None));
    }

    #[test]
    fn every_smaller_limit_reaches_the_limit_and_the_exact_one_finishes() {
        for seed in 0..40 {
            let board = tree_board(4, 4, seed % 2 == 0, seed, true);
            let full = solve_with_report(&board, u64::MAX);
            assert!(!matches!(full.outcome, Outcome::LimitReached(_)));

            let at_limit = solve_with_report(&board, full.steps);
            let below = solve_with_report(&board, full.steps - 1);

            assert_eq!(at_limit, full, "seed {seed}");
            assert!(
                matches!(below.outcome, Outcome::LimitReached(_)),
                "seed {seed}"
            );
        }
    }

    #[test]
    fn a_limit_can_arrive_after_a_first_solution_and_says_so() {
        let found = (0..60).any(|seed| {
            let board = tree_board(4, 4, true, seed, true);
            let full = solve_with_report(&board, u64::MAX);
            (0..full.steps).any(|limit| match solve(&board, limit) {
                Outcome::LimitReached(Some(solution)) => {
                    assert!(is_solved(solution.board()));
                    true
                }
                _ => false,
            })
        });

        assert!(
            found,
            "no limit fell between the first solution and the proof"
        );
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(120))]

        #[test]
        fn the_solver_agrees_with_brute_force(board in arb_solver_board()) {
            let expected = brute_force(&board);

            let outcome = solve(&board, u64::MAX);

            match outcome {
                Outcome::NoSolution => prop_assert_eq!(expected, 0),
                Outcome::Unique(solution) => {
                    prop_assert_eq!(expected, 1);
                    prop_assert!(is_solved(solution.board()));
                }
                Outcome::Multiple(a, b) => {
                    prop_assert_eq!(expected, 2);
                    prop_assert!(is_solved(a.board()) && is_solved(b.board()));
                    prop_assert_ne!(a, b);
                }
                Outcome::LimitReached(_) => prop_assert!(false, "no limit was set"),
            }
        }

        #[test]
        fn a_solution_keeps_every_shape_and_every_empty_cell(board in arb_solver_board()) {
            if let Outcome::Unique(solution) | Outcome::Multiple(solution, _) =
                solve(&board, u64::MAX)
            {
                for pos in board.positions() {
                    let before = board.piece_at(pos);
                    let after = solution.board().piece_at(pos);
                    prop_assert_eq!(before.is_some(), after.is_some());
                    if let (Some(before), Some(after)) = (before, after) {
                        prop_assert!(before.turns_to(after).is_some());
                    }
                }
            }
        }
    }
}
