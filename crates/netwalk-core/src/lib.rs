//! The pure core of `NetWalk`: every game rule, with no I/O.
//!
//! The crate is `no_std`, so that the compiler rejects files, clocks, threads,
//! and sockets here. Tests may use the standard library.

#![no_std]

extern crate alloc;
#[cfg(test)]
extern crate std;

pub mod board;
pub mod code;
pub mod game;
pub mod generator;
pub mod level;
pub mod piece;
pub mod replay;
pub mod score;
pub mod snapshot;
pub mod solver;
#[cfg(test)]
mod testing;
pub mod time;

pub use board::{Board, BoardError, Liveness, MAX_SIZE, MIN_SIZE, Pos};
pub use code::{CodeError, CodeGenerateError, PuzzleCode};
pub use game::{
    Action, Annotation, Event, Game, Logged, RULES_VERSION, Refusal, RestoreError, Status,
};
pub use generator::{
    AttemptError, GENERATOR_VERSION, GenerateError, Limits, Puzzle, generate, generate_attempt,
};
pub use level::{
    Level, LevelRules, LoadedLevels, Problem, ProblemKind, ServerPlacement, SizeOutOfRange,
    SyntaxError, TextError, builtin_levels, parse_levels,
};
pub use piece::{Piece, PieceError, Side, Turn};
pub use replay::{
    Expectation, InvalidLevel, InvalidPath, Mismatch, Origin, Replay, ReplayError, ReplayErrorKind,
    Start, Step, StepKind, TimedAction,
};
pub use score::{Score, target_millis};
pub use snapshot::{ParseError, ParseErrorKind, Snapshot, TakeError};
pub use solver::{Outcome, Report, Solution, solve, solve_with_report};
pub use time::{PlayTime, TimeError};

#[cfg(test)]
mod tests {
    use chacha20::ChaCha8Rng;
    use chacha20::rand_core::{Rng, SeedableRng};

    fn first_words(key: [u8; 32], stream: u64) -> [u32; 4] {
        let mut rng = ChaCha8Rng::from_seed(key);
        rng.set_stream(stream);
        core::array::from_fn(|_| rng.next_u32())
    }

    /// The start of the published `ChaCha8` keystream for an all-zero key and
    /// nonce, so that the generator is checked against the cipher, not itself.
    #[test]
    fn chacha8_matches_the_published_keystream() {
        let expected = [0x2fef_003e, 0xd640_5f89, 0xe8b8_5b7f, 0xa1a5_091f];

        assert_eq!(first_words([0; 32], 0), expected);
    }

    #[test]
    fn chacha8_streams_are_independent_and_reproducible() {
        let key = [7; 32];

        assert_eq!(first_words(key, 1), first_words(key, 1));
        assert_ne!(first_words(key, 0), first_words(key, 1));
    }
}
