//! The `NetWalk` executable.

mod generate;
mod play;
mod run;
mod scores;

use clap::{Parser, Subcommand};
use std::path::PathBuf;
use std::process::ExitCode;

/// A puzzle game about connecting a network.
///
/// With no command, it resumes the suspended game, or asks for a level.
#[derive(Debug, Parser)]
#[command(version, about, args_conflicts_with_subcommands = true)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
    #[command(flatten)]
    options: play::Options,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Start a game from a level, a puzzle code, or a snapshot.
    ///
    /// Replacing an unfinished game asks first. Exits with 0 after a normal
    /// quit, 1 when the game could not be saved or the terminal failed, and 2
    /// when the settings or the input are invalid.
    Play {
        /// The level, such as `newbie`, `normal`, `nerd`, or one of your own.
        #[arg(conflicts_with_all = ["code", "snapshot"])]
        level: Option<String>,
        /// A puzzle code, instead of a level.
        #[arg(long, conflicts_with = "snapshot")]
        code: Option<String>,
        /// A snapshot file, instead of a level.
        #[arg(long)]
        snapshot: Option<PathBuf>,
        #[command(flatten)]
        options: play::Options,
    },
    /// Print the high scores.
    ///
    /// Exits with 0 on success, 1 when the scores cannot be read, and 2 when
    /// there is no such level.
    Scores {
        /// One level's table, instead of all of them.
        level: Option<String>,
    },
    /// Play a script and report the result.
    ///
    /// Exits with 0 when the script passes, 1 when an expectation fails or an
    /// action is unexpectedly turned down, and 2 when the input is invalid.
    Run {
        /// The script to play. A snapshot it names is found next to it.
        script: PathBuf,
    },
    /// Print a new puzzle as a snapshot.
    ///
    /// Give a built-in level and optionally a seed, or a puzzle code. The same
    /// level and seed always print the same puzzle. Exits with 0 on success,
    /// 1 when no puzzle could be generated, 2 when the level or code is
    /// invalid, and 101 when the system supplies no seed.
    Generate {
        /// The level to generate, such as `newbie`, `normal`, or `nerd`.
        #[arg(required_unless_present = "code", conflicts_with = "code")]
        level: Option<String>,
        /// The seed. A random one is used when left out.
        #[arg(long, requires = "level")]
        seed: Option<u64>,
        /// A puzzle code to reproduce, instead of a level.
        #[arg(long)]
        code: Option<String>,
    },
}

fn main() -> ExitCode {
    // An unusable command line exits with 2, like any other invalid input.
    let cli = Cli::parse();
    let Some(command) = cli.command else {
        return play::execute(None, cli.options);
    };
    match command {
        Command::Play {
            level,
            code,
            snapshot,
            options,
        } => play::execute(play::Source::from_args(level, code, snapshot), options),
        Command::Scores { level } => scores::execute(level.as_deref()),
        Command::Run { script } => run::execute(&script),
        Command::Generate { level, seed, code } => generate::execute(&match (level, code) {
            (_, Some(code)) => generate::Source::Code(code),
            (Some(id), None) => generate::Source::Level { id, seed },
            // Clap requires one of the two, so this cannot happen.
            (None, None) => return ExitCode::from(2),
        }),
    }
}
