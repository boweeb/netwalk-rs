//! Scoring: how well a puzzle was solved, in whole numbers.
//!
//! Integer arithmetic keeps scores identical on every machine. With times in
//! milliseconds, the PRD's formula becomes:
//!
//! ```text
//! numerator   = 2000 × par × target
//! denominator = moves × (target + elapsed)
//! score       = (2 × numerator + denominator) / (2 × denominator)
//! ```
//!
//! The division rounds down, which makes the whole expression round to the
//! nearest whole score. Intermediate values use 128 bits.

use crate::board::Board;
use crate::game::{Game, Status};
use crate::time::PlayTime;

/// Milliseconds of target time for each piece that is not four-way.
const TARGET_MILLIS_PER_PIECE: u128 = 3_000;

/// How a finished game scored.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Score {
    /// The score: 1000 for finishing at par in exactly the target time.
    pub score: u64,
    /// Par over moves, in thousandths, rounded to the nearest. Above 1000
    /// means the player beat par.
    pub efficiency_thousandths: u64,
    /// Twice the target time over the target plus the elapsed time, in
    /// thousandths, rounded to the nearest. Approaches 2000 for an instant
    /// solve.
    pub speed_thousandths: u64,
}

/// `numerator / denominator` rounded to the nearest whole number, in
/// 128 bits. A zero denominator gives zero.
const fn rounded_ratio(numerator: u128, denominator: u128) -> u128 {
    if denominator == 0 {
        return 0;
    }
    (2 * numerator + denominator) / (2 * denominator)
}

/// The time a player is expected to take: three seconds for every piece that
/// is not four-way, in milliseconds.
#[must_use]
pub fn target_millis(board: &Board) -> u64 {
    let pieces = board
        .pieces()
        .filter(|(_, piece)| !piece.is_four_way())
        .count();
    u64::try_from(pieces as u128 * TARGET_MILLIS_PER_PIECE).unwrap_or(u64::MAX)
}

impl Score {
    /// Scores a won game. Its board gives the target time.
    ///
    /// Returns `None` for a game that is not won, for a game without par,
    /// because a snapshot's board may have been edited, and for one won with
    /// no moves, which is a snapshot that was loaded already solved.
    #[must_use]
    pub fn calculate(game: &Game, par: Option<u32>) -> Option<Score> {
        if game.status() != Status::Won {
            return None;
        }
        Score::from_parts(game.board(), par, game.moves(), game.elapsed())
    }

    /// The arithmetic, apart from the question of whether the game is over.
    fn from_parts(board: &Board, par: Option<u32>, moves: u32, elapsed: PlayTime) -> Option<Score> {
        let par = u128::from(par?);
        let moves = u128::from(moves);
        let target = u128::from(target_millis(board));
        let elapsed = u128::from(elapsed.as_millis());
        if moves == 0 || par == 0 {
            return None;
        }
        let numerator = 2_000 * par * target;
        let denominator = moves * (target + elapsed);
        let score = rounded_ratio(numerator, denominator);
        let efficiency = rounded_ratio(1_000 * par, moves);
        let speed = rounded_ratio(2_000 * target, target + elapsed);
        Some(Score {
            score: u64::try_from(score).ok()?,
            efficiency_thousandths: u64::try_from(efficiency).ok()?,
            speed_thousandths: u64::try_from(speed).ok()?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::Action;
    use crate::piece::Turn;
    use crate::testing::tree_board;
    use proptest::prelude::{any, prop_assert, prop_assert_eq, proptest};

    /// A full board with this many pieces that are not four-way. Full trees
    /// from the test helper have no four-way pieces most of the time, so the
    /// count is read from the board instead of assumed.
    fn board_and_target() -> (Board, u64) {
        let board = tree_board(10, 9, false, 5, false);
        let target = target_millis(&board);
        (board, target)
    }

    #[test]
    fn the_prd_example_scores_960() {
        // Par 80 and 90 pieces that are not four-way: a target of 270 seconds.
        // Solved in 100 moves and 180 seconds: efficiency 0.8, speed 1.2.
        let target = 270_000u128;
        let elapsed = 180_000u128;
        let numerator = 2_000 * 80 * target;
        let denominator = 100 * (target + elapsed);

        assert_eq!(rounded_ratio(numerator, denominator), 960);
    }

    #[test]
    fn finishing_at_par_in_the_target_time_scores_1000() {
        let (board, target) = board_and_target();

        let score = Score::from_parts(&board, Some(40), 40, PlayTime::from_millis(target)).unwrap();

        assert_eq!(score.score, 1000);
        assert_eq!(score.efficiency_thousandths, 1000);
        assert_eq!(score.speed_thousandths, 1000);
    }

    #[test]
    fn the_prd_example_through_the_public_function() {
        // Build a board whose target is 270 s: 90 pieces that are not four-way.
        let board = (0..2000)
            .map(|seed| tree_board(10, 9, true, seed, false))
            .find(|board| board.pieces().all(|(_, piece)| !piece.is_four_way()))
            .unwrap();
        // That board's target is 270 seconds.
        assert_eq!(target_millis(&board), 270_000);

        let score = Score::from_parts(&board, Some(80), 100, PlayTime::from_millis(180_000));

        let score = score.unwrap();
        assert_eq!(score.score, 960);
        assert_eq!(score.efficiency_thousandths, 800);
        assert_eq!(score.speed_thousandths, 1200);
    }

    #[test]
    fn rounding_goes_to_the_nearest_whole_score() {
        // Exactly one half rounds up, a little less rounds down.
        assert_eq!(rounded_ratio(5, 2), 3);
        assert_eq!(rounded_ratio(7, 3), 2);
        assert_eq!(rounded_ratio(8, 3), 3);
        assert_eq!(rounded_ratio(1, 0), 0);
    }

    #[test]
    fn a_game_without_par_has_no_score() {
        let (board, _) = board_and_target();

        assert_eq!(Score::from_parts(&board, None, 10, PlayTime::ZERO), None);
        assert_eq!(Score::from_parts(&board, Some(5), 0, PlayTime::ZERO), None);
    }

    #[test]
    fn only_a_won_game_has_a_score() {
        let solved = tree_board(5, 5, false, 2, false);
        let (pos, _) = solved
            .pieces()
            .find(|(_, piece)| piece.is_terminal())
            .unwrap();
        let mut start = solved.clone();
        start.rotate(pos, Turn::Clockwise);
        let mut game = Game::new(start);
        assert_eq!(Score::calculate(&game, Some(1)), None);

        game.apply(
            Action::Rotate {
                pos,
                turn: Turn::CounterClockwise,
            },
            PlayTime::from_millis(1_000),
        )
        .unwrap();

        assert_eq!(
            Score::calculate(&game, Some(1)),
            Score::from_parts(&solved, Some(1), 1, PlayTime::from_millis(1_000))
        );
        assert!(Score::calculate(&game, Some(1)).is_some());
        assert_eq!(Score::calculate(&game, None), None);
        // Loaded already solved: won, but with no moves to score.
        assert_eq!(Score::calculate(&Game::new(solved), Some(1)), None);
    }

    #[test]
    fn beating_par_raises_efficiency_above_one() {
        let (board, target) = board_and_target();

        let score = Score::from_parts(&board, Some(50), 25, PlayTime::from_millis(target)).unwrap();

        assert_eq!(score.efficiency_thousandths, 2000);
    }

    proptest! {
        #[test]
        fn the_largest_inputs_do_not_overflow(
            par in 1u32..=8192,
            moves in 1u32..=u32::MAX,
            millis in any::<u64>(),
        ) {
            // The biggest board has 4096 pieces.
            let board = tree_board(64, 64, true, 3, false);

            let score = Score::from_parts(&board, Some(par), moves, PlayTime::from_millis(millis));

            prop_assert!(score.is_some());
        }

        #[test]
        fn the_score_is_the_rounded_product_of_exact_efficiency_and_speed(
            par in 1u32..500,
            moves in 1u32..2000,
            millis in 0u64..10_000_000,
        ) {
            let board = tree_board(10, 9, false, 11, false);
            let target = u128::from(target_millis(&board));

            let score = Score::from_parts(&board, Some(par), moves, PlayTime::from_millis(millis))
                .unwrap();

            let expected = rounded_ratio(
                2_000 * u128::from(par) * target,
                u128::from(moves) * (target + u128::from(millis)),
            );
            prop_assert_eq!(u128::from(score.score), expected);
            // More time never raises the score.
            let later = Score::from_parts(&board, Some(par), moves, PlayTime::from_millis(millis + 1_000))
                .unwrap();
            prop_assert!(later.score <= score.score);
        }
    }
}
