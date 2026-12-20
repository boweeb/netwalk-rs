//! Puzzle codes: the rules, seed, and generator version that identify a puzzle.

use crate::generator::GENERATOR_VERSION;
use crate::level::LevelRules;

/// What identifies a puzzle: the level rules, a seed, and the generator that
/// turned them into a board.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PuzzleCode {
    rules: LevelRules,
    seed: u64,
    generator: u8,
}

impl PuzzleCode {
    /// A code for the current generator.
    #[must_use]
    pub const fn new(rules: LevelRules, seed: u64) -> PuzzleCode {
        PuzzleCode {
            rules,
            seed,
            generator: GENERATOR_VERSION,
        }
    }

    /// The generation rules.
    #[must_use]
    pub const fn rules(&self) -> &LevelRules {
        &self.rules
    }

    /// The seed that belongs to this one puzzle.
    #[must_use]
    pub const fn seed(&self) -> u64 {
        self.seed
    }

    /// The version of the generator that makes this puzzle.
    #[must_use]
    pub const fn generator(&self) -> u8 {
        self.generator
    }
}
