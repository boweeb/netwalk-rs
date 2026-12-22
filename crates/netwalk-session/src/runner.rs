//! Plays a replay inside a session and reports how it went.

use crate::session::{SessionHandle, SessionLost, Step};
use netwalk_core::{Mismatch, PlayTime, Refusal, Replay, RestoreError, Snapshot, Status, StepKind};
use std::fmt;

/// Why a script failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FailureKind {
    /// An action was turned down, and the script did not say it would be.
    Refused(Refusal),
    /// An action was accepted, but the script said it would be turned down.
    NotRefused,
    /// The game was not as the script expected.
    Expectation(Mismatch),
}

impl fmt::Display for FailureKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FailureKind::Refused(refusal) => {
                write!(f, "the action was turned down: {refusal}")
            }
            FailureKind::NotRefused => write!(
                f,
                "the action was accepted, but the script expects it to be turned down"
            ),
            FailureKind::Expectation(mismatch) => write!(f, "{mismatch}"),
        }
    }
}

/// A script that did not pass: where, why, and what the game looked like.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    /// The script's line number, from one. For an action, the action's line.
    pub line: usize,
    /// What went wrong.
    pub kind: FailureKind,
    /// The game when the script stopped, in snapshot text.
    pub snapshot: String,
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "line {}: {}", self.line, self.kind)
    }
}

impl std::error::Error for Failure {}

/// Why a replay could not be played to a verdict.
#[derive(Debug)]
pub enum RunError {
    /// The script failed.
    Failed(Failure),
    /// The starting snapshot could not become a game.
    BadStart(RestoreError),
    /// The session thread could not start, or stopped unexpectedly. That is a bug.
    SessionLost,
}

impl fmt::Display for RunError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RunError::Failed(failure) => write!(f, "{failure}"),
            RunError::BadStart(error) => write!(f, "the starting snapshot is invalid: {error}"),
            RunError::SessionLost => write!(f, "the session stopped unexpectedly"),
        }
    }
}

impl std::error::Error for RunError {}

impl From<SessionLost> for RunError {
    fn from(_: SessionLost) -> RunError {
        RunError::SessionLost
    }
}

/// How a passing script ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Summary {
    /// Steps played.
    pub steps: usize,
    /// Moves made, net of undo.
    pub moves: u32,
    /// Play time at the end.
    pub elapsed: PlayTime,
    /// Where the game stood.
    pub status: Status,
}

/// Plays a replay from a starting snapshot, in a session with a supplied clock.
///
/// The caller reads whatever file the replay names and passes the parsed
/// snapshot. An action with no time happens at the time of the step before
/// it, or at the snapshot's own time for the first. Playback stops at the
/// first failure, so a later step never hides an earlier one.
///
/// # Errors
///
/// [`RunError::Failed`] when the script does not pass, and the others when
/// the session itself cannot run.
pub fn run(replay: &Replay, start: &Snapshot) -> Result<Summary, RunError> {
    let game = start.into_game().map_err(RunError::BadStart)?;
    let mut cursor = game.elapsed();
    let session = SessionHandle::playback(game, start).map_err(|_| RunError::SessionLost)?;

    let mut outcome = Ok(());
    for step in replay.steps() {
        let message = match &step.kind {
            StepKind::Action(timed) => Step::Action {
                action: timed.action,
                at: timed.at.unwrap_or(cursor),
                expect_refused: timed.expect_refused,
            },
            StepKind::Expect(expectation) => Step::Expect(expectation.clone()),
        };
        match session.play(step.line, message) {
            // The game's own time decides what "immediately after" means, so
            // an action that was turned down does not move it.
            Ok(Ok(now)) => cursor = now,
            Ok(Err(failure)) => {
                outcome = Err(RunError::Failed(failure));
                break;
            }
            Err(lost) => {
                outcome = Err(lost.into());
                break;
            }
        }
    }

    // Always stop the thread, so that a failure leaves nothing running.
    let game = session.finish()?;
    outcome?;
    // Time can pass after the last action, as a suspended game records. A
    // won game's clock has stopped, so it keeps its winning time.
    let elapsed = match (game.status(), replay.elapsed()) {
        (Status::Won, _) | (_, None) => game.elapsed(),
        (_, Some(declared)) => game.elapsed().max(declared),
    };
    Ok(Summary {
        steps: replay.steps().len(),
        moves: game.moves(),
        elapsed,
        status: game.status(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SNAPSHOT: &str = "\
snapshot 1
wrap no
server 1,1
moves 0
time 0:00.000
par 2
board
  ╷┘╷
  ┌┼┘
  ╵└╴
locked 2,1
tentative 0,2
";

    const PRD_REPLAY: &str = "\
replay 1
start snapshot example.txt
expect live 2,0
0:01.5 rotate 0,0 left
expect not live 0,0
0:03.0 rotate 1,0 left
expect won
expect moves 2
";

    fn play(script: &str) -> Result<Summary, RunError> {
        let replay = Replay::parse(script).unwrap();
        run(&replay, &Snapshot::parse(SNAPSHOT).unwrap())
    }

    fn failure(script: &str) -> Failure {
        match play(script) {
            Err(RunError::Failed(failure)) => failure,
            other => panic!("expected a failed script, got {other:?}"),
        }
    }

    #[test]
    fn the_prd_replay_passes() {
        let summary = play(PRD_REPLAY).unwrap();
        assert_eq!(summary.steps, 6);
        assert_eq!(summary.moves, 2);
        assert_eq!(summary.status, Status::Won);
        assert_eq!(summary.elapsed, PlayTime::from_millis(3000));
    }

    #[test]
    fn huge_times_play_instantly() {
        // Hours of play time, supplied. Nothing waits for it.
        let started = std::time::Instant::now();
        let summary = play(
            "replay 1\nstart snapshot a\n90000:00.000 rotate 0,0 left\n90001:00 rotate 1,0 left\n",
        )
        .unwrap();
        assert_eq!(summary.status, Status::Won);
        assert_eq!(summary.elapsed, PlayTime::from_millis(90_001 * 60_000));
        assert!(started.elapsed() < std::time::Duration::from_secs(5));
    }

    #[test]
    fn an_action_without_a_time_follows_the_one_before() {
        let summary = play(
            "replay 1\nstart snapshot a\n0:02.250 rotate 0,0 left\nrotate 1,0 left\nexpect won\n",
        )
        .unwrap();
        assert_eq!(summary.elapsed, PlayTime::from_millis(2250));
    }

    #[test]
    fn a_failed_expectation_reports_its_line_and_a_snapshot() {
        let failure = failure("replay 1\nstart snapshot a\nexpect live 2,0\nexpect won\nundo\n");
        assert_eq!(failure.line, 4);
        assert_eq!(failure.kind, FailureKind::Expectation(Mismatch::NotWon));
        assert!(
            failure.snapshot.starts_with("snapshot 1\n"),
            "{}",
            failure.snapshot
        );
        assert!(failure.snapshot.contains("par 2"));
        assert_eq!(
            failure.to_string(),
            "line 4: expected the game to be won, but it is not"
        );
    }

    #[test]
    fn an_unexpected_refusal_stops_the_script() {
        let failure = failure("replay 1\nstart snapshot a\nrotate 2,1 left\nexpect won\n");
        assert_eq!(failure.line, 3);
        assert!(matches!(
            failure.kind,
            FailureKind::Refused(Refusal::Locked(_))
        ));
    }

    #[test]
    fn an_expected_refusal_passes_and_costs_nothing() {
        let summary =
            play("replay 1\nstart snapshot a\nrotate 2,1 left\nexpect refused\nexpect moves 0\n")
                .unwrap();
        assert_eq!(summary.moves, 0);
    }

    #[test]
    fn an_accepted_action_marked_refused_fails_on_the_actions_line() {
        let failure = failure("replay 1\nstart snapshot a\n0:01 rotate 0,0 left\nexpect refused\n");
        assert_eq!(failure.line, 3);
        assert_eq!(failure.kind, FailureKind::NotRefused);
        // The report shows the game after the action went through.
        assert!(failure.snapshot.contains("moves 1"), "{}", failure.snapshot);
    }

    #[test]
    fn a_time_that_goes_backward_is_an_unexpected_refusal() {
        let failure = failure("replay 1\nstart snapshot a\n0:05 undo\n0:01 undo\n");
        assert_eq!(failure.line, 4);
        assert!(matches!(
            failure.kind,
            FailureKind::Refused(Refusal::TimeWentBackward { .. })
        ));
    }

    #[test]
    fn a_refused_earlier_time_does_not_move_the_next_untimed_action_back() {
        let summary = play(
            "replay 1\nstart snapshot a\n0:05 undo\n0:01 undo\nexpect refused\nrotate 0,0 left\n",
        )
        .unwrap();
        assert_eq!(summary.elapsed, PlayTime::from_millis(5000));
    }

    #[test]
    fn the_closing_elapsed_time_is_reported_unless_the_game_was_won() {
        let open = play("replay 1\nstart snapshot a\n0:01 pause\nelapsed 0:09.500\n").unwrap();
        assert_eq!(open.elapsed, PlayTime::from_millis(9500));
        let won = play(&format!("{PRD_REPLAY}elapsed 0:09.500\n")).unwrap();
        assert_eq!(won.elapsed, PlayTime::from_millis(3000));
    }

    #[test]
    fn an_accepted_earlier_action_after_a_refused_later_one_sets_the_next_untimed_time() {
        // The refused 0:09 attempt does not count. The game is at 0:05 when
        // the untimed action runs, so it is not left waiting at 0:09.
        let summary = play(
            "replay 1\nstart snapshot a\n0:05 undo\n0:09 rotate 2,1 left\nexpect refused\nundo\n",
        )
        .unwrap();
        assert_eq!(summary.elapsed, PlayTime::from_millis(5000));
    }

    #[test]
    fn a_failure_while_paused_still_shows_the_board() {
        let failure = failure("replay 1\nstart snapshot a\n0:01 pause\nexpect won\n");
        assert_eq!(failure.line, 4);
        assert!(
            failure.snapshot.starts_with("(the game is paused"),
            "{}",
            failure.snapshot
        );
        assert!(failure.snapshot.contains("snapshot 1"));
    }

    #[test]
    fn a_failure_after_a_win_shows_the_won_board() {
        let failure = failure(
            "replay 1\nstart snapshot a\n0:01 rotate 0,0 left\n0:02 rotate 1,0 left\nrotate 1,0 left\n",
        );
        assert_eq!(failure.line, 5);
        assert_eq!(failure.kind, FailureKind::Refused(Refusal::GameOver));
    }

    #[test]
    fn a_script_passes_the_same_way_every_time() {
        let first = play(PRD_REPLAY).unwrap();
        assert_eq!(first, play(PRD_REPLAY).unwrap());
    }
}
