//! The player's settings file and custom levels file.
//!
//! The two fail differently. Invalid settings stop the program, because
//! carrying on would ignore what the player asked for. A bad custom level only
//! costs that level, so it becomes a warning.

use crate::script::MAX_FILE_BYTES;
use crate::storage::{ReadError, read_limited};
use netwalk_core::{Level, builtin_levels, parse_levels};
use serde::Deserialize;
use std::fmt;
use std::io;
use std::path::{Path, PathBuf};

/// The longest player name, in characters.
const MAX_NAME: usize = 32;

/// What the settings file controls. Command-line options override these.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    /// The name high scores are recorded under.
    pub player: String,
    /// Whether to record every game.
    pub record: bool,
}

impl Settings {
    /// Takes a name given on the command line, which the same rules apply to
    /// as to the settings file.
    ///
    /// # Errors
    ///
    /// Fails when the name cannot be used, and says why.
    pub fn set_player(&mut self, name: String) -> Result<(), String> {
        if !valid_name(&name) {
            return Err(format!(
                "a player name must be 1 to {MAX_NAME} printable characters"
            ));
        }
        self.player = name;
        Ok(())
    }
}

impl Default for Settings {
    /// The login name, or `player`, and no recording.
    fn default() -> Settings {
        let player = std::env::var("USER")
            .ok()
            .filter(|name| valid_name(name))
            .unwrap_or_else(|| "player".to_string());
        Settings {
            player,
            record: false,
        }
    }
}

/// The file as written. Every key may be left out.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Written {
    player: Option<String>,
    record: Option<bool>,
}

/// Why the settings cannot be used.
#[derive(Debug, PartialEq, Eq)]
pub struct SettingsError {
    path: PathBuf,
    problem: String,
}

impl fmt::Display for SettingsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let path = crate::script::display_path(&self.path);
        write!(f, "{path}: {}", self.problem)
    }
}

impl std::error::Error for SettingsError {}

fn valid_name(name: &str) -> bool {
    !name.trim().is_empty()
        && name.chars().count() <= MAX_NAME
        && !name.chars().any(|c| c.is_control() || reorders_text(c))
}

/// Whether this changes the direction text is shown in, which would let a name
/// disguise what surrounds it.
fn reorders_text(c: char) -> bool {
    matches!(
        c,
        '\u{61c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'
    )
}

/// Escapes control and direction characters, so that a file's contents cannot
/// drive or disguise what the terminal shows of it.
pub(crate) fn printable(text: &str) -> String {
    text.chars()
        .map(|c| {
            if c.is_control() || reorders_text(c) {
                c.escape_default().to_string()
            } else {
                c.to_string()
            }
        })
        .collect()
}

/// Reads a file that is allowed not to exist.
fn read_optional(path: &Path) -> Result<Option<String>, String> {
    match read_limited(path, MAX_FILE_BYTES) {
        Ok(text) => Ok(Some(text)),
        Err(ReadError::Io(error)) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(ReadError::Io(error)) => Err(format!("cannot read it: {error}")),
        Err(ReadError::TooLarge) => Err(format!("it is larger than {MAX_FILE_BYTES} bytes")),
    }
}

/// Reads the settings. A missing file gives the defaults.
///
/// # Errors
///
/// Fails when the file cannot be read, is not valid TOML, has an unknown key,
/// or holds a value that cannot be used. The message names the problem.
pub fn load_settings(path: &Path) -> Result<Settings, SettingsError> {
    let failed = |problem: String| SettingsError {
        path: path.to_path_buf(),
        problem,
    };
    let Some(text) = read_optional(path).map_err(failed)? else {
        return Ok(Settings::default());
    };
    let written: Written = toml::from_str(&text).map_err(|error| {
        let line = error
            .span()
            .and_then(|span| text.get(..span.start))
            .map_or(1, |before| before.matches('\n').count() + 1);
        failed(format!("line {line}: {}", printable(error.message())))
    })?;
    let defaults = Settings::default();
    let player = written.player.unwrap_or(defaults.player);
    if !valid_name(&player) {
        return Err(failed(format!(
            "`player` must be 1 to {MAX_NAME} printable characters"
        )));
    }
    Ok(Settings {
        player,
        record: written.record.unwrap_or(defaults.record),
    })
}

/// Every level a game can be started from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Levels {
    /// Built-in levels, then custom ones in file order.
    pub levels: Vec<Level>,
    /// What was skipped, and why.
    pub warnings: Vec<String>,
}

impl Default for Levels {
    /// The built-in levels alone.
    fn default() -> Levels {
        Levels {
            levels: builtin_levels(),
            warnings: Vec::new(),
        }
    }
}

/// Reads the custom levels and adds them to the built-in ones. A missing file
/// adds none. Nothing here fails: problems become warnings.
#[must_use]
pub fn load_levels(path: &Path) -> Levels {
    let mut all = Levels::default();
    let warning = |problem: &str| format!("custom levels: {problem}");
    let text = match read_optional(path) {
        Ok(Some(text)) => text,
        Ok(None) => return all,
        Err(problem) => {
            all.warnings.push(warning(&problem));
            return all;
        }
    };
    let taken: Vec<&str> = all.levels.iter().map(Level::id).collect();
    match parse_levels(&text, &taken) {
        Ok(loaded) => {
            all.warnings.extend(
                loaded
                    .problems
                    .iter()
                    .map(|problem| warning(&problem.to_string())),
            );
            all.levels.extend(loaded.levels);
        }
        Err(error) => all.warnings.push(warning(&printable(&error.to_string()))),
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn file(text: &str) -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("file.toml");
        fs::write(&path, text).unwrap();
        (dir, path)
    }

    #[test]
    fn a_missing_settings_file_gives_the_defaults() {
        let dir = tempfile::tempdir().unwrap();

        let settings = load_settings(&dir.path().join("config.toml")).unwrap();

        let login = std::env::var("USER").ok().filter(|name| valid_name(name));
        assert_eq!(settings.player, login.as_deref().unwrap_or("player"));
        assert!(!settings.record);
    }

    #[test]
    fn settings_override_the_defaults() {
        let (_dir, path) = file("player = \"Ada\"\nrecord = true\n");

        assert_eq!(
            load_settings(&path).unwrap(),
            Settings {
                player: "Ada".to_string(),
                record: true
            }
        );
    }

    #[test]
    fn invalid_settings_name_the_problem() {
        for (text, problem) in [
            ("record = 3\n", "line 1"),
            ("\nplayr = \"Ada\"\n", "playr"),
            ("player = \n", "line 1"),
            ("player = \"  \"\n", "`player`"),
            ("player = \"a\\u001bb\"\n", "`player`"),
        ] {
            let (_dir, path) = file(text);

            let error = load_settings(&path).unwrap_err().to_string();

            assert!(error.contains("file.toml"), "{error}");
            assert!(error.contains(problem), "{text:?} gave {error}");
            assert!(!error.contains('\u{1b}'), "{error:?}");
        }
    }

    #[test]
    fn an_unreadable_settings_file_is_an_error() {
        let dir = tempfile::tempdir().unwrap();

        // A directory is there, but cannot be read as a file.
        assert!(load_settings(dir.path()).is_err());
    }

    fn ids(levels: &Levels) -> Vec<&str> {
        levels.levels.iter().map(Level::id).collect()
    }

    #[test]
    fn custom_levels_follow_the_built_in_ones_in_file_order() {
        let (_dir, path) = file(
            "[[level]]\nid = \"b\"\nname = \"B\"\nwidth = 4\nheight = 4\n\
             [[level]]\nid = \"a\"\nname = \"A\"\nwidth = 4\nheight = 4\n",
        );

        let levels = load_levels(&path);

        assert_eq!(ids(&levels), ["newbie", "normal", "nerd", "b", "a"]);
        assert_eq!(levels.warnings, Vec::<String>::new());
    }

    #[test]
    fn a_bad_level_is_skipped_with_a_warning() {
        let (_dir, path) = file(
            "[[level]]\nid = \"newbie\"\nname = \"Mine\"\nwidth = 4\nheight = 4\n\
             [[level]]\nid = \"ok\"\nname = \"Ok\"\nwidth = 4\nheight = 4\n",
        );

        let levels = load_levels(&path);

        assert_eq!(ids(&levels), ["newbie", "normal", "nerd", "ok"]);
        assert_eq!(levels.warnings.len(), 1);
        assert!(levels.warnings[0].contains("already taken"));
    }

    #[test]
    fn an_unusable_levels_file_leaves_the_built_in_ones() {
        let (_dir, path) = file("[[level]\n");
        let directory = tempfile::tempdir().unwrap();

        for levels in [load_levels(&path), load_levels(directory.path())] {
            assert_eq!(ids(&levels), ["newbie", "normal", "nerd"]);
            assert_eq!(levels.warnings.len(), 1);
        }
    }
}
