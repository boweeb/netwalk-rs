//! The `generate` command: print a new puzzle as a snapshot.

use netwalk_core::{CodeGenerateError, Level, Limits, PuzzleCode, builtin_levels};
use std::fmt;
use std::process::ExitCode;

/// Generation ran out of attempts.
const FAILED: u8 = 1;
/// The level or code cannot be used, so nothing was generated.
const INVALID_INPUT: u8 = 2;
/// The system could not supply a seed. That is a fault, not bad input.
const INTERNAL_ERROR: u8 = 101;

/// What to generate.
#[derive(Clone, Debug)]
pub enum Source {
    /// A built-in level. Without a seed, the system supplies one.
    Level {
        /// The level identifier.
        id: String,
        /// The seed, when the player chose one.
        seed: Option<u64>,
    },
    /// A puzzle code, as typed.
    Code(String),
}

/// Why nothing was printed.
#[derive(Debug)]
pub enum Failure {
    /// No built-in level has this identifier.
    UnknownLevel(String, Vec<String>),
    /// The text is not a puzzle code.
    BadCode(netwalk_core::CodeError),
    /// The code is from another generator version.
    OtherGenerator(CodeGenerateError),
    /// Generation ran out of attempts.
    Exhausted(CodeGenerateError),
    /// The system gave no random seed.
    NoSeed(getrandom::Error),
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Failure::UnknownLevel(id, known) => write!(
                f,
                "there is no level \"{}\"; the levels are {}",
                id.escape_debug(),
                known.join(", ")
            ),
            Failure::BadCode(error) => write!(f, "invalid puzzle code: {error}"),
            Failure::OtherGenerator(error) | Failure::Exhausted(error) => write!(f, "{error}"),
            Failure::NoSeed(error) => write!(f, "the system gave no random seed: {error}"),
        }
    }
}

impl Failure {
    /// The process exit status for this failure.
    #[must_use]
    pub fn exit_code(&self) -> u8 {
        match self {
            Failure::UnknownLevel(..) | Failure::BadCode(_) | Failure::OtherGenerator(_) => {
                INVALID_INPUT
            }
            Failure::Exhausted(_) => FAILED,
            Failure::NoSeed(_) => INTERNAL_ERROR,
        }
    }
}

fn find_level(id: &str) -> Result<Level, Failure> {
    let levels = builtin_levels();
    let wanted = id.to_lowercase();
    levels
        .iter()
        .find(|level| level.id() == wanted)
        .cloned()
        .ok_or_else(|| {
            Failure::UnknownLevel(
                id.to_string(),
                levels.iter().map(|l| l.id().to_string()).collect(),
            )
        })
}

fn random_seed() -> Result<u64, Failure> {
    let mut bytes = [0u8; 8];
    getrandom::fill(&mut bytes).map_err(Failure::NoSeed)?;
    Ok(u64::from_le_bytes(bytes))
}

/// Makes the puzzle and returns its snapshot text.
///
/// # Errors
///
/// Fails before generating when the level or code is unusable, and after it
/// when the limits run out.
pub fn snapshot_text(source: &Source, limits: &Limits) -> Result<String, Failure> {
    let code = match source {
        Source::Level { id, seed } => {
            let level = find_level(id)?;
            let seed = match seed {
                Some(seed) => *seed,
                None => random_seed()?,
            };
            PuzzleCode::new(*level.rules(), seed)
        }
        Source::Code(text) => PuzzleCode::parse(text).map_err(Failure::BadCode)?,
    };
    let puzzle = code.generate(limits).map_err(|error| match error {
        CodeGenerateError::OtherGenerator { .. } => Failure::OtherGenerator(error),
        CodeGenerateError::Failed(_) => Failure::Exhausted(error),
    })?;
    Ok(puzzle.snapshot().to_string())
}

/// Prints the puzzle to standard output. Diagnostics go to standard error.
pub fn execute(source: &Source) -> ExitCode {
    match snapshot_text(source, &Limits::CURRENT) {
        Ok(text) => {
            print!("{text}");
            ExitCode::SUCCESS
        }
        Err(failure) => {
            eprintln!("error: {failure}");
            ExitCode::from(failure.exit_code())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use netwalk_core::{GENERATOR_VERSION, LevelRules, Snapshot};

    fn level(id: &str, seed: Option<u64>) -> Source {
        Source::Level {
            id: id.to_string(),
            seed,
        }
    }

    #[test]
    fn a_seeded_level_gives_the_same_snapshot_every_time() {
        let a = snapshot_text(&level("newbie", Some(7)), &Limits::CURRENT).unwrap();
        let b = snapshot_text(&level("NEWBIE", Some(7)), &Limits::CURRENT).unwrap();

        assert_eq!(a, b);
        let snapshot = Snapshot::parse(&a).unwrap();
        assert!(snapshot.par().is_some_and(|par| par >= 1));
        assert!(snapshot.puzzle().is_some());
    }

    #[test]
    fn the_printed_code_gives_the_same_puzzle_back() {
        let first = snapshot_text(&level("nerd", Some(3)), &Limits::CURRENT).unwrap();
        let code = Snapshot::parse(&first)
            .unwrap()
            .puzzle()
            .unwrap()
            .to_string();

        let again = snapshot_text(&Source::Code(code), &Limits::CURRENT).unwrap();

        assert_eq!(first, again);
    }

    #[test]
    fn an_unseeded_level_still_prints_a_puzzle() {
        let text = snapshot_text(&level("normal", None), &Limits::CURRENT).unwrap();

        assert!(Snapshot::parse(&text).is_ok());
    }

    #[test]
    fn bad_input_exits_with_2_and_a_reason() {
        let unknown = snapshot_text(&level("hard", Some(1)), &Limits::CURRENT).unwrap_err();
        assert_eq!(unknown.exit_code(), 2);
        assert!(
            unknown.to_string().contains("newbie, normal, nerd"),
            "{unknown}"
        );

        let bad = snapshot_text(&Source::Code("nonsense".into()), &Limits::CURRENT).unwrap_err();
        assert_eq!(bad.exit_code(), 2);

        let old = PuzzleCode::new(LevelRules::new(5, 5).unwrap(), 1)
            .with_generator(GENERATOR_VERSION + 1);
        let old = snapshot_text(&Source::Code(old.to_string()), &Limits::CURRENT).unwrap_err();
        assert_eq!(old.exit_code(), 2);
        assert!(old.to_string().contains("generator version"), "{old}");
    }

    #[test]
    fn running_out_of_attempts_is_reported_with_a_nonzero_code() {
        let starved = Limits {
            solver_steps: 1,
            attempts: 3,
            ..Limits::CURRENT
        };

        let failure = snapshot_text(&level("newbie", Some(1)), &starved).unwrap_err();

        assert_eq!(failure.exit_code(), 1);
        assert!(
            failure.to_string().contains("no puzzle in 3 attempts"),
            "{failure}"
        );
    }
}
