//! The `NetWalk` executable.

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
}

fn main() -> ExitCode {
    // An unusable command line exits with 2, like any other invalid input.
    let cli = Cli::parse();
    match cli.command {
        Command::Run { script } => run::execute(&script),
    }
}
