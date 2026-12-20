//! A game: one attempt at a puzzle, and the single rulebook that governs it.

use crate::board::{Board, Liveness, Pos};
use crate::piece::Turn;
use crate::time::PlayTime;
use alloc::vec;
use alloc::vec::Vec;
use core::fmt;

/// The version of the game rules. A change to how moves, liveness, or wins
/// work must raise it, because replays made under other rules could give a
/// different result and are refused.
pub const RULES_VERSION: u32 = 1;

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
    /// Set the mark on one piece. Marks are free.
    Mark {
        /// The piece to mark.
        pos: Pos,
        /// The mark to leave there.
        annotation: Annotation,
    },
    /// Promote every tentative mark to a lock. One undo step.
    LockTentative,
    /// Remove every tentative mark. One undo step.
    ClearTentative,
    /// Remove every mark. One undo step.
    ClearAnnotations,
    /// Take back the latest rotation or annotation change.
    Undo,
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
    /// A piece was marked, or its mark was removed.
    Annotated {
        /// The piece.
        pos: Pos,
        /// Its mark now.
        annotation: Annotation,
    },
    /// A bulk action changed these marks.
    AnnotationsChanged {
        /// The pieces whose marks changed.
        positions: Vec<Pos>,
    },
    /// The latest step was taken back. What it changed follows as `LivenessChanged` or `AnnotationsChanged`.
    Undone,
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
    /// A piece has more than one mark.
    DuplicateMark(Pos),
}

impl fmt::Display for RestoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RestoreError::OutsideBoard(pos) => write!(f, "{pos} is not on the board"),
            RestoreError::EmptyCell(pos) => write!(f, "there is no piece at {pos} to mark"),
            RestoreError::DuplicateMark(pos) => write!(f, "{pos} is marked more than once"),
        }
    }
}

impl core::error::Error for RestoreError {}

/// An accepted action that changed the game, with the time it happened.
///
/// The log is what replays, recordings, and suspended games are built from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Logged {
    /// The play time of the action.
    pub at: PlayTime,
    /// What was done.
    pub action: Action,
}

/// What an undo step puts back: the previous value of whatever changed.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Step {
    /// A rotation, to be turned back the other way for a refund.
    /// `counted` is false when the move count was already at its maximum, so undo must not refund.
    Rotated { pos: Pos, turn: Turn, counted: bool },
    /// Marks as they were, by cell index. A bulk action is one step.
    Marked(Vec<(usize, Annotation)>),
}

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
    undo: Vec<Step>,
    log: Vec<Logged>,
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
            match annotations.get_mut(index) {
                Some(slot) if *slot == Annotation::None => *slot = mark,
                Some(_) => return Err(RestoreError::DuplicateMark(pos)),
                None => {}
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
            undo: Vec::new(),
            log: Vec::new(),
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

    /// Every accepted action that changed the game, oldest first. Actions
    /// with nothing to do are not here, and neither are refusals.
    #[must_use]
    pub fn log(&self) -> &[Logged] {
        &self.log
    }

    /// Whether there is a step to undo.
    #[must_use]
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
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
            Action::Mark { pos, annotation } => self.mark(pos, annotation)?,
            Action::LockTentative => self
                .bulk_mark(|mark| (mark == Annotation::Tentative).then_some(Annotation::Locked))?,
            Action::ClearTentative => {
                self.bulk_mark(|mark| (mark == Annotation::Tentative).then_some(Annotation::None))?
            }
            Action::ClearAnnotations => {
                self.bulk_mark(|mark| (mark != Annotation::None).then_some(Annotation::None))?
            }
            Action::Undo => self.undo()?,
            Action::Pause => self.set_paused(true),
            Action::Resume => self.set_paused(false),
        };
        self.elapsed = at;
        if !events.is_empty() {
            self.log.push(Logged { at, action });
        }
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
        self.check_piece(pos)?;
        let piece = self.board.piece_at(pos).ok_or(Refusal::EmptyCell(pos))?;
        if self.annotation_at(pos) == Annotation::Locked {
            return Err(Refusal::Locked(pos));
        }
        if piece.is_four_way() {
            return Ok(Vec::new());
        }
        self.board.rotate(pos, turn);
        let counted = self.moves < u32::MAX;
        self.moves = self.moves.saturating_add(1);
        self.undo.push(Step::Rotated { pos, turn, counted });
        let mut events = vec![Event::Rotated { pos, turn }];
        events.extend(self.refresh_liveness());
        Ok(events)
    }

    /// Checks that a board action may proceed: not paused, and a piece is there.
    fn check_piece(&self, pos: Pos) -> Result<usize, Refusal> {
        if self.status == Status::Paused {
            return Err(Refusal::Paused);
        }
        let index = self.board.index(pos).ok_or(Refusal::OutsideBoard(pos))?;
        self.board.piece_at(pos).ok_or(Refusal::EmptyCell(pos))?;
        Ok(index)
    }

    fn mark(&mut self, pos: Pos, annotation: Annotation) -> Result<Vec<Event>, Refusal> {
        let index = self.check_piece(pos)?;
        let Some(slot) = self.annotations.get_mut(index) else {
            return Ok(Vec::new());
        };
        if *slot == annotation {
            return Ok(Vec::new());
        }
        self.undo.push(Step::Marked(vec![(index, *slot)]));
        *slot = annotation;
        Ok(vec![Event::Annotated { pos, annotation }])
    }

    /// Changes every mark that `change` maps to a new value, as one undo step.
    fn bulk_mark(
        &mut self,
        change: impl Fn(Annotation) -> Option<Annotation>,
    ) -> Result<Vec<Event>, Refusal> {
        if self.status == Status::Paused {
            return Err(Refusal::Paused);
        }
        let mut previous = Vec::new();
        let mut positions = Vec::new();
        for pos in self.board.positions() {
            let Some(index) = self.board.index(pos) else {
                continue;
            };
            let Some(slot) = self.annotations.get_mut(index) else {
                continue;
            };
            if let Some(new) = change(*slot) {
                previous.push((index, *slot));
                positions.push(pos);
                *slot = new;
            }
        }
        if previous.is_empty() {
            return Ok(Vec::new());
        }
        self.undo.push(Step::Marked(previous));
        Ok(vec![Event::AnnotationsChanged { positions }])
    }

    fn undo(&mut self) -> Result<Vec<Event>, Refusal> {
        if self.status == Status::Paused {
            return Err(Refusal::Paused);
        }
        let Some(step) = self.undo.pop() else {
            return Ok(Vec::new());
        };
        let mut events = vec![Event::Undone];
        match step {
            Step::Rotated { pos, turn, counted } => {
                self.board.rotate(pos, turn.inverse());
                self.moves = self.moves.saturating_sub(u32::from(counted));
                events.extend(self.refresh_liveness());
            }
            Step::Marked(previous) => {
                let mut positions = Vec::new();
                for (index, annotation) in previous {
                    if let Some(slot) = self.annotations.get_mut(index) {
                        *slot = annotation;
                    }
                    if let Some(pos) = self.board.positions().nth(index) {
                        positions.push(pos);
                    }
                }
                events.push(Event::AnnotationsChanged { positions });
            }
        }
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
    use crate::piece::Piece;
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
        // The corner at 0,0 was a lone south side; a left turn opens east.
        assert_eq!(
            game.board().piece_at(Pos::new(0, 0)),
            Piece::from_bits(0b0010).ok()
        );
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

    fn mark(col: u8, row: u8, annotation: Annotation) -> Action {
        Action::Mark {
            pos: Pos::new(col, row),
            annotation,
        }
    }

    fn marks(game: &Game) -> Vec<Annotation> {
        game.board()
            .positions()
            .map(|pos| game.annotation_at(pos))
            .collect()
    }

    #[test]
    fn marking_is_free_and_a_lock_blocks_rotation_until_removed() {
        let mut game = example();

        let events = game.apply(mark(0, 0, Annotation::Locked), at(1)).unwrap();
        assert_eq!(
            events,
            [Event::Annotated {
                pos: Pos::new(0, 0),
                annotation: Annotation::Locked
            }]
        );
        assert_eq!(game.moves(), 0);
        assert_eq!(
            game.apply(left(0, 0), at(2)),
            Err(Refusal::Locked(Pos::new(0, 0)))
        );

        game.apply(mark(0, 0, Annotation::Tentative), at(3))
            .unwrap();
        assert!(
            game.apply(left(0, 0), at(4)).is_ok(),
            "a tentative piece still turns"
        );
    }

    #[test]
    fn marking_an_empty_or_missing_cell_is_refused() {
        let board = board_from_glyphs(false, (1, 1), &["···", "·╷·", "·╷·"]).unwrap();
        let mut game = Game::new(board);

        assert_eq!(
            game.apply(mark(0, 0, Annotation::Locked), at(0)),
            Err(Refusal::EmptyCell(Pos::new(0, 0)))
        );
        assert_eq!(
            game.apply(mark(7, 7, Annotation::Locked), at(0)),
            Err(Refusal::OutsideBoard(Pos::new(7, 7)))
        );
    }

    #[test]
    fn bulk_actions_are_one_undo_step_each() {
        let mut game = example();
        game.apply(mark(0, 0, Annotation::Tentative), at(1))
            .unwrap();
        game.apply(mark(2, 0, Annotation::Tentative), at(2))
            .unwrap();
        game.apply(mark(0, 1, Annotation::Locked), at(3)).unwrap();

        let events = game.apply(Action::LockTentative, at(4)).unwrap();
        assert_eq!(
            events,
            [Event::AnnotationsChanged {
                positions: [Pos::new(2, 0), Pos::new(0, 0)].into_iter().rev().collect()
            }]
        );
        assert_eq!(game.annotation_at(Pos::new(0, 0)), Annotation::Locked);

        game.apply(Action::Undo, at(5)).unwrap();
        assert_eq!(game.annotation_at(Pos::new(0, 0)), Annotation::Tentative);
        assert_eq!(game.annotation_at(Pos::new(2, 0)), Annotation::Tentative);
        assert_eq!(game.annotation_at(Pos::new(0, 1)), Annotation::Locked);

        game.apply(Action::ClearTentative, at(6)).unwrap();
        assert_eq!(game.annotation_at(Pos::new(0, 0)), Annotation::None);
        assert_eq!(game.annotation_at(Pos::new(0, 1)), Annotation::Locked);
        game.apply(Action::ClearAnnotations, at(7)).unwrap();
        assert_eq!(game.annotation_at(Pos::new(0, 1)), Annotation::None);
    }

    #[test]
    fn undoing_a_rotation_refunds_the_move_but_not_the_time() {
        let mut game = example();
        game.apply(left(0, 0), at(1000)).unwrap();
        assert_eq!(game.moves(), 1);

        let events = game.apply(Action::Undo, at(2500)).unwrap();

        assert_eq!(events, [Event::Undone]);
        assert_eq!(game.moves(), 0);
        assert_eq!(game.elapsed(), at(2500));
        assert_eq!(game.board(), example().board());
    }

    #[test]
    fn undo_is_refused_while_paused_and_after_a_win() {
        let mut game = example();
        game.apply(left(0, 0), at(1)).unwrap();
        game.apply(Action::Pause, at(2)).unwrap();
        assert_eq!(game.apply(Action::Undo, at(3)), Err(Refusal::Paused));
        assert_eq!(
            game.apply(Action::ClearAnnotations, at(3)),
            Err(Refusal::Paused)
        );
        game.apply(Action::Resume, at(4)).unwrap();
        game.apply(left(1, 0), at(5)).unwrap();

        assert_eq!(game.status(), Status::Won);
        assert_eq!(game.apply(Action::Undo, at(6)), Err(Refusal::GameOver));
    }

    #[test]
    fn actions_that_change_nothing_are_not_logged_or_undoable() {
        let mut game = example();

        assert_eq!(game.apply(Action::Undo, at(1)).unwrap(), []);
        assert_eq!(game.apply(Action::Resume, at(2)).unwrap(), []);
        assert_eq!(game.apply(left(1, 1), at(3)).unwrap(), []);
        assert_eq!(game.apply(mark(0, 0, Annotation::None), at(4)).unwrap(), []);
        assert_eq!(game.apply(Action::ClearAnnotations, at(5)).unwrap(), []);
        assert_eq!(game.apply(Action::LockTentative, at(6)).unwrap(), []);
        assert_eq!(
            game.apply(left(9, 9), at(7)),
            Err(Refusal::OutsideBoard(Pos::new(9, 9)))
        );

        assert_eq!(game.log(), []);
        assert!(!game.can_undo());
    }

    #[test]
    fn the_log_keeps_accepted_changes_with_their_times() {
        let mut game = example();
        game.apply(Action::Pause, at(10)).unwrap();
        game.apply(Action::Resume, at(20)).unwrap();
        game.apply(left(0, 0), at(30)).unwrap();
        game.apply(Action::Undo, at(40)).unwrap();

        let times: Vec<_> = game
            .log()
            .iter()
            .map(|logged| (logged.at, logged.action))
            .collect();

        assert_eq!(
            times,
            [
                (at(10), Action::Pause),
                (at(20), Action::Resume),
                (at(30), left(0, 0)),
                (at(40), Action::Undo)
            ]
        );
    }

    #[test]
    fn a_locked_four_way_piece_is_refused_not_ignored() {
        let mut game = example();
        game.apply(mark(1, 1, Annotation::Locked), at(1)).unwrap();

        assert_eq!(
            game.apply(left(1, 1), at(2)),
            Err(Refusal::Locked(Pos::new(1, 1)))
        );
    }

    #[test]
    fn undoing_a_mark_reports_the_marks_it_restored() {
        let mut game = example();
        game.apply(mark(0, 0, Annotation::Locked), at(1)).unwrap();

        let events = game.apply(Action::Undo, at(2)).unwrap();

        assert_eq!(
            events,
            [
                Event::Undone,
                Event::AnnotationsChanged {
                    positions: [Pos::new(0, 0)].into()
                }
            ]
        );
    }

    #[test]
    fn the_move_count_saturates_instead_of_overflowing() {
        let board = example().board().clone();
        let mut game = Game::restore(board, &[], u32::MAX, PlayTime::ZERO).unwrap();

        game.apply(left(0, 0), at(1)).unwrap();

        assert_eq!(game.moves(), u32::MAX);
    }

    #[test]
    fn undoing_at_the_saturated_move_count_restores_it() {
        let board = example().board().clone();
        let mut game = Game::restore(board, &[], u32::MAX, PlayTime::ZERO).unwrap();
        game.apply(left(0, 0), at(1)).unwrap();

        game.apply(Action::Undo, at(2)).unwrap();

        assert_eq!(game.moves(), u32::MAX);
    }

    #[test]
    fn restoring_rejects_two_marks_on_one_piece() {
        let board = example().board().clone();
        let marks = [
            (Pos::new(0, 0), Annotation::Locked),
            (Pos::new(0, 0), Annotation::Tentative),
        ];

        assert_eq!(
            Game::restore(board, &marks, 0, PlayTime::ZERO),
            Err(RestoreError::DuplicateMark(Pos::new(0, 0)))
        );
    }

    fn arb_action() -> impl Strategy<Value = Action> {
        let turn = prop_oneof![Just(Turn::Clockwise), Just(Turn::CounterClockwise)];
        let mark = prop_oneof![
            Just(Annotation::None),
            Just(Annotation::Tentative),
            Just(Annotation::Locked)
        ];
        prop_oneof![
            (0u8..10, 0u8..10, turn).prop_map(|(col, row, turn)| Action::Rotate {
                pos: Pos::new(col, row),
                turn
            }),
            (0u8..10, 0u8..10, mark).prop_map(|(col, row, annotation)| Action::Mark {
                pos: Pos::new(col, row),
                annotation
            }),
            Just(Action::LockTentative),
            Just(Action::ClearTentative),
            Just(Action::ClearAnnotations),
            Just(Action::Undo),
            Just(Action::Pause),
            Just(Action::Resume),
        ]
    }

    proptest! {
        #[test]
        fn undoing_every_step_restores_the_start(
            board in arb_board(true),
            steps in prop::collection::vec((arb_action(), 0u64..50), 0..40),
        ) {
            let start = Game::new(board);
            prop_assume!(start.status() != Status::Won);
            let mut game = start.clone();
            let mut now = 0;
            for (action, jump) in steps {
                now += jump;
                let _ = game.apply(action, at(now));
            }
            prop_assume!(game.status() != Status::Won);

            let _ = game.apply(Action::Resume, at(now));
            while game.can_undo() {
                prop_assert!(!game.apply(Action::Undo, at(now)).unwrap().is_empty());
            }

            prop_assert_eq!(game.board(), start.board());
            prop_assert_eq!(marks(&game), marks(&start));
            prop_assert_eq!(game.moves(), start.moves());
        }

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
