//! Logs go to a file, because standard error would draw over the game.

use std::fs::{self, File};
use std::io;
use std::path::Path;
use std::sync::Mutex;

/// The log's name inside the host's log directory.
const FILE: &str = "netwalk.log";

fn open(directory: &Path) -> io::Result<File> {
    fs::create_dir_all(directory)?;
    File::options()
        .create(true)
        .append(true)
        .open(directory.join(FILE))
}

/// Sends everything the program logs, on any thread, to the file. A host that
/// already logs somewhere keeps doing so.
pub(crate) fn to_file(directory: &Path) -> io::Result<()> {
    let file = open(directory)?;
    let _ = tracing_subscriber::fmt()
        .with_ansi(false)
        .with_writer(Mutex::new(file))
        .try_init();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn logged_events_reach_the_file() {
        let root = tempfile::tempdir().unwrap();
        let directory = root.path().join("state/netwalk");

        to_file(&directory).unwrap();
        tracing::info!("a line for the file");

        let text = fs::read_to_string(directory.join(FILE)).unwrap();
        assert!(text.contains("a line for the file"), "{text}");
    }
}
