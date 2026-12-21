//! The generator: grows a random tree, checks the level's rules, and scrambles.
//!
//! The core exposes one attempt at a time. The caller loops over attempt
//! numbers, so a worker can check for cancellation between attempts without
//! the core knowing about threads. Cancelling only discards a result, so it
//! never changes which puzzle a seed produces.
//!
//! # When the generator version must change
//!
//! A puzzle is identified by its rules, its seed, and this version. Anything
//! that can change the puzzle for a fixed seed needs a new
//! [`GENERATOR_VERSION`], and old codes are then refused:
//!
//! - the random key, the stream per attempt, or how a range is chosen,
//! - the order in which random choices are drawn,
//! - any value in [`Limits::CURRENT`],
//! - the solver: its rules, the order it applies them, and how it counts
//!   steps. A better solver can prove a board unique that used to reach the
//!   step limit, so that an earlier attempt succeeds. Few golden puzzles
//!   reach the limit, so the golden tests rarely notice.
//!
//! If a golden puzzle test fails, either the change was a mistake or the
//! version must increase.

use crate::board::{Board, Pos};
use crate::code::PuzzleCode;
use crate::game::Game;
use crate::level::{LevelRules, ServerPlacement};
use crate::piece::{Piece, Side, Turn};
use crate::snapshot::Snapshot;
use crate::solver::{Outcome, solve};
use alloc::string::ToString;
use alloc::vec;
use alloc::vec::Vec;
use chacha20::ChaCha8Rng;
use chacha20::rand_core::{Rng, SeedableRng};
use core::fmt;

/// The version of the generator. See the module documentation for what
/// requires raising it.
pub const GENERATOR_VERSION: u8 = 1;

/// How much work generation may do. These are amounts of work, never time, so
/// that results do not depend on the machine.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// Attempts before giving up.
    pub attempts: u32,
    /// Solver steps in one attempt's uniqueness check.
    pub solver_steps: u64,
    /// Scrambles of one board before giving up on it.
    pub scrambles: u32,
}

impl Limits {
    /// The limits that define the current generator version.
    ///
    /// **Changing any of these values, or anything in the solver that changes
    /// which boards it settles within `solver_steps` (its rules, their order,
    /// or how steps are counted), can change which puzzle a seed produces.
    /// That requires a new [`GENERATOR_VERSION`].** The golden puzzle tests
    /// catch most such changes, but few golden boards reach the step limit,
    /// so a solver improvement can slip past them.
    ///
    /// The values come from `examples/measure.rs` and decision-0013:
    ///
    /// - `attempts`: the built-in levels succeed on 70% to 99% of attempts,
    ///   so 200 attempts fail less than once in a million by a wide margin
    ///   (a test checks this). Larger wrapping levels that need a unique
    ///   solution may still fail, which is reported and never worked around.
    /// - `solver_steps`: a 64x64 attempt that runs into this limit took about
    ///   0.35 seconds in a release build, well under the one second that keeps
    ///   cancelling prompt.
    /// - `scrambles`: a random turning of every piece almost never leaves the
    ///   board solved, so a few dozen tries are plenty.
    pub const CURRENT: Limits = Limits {
        attempts: 200,
        solver_steps: 10_000_000,
        scrambles: 64,
    };
}

/// A scrambled board and what is known about it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Puzzle {
    board: Board,
    par: u32,
    code: PuzzleCode,
}

impl Puzzle {
    /// The starting board.
    #[must_use]
    pub const fn board(&self) -> &Board {
        &self.board
    }

    /// The fewest quarter-turns that undo the scramble, at least one.
    #[must_use]
    pub const fn par(&self) -> u32 {
        self.par
    }

    /// The code that reproduces this puzzle.
    #[must_use]
    pub const fn code(&self) -> &PuzzleCode {
        &self.code
    }

    /// A snapshot of the puzzle before the first move, with its par and code.
    #[must_use]
    pub fn snapshot(&self) -> Snapshot {
        // A new game is not paused, par is at least one, and a generated code
        // is one clean line, so taking a snapshot cannot fail.
        Snapshot::take(
            &Game::new(self.board.clone()),
            Some(self.par),
            Some(&self.code.to_string()),
        )
        .unwrap_or_else(|_| unreachable!("a new game always has a snapshot"))
    }
}

/// Why one attempt produced no puzzle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AttemptError {
    /// The level has no empty cells, but growth left one that cannot be reached.
    EmptyCell,
    /// The level needs a unique solution, and the board has more than one.
    NotUnique,
    /// The solver reached its limit, so uniqueness is not proven.
    UniquenessUnproven,
    /// Every scramble left the board solved.
    NoScramble,
}

impl fmt::Display for AttemptError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            AttemptError::EmptyCell => "a cell was left empty on a level that allows none",
            AttemptError::NotUnique => "the board has more than one solution",
            AttemptError::UniquenessUnproven => {
                "the solver reached its limit before proving the board unique"
            }
            AttemptError::NoScramble => "no scramble left the board unsolved",
        })
    }
}

impl core::error::Error for AttemptError {}

/// Every attempt failed. No rule was relaxed to get here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GenerateError {
    /// How many attempts were made.
    pub attempts: u32,
    /// Why the last one failed. `None` when the limits allowed no attempt.
    pub last: Option<AttemptError>,
}

impl fmt::Display for GenerateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "no puzzle in {} attempts", self.attempts)?;
        match self.last {
            Some(last) => write!(f, "; the last failed because {last}"),
            None => Ok(()),
        }
    }
}

impl core::error::Error for GenerateError {}

/// The 32-byte `ChaCha` key for a seed: the seed in little-endian order, then zeros.
#[must_use]
pub fn key(seed: u64) -> [u8; 32] {
    let mut key = [0; 32];
    key[..8].copy_from_slice(&seed.to_le_bytes());
    key
}

/// The random choices of one attempt, drawn from its own stream.
struct Draw(ChaCha8Rng);

impl Draw {
    fn new(seed: u64, attempt: u32) -> Draw {
        let mut rng = ChaCha8Rng::from_seed(key(seed));
        rng.set_stream(u64::from(attempt));
        Draw(rng)
    }

    /// A number from zero up to but not including `count`, without bias.
    ///
    /// Written here, not taken from a library, because a library's helper can
    /// give different numbers after an upgrade, which would silently change
    /// every puzzle. Values below `2^32 mod count` are discarded, so that each
    /// result is equally likely.
    fn below(&mut self, count: usize) -> usize {
        let count = u32::try_from(count).unwrap_or(u32::MAX).max(1);
        let discard = count.wrapping_neg() % count;
        loop {
            let value = self.0.next_u32();
            if value >= discard {
                return (value % count) as usize;
            }
        }
    }
}

/// How many cells stay empty on a level that allows them: a tenth, rounded to
/// the nearest whole cell.
const fn empty_target(cells: usize) -> usize {
    (cells + 5) / 10
}

fn side_bit(side: Side) -> u8 {
    1 << Side::ALL.iter().position(|&s| s == side).unwrap_or(0)
}

/// Makes one puzzle, or says why this attempt failed.
///
/// The steps follow the PRD: place the server, grow a random tree outward from
/// it, check the empty-cell and uniqueness rules, scramble, and work out par.
///
/// # Errors
///
/// Fails when this attempt breaks a rule. The caller tries the next attempt
/// number. Nothing is repaired and no rule is relaxed.
pub fn generate_attempt(
    rules: &LevelRules,
    seed: u64,
    attempt: u32,
    limits: &Limits,
) -> Result<Puzzle, AttemptError> {
    let mut draw = Draw::new(seed, attempt);
    let (width, height) = (rules.width(), rules.height());
    let server = match rules.server() {
        ServerPlacement::Centered => (width / 2, height / 2),
        ServerPlacement::Random => (1 + draw.below(width - 2), 1 + draw.below(height - 2)),
    };
    let solved = grow(*rules, server, &mut draw)?;
    if rules.unique() {
        match solve(&solved, limits.solver_steps) {
            Outcome::Unique(_) => {}
            Outcome::LimitReached(_) => return Err(AttemptError::UniquenessUnproven),
            // A tree just grown always has a solution, so `NoSolution` would be
            // a bug. Failing the attempt is the safe response.
            Outcome::NoSolution | Outcome::Multiple(..) => return Err(AttemptError::NotUnique),
        }
    }
    let (board, par) = scramble(&solved, limits, &mut draw)?;
    Ok(Puzzle {
        board,
        par,
        code: PuzzleCode::new(*rules, seed),
    })
}

/// Makes a puzzle by trying attempts one after another, up to the limit.
///
/// # Errors
///
/// Fails when every attempt does. The last reason is included.
pub fn generate(rules: &LevelRules, seed: u64, limits: &Limits) -> Result<Puzzle, GenerateError> {
    let mut last = None;
    for attempt in 0..limits.attempts {
        match generate_attempt(rules, seed, attempt, limits) {
            Ok(puzzle) => return Ok(puzzle),
            Err(error) => last = Some(error),
        }
    }
    Err(GenerateError {
        attempts: limits.attempts,
        last,
    })
}

/// The cell beyond one side of a cell, honoring wrapping.
fn step(width: usize, height: usize, wrap: bool, cell: usize, side: Side) -> Option<usize> {
    let (col, row) = (cell % width, cell / width);
    let (col, row) = match side {
        Side::North if row > 0 => (col, row - 1),
        Side::North if wrap => (col, height - 1),
        Side::South if row + 1 < height => (col, row + 1),
        Side::South if wrap => (col, 0),
        Side::West if col > 0 => (col - 1, row),
        Side::West if wrap => (width - 1, row),
        Side::East if col + 1 < width => (col + 1, row),
        Side::East if wrap => (0, row),
        _ => return None,
    };
    Some(row * width + col)
}

/// Grows a random tree from the server (randomized Prim): repeatedly extend a
/// random frontier piece into an empty neighboring cell.
fn grow(rules: LevelRules, server: (usize, usize), draw: &mut Draw) -> Result<Board, AttemptError> {
    let (width, height, wrap) = (rules.width(), rules.height(), rules.wraps());
    let cells = width * height;
    let server_cell = server.1 * width + server.0;
    let target = if rules.empty_cells() {
        cells - empty_target(cells)
    } else {
        cells
    };
    let mut bits = vec![0u8; cells];
    let mut filled = vec![false; cells];
    filled[server_cell] = true;
    let mut count = 1;
    let mut frontier = vec![server_cell];
    while count < target && !frontier.is_empty() {
        let at = draw.below(frontier.len());
        let cell = frontier[at];
        let limit = if cell == server_cell {
            if rules.four_way_server() { 4 } else { 3 }
        } else if rules.four_way_tiles() {
            4
        } else {
            3
        };
        let open: Vec<(Side, usize)> = Side::ALL
            .iter()
            .filter_map(|&side| {
                step(width, height, wrap, cell, side)
                    .filter(|&n| !filled[n])
                    .map(|n| (side, n))
            })
            .collect();
        if bits[cell].count_ones() >= limit || open.is_empty() {
            frontier.swap_remove(at);
            continue;
        }
        let (side, next) = open[draw.below(open.len())];
        bits[cell] |= side_bit(side);
        bits[next] |= side_bit(side.opposite());
        filled[next] = true;
        count += 1;
        frontier.push(next);
    }
    if !rules.empty_cells() && count < cells {
        return Err(AttemptError::EmptyCell);
    }
    let pieces = bits.iter().map(|&b| Piece::from_bits(b).ok()).collect();
    let pos = Pos::new(
        u8::try_from(server.0).unwrap_or(0),
        u8::try_from(server.1).unwrap_or(0),
    );
    Board::new(width, height, wrap, pos, pieces).map_err(|_| AttemptError::EmptyCell)
}

/// Gives every piece a random rotation, drawing for each piece in row-major
/// order, and tries again if the result is already solved.
fn scramble(
    solved: &Board,
    limits: &Limits,
    draw: &mut Draw,
) -> Result<(Board, u32), AttemptError> {
    for _ in 0..limits.scrambles {
        let cells: Vec<Option<Piece>> = solved
            .positions()
            .map(|pos| {
                solved.piece_at(pos).map(|piece| {
                    // Every piece draws, even a four-way one, so that the
                    // draws do not depend on which pieces look symmetric.
                    (0..draw.below(4)).fold(piece, |p, _| p.rotated(Turn::Clockwise))
                })
            })
            .collect();
        let Ok(board) = Board::new(
            solved.width(),
            solved.height(),
            solved.wraps(),
            solved.server(),
            cells,
        ) else {
            continue;
        };
        if board.liveness().count() == board.piece_count() {
            continue;
        }
        let par = board
            .pieces()
            .filter_map(|(pos, piece)| {
                let original = solved.piece_at(pos)?;
                piece.turns_to(original).map(|(_, turns)| u32::from(turns))
            })
            .sum();
        return Ok((board, par));
    }
    Err(AttemptError::NoScramble)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::{Action, Game, Status};
    use crate::level::builtin_levels;
    use crate::time::PlayTime;
    use alloc::string::ToString;
    use proptest::prelude::{ProptestConfig, Strategy, TestCaseError, any};
    use proptest::{prop_assert, prop_assert_eq, proptest};

    /// A small budget so that property tests stay quick. Not a real limit.
    const QUICK: Limits = Limits {
        attempts: 40,
        solver_steps: 200_000,
        scrambles: 64,
    };

    fn rules(w: usize, h: usize) -> LevelRules {
        LevelRules::new(w, h).unwrap()
    }

    fn arb_rules() -> impl Strategy<Value = LevelRules> {
        (
            3usize..=9,
            3usize..=9,
            any::<bool>(),
            any::<bool>(),
            any::<bool>(),
            any::<bool>(),
            any::<bool>(),
            any::<bool>(),
        )
            .prop_map(|(w, h, wrap, tiles, server4, random, unique, empty)| {
                rules(w, h)
                    .with_wrap(wrap)
                    .with_four_way_tiles(tiles)
                    .with_four_way_server(server4)
                    .with_server(if random {
                        ServerPlacement::Random
                    } else {
                        ServerPlacement::Centered
                    })
                    .with_unique(unique)
                    .with_empty_cells(empty)
            })
    }

    #[test]
    fn the_key_is_the_seed_in_little_endian_order_then_zeros() {
        let key = key(0x0102_0304_0506_0708);

        assert_eq!(key[..8], [8, 7, 6, 5, 4, 3, 2, 1]);
        assert_eq!(key[8..], [0; 24]);
    }

    #[test]
    fn each_attempt_draws_from_its_own_stream_of_the_keyed_cipher() {
        let mut direct = ChaCha8Rng::from_seed(key(42));
        direct.set_stream(7);
        let mut draw = Draw::new(42, 7);

        assert_eq!(draw.0.next_u32(), direct.next_u32());
        assert_ne!(Draw::new(42, 7).0.next_u32(), Draw::new(42, 8).0.next_u32());
    }

    #[test]
    fn range_selection_is_pinned_so_a_library_upgrade_cannot_change_puzzles() {
        let mut draw = Draw::new(1, 0);

        let drawn: Vec<usize> = (0..12).map(|i| draw.below(3 + i)).collect();

        assert_eq!(drawn, PINNED_DRAWS);
    }

    const PINNED_DRAWS: [usize; 12] = [1, 1, 2, 0, 2, 6, 5, 6, 7, 0, 12, 10];

    proptest! {
        #[test]
        fn a_range_choice_stays_in_range(seed in any::<u64>(), count in 1usize..5000) {
            let mut draw = Draw::new(seed, 0);
            for _ in 0..8 {
                prop_assert!(draw.below(count) < count);
            }
        }
    }

    #[test]
    fn a_range_choice_is_close_to_even() {
        let mut draw = Draw::new(5, 0);
        let mut seen = [0u32; 3];

        for _ in 0..30_000 {
            seen[draw.below(3)] += 1;
        }

        assert!(
            seen.iter().all(|&n| (9_000..11_000).contains(&n)),
            "{seen:?}"
        );
    }

    #[test]
    fn the_same_rules_seed_and_attempt_give_the_same_puzzle() {
        let rules = rules(6, 6).with_wrap(true);

        let a = generate_attempt(&rules, 9, 3, &Limits::CURRENT);
        let b = generate_attempt(&rules, 9, 3, &Limits::CURRENT);

        assert_eq!(a, b);
        assert_eq!(
            generate(&rules, 9, &Limits::CURRENT),
            generate(&rules, 9, &Limits::CURRENT)
        );
        assert_ne!(
            generate(&rules, 9, &Limits::CURRENT),
            generate(&rules, 10, &Limits::CURRENT)
        );
    }

    #[test]
    fn every_built_in_level_generates() {
        for level in builtin_levels() {
            let puzzle = generate(level.rules(), 1, &Limits::CURRENT).unwrap();

            assert_eq!(puzzle.code().rules(), level.rules());
            assert_eq!(puzzle.board().width(), level.rules().width());
        }
    }

    /// Turns every piece back by its par cost, in row-major order.
    fn win_by_turning_back(puzzle: &Puzzle, solution: &Board) -> Game {
        let mut game = Game::new(puzzle.board().clone());
        let mut millis = 0;
        for (pos, piece) in puzzle.board().pieces() {
            let target = solution.piece_at(pos).unwrap();
            let (turn, count) = piece.turns_to(target).unwrap();
            for _ in 0..count {
                millis += 1;
                game.apply(Action::Rotate { pos, turn }, PlayTime::from_millis(millis))
                    .unwrap();
            }
        }
        game
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(48))]

        #[test]
        fn a_generated_puzzle_obeys_every_rule_of_its_level(
            rules in arb_rules(),
            seed in any::<u64>(),
        ) {
            let Ok(puzzle) = generate(&rules, seed, &QUICK) else {
                // Some rule combinations legitimately run out of attempts, but
                // small ones must not. Skipping here must not hide a failure.
                prop_assert!(rules.width() * rules.height() > 40 || rules.unique() && rules.wraps() && !rules.four_way_tiles(), "{rules:?} failed");
                return Ok(());
            };
            let board = puzzle.board();
            let total = board.piece_count();

            // Server placement.
            let server = board.server();
            if rules.server() == ServerPlacement::Centered {
                prop_assert_eq!(
                    (usize::from(server.col), usize::from(server.row)),
                    (rules.width() / 2, rules.height() / 2)
                );
            }
            // Four-way limits.
            let server_piece = board.piece_at(server).unwrap();
            prop_assert!(rules.four_way_server() || !server_piece.is_four_way());
            prop_assert!(rules.four_way_tiles() || board.pieces()
                .filter(|&(pos, _)| pos != server)
                .all(|(_, piece)| !piece.is_four_way()));
            // Empty cells.
            let cells = rules.width() * rules.height();
            if rules.empty_cells() {
                prop_assert!(total < cells);
                prop_assert!(total + (cells + 5) / 10 <= cells || total + (cells + 5) / 10 >= cells - 3, "{total} of {cells}");
                prop_assert!(total + (cells + 5) / 10 + 3 >= cells);
            } else {
                prop_assert_eq!(total, cells);
            }
            // Solvable, unsolved, and unique when required.
            prop_assert!(board.liveness().count() < total);
            prop_assert!(puzzle.par() >= 1);
            let outcome = solve(board, u64::MAX);
            prop_assert!(!matches!(outcome, Outcome::NoSolution));
            if rules.unique() {
                prop_assert!(matches!(outcome, Outcome::Unique(_)));
            }
        }

        #[test]
        fn turning_every_piece_back_wins_a_unique_puzzle_in_exactly_par(
            w in 3usize..=8,
            h in 3usize..=8,
            wrap in any::<bool>(),
            seed in any::<u64>(),
        ) {
            let rules = rules(w, h).with_wrap(wrap);
            let puzzle = generate(&rules, seed, &QUICK).map_err(|e| TestCaseError::fail(e.to_string()))?;
            let Outcome::Unique(solution) = solve(puzzle.board(), u64::MAX) else {
                return Err(TestCaseError::fail("a unique level gave a different outcome"));
            };

            let game = win_by_turning_back(&puzzle, solution.board());

            prop_assert_eq!(game.status(), Status::Won);
            prop_assert_eq!(game.moves(), puzzle.par());
        }
    }

    #[test]
    fn reaching_the_attempt_limit_fails_and_never_relaxes_a_rule() {
        // With one solver step, uniqueness is never proven.
        let starved = Limits {
            solver_steps: 1,
            attempts: 5,
            ..Limits::CURRENT
        };
        let rules = rules(5, 5);

        let error = generate(&rules, 1, &starved).unwrap_err();

        assert_eq!(error.attempts, 5);
        assert_eq!(error.last, Some(AttemptError::UniquenessUnproven));
        // The same level without the requirement does succeed.
        assert!(generate(&rules.with_unique(false), 1, &starved).is_ok());
    }

    /// The chance that every attempt fails, from a success rate measured on a
    /// fixed set of attempts and lowered by three standard errors.
    fn failure_odds(rules: LevelRules, samples: u32) -> f64 {
        let successes = u32::try_from(
            (0..samples)
                .filter(|&attempt| generate_attempt(&rules, 777, attempt, &Limits::CURRENT).is_ok())
                .count(),
        )
        .unwrap();
        let rate = f64::from(successes) / f64::from(samples);
        let error = (rate * (1.0 - rate) / f64::from(samples)).sqrt();
        let pessimistic = (rate - 3.0 * error).max(0.0);
        (1.0 - pessimistic).powi(i32::try_from(Limits::CURRENT.attempts).unwrap())
    }

    #[test]
    fn the_attempt_limit_makes_failure_of_a_built_in_level_a_one_in_a_million_event_at_most() {
        for level in builtin_levels() {
            let odds = failure_odds(*level.rules(), 600);

            assert!(odds < 1e-6, "{}: {odds:e}", level.id());
        }
    }

    #[test]
    #[ignore = "meaningful only in a release build: cargo test --release -- --ignored"]
    fn a_sixty_four_square_attempt_takes_under_a_second() {
        let rules = rules(64, 64)
            .with_wrap(true)
            .with_four_way_tiles(false)
            .with_server(ServerPlacement::Random);

        for attempt in 0..10 {
            let start = std::time::Instant::now();
            let _ = generate_attempt(&rules, 5, attempt, &Limits::CURRENT);
            let took = start.elapsed();

            assert!(took.as_secs_f64() < 1.0, "attempt {attempt} took {took:?}");
        }
    }

    #[test]
    fn zero_attempts_fail_at_once() {
        let none = Limits {
            attempts: 0,
            ..Limits::CURRENT
        };

        let error = generate(&rules(5, 5), 1, &none).unwrap_err();

        assert_eq!(error.last, None);
        assert_eq!(error.to_string(), "no puzzle in 0 attempts");
    }

    #[test]
    fn a_scramble_that_never_leaves_the_board_unsolved_is_a_failed_attempt() {
        let no_scrambles = Limits {
            scrambles: 0,
            ..Limits::CURRENT
        };

        assert_eq!(
            generate_attempt(&rules(5, 5), 1, 0, &no_scrambles),
            Err(AttemptError::NoScramble)
        );
    }

    #[test]
    fn about_a_tenth_of_the_cells_are_empty_when_allowed() {
        let rules = rules(10, 10).with_empty_cells(true).with_unique(false);

        let puzzle = generate(&rules, 3, &Limits::CURRENT).unwrap();

        let empty = 100 - puzzle.board().piece_count();
        assert!((10..=14).contains(&empty), "{empty} empty cells");
    }
}
