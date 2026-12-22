//! Playing in the terminal: the settings, a session, and the frontend, joined.
//!
//! Everything the player supplied is checked before the session starts, so bad
//! input changes nothing. After that, every way out shuts the session down,
//! which saves the game.

use netwalk_core::{Level, PuzzleCode, Snapshot};
use netwalk_protocol::StartSource;
use netwalk_session::{
    Config, Levels, Locations, SessionHandle, Settings, ShutdownError, display_path, load_levels,
    load_settings, load_snapshot, save_snapshot,
};
use netwalk_tui::{Connection, Error, Options as Frontend};
use std::fmt::Display;
use std::io::{self, Write};
use std::panic::{self, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::rc::Rc;

/// The game could not be played, or could not be saved.
const FAILED: u8 = 1;
/// The settings or the input cannot be used, so nothing was started.
const INVALID_INPUT: u8 = 2;
/// The session stopped unexpectedly, which is a bug. Matches Rust's panic status.
const INTERNAL_ERROR: u8 = 101;

/// Options that override the settings file.
#[derive(Clone, Debug, Default, clap::Args)]
pub struct Options {
    /// Record every game.
    #[arg(long)]
    record: bool,
    /// The name to record high scores under.
    #[arg(long, value_name = "NAME")]
    player: Option<String>,
}

impl Options {
    fn apply(self, mut settings: Settings) -> Result<Settings, String> {
        if let Some(name) = self.player {
            settings.set_player(name)?;
        }
        settings.record |= self.record;
        Ok(settings)
    }
}

/// What the command line asked to start.
#[derive(Clone, Debug)]
pub enum Source {
    Level(String),
    Code(String),
    Snapshot(PathBuf),
}

impl Source {
    /// Clap allows at most one of the three.
    pub fn from_args(
        level: Option<String>,
        code: Option<String>,
        snapshot: Option<PathBuf>,
    ) -> Option<Source> {
        level
            .map(Source::Level)
            .or_else(|| code.map(Source::Code))
            .or_else(|| snapshot.map(Source::Snapshot))
    }

    /// What to ask the session for, when it can be asked at all.
    fn check(self, levels: &Levels) -> Result<StartSource, String> {
        match self {
            Source::Level(id) => {
                if let Some(level) = find_level(&levels.levels, &id) {
                    return Ok(StartSource::Level(level.id().to_string()));
                }
                let known: Vec<&str> = levels.levels.iter().map(Level::id).collect();
                Err(format!(
                    "there is no level \"{}\"; the levels are {}",
                    id.escape_debug(),
                    known.join(", ")
                ))
            }
            Source::Code(text) => match PuzzleCode::parse(&text) {
                Ok(code) if code.is_current() => Ok(StartSource::Puzzle(text)),
                Ok(_) => Err("this puzzle code is from another generator version".to_string()),
                Err(error) => Err(format!("invalid puzzle code: {error}")),
            },
            Source::Snapshot(path) => {
                let bad = |why: String| format!("{}: {why}", display_path(&path));
                let text = load_snapshot(&path).map_err(|error| bad(error.to_string()))?;
                Snapshot::parse(&text)
                    .map_err(|error| bad(error.to_string()))?
                    .into_game()
                    .map_err(|error| bad(error.to_string()))?;
                Ok(StartSource::Snapshot(text))
            }
        }
    }
}

/// The level with this identifier. One typed in the wrong case still finds
/// it, unless that would fit more than one level.
pub fn find_level<'a>(levels: &'a [Level], id: &str) -> Option<&'a Level> {
    levels.iter().find(|level| level.id() == id).or_else(|| {
        let mut close = levels
            .iter()
            .filter(|level| level.id().eq_ignore_ascii_case(id));
        close.next().filter(|_| close.next().is_none())
    })
}

/// A shell expands `~` on the command line, but not what is typed in the game.
fn expand_home(path: &str, home: Option<&Path>) -> PathBuf {
    match (path.strip_prefix("~/"), home) {
        (Some(rest), Some(home)) => home.join(rest),
        _ => PathBuf::from(path),
    }
}

/// Writes a diagnostic. After a hangup standard error may be gone, so a
/// failure to write is ignored, where `eprintln!` would panic.
pub(crate) fn complain(message: impl Display) {
    let _ = writeln!(io::stderr(), "{message}");
}

fn fail(code: u8, message: impl Display) -> ExitCode {
    tracing::error!("{message}");
    complain(format_args!("error: {message}"));
    ExitCode::from(code)
}

pub fn execute(source: Option<Source>, options: Options) -> ExitCode {
    let locations = match Locations::find() {
        Ok(locations) => locations,
        Err(error) => return fail(FAILED, error),
    };
    let settings = match load_settings(&locations.settings_file()) {
        Ok(settings) => settings,
        Err(error) => return fail(INVALID_INPUT, error),
    };
    let settings = match options.apply(settings) {
        Ok(settings) => settings,
        Err(error) => return fail(INVALID_INPUT, error),
    };
    let levels = load_levels(&locations.levels_file());
    let start = match source.map(|source| source.check(&levels)).transpose() {
        Ok(start) => start,
        Err(error) => return fail(INVALID_INPUT, error),
    };
    let config = Config {
        levels,
        settings,
        locations: Some(locations.clone()),
    };
    let session = match netwalk_session::start(config) {
        Ok(session) => session,
        Err(error) => return fail(FAILED, format_args!("cannot start the game: {error}")),
    };
    // Refuse to play without this: a termination signal would otherwise leave
    // the terminal unusable and lose the game.
    if let Err(error) = session.shut_down_on_signals() {
        let _ = session.shutdown();
        return fail(FAILED, format_args!("cannot watch for signals: {error}"));
    }
    play(session, locations, start)
}

fn play(session: SessionHandle, locations: Locations, start: Option<StartSource>) -> ExitCode {
    let session = Rc::new(session);
    let connecting = Rc::clone(&session);
    let log_dir = locations.log_dir();
    let home = std::env::home_dir();
    let frontend = Frontend {
        connect: Box::new(move || {
            let (sender, receiver) = connecting.connect();
            Connection {
                send: Box::new(move |message| sender.send(message).is_ok()),
                receive: Box::new(move || receiver.receive()),
            }
        }),
        save_snapshot: Box::new(move |text| save_snapshot(&locations, text)),
        load_snapshot: Box::new(move |path| load_snapshot(&expand_home(path, home.as_deref()))),
        start,
        log_dir: Some(log_dir),
    };
    // A panic in the frontend must not cost the player the game, so the
    // session is shut down before it goes on unwinding. The frontend has
    // restored the terminal by then.
    let outcome = panic::catch_unwind(AssertUnwindSafe(|| netwalk_tui::run(frontend)));
    // The frontend has dropped its hold, so this is the only one left.
    let Some(session) = Rc::into_inner(session) else {
        return fail(INTERNAL_ERROR, "the session is still in use");
    };
    let ended = session.shutdown();
    match outcome {
        Ok(outcome) => conclude(outcome.err(), ended),
        Err(panic) => {
            if let Err(error) = ended {
                complain(format_args!("error: {error}"));
            }
            panic::resume_unwind(panic)
        }
    }
}

/// Reports what went wrong, the frontend first, and picks the exit status.
fn conclude(frontend: Option<Error>, session: Result<(), ShutdownError>) -> ExitCode {
    let failed = frontend.map(|error| fail(FAILED, error));
    match session {
        Ok(()) => failed.unwrap_or(ExitCode::SUCCESS),
        Err(error @ ShutdownError::Lost) => fail(INTERNAL_ERROR, error),
        Err(error @ ShutdownError::NotSaved(_)) => fail(FAILED, error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings() -> Settings {
        Settings {
            player: "file".to_string(),
            record: false,
        }
    }

    #[test]
    fn options_override_the_settings_and_leave_the_rest() {
        let unchanged = Options::default().apply(settings()).unwrap();
        assert_eq!(unchanged, settings());

        let options = Options {
            record: true,
            player: Some("Ada".to_string()),
        };
        let changed = options.apply(settings()).unwrap();
        assert_eq!((changed.player.as_str(), changed.record), ("Ada", true));

        let blank = Options {
            record: false,
            player: Some(" ".to_string()),
        };
        assert!(blank.apply(settings()).is_err());
    }

    #[test]
    fn a_source_is_checked_before_anything_starts() {
        let levels = Levels::default();
        let level = |id: &str| Source::Level(id.to_string()).check(&levels);

        assert_eq!(
            level("Newbie"),
            Ok(StartSource::Level("newbie".to_string()))
        );
        assert!(level("hard").unwrap_err().contains("newbie, normal, nerd"));
        assert!(Source::Code("nonsense".to_string()).check(&levels).is_err());
        let missing = Source::Snapshot(PathBuf::from("/nonexistent/x.snapshot"));
        assert!(missing.check(&levels).unwrap_err().contains("x.snapshot"));
    }

    #[test]
    fn snapshots_and_codes_are_checked_and_custom_ids_keep_their_case() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("bad.snapshot");
        std::fs::write(&path, "garbage").unwrap();
        let levels = load_levels(&dir.path().join("none.toml"));
        let error = Source::Snapshot(path).check(&levels).unwrap_err();
        assert!(error.contains("line 1"), "{error}");

        let old = PuzzleCode::new(*levels.levels[0].rules(), 1)
            .with_generator(netwalk_core::GENERATOR_VERSION + 1);
        let error = Source::Code(old.to_string()).check(&levels).unwrap_err();
        assert!(error.contains("generator version"), "{error}");

        let custom = dir.path().join("levels.toml");
        std::fs::write(
            &custom,
            "[[level]]\nid = \"Torus\"\nname = \"T\"\nwidth = 4\nheight = 4\n",
        )
        .unwrap();
        let levels = load_levels(&custom);
        for typed in ["Torus", "torus"] {
            assert_eq!(
                Source::Level(typed.to_string()).check(&levels),
                Ok(StartSource::Level("Torus".to_string()))
            );
        }
    }

    #[test]
    fn a_spelling_that_fits_two_levels_finds_neither() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("levels.toml");
        let level =
            |id: &str| format!("[[level]]\nid = \"{id}\"\nname = \"T\"\nwidth = 4\nheight = 4\n");
        std::fs::write(&path, level("Torus") + &level("torus")).unwrap();
        let levels = load_levels(&path).levels;

        let found = |id| find_level(&levels, id).map(Level::id);

        assert_eq!(found("torus"), Some("torus"));
        assert_eq!(found("TORUS"), None);
    }

    #[test]
    fn a_typed_path_may_start_at_home() {
        let home = Path::new("/home/a");

        assert_eq!(expand_home("~/x", Some(home)), Path::new("/home/a/x"));
        assert_eq!(expand_home("x/~", Some(home)), Path::new("x/~"));
        assert_eq!(expand_home("~/x", None), Path::new("~/x"));
    }
}
