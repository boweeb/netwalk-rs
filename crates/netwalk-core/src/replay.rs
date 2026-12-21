//! Replays: a starting position and a list of actions and expectations.
//!
//! Recordings, handwritten scripts, and (later) suspended games share this one
//! text format. Like snapshots, it is parsed by hand, line by line, and every
//! error names its line. The core only reads and writes text. Reading the file
//! a script names is the caller's job.

use crate::board::Pos;
use crate::code::{CodeError, PuzzleCode};
use crate::game::{Action, Annotation, Game, Logged, RULES_VERSION, Status};
use crate::piece::Turn;
use crate::snapshot::{ParseErrorKind, Snapshot, number as whole_number, position, printable_code};
use crate::time::{PlayTime, TimeError};
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::fmt;

/// The version of the replay format this code reads and writes.
pub const FORMAT_VERSION: &str = "1";

/// Where a game began, which decides whether it can be ranked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    /// A generated puzzle. Its score can be ranked.
    Puzzle,
    /// A snapshot. It never enters the high scores, even if it names a puzzle.
    Snapshot,
}

impl Origin {
    const fn word(self) -> &'static str {
        match self {
            Origin::Puzzle => "puzzle",
            Origin::Snapshot => "snapshot",
        }
    }
}

/// Where a replay's game starts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Start {
    /// A snapshot file, named as written in the script. The caller reads it.
    File(String),
    /// A snapshot written inside the replay itself.
    Embedded(Snapshot),
    /// A puzzle code. The caller makes the puzzle, which fails for a code
    /// from another generator version, because no board is stored.
    Puzzle(PuzzleCode),
}

/// What a script says should be true at some point.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Expectation {
    /// Power reaches every one of these pieces.
    Live(Vec<Pos>),
    /// Power reaches none of these pieces.
    NotLive(Vec<Pos>),
    /// Every piece is live and the game is over.
    Won,
    /// The game is not over.
    NotWon,
    /// This many quarter-turns have been made, net of undo.
    Moves(u32),
}

/// How the game differed from an expectation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mismatch {
    /// The expectation names a cell with no piece, or one off the board.
    NoPiece(Pos),
    /// This piece should have been live.
    NotLive(Pos),
    /// This piece should not have been live.
    Live(Pos),
    /// The game should have been won.
    NotWon,
    /// The game should not have been won.
    Won,
    /// The expectation lists no positions, so it checks nothing.
    NoPositions,
    /// The move count was different.
    Moves {
        /// What the script expected.
        expected: u32,
        /// What the game had.
        actual: u32,
    },
}

impl fmt::Display for Mismatch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Mismatch::NoPiece(pos) => write!(f, "there is no piece at {pos}"),
            Mismatch::NoPositions => write!(f, "the expectation names no positions"),
            Mismatch::NotLive(pos) => write!(f, "expected {pos} to be live, but it is not"),
            Mismatch::Live(pos) => write!(f, "expected {pos} not to be live, but it is"),
            Mismatch::NotWon => write!(f, "expected the game to be won, but it is not"),
            Mismatch::Won => write!(f, "expected the game not to be won, but it is"),
            Mismatch::Moves { expected, actual } => {
                write!(f, "expected {expected} moves, but there are {actual}")
            }
        }
    }
}

impl core::error::Error for Mismatch {}

impl Expectation {
    /// Checks the expectation against a game, reporting the first difference.
    ///
    /// # Errors
    ///
    /// Returns what differed. A position that holds no piece is a difference
    /// too, so a mistyped position cannot make an expectation pass quietly.
    pub fn check(&self, game: &Game) -> Result<(), Mismatch> {
        let check_each = |positions: &[Pos], wanted: bool| {
            // A list with nothing in it would pass without checking anything.
            if positions.is_empty() {
                return Err(Mismatch::NoPositions);
            }
            for &pos in positions {
                if game.board().piece_at(pos).is_none() {
                    return Err(Mismatch::NoPiece(pos));
                }
                if game.liveness().is_live(pos) != wanted {
                    return Err(if wanted {
                        Mismatch::NotLive(pos)
                    } else {
                        Mismatch::Live(pos)
                    });
                }
            }
            Ok(())
        };
        match self {
            Expectation::Live(positions) => check_each(positions, true),
            Expectation::NotLive(positions) => check_each(positions, false),
            Expectation::Won if game.status() == Status::Won => Ok(()),
            Expectation::Won => Err(Mismatch::NotWon),
            Expectation::NotWon if game.status() == Status::Won => Err(Mismatch::Won),
            Expectation::NotWon => Ok(()),
            Expectation::Moves(expected) if game.moves() == *expected => Ok(()),
            Expectation::Moves(expected) => Err(Mismatch::Moves {
                expected: *expected,
                actual: game.moves(),
            }),
        }
    }
}

/// An action to try, and when.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TimedAction {
    /// What to attempt.
    pub action: Action,
    /// The elapsed play time. When absent, the action happens immediately
    /// after the previous one, which only the player of the replay can know.
    pub at: Option<PlayTime>,
    /// Whether the game must turn the action down. Accepting it is a failure.
    pub expect_refused: bool,
}

/// What one line of a replay asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StepKind {
    /// Try an action.
    Action(TimedAction),
    /// Check the game.
    Expect(Expectation),
}

/// One step of a replay, with the line it was written on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step {
    /// The line number, from one. Zero for a step that was not read from text.
    pub line: usize,
    /// What to do.
    pub kind: StepKind,
}

/// A level identifier that is not one printable line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InvalidLevel;

impl fmt::Display for InvalidLevel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(
            "a level must be one non-empty line of printable text without surrounding spaces",
        )
    }
}

impl core::error::Error for InvalidLevel {}

/// A snapshot path that is not one printable line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InvalidPath;

impl fmt::Display for InvalidPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(
            "a path must be one non-empty line of printable text without surrounding spaces",
        )
    }
}

impl core::error::Error for InvalidPath {}

/// A starting position and the steps that follow it.
///
/// Equality compares what the replay says, and also the line numbers of its
/// steps, so compare [`Replay::steps`] kinds to ignore where steps were written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Replay {
    rules: u32,
    origin: Option<Origin>,
    level: Option<String>,
    start: Start,
    steps: Vec<Step>,
    elapsed: Option<PlayTime>,
}

impl Replay {
    /// A replay of a game from a starting snapshot: the shape of a recording.
    ///
    /// Every action carries its time, so playing it back gives the same game
    /// however the steps are paced. A recording ends at its last action. A
    /// caller that also knows the time that passed afterward, such as a
    /// suspended game, adds it with [`Replay::with_elapsed`].
    #[must_use]
    pub fn recording(start: Snapshot, log: &[Logged]) -> Replay {
        let steps = log
            .iter()
            .map(|logged| Step {
                line: 0,
                kind: StepKind::Action(TimedAction {
                    action: logged.action,
                    at: Some(logged.at),
                    expect_refused: false,
                }),
            })
            .collect();
        Replay {
            rules: RULES_VERSION,
            origin: None,
            level: None,
            start: Start::Embedded(start),
            steps,
            elapsed: None,
        }
    }

    /// A replay that starts from a named snapshot file, with no steps yet.
    ///
    /// # Errors
    ///
    /// Fails unless the path is one printable line without surrounding spaces,
    /// because it is written on a single line.
    pub fn from_file(path: &str) -> Result<Replay, InvalidPath> {
        if !printable_code(path) {
            return Err(InvalidPath);
        }
        Ok(Replay {
            rules: RULES_VERSION,
            origin: None,
            level: None,
            start: Start::File(path.to_string()),
            steps: Vec::new(),
            elapsed: None,
        })
    }

    /// A replay that starts from a puzzle code, with no steps yet.
    #[must_use]
    pub fn from_puzzle(code: PuzzleCode) -> Replay {
        Replay {
            rules: RULES_VERSION,
            origin: None,
            level: None,
            start: Start::Puzzle(code),
            steps: Vec::new(),
            elapsed: None,
        }
    }

    /// Adds a step to the end.
    #[must_use]
    pub fn with_step(mut self, kind: StepKind) -> Replay {
        self.steps.push(Step { line: 0, kind });
        self
    }

    /// Records where the game began.
    #[must_use]
    pub fn with_origin(mut self, origin: Origin) -> Replay {
        self.origin = Some(origin);
        self
    }

    /// Records the level's identifier.
    ///
    /// # Errors
    ///
    /// Fails unless the level is one printable line without surrounding spaces.
    pub fn with_level(mut self, level: &str) -> Result<Replay, InvalidLevel> {
        if !printable_code(level) {
            return Err(InvalidLevel);
        }
        self.level = Some(level.to_string());
        Ok(self)
    }

    /// Records the play time at the end, which can be later than the last action.
    #[must_use]
    pub fn with_elapsed(mut self, elapsed: PlayTime) -> Replay {
        self.elapsed = Some(elapsed);
        self
    }

    /// The version of the game rules this replay was made under. A script
    /// that does not say gets the current version.
    #[must_use]
    pub const fn rules(&self) -> u32 {
        self.rules
    }

    /// Where the game began, when the replay says. A start from a puzzle code
    /// says so by itself, though an `origin` line takes precedence.
    #[must_use]
    pub const fn origin(&self) -> Option<Origin> {
        match (self.origin, &self.start) {
            (None, Start::Puzzle(_)) => Some(Origin::Puzzle),
            (origin, _) => origin,
        }
    }

    /// The level's identifier, when the replay has one.
    #[must_use]
    pub fn level(&self) -> Option<&str> {
        self.level.as_deref()
    }

    /// Where the game starts.
    #[must_use]
    pub const fn start(&self) -> &Start {
        &self.start
    }

    /// The steps, in order.
    #[must_use]
    pub fn steps(&self) -> &[Step] {
        &self.steps
    }

    /// The play time at the end, when the replay says.
    #[must_use]
    pub const fn elapsed(&self) -> Option<PlayTime> {
        self.elapsed
    }

    /// Reads a replay from text.
    ///
    /// # Errors
    ///
    /// Reports the first problem with its line number. Nothing is changed by
    /// a failed read.
    pub fn parse(text: &str) -> Result<Replay, ReplayError> {
        Parser::default().run(text)
    }
}

/// What was wrong with a line of a replay.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReplayErrorKind {
    /// The text must start with `replay` and a version.
    ExpectedHeader,
    /// The version is not one this code reads.
    UnsupportedVersion(String),
    /// The game rules have changed since this replay was made, so it could
    /// give a different result.
    UnsupportedRules(String),
    /// A line that is not a known keyword or action.
    UnknownLine(String),
    /// A keyword that may appear once appeared again.
    Duplicate(&'static str),
    /// A required keyword never appeared.
    Missing(&'static str),
    /// A keyword needs a value.
    MissingValue(&'static str),
    /// A whole number was expected.
    InvalidNumber(&'static str),
    /// A position was expected, as `column,row`.
    InvalidPosition,
    /// A time was malformed.
    InvalidTime(TimeError),
    /// The puzzle code after `start puzzle` is not valid.
    InvalidCode(CodeError),
    /// `puzzle` or `snapshot` was expected.
    InvalidOrigin,
    /// The text has control characters, or is not one trimmed line.
    InvalidText(&'static str),
    /// An action was not written as expected. Holds the form it takes.
    BadAction(&'static str),
    /// An expectation was not written as expected. Holds the forms it takes.
    BadExpectation(&'static str),
    /// `expect refused` must follow an action that has not already got one.
    RefusedWithoutAction,
    /// A header line appeared after the first step.
    LateHeader(&'static str),
    /// A step appeared before the starting position.
    StepBeforeStart,
    /// Nothing may follow the `elapsed` line.
    AfterElapsed,
    /// `start snapshot` was never closed by `end snapshot`.
    UnterminatedSnapshot,
    /// The embedded snapshot has a problem. The line is a line of the replay.
    Snapshot(ParseErrorKind),
}

impl fmt::Display for ReplayErrorKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ReplayErrorKind::ExpectedHeader => write!(f, "expected `replay {FORMAT_VERSION}`"),
            ReplayErrorKind::UnsupportedVersion(version) => write!(
                f,
                "replay version `{}` is not supported; expected {FORMAT_VERSION}",
                version.escape_debug()
            ),
            ReplayErrorKind::UnsupportedRules(version) => write!(
                f,
                "rules version `{}` is not supported; expected {RULES_VERSION}",
                version.escape_debug()
            ),
            ReplayErrorKind::UnknownLine(text) => {
                write!(f, "unrecognized line `{}`", text.escape_debug())
            }
            ReplayErrorKind::Duplicate(keyword) => write!(f, "`{keyword}` appears more than once"),
            ReplayErrorKind::Missing(keyword) => write!(f, "`{keyword}` is missing"),
            ReplayErrorKind::MissingValue(keyword) => write!(f, "`{keyword}` needs a value"),
            ReplayErrorKind::InvalidNumber(keyword) => {
                write!(f, "`{keyword}` needs a whole number")
            }
            ReplayErrorKind::InvalidPosition => write!(f, "expected a position like 2,1"),
            ReplayErrorKind::InvalidTime(error) => write!(f, "{error}"),
            ReplayErrorKind::InvalidCode(error) => write!(f, "{error}"),
            ReplayErrorKind::InvalidOrigin => write!(f, "expected `puzzle` or `snapshot`"),
            ReplayErrorKind::InvalidText(keyword) => write!(
                f,
                "`{keyword}` must be one line of printable text without surrounding spaces"
            ),
            ReplayErrorKind::BadAction(form) | ReplayErrorKind::BadExpectation(form) => {
                write!(f, "expected `{form}`")
            }
            ReplayErrorKind::RefusedWithoutAction => write!(
                f,
                "`expect refused` must directly follow the action that is turned down"
            ),
            ReplayErrorKind::LateHeader(keyword) => {
                write!(f, "`{keyword}` must come before the first action")
            }
            ReplayErrorKind::StepBeforeStart => {
                write!(f, "the starting position must come before the first action")
            }
            ReplayErrorKind::AfterElapsed => write!(f, "nothing may follow `elapsed`"),
            ReplayErrorKind::UnterminatedSnapshot => {
                write!(f, "`start snapshot` is never closed by `end snapshot`")
            }
            ReplayErrorKind::Snapshot(kind) => write!(f, "in the embedded snapshot, {kind}"),
        }
    }
}

/// A replay that could not be read, with the line to blame.
///
/// Lines count from one. A required line that is absent is blamed on the line
/// after the last.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReplayError {
    /// The line number, from one.
    pub line: usize,
    /// What was wrong.
    pub kind: ReplayErrorKind,
}

impl fmt::Display for ReplayError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "line {}: {}", self.line, self.kind)
    }
}

impl core::error::Error for ReplayError {}

const ROTATE_FORM: &str = "rotate COLUMN,ROW left|right";
const MARK_FORM: &str = "mark COLUMN,ROW none|tentative|locked";
const CLEAR_FORM: &str = "clear tentative|marks";
const ACTION_FORMS: &str =
    "rotate, mark, lock tentative, clear tentative, clear marks, undo, pause, or resume";
const EXPECT_FORMS: &str = "expect live POS..., expect not live POS..., expect won, expect not won, expect moves N, or expect refused";

fn fail<T>(line: usize, kind: ReplayErrorKind) -> Result<T, ReplayError> {
    Err(ReplayError { line, kind })
}

/// Everything read so far. Each single-use line is `None` until it appears.
#[derive(Default)]
struct Parser {
    rules: Option<u32>,
    origin: Option<Origin>,
    level: Option<String>,
    start: Option<Start>,
    steps: Vec<Step>,
    elapsed: Option<PlayTime>,
}

fn once<T>(
    slot: &mut Option<T>,
    line: usize,
    keyword: &'static str,
    value: T,
) -> Result<(), ReplayError> {
    if slot.replace(value).is_some() {
        return fail(line, ReplayErrorKind::Duplicate(keyword));
    }
    Ok(())
}

fn positions(line: usize, tokens: &[&str]) -> Result<Vec<Pos>, ReplayError> {
    tokens
        .iter()
        .map(|token| one_position(line, token))
        .collect()
}

fn one_position(line: usize, token: &str) -> Result<Pos, ReplayError> {
    position(token).ok_or(ReplayError {
        line,
        kind: ReplayErrorKind::InvalidPosition,
    })
}

impl Parser {
    fn run(mut self, text: &str) -> Result<Replay, ReplayError> {
        let total = text.lines().count();
        let mut lines = text
            .lines()
            .enumerate()
            .map(|(index, line)| (index + 1, line));
        let mut started = false;
        let mut closed_at = None;
        while let Some((number, raw)) = lines.next() {
            if raw.trim().is_empty() {
                continue;
            }
            if !started {
                Self::header(number, raw)?;
                started = true;
                continue;
            }
            if closed_at.is_some() {
                return fail(number, ReplayErrorKind::AfterElapsed);
            }
            if raw.starts_with(char::is_whitespace) {
                return fail(number, ReplayErrorKind::UnknownLine(raw.trim().to_string()));
            }
            let (keyword, value) = match raw.split_once(char::is_whitespace) {
                Some((keyword, value)) => (keyword, value.trim()),
                None => (raw, ""),
            };
            match keyword {
                "rules" => self.rules_line(number, value)?,
                "origin" => {
                    self.only_before_start(number, "origin")?;
                    let origin = match value {
                        "puzzle" => Origin::Puzzle,
                        "snapshot" => Origin::Snapshot,
                        "" => return fail(number, ReplayErrorKind::MissingValue("origin")),
                        _ => return fail(number, ReplayErrorKind::InvalidOrigin),
                    };
                    once(&mut self.origin, number, "origin", origin)?;
                }
                "level" => {
                    self.only_before_start(number, "level")?;
                    if value.is_empty() {
                        return fail(number, ReplayErrorKind::MissingValue("level"));
                    }
                    if !printable_code(value) {
                        return fail(number, ReplayErrorKind::InvalidText("level"));
                    }
                    once(&mut self.level, number, "level", value.to_string())?;
                }
                "start" => {
                    self.only_before_steps(number, "start")?;
                    let start = Self::start_line(number, value, &mut lines)?;
                    once(&mut self.start, number, "start", start)?;
                }
                "elapsed" => {
                    if self.start.is_none() {
                        return fail(number, ReplayErrorKind::StepBeforeStart);
                    }
                    match PlayTime::parse(value) {
                        Ok(time) => once(&mut self.elapsed, number, "elapsed", time)?,
                        Err(error) => return fail(number, ReplayErrorKind::InvalidTime(error)),
                    }
                    closed_at = Some(number);
                }
                "expect" => self.expect_line(number, value)?,
                _ => self.action_line(number, raw)?,
            }
        }
        if !started {
            return fail(total + 1, ReplayErrorKind::ExpectedHeader);
        }
        let start = self.start.ok_or(ReplayError {
            line: total + 1,
            kind: ReplayErrorKind::Missing("start"),
        })?;
        Ok(Replay {
            rules: self.rules.unwrap_or(RULES_VERSION),
            origin: self.origin,
            level: self.level,
            start,
            steps: self.steps,
            elapsed: self.elapsed,
        })
    }

    fn header(number: usize, raw: &str) -> Result<(), ReplayError> {
        if raw.starts_with(char::is_whitespace) {
            return fail(number, ReplayErrorKind::ExpectedHeader);
        }
        let mut words = raw.split_whitespace();
        match (words.next(), words.next(), words.next()) {
            (Some("replay"), Some(FORMAT_VERSION), None) => Ok(()),
            (Some("replay"), Some(version), None) => fail(
                number,
                ReplayErrorKind::UnsupportedVersion(version.to_string()),
            ),
            _ => fail(number, ReplayErrorKind::ExpectedHeader),
        }
    }

    /// Header lines describe the whole replay, so they cannot trail the steps.
    fn only_before_steps(&self, number: usize, keyword: &'static str) -> Result<(), ReplayError> {
        if self.steps.is_empty() {
            Ok(())
        } else {
            fail(number, ReplayErrorKind::LateHeader(keyword))
        }
    }

    /// The descriptive lines come before `start`, which comes before the steps.
    fn only_before_start(&self, number: usize, keyword: &'static str) -> Result<(), ReplayError> {
        if self.start.is_none() {
            Ok(())
        } else {
            fail(number, ReplayErrorKind::LateHeader(keyword))
        }
    }

    fn rules_line(&mut self, number: usize, value: &str) -> Result<(), ReplayError> {
        self.only_before_start(number, "rules")?;
        if value.is_empty() {
            return fail(number, ReplayErrorKind::MissingValue("rules"));
        }
        let Some(version) = whole_number::<u32>(value) else {
            return fail(number, ReplayErrorKind::InvalidNumber("rules"));
        };
        if version != RULES_VERSION {
            return fail(number, ReplayErrorKind::UnsupportedRules(value.to_string()));
        }
        once(&mut self.rules, number, "rules", version)
    }

    /// `start snapshot FILE`, or `start snapshot` followed by the snapshot's
    /// own lines up to `end snapshot`.
    fn start_line<'a>(
        number: usize,
        value: &str,
        lines: &mut impl Iterator<Item = (usize, &'a str)>,
    ) -> Result<Start, ReplayError> {
        if let Some(code) = value.strip_prefix("puzzle")
            && (code.is_empty() || code.starts_with(char::is_whitespace))
        {
            return PuzzleCode::parse(code.trim())
                .map(Start::Puzzle)
                .map_err(|error| ReplayError {
                    line: number,
                    kind: ReplayErrorKind::InvalidCode(error),
                });
        }
        let path = match value.strip_prefix("snapshot") {
            Some("") => None,
            Some(rest) if rest.starts_with(char::is_whitespace) => Some(rest.trim()),
            _ => {
                return fail(
                    number,
                    ReplayErrorKind::UnknownLine(format_args!("start {value}").to_string()),
                );
            }
        };
        if let Some(path) = path {
            if !printable_code(path) {
                return fail(number, ReplayErrorKind::InvalidText("start snapshot"));
            }
            return Ok(Start::File(path.to_string()));
        }
        let mut body = String::new();
        let mut closed = false;
        for (_, raw) in lines.by_ref() {
            if raw.trim() == "end snapshot" {
                closed = true;
                break;
            }
            body.push_str(raw);
            body.push('\n');
        }
        if !closed {
            return fail(number, ReplayErrorKind::UnterminatedSnapshot);
        }
        // The snapshot's line one is the line after `start snapshot`.
        Snapshot::parse(&body)
            .map(Start::Embedded)
            .map_err(|error| ReplayError {
                line: number + error.line,
                kind: ReplayErrorKind::Snapshot(error.kind),
            })
    }

    fn expect_line(&mut self, number: usize, value: &str) -> Result<(), ReplayError> {
        self.after_start(number)?;
        let tokens: Vec<&str> = value.split_whitespace().collect();
        let bad = || fail(number, ReplayErrorKind::BadExpectation(EXPECT_FORMS));
        let expectation = match tokens.as_slice() {
            ["refused"] => return self.refuse_previous(number),
            ["won"] => Expectation::Won,
            ["not", "won"] => Expectation::NotWon,
            ["moves", count] => match whole_number(count) {
                Some(count) => Expectation::Moves(count),
                None => return fail(number, ReplayErrorKind::InvalidNumber("moves")),
            },
            ["live", rest @ ..] if !rest.is_empty() => Expectation::Live(positions(number, rest)?),
            ["not", "live", rest @ ..] if !rest.is_empty() => {
                Expectation::NotLive(positions(number, rest)?)
            }
            _ => return bad(),
        };
        self.steps.push(Step {
            line: number,
            kind: StepKind::Expect(expectation),
        });
        Ok(())
    }

    /// Attaches `expect refused` to the action just before it.
    fn refuse_previous(&mut self, number: usize) -> Result<(), ReplayError> {
        match self.steps.last_mut() {
            Some(Step {
                kind: StepKind::Action(action),
                ..
            }) if !action.expect_refused => {
                action.expect_refused = true;
                Ok(())
            }
            _ => fail(number, ReplayErrorKind::RefusedWithoutAction),
        }
    }

    fn after_start(&self, number: usize) -> Result<(), ReplayError> {
        if self.start.is_some() {
            Ok(())
        } else {
            fail(number, ReplayErrorKind::StepBeforeStart)
        }
    }

    fn action_line(&mut self, number: usize, raw: &str) -> Result<(), ReplayError> {
        let mut tokens: Vec<&str> = raw.split_whitespace().collect();
        let at = match tokens.first() {
            Some(token) if token.contains(':') => {
                let time = PlayTime::parse(token).map_err(|error| ReplayError {
                    line: number,
                    kind: ReplayErrorKind::InvalidTime(error),
                })?;
                tokens.remove(0);
                Some(time)
            }
            _ => None,
        };
        let Some(&verb) = tokens.first() else {
            return fail(number, ReplayErrorKind::BadAction(ACTION_FORMS));
        };
        if !matches!(
            verb,
            "rotate" | "mark" | "lock" | "clear" | "undo" | "pause" | "resume"
        ) {
            return fail(number, ReplayErrorKind::UnknownLine(raw.trim().to_string()));
        }
        self.after_start(number)?;
        let action = Self::action(number, &tokens)?;
        self.steps.push(Step {
            line: number,
            kind: StepKind::Action(TimedAction {
                action,
                at,
                expect_refused: false,
            }),
        });
        Ok(())
    }

    fn action(number: usize, tokens: &[&str]) -> Result<Action, ReplayError> {
        let bad = |form| fail(number, ReplayErrorKind::BadAction(form));
        Ok(match tokens {
            ["rotate", pos, turn] => {
                let turn = match *turn {
                    "left" => Turn::CounterClockwise,
                    "right" => Turn::Clockwise,
                    _ => return bad(ROTATE_FORM),
                };
                Action::Rotate {
                    pos: one_position(number, pos)?,
                    turn,
                }
            }
            ["rotate", ..] => return bad(ROTATE_FORM),
            ["mark", pos, mark] => {
                let annotation = match *mark {
                    "none" => Annotation::None,
                    "tentative" => Annotation::Tentative,
                    "locked" => Annotation::Locked,
                    _ => return bad(MARK_FORM),
                };
                Action::Mark {
                    pos: one_position(number, pos)?,
                    annotation,
                }
            }
            ["mark", ..] => return bad(MARK_FORM),
            ["lock", "tentative"] => Action::LockTentative,
            ["lock", ..] => return bad("lock tentative"),
            ["clear", "tentative"] => Action::ClearTentative,
            ["clear", "marks"] => Action::ClearAnnotations,
            ["clear", ..] => return bad(CLEAR_FORM),
            ["undo"] => Action::Undo,
            ["pause"] => Action::Pause,
            ["resume"] => Action::Resume,
            _ => return bad(ACTION_FORMS),
        })
    }
}

/// An accepted action as one line of a replay, without the newline. A
/// recording appends these as they happen.
impl fmt::Display for Logged {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {}", self.at, ActionText(self.action))
    }
}

/// The words that write an action, after its time.
struct ActionText(Action);

impl fmt::Display for ActionText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            Action::Rotate { pos, turn } => write!(
                f,
                "rotate {pos} {}",
                match turn {
                    Turn::CounterClockwise => "left",
                    Turn::Clockwise => "right",
                }
            ),
            Action::Mark { pos, annotation } => write!(
                f,
                "mark {pos} {}",
                match annotation {
                    Annotation::None => "none",
                    Annotation::Tentative => "tentative",
                    Annotation::Locked => "locked",
                }
            ),
            Action::LockTentative => f.write_str("lock tentative"),
            Action::ClearTentative => f.write_str("clear tentative"),
            Action::ClearAnnotations => f.write_str("clear marks"),
            Action::Undo => f.write_str("undo"),
            Action::Pause => f.write_str("pause"),
            Action::Resume => f.write_str("resume"),
        }
    }
}

fn write_expectation(f: &mut fmt::Formatter<'_>, expectation: &Expectation) -> fmt::Result {
    let write_all = |f: &mut fmt::Formatter<'_>, positions: &[Pos]| {
        positions.iter().try_for_each(|pos| write!(f, " {pos}"))
    };
    match expectation {
        Expectation::Live(positions) => {
            f.write_str("expect live")?;
            write_all(f, positions)?;
        }
        Expectation::NotLive(positions) => {
            f.write_str("expect not live")?;
            write_all(f, positions)?;
        }
        Expectation::Won => f.write_str("expect won")?,
        Expectation::NotWon => f.write_str("expect not won")?,
        Expectation::Moves(count) => write!(f, "expect moves {count}")?,
    }
    writeln!(f)
}

/// Writes the replay in the text format, ending with a newline.
impl fmt::Display for Replay {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "replay {FORMAT_VERSION}")?;
        writeln!(f, "rules {}", self.rules)?;
        if let Some(origin) = self.origin {
            writeln!(f, "origin {}", origin.word())?;
        }
        if let Some(level) = &self.level {
            writeln!(f, "level {level}")?;
        }
        match &self.start {
            Start::File(path) => writeln!(f, "start snapshot {path}")?,
            Start::Puzzle(code) => writeln!(f, "start puzzle {code}")?,
            Start::Embedded(snapshot) => {
                writeln!(f, "start snapshot")?;
                write!(f, "{snapshot}")?;
                writeln!(f, "end snapshot")?;
            }
        }
        for step in &self.steps {
            match &step.kind {
                StepKind::Action(timed) => {
                    if let Some(at) = timed.at {
                        write!(f, "{at} ")?;
                    }
                    writeln!(f, "{}", ActionText(timed.action))?;
                    if timed.expect_refused {
                        writeln!(f, "expect refused")?;
                    }
                }
                StepKind::Expect(expectation) => write_expectation(f, expectation)?,
            }
        }
        if let Some(elapsed) = self.elapsed {
            writeln!(f, "elapsed {elapsed}")?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::arb_board;
    use alloc::format;
    use alloc::vec;
    use proptest::prelude::*;

    /// The PRD's replay, with the snapshot it names written out.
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

    const EXAMPLE_SNAPSHOT: &str = "\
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
not live 0,0 1,0
";

    fn at(millis: u64) -> PlayTime {
        PlayTime::from_millis(millis)
    }

    fn error_of(text: &str) -> ReplayError {
        Replay::parse(text).expect_err("the text should be rejected")
    }

    /// Plays a replay's actions against a game, the way a session does.
    /// Expectations are checked too. Returns the game, or the failing line.
    fn play(replay: &Replay, mut game: Game) -> Result<Game, usize> {
        let mut cursor = game.elapsed();
        for step in replay.steps() {
            match &step.kind {
                StepKind::Action(timed) => {
                    let when = timed.at.unwrap_or(cursor);
                    cursor = when;
                    let accepted = game.apply(timed.action, when).is_ok();
                    if accepted == timed.expect_refused {
                        return Err(step.line);
                    }
                }
                StepKind::Expect(expectation) => {
                    expectation.check(&game).map_err(|_| step.line)?;
                }
            }
        }
        Ok(game)
    }

    #[test]
    fn the_prd_replay_parses_and_solves_the_prd_snapshot() {
        let replay = Replay::parse(PRD_REPLAY).unwrap();
        assert_eq!(replay.rules(), RULES_VERSION);
        assert_eq!(replay.start(), &Start::File("example.txt".into()));
        assert_eq!(replay.steps().len(), 6);
        assert_eq!(replay.steps()[1].line, 4);

        let game = Snapshot::parse(EXAMPLE_SNAPSHOT)
            .unwrap()
            .into_game()
            .unwrap();
        let game = play(&replay, game).unwrap();
        assert_eq!(game.status(), Status::Won);
        assert_eq!(game.moves(), 2);
    }

    #[test]
    fn an_action_without_a_time_has_none_to_resolve_later() {
        let replay = Replay::parse("replay 1\nstart snapshot a.txt\nundo\n0:02 pause\n").unwrap();
        let times: Vec<_> = replay
            .steps()
            .iter()
            .filter_map(|step| match &step.kind {
                StepKind::Action(timed) => Some(timed.at),
                StepKind::Expect(_) => None,
            })
            .collect();
        assert_eq!(times, vec![None, Some(at(2000))]);
    }

    #[test]
    fn every_action_and_expectation_is_read() {
        let text = "\
replay 1
start snapshot a.txt
rotate 1,2 right
mark 0,0 tentative
mark 0,0 locked
mark 0,0 none
lock tentative
clear tentative
clear marks
undo
pause
resume
expect live 0,0 1,1
expect not live 2,2
expect won
expect not won
expect moves 0
";
        let replay = Replay::parse(text).unwrap();
        assert_eq!(replay.steps().len(), 15);
        assert_eq!(
            replay.steps()[0].kind,
            StepKind::Action(TimedAction {
                action: Action::Rotate {
                    pos: Pos::new(1, 2),
                    turn: Turn::Clockwise
                },
                at: None,
                expect_refused: false
            })
        );
    }

    #[test]
    fn expect_refused_attaches_to_the_action_before_it() {
        let text = "replay 1\nstart snapshot a.txt\n0:01 rotate 0,0 left\n\nexpect refused\nundo\n";
        let replay = Replay::parse(text).unwrap();
        let flags: Vec<_> = replay
            .steps()
            .iter()
            .map(|step| match &step.kind {
                StepKind::Action(timed) => timed.expect_refused,
                StepKind::Expect(_) => false,
            })
            .collect();
        assert_eq!(flags, vec![true, false]);
        // The step keeps the action's own line, which is where a failure points.
        assert_eq!(replay.steps()[0].line, 3);
    }

    #[test]
    fn expect_refused_is_rejected_anywhere_else() {
        let head = "replay 1\nstart snapshot a.txt\n";
        for (body, line) in [
            ("expect refused\n", 3),
            ("undo\nexpect refused\nexpect refused\n", 5),
            ("undo\nexpect won\nexpect refused\n", 5),
            ("expect moves 0\nexpect refused\n", 4),
        ] {
            let error = error_of(&format!("{head}{body}"));
            assert_eq!(error.kind, ReplayErrorKind::RefusedWithoutAction, "{body}");
            assert_eq!(error.line, line, "{body}");
        }
        // Before the start there is nothing to refuse either.
        assert_eq!(
            error_of("replay 1\nexpect refused\n").kind,
            ReplayErrorKind::StepBeforeStart
        );
        // Nor may it follow the start, which is not an action.
        assert_eq!(
            error_of("replay 1\nstart snapshot a.txt\nexpect refused\n").line,
            3
        );
    }

    #[test]
    fn the_header_lines_are_read() {
        let text = "\
replay 1
rules 1
origin puzzle
level easy-1
start snapshot some dir/a b.txt
undo
elapsed 0:09.250
";
        let replay = Replay::parse(text).unwrap();
        assert_eq!(replay.rules(), 1);
        assert_eq!(replay.origin(), Some(Origin::Puzzle));
        assert_eq!(replay.level(), Some("easy-1"));
        assert_eq!(replay.start(), &Start::File("some dir/a b.txt".into()));
        assert_eq!(replay.elapsed(), Some(at(9250)));
    }

    #[test]
    fn an_unsupported_rules_version_is_rejected() {
        for value in ["2", "0"] {
            let error = error_of(&format!("replay 1\nrules {value}\nstart snapshot a\n"));
            assert_eq!(error.line, 2);
            assert_eq!(
                error.kind,
                ReplayErrorKind::UnsupportedRules(value.to_string())
            );
        }
        assert_eq!(
            error_of("replay 1\nrules one\n").kind,
            ReplayErrorKind::InvalidNumber("rules")
        );
        assert_eq!(
            error_of("replay 2\n").kind,
            ReplayErrorKind::UnsupportedVersion("2".into())
        );
    }

    #[test]
    fn descriptive_lines_must_come_before_start() {
        for keyword in ["rules 1", "origin puzzle", "level easy"] {
            let error = error_of(&format!("replay 1\nstart snapshot a\n{keyword}\n"));
            assert_eq!(error.line, 3, "{keyword}");
            assert!(
                matches!(error.kind, ReplayErrorKind::LateHeader(_)),
                "{keyword}"
            );
        }
    }

    #[test]
    fn an_expectation_with_no_positions_fails_instead_of_passing() {
        let game = Snapshot::parse(EXAMPLE_SNAPSHOT)
            .unwrap()
            .into_game()
            .unwrap();
        assert_eq!(
            Expectation::Live(vec![]).check(&game),
            Err(Mismatch::NoPositions)
        );
        assert_eq!(
            Expectation::NotLive(vec![]).check(&game),
            Err(Mismatch::NoPositions)
        );
    }

    #[test]
    fn a_script_may_omit_the_rules_line() {
        let replay = Replay::parse("replay 1\nstart snapshot a\n").unwrap();
        assert_eq!(replay.rules(), RULES_VERSION);
    }

    #[test]
    fn an_embedded_snapshot_is_read_and_its_errors_use_replay_lines() {
        let text = format!("replay 1\nstart snapshot\n{EXAMPLE_SNAPSHOT}end snapshot\nundo\n");
        let replay = Replay::parse(&text).unwrap();
        let Start::Embedded(snapshot) = replay.start() else {
            panic!("expected an embedded snapshot");
        };
        assert_eq!(snapshot.par(), Some(2));
        assert_eq!(
            replay.steps()[0].line,
            2 + EXAMPLE_SNAPSHOT.lines().count() + 2
        );

        // Line 4 of the replay is line 2 of the snapshot.
        let broken = "replay 1\nstart snapshot\nsnapshot 1\nwrap maybe\nend snapshot\n";
        let error = error_of(broken);
        assert_eq!(error.line, 4);
        assert_eq!(
            error.kind,
            ReplayErrorKind::Snapshot(ParseErrorKind::InvalidWrap)
        );

        // A missing line is blamed on the closing line.
        let error = error_of("replay 1\nstart snapshot\nsnapshot 1\nend snapshot\n");
        assert_eq!(error.line, 4);
        assert_eq!(
            error.kind,
            ReplayErrorKind::Snapshot(ParseErrorKind::Missing("wrap"))
        );
        assert_eq!(
            error_of("replay 1\nstart snapshot\nsnapshot 1\n").kind,
            ReplayErrorKind::UnterminatedSnapshot
        );
    }

    #[test]
    fn errors_name_their_lines() {
        let cases: [(&str, usize, ReplayErrorKind); 15] = [
            ("", 1, ReplayErrorKind::ExpectedHeader),
            ("snapshot 1\n", 1, ReplayErrorKind::ExpectedHeader),
            ("\n\nreplay\n", 3, ReplayErrorKind::ExpectedHeader),
            ("replay 1\n", 2, ReplayErrorKind::Missing("start")),
            (
                "replay 1\nstart snapshot a\nstart snapshot b\n",
                3,
                ReplayErrorKind::Duplicate("start"),
            ),
            ("replay 1\nundo\n", 2, ReplayErrorKind::StepBeforeStart),
            (
                "replay 1\nstart snapshot a\nundo\nrules 1\n",
                4,
                ReplayErrorKind::LateHeader("rules"),
            ),
            (
                "replay 1\nstart snapshot a\nelapsed 0:01\nundo\n",
                4,
                ReplayErrorKind::AfterElapsed,
            ),
            (
                "replay 1\nstart snapshot a\njump 1,1\n",
                3,
                ReplayErrorKind::UnknownLine("jump 1,1".into()),
            ),
            (
                "replay 1\nstart snapshot a\nrotate 1,1\n",
                3,
                ReplayErrorKind::BadAction(ROTATE_FORM),
            ),
            (
                "replay 1\nstart snapshot a\n0:1 undo\n",
                3,
                ReplayErrorKind::InvalidTime(TimeError::Malformed),
            ),
            (
                "replay 1\nstart snapshot a\nrotate 1;1 left\n",
                3,
                ReplayErrorKind::InvalidPosition,
            ),
            (
                "replay 1\nstart snapshot a\nexpect moves -1\n",
                3,
                ReplayErrorKind::InvalidNumber("moves"),
            ),
            (
                "replay 1\nstart snapshot a\nexpect live\n",
                3,
                ReplayErrorKind::BadExpectation(EXPECT_FORMS),
            ),
            (
                "replay 1\norigin maybe\n",
                2,
                ReplayErrorKind::InvalidOrigin,
            ),
        ];
        for (text, line, kind) in cases {
            let error = error_of(text);
            assert_eq!((error.line, error.kind), (line, kind), "{text:?}");
        }
    }

    #[test]
    fn errors_say_where_and_why() {
        let error = error_of("replay 1\nstart snapshot a\nrotate 1,1 up\n");
        assert_eq!(
            error.to_string(),
            "line 3: expected `rotate COLUMN,ROW left|right`"
        );
    }

    #[test]
    fn control_characters_in_errors_are_escaped() {
        let error = error_of("replay 1\nstart snapshot a\n\u{1b}[2Jboom\n");
        assert!(!error.to_string().contains('\u{1b}'), "{error}");
    }

    #[test]
    fn expectations_check_the_game() {
        let game = Snapshot::parse(EXAMPLE_SNAPSHOT)
            .unwrap()
            .into_game()
            .unwrap();
        let live = |col, row| Pos::new(col, row);
        assert_eq!(
            Expectation::Live(vec![live(2, 0), live(1, 1)]).check(&game),
            Ok(())
        );
        assert_eq!(
            Expectation::Live(vec![live(2, 0), live(0, 0)]).check(&game),
            Err(Mismatch::NotLive(live(0, 0)))
        );
        assert_eq!(
            Expectation::NotLive(vec![live(2, 0)]).check(&game),
            Err(Mismatch::Live(live(2, 0)))
        );
        assert_eq!(
            Expectation::Live(vec![live(9, 9)]).check(&game),
            Err(Mismatch::NoPiece(live(9, 9)))
        );
        assert_eq!(Expectation::Won.check(&game), Err(Mismatch::NotWon));
        assert_eq!(Expectation::NotWon.check(&game), Ok(()));
        assert_eq!(
            Expectation::Moves(3).check(&game),
            Err(Mismatch::Moves {
                expected: 3,
                actual: 0
            })
        );
    }

    #[test]
    fn a_failed_expectation_or_refusal_stops_play_at_its_line() {
        let game = || {
            Snapshot::parse(EXAMPLE_SNAPSHOT)
                .unwrap()
                .into_game()
                .unwrap()
        };
        let head = "replay 1\nstart snapshot a\n";
        let wrong = Replay::parse(&format!("{head}expect won\n")).unwrap();
        assert_eq!(play(&wrong, game()).unwrap_err(), 3);
        // The locked piece turns the action down, so this needs `expect refused`.
        let unexpected = Replay::parse(&format!("{head}rotate 2,1 left\n")).unwrap();
        assert_eq!(play(&unexpected, game()).unwrap_err(), 3);
        let expected = Replay::parse(&format!("{head}rotate 2,1 left\nexpect refused\n")).unwrap();
        assert!(play(&expected, game()).is_ok());
        // An accepted action marked as refused fails too.
        let accepted = Replay::parse(&format!("{head}rotate 0,0 left\nexpect refused\n")).unwrap();
        assert_eq!(play(&accepted, game()).unwrap_err(), 3);
    }

    #[test]
    fn writing_gives_the_documented_shape() {
        let snapshot = Snapshot::parse(EXAMPLE_SNAPSHOT).unwrap();
        let replay = Replay::from_file("example.txt")
            .unwrap()
            .with_origin(Origin::Snapshot)
            .with_step(StepKind::Action(TimedAction {
                action: Action::Rotate {
                    pos: Pos::new(0, 0),
                    turn: Turn::CounterClockwise,
                },
                at: Some(at(1500)),
                expect_refused: true,
            }))
            .with_step(StepKind::Expect(Expectation::Won))
            .with_elapsed(at(2000));
        assert_eq!(
            replay.to_string(),
            "replay 1\nrules 1\norigin snapshot\nstart snapshot example.txt\n\
             0:01.500 rotate 0,0 left\nexpect refused\nexpect won\nelapsed 0:02.000\n"
        );
        let embedded = Replay::recording(snapshot.clone(), &[]);
        assert_eq!(
            embedded.to_string(),
            format!("replay 1\nrules 1\nstart snapshot\n{snapshot}end snapshot\n")
        );
    }

    #[test]
    fn a_level_must_be_one_printable_line() {
        for level in ["", " easy", "easy ", "a\nb", "a\u{1b}b", "a\u{202E}b"] {
            assert_eq!(
                Replay::from_file("a").unwrap().with_level(level),
                Err(InvalidLevel),
                "{level:?}"
            );
        }
        assert!(Replay::from_file("a").unwrap().with_level("easy-1").is_ok());
        assert_eq!(Replay::from_file("a\nreplay 1"), Err(InvalidPath));
        assert_eq!(Replay::from_file(" a"), Err(InvalidPath));
    }

    fn arb_pos() -> impl Strategy<Value = Pos> {
        (0u8..8, 0u8..8).prop_map(|(col, row)| Pos::new(col, row))
    }

    fn arb_action() -> impl Strategy<Value = Action> {
        let turn = prop_oneof![Just(Turn::Clockwise), Just(Turn::CounterClockwise)];
        let mark = prop_oneof![
            Just(Annotation::None),
            Just(Annotation::Tentative),
            Just(Annotation::Locked)
        ];
        prop_oneof![
            (arb_pos(), turn).prop_map(|(pos, turn)| Action::Rotate { pos, turn }),
            (arb_pos(), mark).prop_map(|(pos, annotation)| Action::Mark { pos, annotation }),
            Just(Action::LockTentative),
            Just(Action::ClearTentative),
            Just(Action::ClearAnnotations),
            Just(Action::Undo),
            Just(Action::Pause),
            Just(Action::Resume),
        ]
    }

    fn arb_expectation() -> impl Strategy<Value = Expectation> {
        let many = || prop::collection::vec(arb_pos(), 1..4);
        prop_oneof![
            many().prop_map(Expectation::Live),
            many().prop_map(Expectation::NotLive),
            Just(Expectation::Won),
            Just(Expectation::NotWon),
            any::<u32>().prop_map(Expectation::Moves),
        ]
    }

    fn arb_step() -> impl Strategy<Value = StepKind> {
        prop_oneof![
            (
                arb_action(),
                prop::option::of(0u64..1_000_000_000),
                any::<bool>()
            )
                .prop_map(|(action, at, expect_refused)| StepKind::Action(
                    TimedAction {
                        action,
                        at: at.map(PlayTime::from_millis),
                        expect_refused,
                    }
                )),
            arb_expectation().prop_map(StepKind::Expect),
        ]
    }

    fn arb_replay() -> impl Strategy<Value = Replay> {
        let start = prop_oneof![
            "[a-z][a-z ./]{0,10}[a-z]".prop_map(|path| Replay::from_file(&path).unwrap()),
            arb_board(true).prop_map(|board| {
                let snapshot = Snapshot::take(&Game::new(board), Some(3), Some("code")).unwrap();
                Replay::recording(snapshot, &[])
            }),
        ];
        (
            start,
            prop::option::of(prop_oneof![Just(Origin::Puzzle), Just(Origin::Snapshot)]),
            prop::option::of("[a-z][a-z0-9-]{0,10}"),
            prop::collection::vec(arb_step(), 0..20),
            prop::option::of(0u64..1_000_000_000),
        )
            .prop_map(|(mut replay, origin, level, steps, elapsed)| {
                replay.origin = origin;
                replay.level = level;
                replay.elapsed = elapsed.map(PlayTime::from_millis);
                for kind in steps {
                    replay = replay.with_step(kind);
                }
                replay
            })
    }

    proptest! {
        #[test]
        fn writing_then_reading_gives_the_same_replay(replay in arb_replay()) {
            let text = replay.to_string();
            let read = Replay::parse(&text).unwrap();
            prop_assert_eq!(read.rules(), replay.rules());
            prop_assert_eq!(read.origin(), replay.origin());
            prop_assert_eq!(read.level(), replay.level());
            prop_assert_eq!(read.start(), replay.start());
            prop_assert_eq!(read.elapsed(), replay.elapsed());
            let kinds = |replay: &Replay| replay.steps().iter().map(|s| s.kind.clone()).collect::<Vec<_>>();
            prop_assert_eq!(kinds(&read), kinds(&replay));
            // Writing is stable: reading what was written and writing it again changes nothing.
            prop_assert_eq!(read.to_string(), text);
        }

        #[test]
        fn replaying_a_game_log_reproduces_the_game(
            board in arb_board(true),
            attempts in prop::collection::vec((arb_action(), 0u64..400), 0..40),
        ) {
            let start = Game::new(board);
            let snapshot = Snapshot::take(&start, None, None).unwrap();
            let mut original = snapshot.into_game().unwrap();
            let mut now = 0;
            for (action, step) in attempts {
                now += step;
                // Refusals and no-ops are part of what is being tested.
                let _ = original.apply(action, PlayTime::from_millis(now));
            }

            let recording = Replay::recording(snapshot, original.log());
            let read = Replay::parse(&recording.to_string()).unwrap();
            let Start::Embedded(start) = read.start() else {
                panic!("a recording embeds its start");
            };
            let replayed = play(&read, start.into_game().unwrap()).unwrap();

            prop_assert_eq!(replayed.board(), original.board());
            prop_assert_eq!(replayed.moves(), original.moves());
            prop_assert_eq!(replayed.status(), original.status());
            prop_assert_eq!(replayed.log(), original.log());
            prop_assert_eq!(replayed.can_undo(), original.can_undo());
            for pos in original.board().positions() {
                prop_assert_eq!(replayed.annotation_at(pos), original.annotation_at(pos));
            }
            // Only actions that did nothing are missing from the log, so the
            // replay's clock can stop earlier but never later.
            prop_assert!(replayed.elapsed() <= original.elapsed());
        }

        #[test]
        fn arbitrary_text_never_panics(text in ".*") {
            let _ = Replay::parse(&text);
        }

        #[test]
        fn lines_made_of_the_vocabulary_never_panic(
            lines in prop::collection::vec(
                prop::collection::vec(
                    prop::sample::select(vec![
                        "replay", "1", "start", "snapshot", "end", "rules", "origin", "level",
                        "elapsed", "expect", "refused", "not", "live", "won", "moves", "rotate",
                        "mark", "lock", "clear", "undo", "pause", "resume", "left", "right",
                        "tentative", "locked", "none", "0,0", "1,1", "9,9", "0:01.5", "0:1", "wrap",
                        "server", "board", "yes", "no", "·", "┼", "x",
                    ]),
                    0..5,
                ),
                0..16,
            ),
        ) {
            let text = lines.iter().map(|line| line.join(" ")).collect::<Vec<_>>().join("\n");
            let _ = Replay::parse(&text);
            let _ = Replay::parse(&format!("replay 1\nstart snapshot a\n{text}"));
            let _ = Replay::parse(&format!("replay 1\nstart snapshot\n{text}\nend snapshot\n"));
        }
    }
}

#[cfg(test)]
mod puzzle_start_tests {
    use super::*;
    use crate::generator::GENERATOR_VERSION;
    use crate::level::LevelRules;
    use alloc::format;
    use alloc::string::ToString;

    fn code(generator: u8) -> PuzzleCode {
        PuzzleCode::new(LevelRules::new(6, 5).unwrap().with_wrap(true), 77)
            .with_generator(generator)
    }

    #[test]
    fn a_replay_can_start_from_a_puzzle_code() {
        let text = format!("replay 1\nstart puzzle {}\nundo\n", code(GENERATOR_VERSION));

        let replay = Replay::parse(&text).unwrap();

        assert_eq!(replay.start(), &Start::Puzzle(code(GENERATOR_VERSION)));
        let again = Replay::parse(&replay.to_string()).unwrap();
        assert_eq!(again.start(), replay.start());
        let kinds = |r: &Replay| r.steps().iter().map(|s| s.kind.clone()).collect::<Vec<_>>();
        assert_eq!(kinds(&again), kinds(&replay));
    }

    #[test]
    fn a_start_from_a_code_is_a_puzzle_unless_a_line_says_otherwise() {
        let code = code(GENERATOR_VERSION);
        let plain = Replay::parse(&format!("replay 1\nstart puzzle {code}\n")).unwrap();
        let marked = format!("replay 1\norigin snapshot\nstart puzzle {code}\n");

        assert_eq!(plain.origin(), Some(Origin::Puzzle));
        assert_eq!(Replay::from_puzzle(code).origin(), Some(Origin::Puzzle));
        assert_eq!(
            Replay::parse(&marked).unwrap().origin(),
            Some(Origin::Snapshot)
        );
    }

    #[test]
    fn a_code_may_be_typed_loosely_and_is_written_back_normalized() {
        let loose = code(GENERATOR_VERSION)
            .to_string()
            .to_lowercase()
            .replace('-', " ");

        let replay = Replay::parse(&format!("replay 1\nstart puzzle {loose}\n")).unwrap();

        assert!(
            replay
                .to_string()
                .contains(&format!("start puzzle {}\n", code(GENERATOR_VERSION)))
        );
    }

    #[test]
    fn a_bad_code_is_reported_on_its_line() {
        let error = error_of("replay 1\nstart puzzle ABCD\n");

        assert_eq!(error.line, 2);
        assert_eq!(
            error.kind,
            ReplayErrorKind::InvalidCode(CodeError::WrongLength(4))
        );
        assert_eq!(error_of("replay 1\nstart puzzle\n").line, 2);
        assert_eq!(error_of("replay 1\nstart puzzles x\n").line, 2);
    }

    #[test]
    fn a_code_from_another_generator_still_parses() {
        let text = format!("replay 1\nstart puzzle {}\n", code(GENERATOR_VERSION + 3));

        let replay = Replay::parse(&text).unwrap();

        assert!(matches!(replay.start(), Start::Puzzle(c) if !c.is_current()));
    }

    #[test]
    fn a_replay_that_stores_its_board_loads_whatever_code_it_names() {
        let old = code(GENERATOR_VERSION + 3).to_string();
        let snapshot = format!(
            "snapshot 1\nwrap no\nserver 1,1\npar 2\npuzzle {old}\nboard\n  ╷┘╷\n  ┌┼┘\n  ╵└╴\n"
        );
        let text =
            format!("replay 1\norigin puzzle\nstart snapshot\n{snapshot}end snapshot\nundo\n");

        let replay = Replay::parse(&text).unwrap();

        let Start::Embedded(start) = replay.start() else {
            panic!("expected an embedded snapshot");
        };
        assert_eq!(start.puzzle(), Some(old.as_str()));
    }

    #[test]
    fn a_snapshot_that_names_another_generators_code_loads() {
        let old = code(GENERATOR_VERSION + 3).to_string();
        let text = format!(
            "snapshot 1\nwrap no\nserver 1,1\npar 2\npuzzle {old}\nboard\n  ╷┘╷\n  ┌┼┘\n  ╵└╴\n"
        );

        let snapshot = Snapshot::parse(&text).unwrap();

        assert_eq!(snapshot.puzzle(), Some(old.as_str()));
        assert!(snapshot.into_game().is_ok());
    }

    fn error_of(text: &str) -> ReplayError {
        Replay::parse(text).unwrap_err()
    }
}
