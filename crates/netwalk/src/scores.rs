//! The `scores` command: print the high score tables.

use crate::play::{complain, find_level};
use netwalk_core::Level;
use netwalk_protocol::ScoreEntry;
use netwalk_session::{Locations, load_levels, read_scores};
use std::fmt::Write as _;
use std::io::{self, Write};
use std::process::ExitCode;

/// The scores cannot be read.
const FAILED: u8 = 1;
/// There is no such level.
const INVALID_INPUT: u8 = 2;

/// A time in minutes and seconds.
fn time(milliseconds: u64) -> String {
    let seconds = milliseconds / 1000;
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

/// One level's table. A name comes from a file, so it is kept from driving the
/// terminal.
fn table(level: &Level, entries: &[ScoreEntry]) -> String {
    let mut text = format!("{} ({})\n", level.name(), level.id());
    if entries.is_empty() {
        text.push_str("  no scores yet\n");
    }
    let printable = |field: &str| {
        field
            .chars()
            .filter(|c| !c.is_control())
            .collect::<String>()
    };
    for (entry, place) in entries.iter().zip(1u32..) {
        // Writing to a string cannot fail.
        let _ = writeln!(
            text,
            "{place:>4}  {:<16} {:>6} {:>8}  moves {}, par {}  {}  {}",
            printable(&entry.name),
            entry.score,
            time(entry.time_ms),
            entry.moves,
            entry.par,
            printable(&entry.date),
            printable(&entry.puzzle),
        );
    }
    text
}

/// The tables of the level asked for, or of every level.
fn report(locations: &Locations, levels: &[Level], wanted: Option<&str>) -> Result<String, u8> {
    let chosen: Vec<&Level> = match wanted {
        Some(id) => find_level(levels, id).into_iter().collect(),
        None => levels.iter().collect(),
    };
    if chosen.is_empty() {
        let known: Vec<&str> = levels.iter().map(Level::id).collect();
        complain(format_args!(
            "error: no such level; the levels are {}",
            known.join(", ")
        ));
        return Err(INVALID_INPUT);
    }
    let tables = chosen.into_iter().map(|level| {
        read_scores(locations, level)
            .map(|entries| table(level, &entries))
            .map_err(|why| {
                complain(format_args!("error: cannot read the high scores: {why}"));
                FAILED
            })
    });
    Ok(tables.collect::<Result<Vec<_>, _>>()?.join("\n"))
}

pub fn execute(level: Option<&str>) -> ExitCode {
    let locations = match Locations::find() {
        Ok(locations) => locations,
        Err(error) => {
            complain(format_args!("error: {error}"));
            return ExitCode::from(FAILED);
        }
    };
    let levels = load_levels(&locations.levels_file());
    for warning in &levels.warnings {
        complain(format_args!("warning: {warning}"));
    }
    match report(&locations, &levels.levels, level) {
        // A reader that stops early, such as `head`, is not an error.
        Ok(text) => match io::stdout().write_all(text.as_bytes()) {
            Err(error) if error.kind() != io::ErrorKind::BrokenPipe => {
                complain(format_args!("error: cannot write the scores: {error}"));
                ExitCode::from(FAILED)
            }
            _ => ExitCode::SUCCESS,
        },
        Err(code) => ExitCode::from(code),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use netwalk_core::builtin_levels;
    use std::fs;

    fn locations() -> (tempfile::TempDir, Locations) {
        let root = tempfile::tempdir().unwrap();
        let locations = Locations::under(root.path(), root.path(), root.path());
        (root, locations)
    }

    #[test]
    fn every_level_has_a_table() {
        let (_root, locations) = locations();

        let text = report(&locations, &builtin_levels(), None).unwrap();

        assert_eq!(text.matches("no scores yet").count(), 3);
        assert!(text.starts_with("Newbie (newbie)\n"), "{text}");
    }

    #[test]
    fn a_name_cannot_drive_the_terminal() {
        let entry = ScoreEntry {
            name: "a\u{1b}[2J".to_string(),
            score: 900,
            time_ms: 61_000,
            moves: 9,
            par: 8,
            puzzle: "CODE".to_string(),
            date: "2026-12-21".to_string(),
        };

        let text = table(&builtin_levels()[0], &[entry]);

        assert!(!text.contains('\u{1b}'), "{text:?}");
        assert!(text.contains("900") && text.contains("1:01"), "{text}");
    }

    #[test]
    fn bad_requests_and_bad_files_exit_differently() {
        let (root, locations) = locations();
        let levels = builtin_levels();

        assert_eq!(report(&locations, &levels, Some("hard")), Err(2));

        fs::create_dir_all(root.path().join("netwalk")).unwrap();
        fs::write(locations.scores_file(), "not json").unwrap();
        assert_eq!(report(&locations, &levels, Some("Newbie")), Err(1));
    }
}
