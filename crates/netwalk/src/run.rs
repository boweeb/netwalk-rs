//! The `run` command: play a script and say how it went.

use netwalk_core::Status;
use netwalk_session::{RunError, Summary, display_path, load_script};
use std::path::Path;
use std::process::ExitCode;

/// The script passed.
const PASSED: u8 = 0;
/// An expectation failed, or an action was unexpectedly turned down.
const FAILED: u8 = 1;
/// The input could not be used, so nothing was played.
const INVALID_INPUT: u8 = 2;
/// The session stopped unexpectedly, which is a bug. Matches Rust's panic status.
const INTERNAL_ERROR: u8 = 101;

/// Plays the script. Results go to standard output, and diagnostics to
/// standard error.
pub fn execute(path: &Path) -> ExitCode {
    let script = match load_script(path) {
        Ok(script) => script,
        Err(error) => {
            eprintln!("error: {error}");
            return ExitCode::from(INVALID_INPUT);
        }
    };
    match netwalk_session::run(&script.replay, &script.start) {
        Ok(summary) => {
            println!("ok: {}: {}", display_path(path), describe(&summary));
            ExitCode::from(PASSED)
        }
        Err(RunError::Failed(failure)) => {
            println!("FAIL: {}: {failure}", display_path(path));
            println!();
            print!("{}", failure.snapshot);
            ExitCode::from(FAILED)
        }
        Err(error @ RunError::BadStart(_)) => {
            eprintln!("error: {}: {error}", display_path(path));
            ExitCode::from(INVALID_INPUT)
        }
        Err(error @ RunError::SessionLost) => {
            eprintln!("error: {error}");
            ExitCode::from(INTERNAL_ERROR)
        }
    }
}

fn describe(summary: &Summary) -> String {
    let state = match summary.status {
        Status::Won => "won",
        Status::Playing => "playing",
        Status::Paused => "paused",
    };
    let steps = summary.steps;
    let moves = summary.moves;
    let elapsed = summary.elapsed;
    format!("{steps} steps, {state}, {moves} moves, {elapsed}")
}
