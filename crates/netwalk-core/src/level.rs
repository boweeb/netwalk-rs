//! Levels: named sets of generation rules, kept as data.
//!
//! The built-in levels are written in the same TOML format as custom ones and
//! read by the same code. A file is first parsed as generic TOML, and each
//! `[[level]]` is then converted on its own, so that one bad level cannot
//! reject the others.

use crate::board::{MAX_SIZE, MIN_SIZE};
use crate::snapshot::printable_code;
use alloc::collections::BTreeSet;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::fmt;
use toml::{Table, Value};

/// Where the server goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ServerPlacement {
    /// Column `width / 2` and row `height / 2`, rounding down.
    Centered,
    /// Any cell off the edge, chosen from the seed.
    Random,
}

impl ServerPlacement {
    const fn word(self) -> &'static str {
        match self {
            ServerPlacement::Centered => "centered",
            ServerPlacement::Random => "random",
        }
    }
}

/// A board size outside [`MIN_SIZE`] to [`MAX_SIZE`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SizeOutOfRange {
    /// The width asked for.
    pub width: i64,
    /// The height asked for.
    pub height: i64,
}

impl fmt::Display for SizeOutOfRange {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "a {}x{} board is outside {MIN_SIZE}x{MIN_SIZE} to {MAX_SIZE}x{MAX_SIZE}",
            self.width, self.height
        )
    }
}

impl core::error::Error for SizeOutOfRange {}

/// The rules that decide which puzzles a level produces.
///
/// These are the whole identity of a puzzle apart from its seed, which is why
/// a puzzle code holds them and nothing else about the level.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "the PRD defines these levers as independent yes-or-no properties"
)]
pub struct LevelRules {
    width: u8,
    height: u8,
    wrap: bool,
    four_way_tiles: bool,
    four_way_server: bool,
    server: ServerPlacement,
    unique: bool,
    empty_cells: bool,
}

impl LevelRules {
    /// Rules for a board of the given size, with the defaults a custom level
    /// gets for every key it leaves out: bounded, four-way pieces allowed,
    /// a centered server, a unique solution, and no empty cells.
    ///
    /// # Errors
    ///
    /// Fails when either side is outside [`MIN_SIZE`] to [`MAX_SIZE`].
    pub fn new(width: usize, height: usize) -> Result<LevelRules, SizeOutOfRange> {
        let size = MIN_SIZE..=MAX_SIZE;
        match (u8::try_from(width), u8::try_from(height)) {
            (Ok(w), Ok(h)) if size.contains(&width) && size.contains(&height) => Ok(LevelRules {
                width: w,
                height: h,
                wrap: false,
                four_way_tiles: true,
                four_way_server: true,
                server: ServerPlacement::Centered,
                unique: true,
                empty_cells: false,
            }),
            _ => Err(SizeOutOfRange {
                width: i64::try_from(width).unwrap_or(i64::MAX),
                height: i64::try_from(height).unwrap_or(i64::MAX),
            }),
        }
    }

    /// Whether opposite edges are adjacent.
    #[must_use]
    pub const fn with_wrap(mut self, wrap: bool) -> LevelRules {
        self.wrap = wrap;
        self
    }

    /// Whether tiles may have all four sides open.
    #[must_use]
    pub const fn with_four_way_tiles(mut self, allowed: bool) -> LevelRules {
        self.four_way_tiles = allowed;
        self
    }

    /// Whether the server may have all four sides open.
    #[must_use]
    pub const fn with_four_way_server(mut self, allowed: bool) -> LevelRules {
        self.four_way_server = allowed;
        self
    }

    /// Where the server goes.
    #[must_use]
    pub const fn with_server(mut self, placement: ServerPlacement) -> LevelRules {
        self.server = placement;
        self
    }

    /// Whether a puzzle must have exactly one solution.
    #[must_use]
    pub const fn with_unique(mut self, unique: bool) -> LevelRules {
        self.unique = unique;
        self
    }

    /// Whether about a tenth of the cells are left empty.
    #[must_use]
    pub const fn with_empty_cells(mut self, allowed: bool) -> LevelRules {
        self.empty_cells = allowed;
        self
    }

    /// Columns.
    #[must_use]
    pub const fn width(&self) -> usize {
        self.width as usize
    }

    /// Rows.
    #[must_use]
    pub const fn height(&self) -> usize {
        self.height as usize
    }

    /// Whether opposite edges are adjacent.
    #[must_use]
    pub const fn wraps(&self) -> bool {
        self.wrap
    }

    /// Whether tiles may have all four sides open.
    #[must_use]
    pub const fn four_way_tiles(&self) -> bool {
        self.four_way_tiles
    }

    /// Whether the server may have all four sides open.
    #[must_use]
    pub const fn four_way_server(&self) -> bool {
        self.four_way_server
    }

    /// Where the server goes.
    #[must_use]
    pub const fn server(&self) -> ServerPlacement {
        self.server
    }

    /// Whether a puzzle must have exactly one solution.
    #[must_use]
    pub const fn unique(&self) -> bool {
        self.unique
    }

    /// Whether about a tenth of the cells are left empty.
    #[must_use]
    pub const fn empty_cells(&self) -> bool {
        self.empty_cells
    }
}

/// Why a level's text fields were refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextError {
    /// An identifier is one to 32 letters, digits, hyphens, or underscores.
    InvalidId,
    /// A name is one non-empty line of printable text without surrounding spaces.
    InvalidName,
    /// A description is one line of printable text without surrounding spaces, or empty.
    InvalidDescription,
}

impl fmt::Display for TextError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            TextError::InvalidId => "an id is one to 32 letters, digits, hyphens, or underscores",
            TextError::InvalidName => {
                "a name must be one non-empty line of printable text without surrounding spaces"
            }
            TextError::InvalidDescription => {
                "a description must be one line of printable text without surrounding spaces"
            }
        })
    }
}

impl core::error::Error for TextError {}

/// The longest identifier. It is written in replays and keys the high scores.
const MAX_ID_LEN: usize = 32;

fn valid_id(id: &str) -> bool {
    (1..=MAX_ID_LEN).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// A named set of rules.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Level {
    id: String,
    name: String,
    description: String,
    rules: LevelRules,
}

impl Level {
    /// A level from its parts.
    ///
    /// # Errors
    ///
    /// Fails when the identifier, name, or description is not acceptable.
    pub fn new(
        id: &str,
        name: &str,
        description: &str,
        rules: LevelRules,
    ) -> Result<Level, TextError> {
        if !valid_id(id) {
            return Err(TextError::InvalidId);
        }
        if !printable_code(name) {
            return Err(TextError::InvalidName);
        }
        if !description.is_empty() && !printable_code(description) {
            return Err(TextError::InvalidDescription);
        }
        Ok(Level {
            id: id.to_string(),
            name: name.to_string(),
            description: description.to_string(),
            rules,
        })
    }

    /// The stable key for scores and settings.
    #[must_use]
    pub fn id(&self) -> &str {
        &self.id
    }

    /// The display name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The display description, possibly empty.
    #[must_use]
    pub fn description(&self) -> &str {
        &self.description
    }

    /// The generation rules.
    #[must_use]
    pub const fn rules(&self) -> &LevelRules {
        &self.rules
    }
}

/// The built-in levels, in the format of a custom levels file.
const BUILTIN_TOML: &str = r#"
[[level]]
id = "newbie"
name = "Newbie"
description = "A small bounded board"
width = 5
height = 5
wrap = false
four_way_tiles = true
four_way_server = true
server = "centered"
unique = true
empty_cells = false

[[level]]
id = "normal"
name = "Normal"
description = "The classic board size"
width = 10
height = 9
wrap = false
four_way_tiles = true
four_way_server = true
server = "centered"
unique = true
empty_cells = false

[[level]]
id = "nerd"
name = "Nerd"
description = "Wraps around, with no four-way tiles and a hidden server"
width = 10
height = 9
wrap = true
four_way_tiles = false
four_way_server = true
server = "random"
unique = true
empty_cells = false
"#;

/// The levels compiled into the program. Their identifiers cannot be reused.
#[must_use]
pub fn builtin_levels() -> Vec<Level> {
    // The text is fixed and tested, so a problem here would be a bug that the
    // tests catch. Returning what loaded keeps the library free of panics.
    parse_levels(BUILTIN_TOML, &[]).map_or_else(|_| Vec::new(), |loaded| loaded.levels)
}

/// Text that is not valid TOML. No level can be taken from it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SyntaxError(String);

impl fmt::Display for SyntaxError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "the levels are not valid TOML: {}", self.0)
    }
}

impl core::error::Error for SyntaxError {}

/// What was wrong with one level, or with the file around the levels.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProblemKind {
    /// The file has a key that is not `level`.
    UnknownFileKey(String),
    /// `level` is not an array of tables.
    NotAnArray,
    /// A level is not a table.
    NotATable,
    /// A level has a key that is not one of the level keys.
    UnknownKey(String),
    /// A required key is absent.
    Missing(&'static str),
    /// A key has a value of the wrong type.
    WrongType {
        /// The key.
        key: &'static str,
        /// What it should hold.
        expected: &'static str,
    },
    /// The server placement is neither `centered` nor `random`.
    UnknownPlacement(String),
    /// The size is out of range.
    Size(SizeOutOfRange),
    /// The identifier, name, or description is not acceptable.
    Text(TextError),
    /// An earlier level, or a built-in one, already has the identifier.
    RepeatedId(String),
}

impl fmt::Display for ProblemKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ProblemKind::UnknownFileKey(key) => {
                write!(
                    f,
                    "unknown key `{}`, expected only `level`",
                    key.escape_debug()
                )
            }
            ProblemKind::NotAnArray => write!(f, "`level` must be an array of tables"),
            ProblemKind::NotATable => write!(f, "a level must be a table"),
            ProblemKind::UnknownKey(key) => write!(f, "unknown key `{}`", key.escape_debug()),
            ProblemKind::Missing(key) => write!(f, "the key `{key}` is required"),
            ProblemKind::WrongType { key, expected } => {
                write!(f, "`{key}` must be {expected}")
            }
            ProblemKind::UnknownPlacement(word) => write!(
                f,
                "`server` must be \"centered\" or \"random\", not \"{}\"",
                word.escape_debug()
            ),
            ProblemKind::Size(error) => write!(f, "{error}"),
            ProblemKind::Text(error) => write!(f, "{error}"),
            ProblemKind::RepeatedId(id) => {
                write!(f, "the id \"{}\" is already taken", id.escape_debug())
            }
        }
    }
}

/// A reason a level, or the file, could not be used.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    /// The level's position in the file, counting from one. `None` for a
    /// problem with the file itself.
    pub number: Option<usize>,
    /// The level's identifier, when it had a readable one.
    pub id: Option<String>,
    /// What was wrong.
    pub kind: ProblemKind,
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match (self.number, &self.id) {
            (Some(number), Some(id)) => {
                write!(
                    f,
                    "level {number} (\"{}\"): {}",
                    id.escape_debug(),
                    self.kind
                )
            }
            (Some(number), None) => write!(f, "level {number}: {}", self.kind),
            (None, _) => write!(f, "{}", self.kind),
        }
    }
}

/// The result of reading a levels file that is valid TOML.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoadedLevels {
    /// The levels that were valid, in file order.
    pub levels: Vec<Level>,
    /// Everything that was skipped, with the reason.
    pub problems: Vec<Problem>,
}

const LEVEL_KEYS: [&str; 11] = [
    "id",
    "name",
    "description",
    "width",
    "height",
    "wrap",
    "four_way_tiles",
    "four_way_server",
    "server",
    "unique",
    "empty_cells",
];

/// Reads custom levels. Identifiers in `taken`, such as the built-in ones,
/// cannot be reused.
///
/// # Errors
///
/// Fails only when the text is not valid TOML. Then no level loads. Anything
/// wrong inside a level skips just that level and is listed in the result.
pub fn parse_levels(text: &str, taken: &[&str]) -> Result<LoadedLevels, SyntaxError> {
    let table: Table = text
        .parse()
        .map_err(|error: toml::de::Error| SyntaxError(error.message().to_string()))?;
    let mut loaded = LoadedLevels {
        levels: Vec::new(),
        problems: Vec::new(),
    };
    for key in table.keys().filter(|key| key.as_str() != "level") {
        loaded.problems.push(Problem {
            number: None,
            id: None,
            kind: ProblemKind::UnknownFileKey(key.clone()),
        });
    }
    let entries = match table.get("level") {
        None => return Ok(loaded),
        Some(Value::Array(entries)) => entries,
        Some(_) => {
            loaded.problems.push(Problem {
                number: None,
                id: None,
                kind: ProblemKind::NotAnArray,
            });
            return Ok(loaded);
        }
    };
    let mut ids: BTreeSet<String> = taken.iter().map(ToString::to_string).collect();
    for (index, entry) in entries.iter().enumerate() {
        let number = index + 1;
        match convert(entry, &ids) {
            Ok(level) => {
                ids.insert(level.id().to_string());
                loaded.levels.push(level);
            }
            Err((id, kind)) => loaded.problems.push(Problem {
                number: Some(number),
                id,
                kind,
            }),
        }
    }
    Ok(loaded)
}

type Failure = (Option<String>, ProblemKind);

fn convert(entry: &Value, taken: &BTreeSet<String>) -> Result<Level, Failure> {
    let Value::Table(table) = entry else {
        return Err((None, ProblemKind::NotATable));
    };
    // The identifier is read first so that every later problem can name it.
    let id = table
        .get("id")
        .and_then(Value::as_str)
        .map(ToString::to_string);
    let fail = |kind| (id.clone(), kind);
    if let Some(key) = table.keys().find(|key| !LEVEL_KEYS.contains(&key.as_str())) {
        return Err(fail(ProblemKind::UnknownKey(key.clone())));
    }
    let text = |key: &'static str| -> Result<Option<&str>, Failure> {
        match table.get(key) {
            None => Ok(None),
            Some(Value::String(value)) => Ok(Some(value.as_str())),
            Some(_) => Err(fail(ProblemKind::WrongType {
                key,
                expected: "a string",
            })),
        }
    };
    let flag = |key: &'static str, default: bool| -> Result<bool, Failure> {
        match table.get(key) {
            None => Ok(default),
            Some(Value::Boolean(value)) => Ok(*value),
            Some(_) => Err(fail(ProblemKind::WrongType {
                key,
                expected: "true or false",
            })),
        }
    };
    let size = |key: &'static str| -> Result<i64, Failure> {
        match table.get(key) {
            None => Err(fail(ProblemKind::Missing(key))),
            Some(Value::Integer(value)) => Ok(*value),
            Some(_) => Err(fail(ProblemKind::WrongType {
                key,
                expected: "a whole number",
            })),
        }
    };
    let id_text = text("id")?.ok_or_else(|| fail(ProblemKind::Missing("id")))?;
    let name = text("name")?.ok_or_else(|| fail(ProblemKind::Missing("name")))?;
    let description = text("description")?.unwrap_or("");
    let (width, height) = (size("width")?, size("height")?);
    let in_range = |value: i64| usize::try_from(value).ok();
    let mut rules = match (in_range(width), in_range(height)) {
        (Some(w), Some(h)) => LevelRules::new(w, h),
        _ => Err(SizeOutOfRange { width, height }),
    }
    .map_err(|error| fail(ProblemKind::Size(error)))?;
    rules = rules
        .with_wrap(flag("wrap", false)?)
        .with_four_way_tiles(flag("four_way_tiles", true)?)
        .with_four_way_server(flag("four_way_server", true)?)
        .with_unique(flag("unique", true)?)
        .with_empty_cells(flag("empty_cells", false)?);
    rules = match text("server")? {
        None | Some("centered") => rules.with_server(ServerPlacement::Centered),
        Some("random") => rules.with_server(ServerPlacement::Random),
        Some(other) => {
            return Err(fail(ProblemKind::UnknownPlacement(other.to_string())));
        }
    };
    let level =
        Level::new(id_text, name, description, rules).map_err(|e| fail(ProblemKind::Text(e)))?;
    if taken.contains(level.id()) {
        return Err(fail(ProblemKind::RepeatedId(level.id().to_string())));
    }
    Ok(level)
}

impl fmt::Display for ServerPlacement {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.word())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::format;
    use proptest::prelude::*;

    fn good(id: &str) -> String {
        format!("[[level]]\nid = \"{id}\"\nname = \"N {id}\"\nwidth = 4\nheight = 4\n")
    }

    fn load(text: &str) -> LoadedLevels {
        parse_levels(text, &["newbie", "normal", "nerd"]).unwrap()
    }

    #[test]
    fn the_built_in_levels_match_the_prd_table() {
        let levels = builtin_levels();
        let summary: Vec<_> = levels
            .iter()
            .map(|level| {
                let r = level.rules();
                (
                    level.id(),
                    (r.width(), r.height(), r.wraps()),
                    (r.four_way_tiles(), r.four_way_server(), r.server()),
                    (r.unique(), r.empty_cells()),
                )
            })
            .collect();

        assert_eq!(
            summary,
            [
                (
                    "newbie",
                    (5, 5, false),
                    (true, true, ServerPlacement::Centered),
                    (true, false)
                ),
                (
                    "normal",
                    (10, 9, false),
                    (true, true, ServerPlacement::Centered),
                    (true, false)
                ),
                (
                    "nerd",
                    (10, 9, true),
                    (false, true, ServerPlacement::Random),
                    (true, false)
                ),
            ]
        );
    }

    #[test]
    fn built_in_levels_are_read_by_the_custom_level_reader() {
        // They must load without a single problem, or `builtin_levels` would
        // quietly return fewer levels.
        let loaded = parse_levels(BUILTIN_TOML, &[]).unwrap();

        assert!(loaded.problems.is_empty(), "{:?}", loaded.problems);
        assert_eq!(loaded.levels, builtin_levels());
    }

    #[test]
    fn the_tdd_example_loads_with_every_key() {
        let text = r#"
[[level]]
id = "torus"
name = "Torus"
description = "Wraps around, with a hidden server"
width = 12
height = 12
wrap = true
four_way_tiles = false
four_way_server = true
server = "random"
unique = true
empty_cells = false
"#;

        let loaded = load(text);

        assert_eq!(loaded.problems, []);
        let rules = loaded.levels[0].rules();
        assert_eq!((rules.width(), rules.height()), (12, 12));
        assert!(rules.wraps() && !rules.four_way_tiles() && rules.unique());
        assert_eq!(rules.server(), ServerPlacement::Random);
    }

    #[test]
    fn keys_left_out_take_the_documented_defaults() {
        let loaded = load(&good("plain"));

        let rules = *loaded.levels[0].rules();
        assert_eq!(rules, LevelRules::new(4, 4).unwrap());
        assert_eq!(loaded.levels[0].description(), "");
        assert!(!rules.wraps() && rules.four_way_tiles() && rules.four_way_server());
        assert!(rules.unique() && !rules.empty_cells());
        assert_eq!(rules.server(), ServerPlacement::Centered);
    }

    #[test]
    fn one_bad_level_is_skipped_and_the_rest_load() {
        let text = format!(
            "{}\n[[level]]\nid = \"bad\"\nname = \"Bad\"\nwidth = 2\nheight = 4\n\n{}",
            good("first"),
            good("last")
        );

        let loaded = load(&text);

        let ids: Vec<_> = loaded.levels.iter().map(Level::id).collect();
        assert_eq!(ids, ["first", "last"]);
        assert_eq!(loaded.problems.len(), 1);
        assert_eq!(loaded.problems[0].number, Some(2));
        assert_eq!(loaded.problems[0].id.as_deref(), Some("bad"));
        assert!(matches!(loaded.problems[0].kind, ProblemKind::Size(_)));
    }

    #[test]
    fn unknown_keys_are_rejected() {
        let text = format!("{}wrapp = true\n", good("typo"));

        let loaded = load(&text);

        assert_eq!(loaded.levels, []);
        assert_eq!(
            loaded.problems[0].kind,
            ProblemKind::UnknownKey("wrapp".into())
        );
        assert!(loaded.problems[0].to_string().contains("wrapp"));
    }

    #[test]
    fn unknown_keys_at_the_top_of_the_file_do_not_reject_levels() {
        let loaded = load(&format!("title = \"x\"\n{}", good("ok")));

        assert_eq!(loaded.levels.len(), 1);
        assert_eq!(loaded.problems[0].number, None);
        assert_eq!(
            loaded.problems[0].kind,
            ProblemKind::UnknownFileKey("title".into())
        );
    }

    #[test]
    fn sizes_outside_the_limits_are_rejected() {
        for (w, h) in [(2, 5), (5, 2), (65, 5), (5, 65), (0, 0), (-3, 5)] {
            let text = format!("[[level]]\nid = \"s\"\nname = \"S\"\nwidth = {w}\nheight = {h}\n");

            let loaded = load(&text);

            assert!(loaded.levels.is_empty(), "{w}x{h}");
            assert!(
                matches!(loaded.problems[0].kind, ProblemKind::Size(_)),
                "{w}x{h}"
            );
        }
        // The limits themselves are fine.
        let edge = "[[level]]\nid = \"s\"\nname = \"S\"\nwidth = 3\nheight = 64\n";
        assert_eq!(load(edge).levels.len(), 1);
    }

    #[test]
    fn repeated_identifiers_are_rejected_including_built_in_ones() {
        let text = format!("{}{}{}", good("twice"), good("twice"), good("nerd"));

        let loaded = load(&text);

        assert_eq!(loaded.levels.len(), 1);
        assert_eq!(
            loaded.problems.iter().map(|p| p.number).collect::<Vec<_>>(),
            [Some(2), Some(3)]
        );
        assert!(
            loaded
                .problems
                .iter()
                .all(|p| matches!(p.kind, ProblemKind::RepeatedId(_)))
        );
    }

    #[test]
    fn a_level_with_a_wrong_type_or_unknown_placement_is_skipped() {
        let cases = [
            ("wrap = \"yes\"\nwidth = 4", "wrap"),
            ("width = \"4\"", "width"),
            ("width = 4\nserver = \"corner\"", "corner"),
            ("width = 4\nunique = 1", "unique"),
        ];
        for (extra, mention) in cases {
            let text = format!("[[level]]\nid = \"x\"\nname = \"X\"\nheight = 4\n{extra}\n");

            let loaded = load(&text);

            assert!(loaded.levels.is_empty(), "{extra}");
            assert!(
                loaded.problems[0].to_string().contains(mention),
                "{extra}: {}",
                loaded.problems[0]
            );
        }
        let text = "[[level]]\nid = \"x\"\nname = 5\nwidth = 4\nheight = 4\n";
        assert!(load(text).problems[0].to_string().contains("name"));
    }

    #[test]
    fn text_that_is_not_toml_yields_no_levels_and_an_error() {
        let error = parse_levels("[[level\nid = ", &[]).unwrap_err();

        assert!(
            error
                .to_string()
                .starts_with("the levels are not valid TOML")
        );
    }

    #[test]
    fn level_text_must_be_one_clean_line() {
        let rules = LevelRules::new(4, 4).unwrap();

        assert!(Level::new("ok-1_x", "Fine", "", rules).is_ok());
        for id in ["", "has space", "ü", &"x".repeat(33), "a\nb"] {
            assert_eq!(
                Level::new(id, "Fine", "", rules),
                Err(TextError::InvalidId),
                "{id:?}"
            );
        }
        assert_eq!(
            Level::new("a", "two\nlines", "", rules),
            Err(TextError::InvalidName)
        );
        assert_eq!(Level::new("a", "", "", rules), Err(TextError::InvalidName));
        assert_eq!(
            Level::new("a", "Fine", "\u{1b}[2J", rules),
            Err(TextError::InvalidDescription)
        );
    }

    #[test]
    fn a_missing_required_key_names_it() {
        let loaded = load("[[level]]\nid = \"a\"\nname = \"A\"\nheight = 4\n");

        assert_eq!(loaded.problems[0].kind, ProblemKind::Missing("width"));
    }

    #[test]
    fn level_must_be_an_array_of_tables() {
        let loaded = load("level = 3\n");
        assert_eq!(loaded.problems[0].kind, ProblemKind::NotAnArray);

        let loaded = load("level = [1]\n");
        assert_eq!(loaded.problems[0].kind, ProblemKind::NotATable);
    }

    proptest! {
        #[test]
        fn arbitrary_text_never_panics(text in "\\PC{0,200}") {
            let _ = parse_levels(&text, &[]);
        }

        #[test]
        fn sizes_are_accepted_exactly_inside_the_limits(w in -5i64..80, h in -5i64..80) {
            let text = format!("[[level]]\nid = \"s\"\nname = \"S\"\nwidth = {w}\nheight = {h}\n");

            let loaded = parse_levels(&text, &[]).unwrap();

            let range = 3..=64;
            prop_assert_eq!(loaded.levels.len() == 1, range.contains(&w) && range.contains(&h));
        }
    }
}
