//! Golden puzzles: the expected puzzle for a fixed set of rules and seeds.
//!
//! If one fails, either the change was a mistake or the generator version in
//! `generator.rs` must increase. After raising it on purpose, rewrite the
//! expected files with `NETWALK_BLESS=1 cargo test -p netwalk-core --test golden`.

#![allow(missing_docs, clippy::unwrap_used, clippy::expect_used)]

use netwalk_core::{
    GENERATOR_VERSION, LevelRules, Limits, ServerPlacement, builtin_levels, generate_attempt,
};
use std::path::PathBuf;

struct Case {
    name: &'static str,
    rules: LevelRules,
    seed: u64,
}

fn rules(width: usize, height: usize) -> LevelRules {
    LevelRules::new(width, height).unwrap()
}

fn cases() -> Vec<Case> {
    let mut cases: Vec<Case> = builtin_levels()
        .iter()
        .map(|level| Case {
            name: match level.id() {
                "newbie" => "newbie",
                "normal" => "normal",
                _ => "nerd",
            },
            rules: *level.rules(),
            seed: 20_261_220,
        })
        .collect();
    cases.extend([
        // Each generation rule, one at a time, away from the built-in levels.
        Case {
            name: "empty-cells",
            rules: rules(8, 7).with_empty_cells(true),
            seed: 11,
        },
        Case {
            name: "no-four-way-server",
            rules: rules(7, 6).with_four_way_server(false),
            seed: 12,
        },
        Case {
            name: "no-four-way-tiles",
            rules: rules(6, 7).with_four_way_tiles(false),
            seed: 13,
        },
        Case {
            name: "wrapping-random-server",
            rules: rules(9, 9)
                .with_wrap(true)
                .with_server(ServerPlacement::Random),
            seed: 14,
        },
        Case {
            name: "not-unique",
            rules: rules(7, 7).with_unique(false),
            seed: 15,
        },
        // A seed whose first attempt fails the uniqueness check, so the
        // attempt number and the independent streams are covered.
        Case {
            name: "later-attempt",
            rules: rules(10, 9)
                .with_wrap(true)
                .with_four_way_tiles(false)
                .with_server(ServerPlacement::Random),
            seed: 16,
        },
    ]);
    cases
}

fn path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/golden")
        .join(format!("{name}.txt"))
}

fn actual(case: &Case) -> String {
    let (attempt, puzzle) = (0..Limits::CURRENT.attempts)
        .find_map(|attempt| {
            generate_attempt(&case.rules, case.seed, attempt, &Limits::CURRENT)
                .ok()
                .map(|puzzle| (attempt, puzzle))
        })
        .unwrap();
    format!(
        "generator {GENERATOR_VERSION}\nattempt {attempt}\n{}",
        puzzle.snapshot()
    )
}

#[test]
fn the_golden_puzzles_are_unchanged() {
    let bless = std::env::var("NETWALK_BLESS").is_ok_and(|value| value == "1");
    for case in cases() {
        let actual = actual(&case);
        let file = path(case.name);
        if bless {
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(&file, &actual).unwrap();
            continue;
        }
        let expected = std::fs::read_to_string(&file)
            .unwrap_or_else(|_| panic!("{} is missing; run with NETWALK_BLESS=1", file.display()));
        assert_eq!(
            actual, expected,
            "golden puzzle {} changed: was that on purpose? If so, raise GENERATOR_VERSION",
            case.name
        );
    }
}

#[test]
fn at_least_one_golden_puzzle_needs_more_than_one_attempt() {
    let later = cases()
        .iter()
        .any(|case| !actual(case).contains("attempt 0\n"));

    assert!(later, "no golden case covers a failed first attempt");
}
