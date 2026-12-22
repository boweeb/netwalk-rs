//! The high score file: a ranked table for each level and set of rules.
//!
//! Its types are its own, so that the file does not change with the protocol.

use crate::script::MAX_FILE_BYTES;
use crate::settings::printable;
use crate::storage::{FileLock, Locations, ReadError, read_limited, replace_file};
use netwalk_core::Level;
use netwalk_protocol::ScoreEntry;
use serde::{Deserialize, Serialize};
use std::io;
use std::path::Path;

/// The version of the file's layout.
const VERSION: u32 = 1;

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Scores {
    version: u32,
    tables: Vec<Table>,
}

/// One level's scores, best first. A level whose rules change gets a new table,
/// because the old scores cannot be compared with the new ones.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Table {
    level: String,
    rules: [u8; 3],
    entries: Vec<Entry>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    name: String,
    score: u64,
    time_ms: u64,
    moves: u32,
    par: u32,
    puzzle: String,
    date: String,
}

impl Entry {
    /// Whether this one ranks above the other: a higher score, then a shorter
    /// time, then an earlier date.
    fn beats(&self, other: &Entry) -> bool {
        other
            .score
            .cmp(&self.score)
            .then_with(|| self.time_ms.cmp(&other.time_ms))
            .then_with(|| self.date.cmp(&other.date))
            .is_lt()
    }
}

impl From<ScoreEntry> for Entry {
    fn from(entry: ScoreEntry) -> Entry {
        let ScoreEntry {
            name,
            score,
            time_ms,
            moves,
            par,
            puzzle,
            date,
        } = entry;
        Entry {
            name,
            score,
            time_ms,
            moves,
            par,
            puzzle,
            date,
        }
    }
}

impl From<Entry> for ScoreEntry {
    fn from(entry: Entry) -> ScoreEntry {
        let Entry {
            name,
            score,
            time_ms,
            moves,
            par,
            puzzle,
            date,
        } = entry;
        ScoreEntry {
            name,
            score,
            time_ms,
            moves,
            par,
            puzzle,
            date,
        }
    }
}

/// Reads the whole file. A missing one holds no scores.
fn load(path: &Path) -> Result<Scores, String> {
    let empty = Scores {
        version: VERSION,
        tables: Vec::new(),
    };
    let text = match read_limited(path, MAX_FILE_BYTES) {
        Ok(text) => text,
        Err(ReadError::Io(error)) if error.kind() == io::ErrorKind::NotFound => return Ok(empty),
        Err(ReadError::Io(error)) => return Err(format!("cannot read the file: {error}")),
        Err(ReadError::TooLarge) => {
            return Err(format!("the file is larger than {MAX_FILE_BYTES} bytes"));
        }
    };
    let scores: Scores =
        serde_json::from_str(&text).map_err(|error| printable(&error.to_string()))?;
    if scores.version != VERSION {
        return Err(format!("file version {} is not supported", scores.version));
    }
    Ok(scores)
}

fn lock(path: &Path) -> Result<FileLock, String> {
    FileLock::acquire(path).map_err(|error| format!("cannot lock the file: {error}"))
}

/// Checks that the file can be read, without changing it.
pub(crate) fn check(path: &Path) -> Result<(), String> {
    let _lock = lock(path)?;
    load(path).map(|_| ())
}

/// A level's scores, best first.
pub(crate) fn read(path: &Path, level: &str, rules: [u8; 3]) -> Result<Vec<ScoreEntry>, String> {
    let _lock = lock(path)?;
    let table = load(path)?
        .tables
        .into_iter()
        .find(|table| table.level == level && table.rules == rules);
    let entries = table.map_or_default(|table| table.entries);
    Ok(entries.into_iter().map(ScoreEntry::from).collect())
}

/// A level's high scores, best first, for a host that runs no session.
///
/// # Errors
///
/// Fails when the file cannot be locked or read.
pub fn read_scores(locations: &Locations, level: &Level) -> Result<Vec<ScoreEntry>, String> {
    read(&locations.scores_file(), level.id(), level.rules().packed())
}

/// Adds an entry to a level's table and returns its place, from one. A file
/// that cannot be read is left as it is.
pub(crate) fn record(
    path: &Path,
    level: &str,
    rules: [u8; 3],
    entry: ScoreEntry,
) -> Result<u32, String> {
    // Held from reading to writing, because two sessions can finish at once.
    let _lock = lock(path)?;
    let mut scores = load(path)?;
    let found = scores
        .tables
        .iter()
        .position(|table| table.level == level && table.rules == rules);
    let index = found.unwrap_or_else(|| {
        scores.tables.push(Table {
            level: level.to_string(),
            rules,
            entries: Vec::new(),
        });
        scores.tables.len() - 1
    });
    let entry = Entry::from(entry);
    let entries = &mut scores.tables[index].entries;
    // After its equals, which were there first.
    let place = entries
        .iter()
        .position(|other| entry.beats(other))
        .unwrap_or(entries.len());
    entries.insert(place, entry);
    let text = serde_json::to_string_pretty(&scores).map_err(|error| error.to_string())?;
    replace_file(path, text.as_bytes())
        .map_err(|error| format!("cannot write the file: {error}"))?;
    Ok(u32::try_from(place + 1).unwrap_or(u32::MAX))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    const RULES: [u8; 3] = [5, 5, 12];

    fn entry(name: &str, score: u64, time_ms: u64, date: &str) -> ScoreEntry {
        ScoreEntry {
            name: name.to_string(),
            score,
            time_ms,
            moves: 10,
            par: 10,
            puzzle: "CODE".to_string(),
            date: date.to_string(),
        }
    }

    fn names(path: &Path, level: &str, rules: [u8; 3]) -> Vec<String> {
        let entries = read(path, level, rules).unwrap();
        entries.into_iter().map(|entry| entry.name).collect()
    }

    #[test]
    fn entries_are_ranked_by_score_then_time_then_date() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("scores.json");
        let add = |name, score, time, date| {
            record(&path, "a", RULES, entry(name, score, time, date)).unwrap()
        };

        assert_eq!(add("middle", 500, 2_000, "2026-02-02"), 1);
        assert_eq!(add("best", 900, 9_000, "2026-03-03"), 1);
        assert_eq!(add("worst", 100, 1, "2026-01-01"), 3);
        assert_eq!(add("slower", 500, 3_000, "2026-01-01"), 3);
        assert_eq!(add("earlier", 500, 2_000, "2026-01-01"), 2);
        assert_eq!(add("same", 500, 2_000, "2026-02-02"), 4);

        assert_eq!(
            names(&path, "a", RULES),
            ["best", "earlier", "middle", "same", "slower", "worst"]
        );
    }

    #[test]
    fn each_level_and_set_of_rules_has_its_own_table() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("scores.json");
        let changed = [6, 5, 12];

        record(&path, "a", RULES, entry("one", 1, 1, "2026-01-01")).unwrap();
        record(&path, "b", RULES, entry("two", 1, 1, "2026-01-01")).unwrap();
        record(&path, "a", changed, entry("three", 1, 1, "2026-01-01")).unwrap();

        assert_eq!(names(&path, "a", RULES), ["one"]);
        assert_eq!(names(&path, "b", RULES), ["two"]);
        assert_eq!(names(&path, "a", changed), ["three"]);
        assert_eq!(names(&path, "c", RULES), Vec::<String>::new());
    }

    #[test]
    fn an_unreadable_file_is_left_untouched() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("scores.json");
        for text in [
            "not JSON",
            r#"{"version":2,"tables":[]}"#,
            r#"{"version":1,"tables":[],"\u001b[2J":1}"#,
        ] {
            fs::write(&path, text).unwrap();

            let why = record(&path, "a", RULES, entry("x", 1, 1, "2026-01-01")).unwrap_err();

            assert!(!why.contains('\u{1b}'), "{why:?}");
            assert!(check(&path).is_err());
            assert_eq!(fs::read_to_string(&path).unwrap(), text);
        }
    }

    #[test]
    fn writers_at_once_lose_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("scores.json");

        std::thread::scope(|scope| {
            for _ in 0..8 {
                scope.spawn(|| {
                    for _ in 0..5 {
                        record(&path, "a", RULES, entry("x", 1, 1, "2026-01-01")).unwrap();
                    }
                });
            }
        });

        assert_eq!(read(&path, "a", RULES).unwrap().len(), 40);
    }
}
