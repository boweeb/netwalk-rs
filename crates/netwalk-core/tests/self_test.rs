//! The self-test: generate puzzles, solve them, play the solutions, and check
//! that every game is won. It tests the generator, solver, and rules against
//! each other.
//!
//! It runs a small number of puzzles for each level by default. Run it longer
//! with `NETWALK_SELF_TEST=500 cargo test -p netwalk-core --release --test self_test`.

#![allow(missing_docs, clippy::unwrap_used, clippy::expect_used)]

use netwalk_core::{
    Action, Game, LevelRules, Limits, Outcome, PlayTime, ServerPlacement, Snapshot, Status,
    builtin_levels, generate, solve,
};

/// Puzzles per level, from the environment or a small default.
fn count() -> u64 {
    std::env::var("NETWALK_SELF_TEST")
        .ok()
        .and_then(|text| text.parse().ok())
        .unwrap_or(6)
}

fn levels() -> Vec<(String, LevelRules)> {
    let mut levels: Vec<(String, LevelRules)> = builtin_levels()
        .iter()
        .map(|level| (level.id().to_string(), *level.rules()))
        .collect();
    let base = LevelRules::new(7, 6).unwrap();
    levels.extend([
        ("empty-cells".to_string(), base.with_empty_cells(true)),
        (
            "wrapping, random server, no four-way".to_string(),
            base.with_wrap(true)
                .with_four_way_tiles(false)
                .with_server(ServerPlacement::Random),
        ),
        ("not unique".to_string(), base.with_unique(false)),
    ]);
    levels
}

#[test]
fn every_generated_puzzle_is_won_by_playing_the_solvers_solution() {
    for (name, rules) in levels() {
        for seed in 0..count() {
            let context = format!("{name}, seed {seed}");
            let puzzle = generate(&rules, seed, &Limits::CURRENT)
                .unwrap_or_else(|error| panic!("{context}: {error}"));

            // The puzzle survives being written down and read back.
            let text = puzzle.snapshot().to_string();
            let read = Snapshot::parse(&text).unwrap();
            assert_eq!(read.board(), puzzle.board(), "{context}");

            let solution = match solve(puzzle.board(), Limits::CURRENT.solver_steps) {
                Outcome::Unique(solution) => solution,
                Outcome::Multiple(solution, _) if !rules.unique() => solution,
                other => panic!("{context}: unexpected outcome {other:?}"),
            };

            let mut game = Game::new(puzzle.board().clone());
            assert_eq!(game.status(), Status::Playing, "{context}");
            let mut millis = 0;
            for (pos, piece) in puzzle.board().pieces() {
                let target = solution.board().piece_at(pos).unwrap();
                let (turn, turns) = piece.turns_to(target).unwrap();
                for _ in 0..turns {
                    millis += 1;
                    game.apply(Action::Rotate { pos, turn }, PlayTime::from_millis(millis))
                        .unwrap();
                }
            }

            assert_eq!(game.status(), Status::Won, "{context}");
            if rules.unique() {
                assert_eq!(game.moves(), puzzle.par(), "{context}");
            }
        }
    }
}
