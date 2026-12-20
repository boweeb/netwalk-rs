//! A game: one attempt at a puzzle, and the single rulebook that governs it.

use crate::board::{Board, Liveness, Pos};
use crate::piece::Turn;
use crate::time::PlayTime;
use alloc::vec;
use alloc::vec::Vec;
use core::fmt;

/// A player's mark on a piece. A piece has only one at a time.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Annotation {
    /// No mark.
    #[default]
    None,
    /// "I think so." The piece can still be rotated.
    Tentative,
    /// "I'm sure." The piece cannot be rotated until unlocked.
    Locked,
}

/// Where a game stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// Board actions are accepted.
    Playing,
    /// The clock is stopped and the board is hidden.
    Paused,
    /// Every piece is live. Nothing changes anymore.
    Won,
}

/// Anything a player can do to a game.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// Turn one piece a quarter-turn.
    Rotate {
        /// The piece to turn.
        pos: Pos,
        /// The direction.
        turn: Turn,
    },
    /// Stop the clock and hide the board.
    Pause,
    /// Start the clock again.
    Resume,
}

/// What happened because of an accepted action.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// A piece turned, costing one move.
    Rotated {
        /// The piece that turned.
        pos: Pos,
        /// The direction.
        turn: Turn,
    },
    /// Power now reaches, or no longer reaches, some pieces.
    LivenessChanged {
        /// Pieces that became live.
        lit: Vec<Pos>,
        /// Pieces that stopped being live.
        unlit: Vec<Pos>,
    },
    /// Every piece is live. The game is over.
    Won,
    /// The game was paused.
    Paused,
    /// The game was resumed.
    Resumed,
}

/// Why an action was turned down. A refusal changes nothing and costs nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The game is won, so nothing changes anymore.
    GameOver,
    /// Board actions wait until the game is resumed.
    Paused,
    /// The position is not on the board.
    OutsideBoard(Pos),
    /// The cell holds no piece.
    EmptyCell(Pos),
    /// The piece is locked.
    Locked(Pos),
    /// The supplied time is earlier than the game's latest time.
    TimeWentBackward {
        /// The game's latest time.
        latest: PlayTime,
        /// The time supplied.
        at: PlayTime,
    },
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Refusal::GameOver => write!(f, "the game is over"),
            Refusal::Paused => write!(f, "the game is paused"),
            Refusal::OutsideBoard(pos) => write!(f, "{pos} is not on the board"),
            Refusal::EmptyCell(pos) => write!(f, "there is no piece at {pos}"),
            Refusal::Locked(pos) => write!(f, "the piece at {pos} is locked"),
            Refusal::TimeWentBackward { latest, at } => {
                write!(f, "time cannot go back from {latest} to {at}")
            }
        }
    }
}

impl core::error::Error for Refusal {}

/// Why a game could not be restored from saved parts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RestoreError {
    /// A mark names a position that is not on the board.
    OutsideBoard(Pos),
    /// A mark names a cell with no piece.
    EmptyCell(Pos),
}

impl fmt::Display for RestoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RestoreError::OutsideBoard(pos) => write!(f, "{pos} is not on the board"),
            RestoreError::EmptyCell(pos) => write!(f, "there is no piece at {pos} to mark"),
        }
    }
}

impl core::error::Error for RestoreError {}

/// One attempt at a puzzle: the current board, marks, moves, and status.
///
/// [`Game::apply`] is the only way to change it, so the rules cannot be
/// bypassed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Game {
    board: Board,
    annotations: Vec<Annotation>,
    liveness: Liveness,
    moves: u32,
    elapsed: PlayTime,
    status: Status,
}

impl Game {
    /// Starts a game on a board, with no marks, no moves, and no time.
    ///
    /// A board that is already solved starts as a won game.
    #[must_use]
    pub fn new(board: Board) -> Game {
        let annotations = vec![Annotation::None; board.width() * board.height()];
        Game::from_parts(board, annotations, 0, PlayTime::ZERO)
    }

    /// Recreates a game at a moment in its life, such as a loaded snapshot.
    /// Undo history is not part of a moment, so it starts empty.
    ///
    /// # Errors
    ///
    /// Fails when a mark is not on a piece.
    pub fn restore(
        board: Board,
        marks: &[(Pos, Annotation)],
        moves: u32,
        elapsed: PlayTime,
    ) -> Result<Game, RestoreError> {
        let mut annotations = vec![Annotation::None; board.width() * board.height()];
        for &(pos, mark) in marks {
            let index = board.index(pos).ok_or(RestoreError::OutsideBoard(pos))?;
            if board.piece_at(pos).is_none() {
                return Err(RestoreError::EmptyCell(pos));
            }
            if let Some(slot) = annotations.get_mut(index) {
                *slot = mark;
            }
        }
        Ok(Game::from_parts(board, annotations, moves, elapsed))
    }

    fn from_parts(
        board: Board,
        annotations: Vec<Annotation>,
        moves: u32,
        elapsed: PlayTime,
    ) -> Game {
        let liveness = board.liveness();
        let status = if liveness.count() == board.piece_count() {
            Status::Won
        } else {
            Status::Playing
        };
        Game {
            board,
            annotations,
            liveness,
            moves,
            elapsed,
            status,
        }
    }

    /// The board as it is now.
    #[must_use]
    pub const fn board(&self) -> &Board {
        &self.board
    }

    /// Which pieces power reaches.
    #[must_use]
    pub const fn liveness(&self) -> &Liveness {
        &self.liveness
    }

    /// The mark on a piece. Empty cells and positions off the board have none.
    #[must_use]
    pub fn annotation_at(&self, pos: Pos) -> Annotation {
        self.board
            .index(pos)
            .and_then(|index| self.annotations.get(index).copied())
            .unwrap_or_default()
    }

    /// Quarter-turns made, net of undo.
    #[must_use]
    pub const fn moves(&self) -> u32 {
        self.moves
    }

    /// The play time of the latest accepted action. It freezes at a win.
    #[must_use]
    pub const fn elapsed(&self) -> PlayTime {
        self.elapsed
    }

    /// Where the game stands.
    #[must_use]
    pub const fn status(&self) -> Status {
        self.status
    }

    /// Applies an action at an elapsed play time.
    ///
    /// Every refusal is decided before the first change, so a refused action
    /// leaves the game exactly as it was. An action that has nothing to do,
    /// such as rotating a four-way piece, is accepted and returns no events.
    ///
    /// # Errors
    ///
    /// Returns the [`Refusal`] when the action is not allowed.
    pub fn apply(&mut self, action: Action, at: PlayTime) -> Result<Vec<Event>, Refusal> {
        if at < self.elapsed {
            return Err(Refusal::TimeWentBackward {
                latest: self.elapsed,
                at,
            });
        }
        if self.status == Status::Won {
            return Err(Refusal::GameOver);
        }
        let events = match action {
            Action::Rotate { pos, turn } => self.rotate(pos, turn)?,
            Action::Pause => self.set_paused(true),
            Action::Resume => self.set_paused(false),
        };
        self.elapsed = at;
        Ok(events)
    }

    fn set_paused(&mut self, paused: bool) -> Vec<Event> {
        match (self.status, paused) {
            (Status::Playing, true) => {
                self.status = Status::Paused;
                vec![Event::Paused]
            }
            (Status::Paused, false) => {
                self.status = Status::Playing;
                vec![Event::Resumed]
            }
            _ => Vec::new(),
        }
    }

    fn rotate(&mut self, pos: Pos, turn: Turn) -> Result<Vec<Event>, Refusal> {
        if self.status == Status::Paused {
            return Err(Refusal::Paused);
        }
        if !self.board.contains(pos) {
            return Err(Refusal::OutsideBoard(pos));
        }
        let piece = self.board.piece_at(pos).ok_or(Refusal::EmptyCell(pos))?;
        if self.annotation_at(pos) == Annotation::Locked {
            return Err(Refusal::Locked(pos));
        }
        if piece.is_four_way() {
            return Ok(Vec::new());
        }
        self.board.rotate(pos, turn);
        self.moves += 1;
        let mut events = vec![Event::Rotated { pos, turn }];
        events.extend(self.refresh_liveness());
        Ok(events)
    }

    /// Recomputes liveness after the board changed, and reports what differs.
    fn refresh_liveness(&mut self) -> Vec<Event> {
        let before = core::mem::replace(&mut self.liveness, self.board.liveness());
        let mut lit = Vec::new();
        let mut unlit = Vec::new();
        for pos in self.board.positions() {
            match (before.is_live(pos), self.liveness.is_live(pos)) {
                (false, true) => lit.push(pos),
                (true, false) => unlit.push(pos),
                _ => {}
            }
        }
        let mut events = Vec::new();
        if !lit.is_empty() || !unlit.is_empty() {
            events.push(Event::LivenessChanged { lit, unlit });
        }
        if self.liveness.count() == self.board.piece_count() {
            self.status = Status::Won;
            events.push(Event::Won);
        }
        events
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{arb_board, board_from_glyphs};
    use proptest::prelude::*;

    /// The PRD's example position, two turns from solved.
    fn example() -> Game {
        Game::new(board_from_glyphs(false, (1, 1), &["╷┘╷", "┌┼┘", "╵└╴"]).unwrap())
    }

    fn at(millis: u64) -> PlayTime {
        PlayTime::from_millis(millis)
    }

    fn left(col: u8, row: u8) -> Action {
        Action::Rotate {
            pos: Pos::new(col, row),
            turn: Turn::CounterClockwise,
        }
    }

    #[test]
    fn rotating_reports_the_turn_and_what_it_lit() {
        let mut game = example();

        let events = game.apply(left(0, 0), at(1500)).unwrap();

        assert_eq!(
            events,
            [Event::Rotated {
                pos: Pos::new(0, 0),
                turn: Turn::CounterClockwise
            }]
        );
        assert_eq!(game.moves(), 1);
        assert_eq!(game.elapsed(), at(1500));
    }

    #[test]
    fn the_example_is_won_by_two_rotations_and_then_freezes() {
        let mut game = example();
        assert!(game.liveness().is_live(Pos::new(2, 0)));
        assert!(!game.liveness().is_live(Pos::new(0, 0)));

        game.apply(left(0, 0), at(1500)).unwrap();
        let events = game.apply(left(1, 0), at(3000)).unwrap();

        assert_eq!(
            events,
            [
                Event::Rotated {
                    pos: Pos::new(1, 0),
                    turn: Turn::CounterClockwise
                },
                Event::LivenessChanged {
                    lit: [Pos::new(0, 0), Pos::new(1, 0)].into(),
                    unlit: Vec::new()
                },
                Event::Won,
            ]
        );
        assert_eq!(game.status(), Status::Won);
        assert_eq!(game.moves(), 2);
        assert_eq!(game.apply(left(2, 0), at(4000)), Err(Refusal::GameOver));
        assert_eq!(game.apply(Action::Pause, at(4000)), Err(Refusal::GameOver));
        assert_eq!(game.elapsed(), at(3000), "the clock froze at the win");
        assert_eq!(game.moves(), 2);
    }

    #[test]
    fn a_solved_board_starts_won() {
        let board = board_from_glyphs(false, (1, 1), &["╶┐╷", "┌┼┘", "╵└╴"]).unwrap();

        let mut game = Game::new(board);

        assert_eq!(game.status(), Status::Won);
        assert_eq!(game.apply(left(0, 0), at(0)), Err(Refusal::GameOver));
    }

    #[test]
    fn a_four_way_piece_turns_for_free() {
        let mut game = example();

        let events = game.apply(left(1, 1), at(10)).unwrap();

        assert_eq!(events, []);
        assert_eq!(game.moves(), 0);
    }

    #[test]
    fn refusals_name_their_reason() {
        let board = board_from_glyphs(false, (1, 1), &["···", "·╷·", "·╷·"]).unwrap();
        let mut game = Game::new(board);

        assert_eq!(
            game.apply(left(0, 0), at(0)),
            Err(Refusal::EmptyCell(Pos::new(0, 0)))
        );
        assert_eq!(
            game.apply(left(3, 0), at(0)),
            Err(Refusal::OutsideBoard(Pos::new(3, 0)))
        );
    }

    #[test]
    fn a_locked_piece_refuses_rotation() {
        let board = board_from_glyphs(false, (1, 1), &["╷┘╷", "┌┼┘", "╵└╴"]).unwrap();
        let mark = [(Pos::new(0, 0), Annotation::Locked)];
        let mut game = Game::restore(board, &mark, 0, PlayTime::ZERO).unwrap();

        assert_eq!(
            game.apply(left(0, 0), at(0)),
            Err(Refusal::Locked(Pos::new(0, 0)))
        );
        assert_eq!(game.moves(), 0);
    }

    #[test]
    fn restoring_rejects_marks_that_are_not_on_pieces() {
        let board = board_from_glyphs(false, (1, 1), &["···", "·╷·", "·╵·"]).unwrap();

        let empty = [(Pos::new(0, 0), Annotation::Tentative)];
        let outside = [(Pos::new(9, 0), Annotation::Tentative)];

        assert_eq!(
            Game::restore(board.clone(), &empty, 0, PlayTime::ZERO),
            Err(RestoreError::EmptyCell(Pos::new(0, 0)))
        );
        assert_eq!(
            Game::restore(board, &outside, 0, PlayTime::ZERO),
            Err(RestoreError::OutsideBoard(Pos::new(9, 0)))
        );
    }

    #[test]
    fn pausing_blocks_board_actions_until_resumed() {
        let mut game = example();

        assert_eq!(game.apply(Action::Pause, at(100)).unwrap(), [Event::Paused]);
        assert_eq!(game.apply(Action::Pause, at(200)).unwrap(), []);
        assert_eq!(game.apply(left(0, 0), at(300)), Err(Refusal::Paused));
        assert_eq!(
            game.apply(Action::Resume, at(400)).unwrap(),
            [Event::Resumed]
        );
        assert_eq!(game.apply(Action::Resume, at(500)).unwrap(), []);
        assert!(game.apply(left(0, 0), at(600)).is_ok());
    }

    #[test]
    fn time_may_not_run_backward() {
        let mut game = example();
        game.apply(left(0, 0), at(500)).unwrap();

        let result = game.apply(left(0, 0), at(499));

        assert_eq!(
            result,
            Err(Refusal::TimeWentBackward {
                latest: at(500),
                at: at(499)
            })
        );
        assert!(
            game.apply(left(0, 0), at(500)).is_ok(),
            "the same instant is fine"
        );
    }

    fn arb_action() -> impl Strategy<Value = Action> {
        let turn = prop_oneof![Just(Turn::Clockwise), Just(Turn::CounterClockwise)];
        prop_oneof![
            (0u8..10, 0u8..10, turn).prop_map(|(col, row, turn)| Action::Rotate {
                pos: Pos::new(col, row),
                turn
            }),
            Just(Action::Pause),
            Just(Action::Resume),
        ]
    }

    proptest! {
        #[test]
        fn a_refused_action_leaves_the_game_unchanged(
            board in arb_board(true),
            steps in prop::collection::vec((arb_action(), 0u64..50), 0..40),
        ) {
            let mut game = Game::new(board);
            let mut now: u64 = 0;
            for (action, jump) in steps {
                // Sometimes step backward in time, to provoke that refusal too.
                let attempt = if jump % 7 == 0 { now.saturating_sub(jump) } else { now + jump };
                let before = game.clone();
                if game.apply(action, at(attempt)).is_ok() {
                    now = now.max(attempt);
                } else {
                    prop_assert_eq!(&game, &before);
                }
            }
        }

        #[test]
        fn the_game_is_won_exactly_when_every_piece_is_live(
            board in arb_board(true),
            steps in prop::collection::vec((0u8..10, 0u8..10, any::<bool>()), 0..60),
        ) {
            let mut game = Game::new(board);
            for (col, row, clockwise) in steps {
                let turn = if clockwise { Turn::Clockwise } else { Turn::CounterClockwise };
                let _ = game.apply(Action::Rotate { pos: Pos::new(col, row), turn }, PlayTime::ZERO);
                let all_live = game.liveness().count() == game.board().piece_count();
                prop_assert_eq!(game.status() == Status::Won, all_live);
                prop_assert_eq!(game.liveness(), &game.board().liveness());
            }
        }

        #[test]
        fn a_move_is_charged_only_when_a_piece_changes(board in arb_board(true), col in 0u8..8, row in 0u8..8) {
            let mut game = Game::new(board);
            let pos = Pos::new(col, row);
            let before = game.board().piece_at(pos);
            let moves = game.moves();

            let result = game.apply(Action::Rotate { pos, turn: Turn::Clockwise }, PlayTime::ZERO);

            let changed = game.board().piece_at(pos) != before;
            prop_assert_eq!(game.moves(), moves + u32::from(changed));
            prop_assert_eq!(result.is_ok() && before.is_some_and(|p| !p.is_four_way()), changed);
        }
    }
}
