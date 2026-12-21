//! The `NetWalk` executable.

mod generate;
mod run;

use clap::{Parser, Subcommand};
use std::path::PathBuf;
use std::process::ExitCode;

// Declares the dependency direction from the TDD until the first real use.
use netwalk_core as _;
use netwalk_protocol as _;
use netwalk_tui as _;

/// A puzzle game about connecting a network.
#[derive(Debug, Parser)]
#[command(version, about)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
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
    match cli.command {
        Command::Run { script } => run::execute(&script),
        Command::Generate { level, seed, code } => generate::execute(&match (level, code) {
            (_, Some(code)) => generate::Source::Code(code),
            (Some(id), None) => generate::Source::Level { id, seed },
            // Clap requires one of the two, so this cannot happen.
            (None, None) => return ExitCode::from(2),
        }),
    }
}
