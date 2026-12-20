//! Snapshots: a readable text picture of a game at one moment.
//!
//! A snapshot is meant to be read, written, and edited by people, so it is
//! parsed by hand, line by line, and every error names its line.

use crate::board::{Board, BoardError, Pos};
use crate::game::{Annotation, Game, RestoreError, Status};
use crate::piece::Piece;
use crate::time::{PlayTime, TimeError};
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::fmt;

/// The version of the snapshot format this code reads and writes.
pub const FORMAT_VERSION: &str = "1";

/// The glyph for a cell with no piece.
const EMPTY_GLYPH: char = '·';

/// Why a snapshot could not be taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TakeError {
    /// A paused game hides its board, so it cannot be saved.
    Paused,
    /// A puzzle code must be one line without surrounding spaces.
    BadPuzzleCode,
    /// Par is at least one, because no puzzle starts solved.
    ZeroPar,
}

impl fmt::Display for TakeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            TakeError::Paused => "a paused game cannot be saved",
            TakeError::BadPuzzleCode => {
                "a puzzle code must be one non-empty line of printable text without surrounding spaces"
            }
            TakeError::ZeroPar => "par must be at least 1",
        })
    }
}

impl core::error::Error for TakeError {}

/// What was wrong with a line of text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ParseErrorKind {
    /// The text must start with `snapshot` and a version.
    ExpectedHeader,
    /// The version is not one this code reads.
    UnsupportedVersion(String),
    /// A line with no known keyword. Only board rows are indented.
    UnknownLine(String),
    /// A keyword that may appear once appeared again.
    Duplicate(&'static str),
    /// A required keyword never appeared.
    Missing(&'static str),
    /// A keyword needs a value.
    MissingValue(&'static str),
    /// A number was expected.
    InvalidNumber(&'static str),
    /// A position was expected, as `column,row`.
    InvalidPosition,
    /// `yes` or `no` was expected.
    InvalidWrap,
    /// A time was malformed.
    InvalidTime(TimeError),
    /// A board row has a different width from the first.
    RowWidth {
        /// The first row's width.
        expected: usize,
        /// This row's width.
        actual: usize,
    },
    /// A board character is not a piece or an empty cell.
    UnknownGlyph(char),
    /// The board broke a rule.
    Board(BoardError),
    /// A mark names a position that is not on the board.
    MarkOutsideBoard(Pos),
    /// A mark names a cell with no piece.
    MarkOnEmptyCell(Pos),
    /// A piece has more than one mark.
    DuplicateMark(Pos),
    /// The puzzle code has control characters.
    InvalidPuzzleCode,
    /// A line has text after a keyword that takes none.
    UnexpectedValue(&'static str),
}

/// A snapshot that could not be read, with the line to blame.
///
/// Lines count from one. A required line that is absent is blamed on the
/// line after the last.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParseError {
    /// The line number, from one.
    pub line: usize,
    /// What was wrong.
    pub kind: ParseErrorKind,
}

impl fmt::Display for ParseErrorKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ParseErrorKind::ExpectedHeader => write!(f, "expected `snapshot {FORMAT_VERSION}`"),
            ParseErrorKind::UnsupportedVersion(version) => {
                let version = version.escape_debug();
                write!(
                    f,
                    "snapshot version `{version}` is not supported; expected {FORMAT_VERSION}"
                )
            }
            ParseErrorKind::UnknownLine(text) => {
                write!(f, "unrecognized line `{}`", text.escape_debug())
            }
            ParseErrorKind::Duplicate(keyword) => write!(f, "`{keyword}` appears more than once"),
            ParseErrorKind::Missing(keyword) => write!(f, "`{keyword}` is missing"),
            ParseErrorKind::MissingValue(keyword) => write!(f, "`{keyword}` needs a value"),
            ParseErrorKind::InvalidNumber(keyword) => write!(f, "`{keyword}` needs a whole number"),
            ParseErrorKind::InvalidPosition => write!(f, "expected a position like 2,1"),
            ParseErrorKind::InvalidWrap => write!(f, "expected `yes` or `no`"),
            ParseErrorKind::InvalidTime(error) => write!(f, "{error}"),
            ParseErrorKind::RowWidth { expected, actual } => {
                write!(
                    f,
                    "this row has {actual} cells, but the first has {expected}"
                )
            }
            ParseErrorKind::UnknownGlyph(glyph) => {
                write!(f, "`{}` is not a piece", glyph.escape_debug())
            }
            ParseErrorKind::Board(error) => write!(f, "{error}"),
            ParseErrorKind::MarkOutsideBoard(pos) => write!(f, "{pos} is not on the board"),
            ParseErrorKind::MarkOnEmptyCell(pos) => write!(f, "there is no piece at {pos} to mark"),
            ParseErrorKind::DuplicateMark(pos) => write!(f, "{pos} is marked more than once"),
            ParseErrorKind::InvalidPuzzleCode => {
                write!(f, "the puzzle code has control characters")
            }
            ParseErrorKind::UnexpectedValue(keyword) => write!(f, "`{keyword}` takes no value"),
        }
    }
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "line {}: {}", self.line, self.kind)
    }
}

impl core::error::Error for ParseError {}

/// A game at one moment: the position, marks, moves, and time.
///
/// Undo history is not part of a snapshot. Liveness is not either: it is
/// recomputed whenever a snapshot becomes a game.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Snapshot {
    board: Board,
    marks: Vec<(Pos, Annotation)>,
    moves: u32,
    elapsed: PlayTime,
    par: Option<u32>,
    puzzle: Option<String>,
}

impl Snapshot {
    /// Takes a snapshot of a game.
    ///
    /// # Errors
    ///
    /// Fails while the game is paused, and when the puzzle code is not a
    /// single trimmed line.
    pub fn take(
        game: &Game,
        par: Option<u32>,
        puzzle: Option<&str>,
    ) -> Result<Snapshot, TakeError> {
        if game.status() == Status::Paused {
            return Err(TakeError::Paused);
        }
        if par == Some(0) {
            return Err(TakeError::ZeroPar);
        }
        if puzzle.is_some_and(|code| !printable_code(code)) {
            return Err(TakeError::BadPuzzleCode);
        }
        let marks = game
            .board()
            .positions()
            .map(|pos| (pos, game.annotation_at(pos)))
            .filter(|&(_, mark)| mark != Annotation::None)
            .collect();
        Ok(Snapshot {
            board: game.board().clone(),
            marks,
            moves: game.moves(),
            elapsed: game.elapsed(),
            par,
            puzzle: puzzle.map(ToString::to_string),
        })
    }

    /// The board.
    #[must_use]
    pub const fn board(&self) -> &Board {
        &self.board
    }

    /// The marks, row by row. Unmarked pieces are not listed.
    #[must_use]
    pub fn marks(&self) -> &[(Pos, Annotation)] {
        &self.marks
    }

    /// Moves made so far.
    #[must_use]
    pub const fn moves(&self) -> u32 {
        self.moves
    }

    /// Play time so far.
    #[must_use]
    pub const fn elapsed(&self) -> PlayTime {
        self.elapsed
    }

    /// The puzzle's par, when known.
    #[must_use]
    pub const fn par(&self) -> Option<u32> {
        self.par
    }

    /// The puzzle code, kept as written. Decoding it is not this module's job.
    #[must_use]
    pub fn puzzle(&self) -> Option<&str> {
        self.puzzle.as_deref()
    }

    /// Recreates the game. Liveness is recomputed, so a solved board gives a
    /// finished game. A game made this way has no score.
    ///
    /// # Errors
    ///
    /// Fails only when the snapshot was built by hand with a bad mark; one
    /// that came from [`Snapshot::parse`] or [`Snapshot::take`] always works.
    pub fn into_game(&self) -> Result<Game, RestoreError> {
        Game::restore(self.board.clone(), &self.marks, self.moves, self.elapsed)
    }

    /// Reads a snapshot from text.
    ///
    /// # Errors
    ///
    /// Reports the first problem with its line number. Nothing is changed
    /// by a failed read.
    pub fn parse(text: &str) -> Result<Snapshot, ParseError> {
        Parser::default().run(text)
    }
}

/// Writes the snapshot in the text format, ending with a newline.
impl fmt::Display for Snapshot {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "snapshot {FORMAT_VERSION}")?;
        if let Some(code) = &self.puzzle {
            writeln!(f, "puzzle {code}")?;
        }
        writeln!(f, "wrap {}", if self.board.wraps() { "yes" } else { "no" })?;
        writeln!(f, "server {}", self.board.server())?;
        writeln!(f, "moves {}", self.moves)?;
        writeln!(f, "time {}", self.elapsed)?;
        if let Some(par) = self.par {
            writeln!(f, "par {par}")?;
        }
        writeln!(f, "board")?;
        let width = self.board.width();
        for pos in self.board.positions() {
            if pos.col == 0 {
                f.write_str("  ")?;
            }
            write!(
                f,
                "{}",
                self.board.piece_at(pos).map_or(EMPTY_GLYPH, Piece::glyph)
            )?;
            if usize::from(pos.col) + 1 == width {
                writeln!(f)?;
            }
        }
        for (keyword, kind) in [
            ("locked", Annotation::Locked),
            ("tentative", Annotation::Tentative),
        ] {
            write_positions(
                f,
                keyword,
                self.marks
                    .iter()
                    .filter(|(_, mark)| *mark == kind)
                    .map(|&(pos, _)| pos),
            )?;
        }
        // For the reader's benefit only. Liveness is always recomputed on load.
        let liveness = self.board.liveness();
        write_positions(
            f,
            "not live",
            self.board
                .pieces()
                .map(|(pos, _)| pos)
                .filter(|&pos| !liveness.is_live(pos)),
        )
    }
}

fn write_positions(
    f: &mut fmt::Formatter<'_>,
    keyword: &str,
    positions: impl Iterator<Item = Pos>,
) -> fmt::Result {
    let mut positions = positions.peekable();
    if positions.peek().is_none() {
        return Ok(());
    }
    f.write_str(keyword)?;
    for pos in positions {
        write!(f, " {pos}")?;
    }
    writeln!(f)
}

/// Everything read so far. Each single-use line is `None` until it appears.
#[derive(Default)]
struct Parser {
    puzzle: Option<String>,
    wrap: Option<bool>,
    server: Option<Pos>,
    moves: Option<u32>,
    elapsed: Option<PlayTime>,
    par: Option<u32>,
    board: Option<(usize, Vec<Vec<Option<Piece>>>)>,
    marks: Vec<(usize, Pos, Annotation)>,
    seen_not_live: bool,
}

fn fail<T>(line: usize, kind: ParseErrorKind) -> Result<T, ParseError> {
    Err(ParseError { line, kind })
}

fn once<T>(
    slot: &mut Option<T>,
    line: usize,
    keyword: &'static str,
    value: T,
) -> Result<(), ParseError> {
    if slot.replace(value).is_some() {
        return fail(line, ParseErrorKind::Duplicate(keyword));
    }
    Ok(())
}

/// Reads decimal digits only, so that `+1` and `-1` are not numbers here.
pub(crate) fn number<T: core::str::FromStr>(text: &str) -> Option<T> {
    if text.is_empty() || !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

pub(crate) fn position(token: &str) -> Option<Pos> {
    let (col, row) = token.split_once(',')?;
    Some(Pos::new(number(col)?, number(row)?))
}

impl Parser {
    fn run(mut self, text: &str) -> Result<Snapshot, ParseError> {
        let total = text.lines().count();
        let mut lines = text
            .lines()
            .enumerate()
            .map(|(index, line)| (index + 1, line))
            .peekable();
        let mut started = false;
        while let Some((number, raw)) = lines.next() {
            if raw.trim().is_empty() {
                continue;
            }
            if !started {
                Self::header(number, raw)?;
                started = true;
                continue;
            }
            let (keyword, value) = match raw.split_once(char::is_whitespace) {
                Some((keyword, value)) => (keyword, value.trim()),
                None => (raw, ""),
            };
            if raw.starts_with(char::is_whitespace) {
                return fail(number, ParseErrorKind::UnknownLine(raw.trim().to_string()));
            }
            match keyword {
                "wrap" => {
                    let wrap = match value {
                        "yes" => true,
                        "no" => false,
                        _ => return fail(number, ParseErrorKind::InvalidWrap),
                    };
                    once(&mut self.wrap, number, "wrap", wrap)?;
                }
                "server" => {
                    let pos = position(value).ok_or(ParseError {
                        line: number,
                        kind: ParseErrorKind::InvalidPosition,
                    })?;
                    once(&mut self.server, number, "server", pos)?;
                }
                "moves" => {
                    let moves = number_or(value, number, "moves")?;
                    once(&mut self.moves, number, "moves", moves)?;
                }
                "par" => {
                    let par = number_or(value, number, "par")?;
                    if par == 0 {
                        return fail(number, ParseErrorKind::InvalidNumber("par"));
                    }
                    once(&mut self.par, number, "par", par)?;
                }
                "time" => match PlayTime::parse(value) {
                    Ok(time) => once(&mut self.elapsed, number, "time", time)?,
                    Err(error) => return fail(number, ParseErrorKind::InvalidTime(error)),
                },
                "puzzle" => {
                    if value.is_empty() {
                        return fail(number, ParseErrorKind::MissingValue("puzzle"));
                    }
                    if !printable_code(value) {
                        return fail(number, ParseErrorKind::InvalidPuzzleCode);
                    }
                    once(&mut self.puzzle, number, "puzzle", value.to_string())?;
                }
                "board" => {
                    if !value.is_empty() {
                        return fail(number, ParseErrorKind::UnexpectedValue("board"));
                    }
                    let mut rows = Vec::new();
                    while let Some(&(row_number, row)) = lines.peek() {
                        if !row.starts_with(char::is_whitespace) || row.trim().is_empty() {
                            break;
                        }
                        lines.next();
                        rows.push((row_number, row.trim()));
                    }
                    let cells = Self::board_rows(&rows)?;
                    once(&mut self.board, number, "board", (number, cells))?;
                }
                "locked" => self.marks_line(number, "locked", value, Annotation::Locked)?,
                "tentative" => {
                    self.marks_line(number, "tentative", value, Annotation::Tentative)?;
                }
                "not" => self.not_live_line(number, raw, value)?,
                _ => return fail(number, ParseErrorKind::UnknownLine(raw.trim().to_string())),
            }
        }
        if !started {
            return fail(total + 1, ParseErrorKind::ExpectedHeader);
        }
        self.finish(total + 1)
    }

    /// The `not live` line is only checked for syntax, because liveness is
    /// recomputed on load.
    fn not_live_line(&mut self, number: usize, raw: &str, value: &str) -> Result<(), ParseError> {
        let Some(rest) = value
            .strip_prefix("live")
            .filter(|rest| rest.is_empty() || rest.starts_with(char::is_whitespace))
        else {
            return fail(number, ParseErrorKind::UnknownLine(raw.trim().to_string()));
        };
        if core::mem::replace(&mut self.seen_not_live, true) {
            return fail(number, ParseErrorKind::Duplicate("not live"));
        }
        for token in rest.split_whitespace() {
            position(token).ok_or(ParseError {
                line: number,
                kind: ParseErrorKind::InvalidPosition,
            })?;
        }
        Ok(())
    }

    fn header(number: usize, raw: &str) -> Result<(), ParseError> {
        let mut words = raw.split_whitespace();
        match (words.next(), words.next(), words.next()) {
            (Some("snapshot"), Some(FORMAT_VERSION), None) => Ok(()),
            (Some("snapshot"), Some(version), None) => fail(
                number,
                ParseErrorKind::UnsupportedVersion(version.to_string()),
            ),
            _ => fail(number, ParseErrorKind::ExpectedHeader),
        }
    }

    fn board_rows(rows: &[(usize, &str)]) -> Result<Vec<Vec<Option<Piece>>>, ParseError> {
        let mut cells: Vec<Vec<Option<Piece>>> = Vec::new();
        for &(number, row) in rows {
            let mut line = Vec::new();
            for glyph in row.chars() {
                let cell = if glyph == EMPTY_GLYPH {
                    None
                } else {
                    Some(Piece::from_glyph(glyph).ok_or(ParseError {
                        line: number,
                        kind: ParseErrorKind::UnknownGlyph(glyph),
                    })?)
                };
                line.push(cell);
            }
            if let Some(first) = cells.first() {
                if first.len() != line.len() {
                    return fail(
                        number,
                        ParseErrorKind::RowWidth {
                            expected: first.len(),
                            actual: line.len(),
                        },
                    );
                }
            }
            cells.push(line);
        }
        Ok(cells)
    }

    fn marks_line(
        &mut self,
        number: usize,
        keyword: &'static str,
        value: &str,
        mark: Annotation,
    ) -> Result<(), ParseError> {
        if value.is_empty() {
            return fail(number, ParseErrorKind::MissingValue(keyword));
        }
        for token in value.split_whitespace() {
            let pos = position(token).ok_or(ParseError {
                line: number,
                kind: ParseErrorKind::InvalidPosition,
            })?;
            self.marks.push((number, pos, mark));
        }
        Ok(())
    }

    fn finish(self, end: usize) -> Result<Snapshot, ParseError> {
        let missing = |keyword| ParseError {
            line: end,
            kind: ParseErrorKind::Missing(keyword),
        };
        let wrap = self.wrap.ok_or_else(|| missing("wrap"))?;
        let server = self.server.ok_or_else(|| missing("server"))?;
        let (board_line, rows) = self.board.ok_or_else(|| missing("board"))?;
        let width = rows.first().map_or(0, Vec::len);
        let height = rows.len();
        let cells = rows.into_iter().flatten().collect();
        let board = Board::new(width, height, wrap, server, cells).map_err(|error| ParseError {
            line: board_line,
            kind: ParseErrorKind::Board(error),
        })?;

        let mut marks: Vec<(Pos, Annotation)> = Vec::new();
        for (line, pos, mark) in self.marks {
            let kind = if !board.contains(pos) {
                Some(ParseErrorKind::MarkOutsideBoard(pos))
            } else if board.piece_at(pos).is_none() {
                Some(ParseErrorKind::MarkOnEmptyCell(pos))
            } else if marks.iter().any(|&(known, _)| known == pos) {
                Some(ParseErrorKind::DuplicateMark(pos))
            } else {
                None
            };
            if let Some(kind) = kind {
                return fail(line, kind);
            }
            marks.push((pos, mark));
        }
        marks.sort_by_key(|&(pos, _)| (pos.row, pos.col));
        Ok(Snapshot {
            board,
            marks,
            moves: self.moves.unwrap_or(0),
            elapsed: self.elapsed.unwrap_or(PlayTime::ZERO),
            par: self.par,
            puzzle: self.puzzle,
        })
    }
}

/// A puzzle code is one trimmed line with no control characters, so that
/// printing it cannot manipulate a terminal.
pub(crate) fn printable_code(code: &str) -> bool {
    !code.is_empty()
        && code.trim() == code
        && !code
            .chars()
            .any(|c| c.is_control() || is_invisible_format(c))
}

/// Format characters that change how text is displayed without being seen,
/// such as the ones that reorder text direction. A code containing them could
/// make a printed line read differently from what it holds.
fn is_invisible_format(c: char) -> bool {
    matches!(
        c,
        '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{2069}' | '\u{FEFF}'
    )
}

fn number_or(value: &str, line: usize, keyword: &'static str) -> Result<u32, ParseError> {
    if value.is_empty() {
        return fail(line, ParseErrorKind::MissingValue(keyword));
    }
    number(value).ok_or(ParseError {
        line,
        kind: ParseErrorKind::InvalidNumber(keyword),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::Action;
    use crate::piece::Turn;
    use crate::testing::arb_board;
    use proptest::prelude::*;

    /// The example from the PRD, apart from the time, which the PRD now writes
    /// with three decimal places.
    const EXAMPLE: &str = "\
snapshot 1
wrap no
server 1,1
moves 0
time 0:00.0
par 2
board
  ╷┘╷
  ┌┼┘
  ╵└╴
locked 2,1
tentative 0,2
not live 0,0 1,0
";

    fn at(millis: u64) -> PlayTime {
        PlayTime::from_millis(millis)
    }

    #[test]
    fn the_prd_example_parses_and_is_won_by_its_two_rotations() {
        let snapshot = Snapshot::parse(EXAMPLE).unwrap();
        let mut game = snapshot.into_game().unwrap();

        assert_eq!(snapshot.par(), Some(2));
        assert_eq!(game.status(), Status::Playing);
        assert_eq!(game.annotation_at(Pos::new(2, 1)), Annotation::Locked);
        assert_eq!(game.annotation_at(Pos::new(0, 2)), Annotation::Tentative);
        assert!(game.liveness().is_live(Pos::new(2, 0)));
        assert!(!game.liveness().is_live(Pos::new(0, 0)));

        for (col, at_ms) in [(0, 1500), (1, 3000)] {
            let turn = Turn::CounterClockwise;
            game.apply(
                Action::Rotate {
                    pos: Pos::new(col, 0),
                    turn,
                },
                at(at_ms),
            )
            .unwrap();
        }

        assert_eq!(game.status(), Status::Won);
        assert_eq!(game.moves(), 2);
    }

    #[test]
    fn times_are_written_with_three_decimal_places() {
        let snapshot = Snapshot::parse(EXAMPLE).unwrap();

        let text = snapshot.to_string();

        assert!(text.contains("time 0:00.000\n"), "{text}");
        assert!(text.contains("not live 0,0 1,0\n"), "{text}");
        assert_eq!(Snapshot::parse(&text), Ok(snapshot));
    }

    #[test]
    fn up_to_three_decimals_are_read() {
        let text = EXAMPLE.replace("0:00.0", "1:02.345");

        let snapshot = Snapshot::parse(&text).unwrap();

        assert_eq!(snapshot.elapsed(), at(62_345));
        assert_eq!(
            Snapshot::parse(&EXAMPLE.replace("0:00.0", "0:00.1234"))
                .unwrap_err()
                .kind,
            ParseErrorKind::InvalidTime(TimeError::TooPrecise)
        );
    }

    #[test]
    fn the_puzzle_code_is_kept_as_written() {
        let text = EXAMPLE.replace("par 2\n", "par 2\npuzzle  NW1-ABC DEF-9  \n");

        let snapshot = Snapshot::parse(&text).unwrap();

        assert_eq!(snapshot.puzzle(), Some("NW1-ABC DEF-9"));
        assert!(snapshot.to_string().contains("puzzle NW1-ABC DEF-9\n"));
    }

    #[test]
    fn a_solved_board_loads_as_a_finished_game() {
        let text = EXAMPLE.replace("╷┘╷\n  ┌┼┘\n  ╵└╴", "╶┐╷\n  ┌┼┘\n  ╵└╴");

        let game = Snapshot::parse(&text).unwrap().into_game().unwrap();

        assert_eq!(game.status(), Status::Won);
    }

    #[test]
    fn a_stale_not_live_line_is_ignored() {
        let text = EXAMPLE.replace("not live 0,0 1,0", "not live 2,2");

        let game = Snapshot::parse(&text).unwrap().into_game().unwrap();

        assert!(!game.liveness().is_live(Pos::new(1, 0)));
    }

    #[test]
    fn a_paused_game_cannot_be_saved() {
        let mut game = Snapshot::parse(EXAMPLE).unwrap().into_game().unwrap();
        game.apply(Action::Pause, at(1)).unwrap();

        assert_eq!(Snapshot::take(&game, None, None), Err(TakeError::Paused));
    }

    #[test]
    fn a_puzzle_code_must_be_one_trimmed_line() {
        let game = Snapshot::parse(EXAMPLE).unwrap().into_game().unwrap();

        for bad in ["", " a", "a ", "a\nb"] {
            assert_eq!(
                Snapshot::take(&game, None, Some(bad)),
                Err(TakeError::BadPuzzleCode)
            );
        }
    }

    fn error(text: &str) -> (usize, ParseErrorKind) {
        let error = Snapshot::parse(text).unwrap_err();
        (error.line, error.kind)
    }

    #[test]
    fn bad_input_is_rejected_with_its_line() {
        assert_eq!(error(""), (1, ParseErrorKind::ExpectedHeader));
        assert_eq!(error("hello\n"), (1, ParseErrorKind::ExpectedHeader));
        assert_eq!(
            error(&EXAMPLE.replace("snapshot 1", "snapshot 2")),
            (1, ParseErrorKind::UnsupportedVersion("2".into()))
        );
        assert_eq!(
            error(&EXAMPLE.replace("wrap no", "wrap maybe")),
            (2, ParseErrorKind::InvalidWrap)
        );
        assert_eq!(
            error(&EXAMPLE.replace("server 1,1", "server 1;1")),
            (3, ParseErrorKind::InvalidPosition)
        );
        assert_eq!(
            error(&EXAMPLE.replace("moves 0", "moves -1")),
            (4, ParseErrorKind::InvalidNumber("moves"))
        );
        assert_eq!(
            error(&EXAMPLE.replace("par 2", "par")),
            (6, ParseErrorKind::MissingValue("par"))
        );
        assert_eq!(
            error(&EXAMPLE.replace("par 2", "speed 2")),
            (6, ParseErrorKind::UnknownLine("speed 2".into()))
        );
        assert_eq!(
            error(&EXAMPLE.replace("par 2", "moves 3")),
            (6, ParseErrorKind::Duplicate("moves"))
        );
        assert_eq!(
            error(&EXAMPLE.replace("┌┼┘", "┌┼")),
            (
                9,
                ParseErrorKind::RowWidth {
                    expected: 3,
                    actual: 2
                }
            )
        );
        assert_eq!(
            error(&EXAMPLE.replace("┌┼┘", "┌x┘")),
            (9, ParseErrorKind::UnknownGlyph('x'))
        );
        assert_eq!(
            error(&EXAMPLE.replace("locked 2,1", "locked 5,5")),
            (11, ParseErrorKind::MarkOutsideBoard(Pos::new(5, 5)))
        );
        assert_eq!(
            error(&EXAMPLE.replace("tentative 0,2", "tentative 2,1")),
            (12, ParseErrorKind::DuplicateMark(Pos::new(2, 1)))
        );
        assert_eq!(
            error(&EXAMPLE.replace("server 1,1\n", "")),
            (13, ParseErrorKind::Missing("server"))
        );
    }

    #[test]
    fn an_impossible_open_side_total_is_blamed_on_the_board_line() {
        let text = EXAMPLE.replace("╵└╴", "┼└╴");

        assert_eq!(
            error(&text),
            (
                7,
                ParseErrorKind::Board(BoardError::OpenSideTotal {
                    expected: 16,
                    actual: 19
                })
            )
        );
    }

    #[test]
    fn marks_on_empty_cells_are_rejected() {
        let text = "snapshot 1\nwrap no\nserver 1,1\nboard\n  ···\n  ·╷·\n  ·╷·\ntentative 0,0\n";

        assert_eq!(
            error(text),
            (8, ParseErrorKind::MarkOnEmptyCell(Pos::new(0, 0)))
        );
    }

    #[test]
    fn errors_read_as_sentences() {
        let error = Snapshot::parse(&EXAMPLE.replace("snapshot 1", "snapshot 2")).unwrap_err();

        assert_eq!(
            error.to_string(),
            "line 1: snapshot version `2` is not supported; expected 1"
        );
    }

    #[test]
    fn spaces_inside_a_board_row_are_unknown_glyphs() {
        let text = EXAMPLE.replace("┌┼┘", "┌ ┘");

        assert_eq!(error(&text), (9, ParseErrorKind::UnknownGlyph(' ')));
    }

    #[test]
    fn a_blank_line_ends_the_board() {
        let text = EXAMPLE.replace("  ┌┼┘", "\n  ┌┼┘");

        assert_eq!(
            error(&text),
            (10, ParseErrorKind::UnknownLine("┌┼┘".into()))
        );
    }

    #[test]
    fn snapshot_syntax_is_strict() {
        assert_eq!(
            error(&EXAMPLE.replace("board\n", "board extra\n")),
            (7, ParseErrorKind::UnexpectedValue("board"))
        );
        assert_eq!(
            error(&EXAMPLE.replace("not live", "not livex")),
            (13, ParseErrorKind::UnknownLine("not livex 0,0 1,0".into()))
        );
        assert_eq!(
            error(&EXAMPLE.replace("par 2", "par 0")),
            (6, ParseErrorKind::InvalidNumber("par"))
        );
        assert_eq!(
            error(&EXAMPLE.replace("par 2", "puzzle a\u{1b}[2Jb")),
            (6, ParseErrorKind::InvalidPuzzleCode)
        );
    }

    #[test]
    fn taking_rejects_zero_par_and_control_characters() {
        let game = Snapshot::parse(EXAMPLE).unwrap().into_game().unwrap();

        assert_eq!(
            Snapshot::take(&game, Some(0), None),
            Err(TakeError::ZeroPar)
        );
        assert_eq!(
            Snapshot::take(&game, None, Some("a\u{1b}b")),
            Err(TakeError::BadPuzzleCode)
        );
    }

    #[test]
    fn error_messages_escape_control_characters() {
        let error = Snapshot::parse(&EXAMPLE.replace("par 2", "\u{1b}[2J")).unwrap_err();

        assert!(!error.to_string().contains('\u{1b}'));
    }

    fn arb_snapshot_text() -> impl Strategy<Value = (String, Snapshot)> {
        (
            arb_board(true),
            prop::collection::vec((any::<usize>(), 0u8..3), 0..6),
            any::<u32>(),
            0..u64::MAX / 2,
            prop::option::of(any::<u32>()),
            prop::option::of("[A-Za-z0-9-]{1,12}"),
        )
            .prop_map(|(board, marks, moves, millis, par, puzzle)| {
                let pieces: Vec<Pos> = board.pieces().map(|(pos, _)| pos).collect();
                let mut chosen: Vec<(Pos, Annotation)> = Vec::new();
                for (pick, kind) in marks {
                    let pos = pieces[pick % pieces.len()];
                    let mark = if kind == 0 {
                        Annotation::Tentative
                    } else {
                        Annotation::Locked
                    };
                    if chosen.iter().all(|&(known, _)| known != pos) {
                        chosen.push((pos, mark));
                    }
                }
                let game =
                    Game::restore(board, &chosen, moves, PlayTime::from_millis(millis)).unwrap();
                let snapshot = Snapshot::take(&game, par, puzzle.as_deref()).unwrap();
                (snapshot.to_string(), snapshot)
            })
    }

    proptest! {
        #[test]
        fn writing_then_reading_gives_the_same_position((text, snapshot) in arb_snapshot_text()) {
            prop_assert_eq!(Snapshot::parse(&text), Ok(snapshot));
        }

        #[test]
        fn a_game_survives_a_snapshot_round_trip((text, snapshot) in arb_snapshot_text()) {
            let game = snapshot.into_game().unwrap();
            let again = Snapshot::parse(&text).unwrap().into_game().unwrap();

            prop_assert_eq!(game, again);
        }

        #[test]
        fn arbitrary_text_never_panics(text in "\\PC*") {
            let _ = Snapshot::parse(&text);
        }

        #[test]
        fn damaged_snapshots_never_panic(
            (text, _) in arb_snapshot_text(),
            at in any::<usize>(),
            replacement in prop::option::of(any::<char>()),
        ) {
            let mut chars: Vec<char> = text.chars().collect();
            let index = at % chars.len();
            match replacement {
                Some(c) => chars[index] = c,
                None => { chars.remove(index); }
            }
            let damaged: String = chars.into_iter().collect();

            let _ = Snapshot::parse(&damaged);
        }
    }

    #[test]
    fn a_puzzle_code_may_not_hide_text_direction_changes() {
        for hidden in ['\u{202E}', '\u{200F}', '\u{2066}', '\u{FEFF}'] {
            let text = EXAMPLE.replace("par 2", &alloc::format!("par 2\npuzzle ab{hidden}cd"));
            let error = Snapshot::parse(&text).unwrap_err();
            assert_eq!(error.kind, ParseErrorKind::InvalidPuzzleCode, "{hidden:?}");
        }
    }
}
