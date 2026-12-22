//! Taking over the terminal, and giving it back however the program leaves.
//!
//! `ratatui` can do both, but its panic hook restores the terminal for a panic
//! on any thread. The session runs on its own thread, and the frontend would
//! go on drawing over the restored screen until it noticed. So the hook here
//! restores at once only for the thread that draws.

use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;
use ratatui::crossterm::cursor::Show;
use ratatui::crossterm::event::{DisableMouseCapture, EnableMouseCapture};
use ratatui::crossterm::execute;
use ratatui::crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};
use std::io::{self, Stdout, Write};
use std::panic::{self, PanicHookInfo};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;

type Hook = Box<dyn Fn(&PanicHookInfo<'_>) + Sync + Send>;

/// The terminal while the game has it. Dropping it gives it back.
pub(crate) struct Screen {
    pub(crate) terminal: Terminal<CrosstermBackend<Stdout>>,
    /// The hook that was there before.
    previous: Arc<Hook>,
    /// Panics of other threads, held until they can be printed.
    held: Arc<Mutex<Vec<String>>>,
    restored: bool,
}

impl Screen {
    /// Switches to raw mode and the alternate screen, with the mouse captured.
    pub(crate) fn open() -> io::Result<Screen> {
        let previous = Arc::new(panic::take_hook());
        let held = Arc::new(Mutex::new(Vec::new()));
        install(Arc::clone(&previous), Arc::clone(&held));
        match enter() {
            Ok(terminal) => Ok(Screen {
                terminal,
                previous,
                held,
                restored: false,
            }),
            Err(error) => {
                // Part of the setup may have happened.
                restore(&mut io::stdout());
                uninstall(previous);
                print_held(&held);
                Err(error)
            }
        }
    }

    /// Gives the terminal back, then says what happened on other threads.
    pub(crate) fn close(mut self) {
        self.give_back();
        uninstall(Arc::clone(&self.previous));
        print_held(&self.held);
    }

    fn give_back(&mut self) {
        if !self.restored {
            self.restored = true;
            restore(self.terminal.backend_mut());
        }
    }
}

impl Drop for Screen {
    fn drop(&mut self) {
        // Reached without `close` only by an early return or while unwinding.
        // The hook has restored the terminal before an unwind, and restoring
        // again would move the cursor back over the panic's report.
        if !thread::panicking() {
            self.give_back();
        }
    }
}

fn enter() -> io::Result<Terminal<CrosstermBackend<Stdout>>> {
    enable_raw_mode()?;
    let mut out = io::stdout();
    execute!(out, EnterAlternateScreen, EnableMouseCapture)?;
    Terminal::new(CrosstermBackend::new(out))
}

/// Undoes [`enter`]. Each step is tried whatever became of the others, and a
/// failure has nowhere to be reported: the terminal is what is broken.
fn restore(out: &mut impl Write) {
    let _ = execute!(out, DisableMouseCapture);
    let _ = execute!(out, LeaveAlternateScreen, Show);
    let _ = disable_raw_mode();
}

/// Prints what other threads reported. The terminal may be gone, so a failed
/// write is ignored, where `eprintln!` would panic.
fn print_held(held: &Mutex<Vec<String>>) {
    let mut held = held.lock().unwrap_or_else(PoisonError::into_inner);
    for report in held.drain(..) {
        let _ = writeln!(io::stderr(), "{report}");
    }
}

fn install(previous: Arc<Hook>, held: Arc<Mutex<Vec<String>>>) {
    let drawing = thread::current().id();
    panic::set_hook(Box::new(move |info| {
        tracing::error!("{info}");
        if thread::current().id() == drawing {
            restore(&mut io::stdout());
            previous(info);
            print_held(&held);
        } else {
            held.lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(info.to_string());
        }
    }));
}

fn uninstall(previous: Arc<Hook>) {
    drop(panic::take_hook());
    panic::set_hook(Box::new(move |info| previous(info)));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restoring_leaves_the_alternate_screen_and_shows_the_cursor() {
        let mut out = Vec::new();

        restore(&mut out);

        let written = String::from_utf8(out).unwrap();
        // Mouse reporting off, the main screen back, and the cursor shown.
        for sequence in ["\x1b[?1000l", "\x1b[?1049l", "\x1b[?25h"] {
            assert!(written.contains(sequence), "{sequence:?} in {written:?}");
        }
    }
}
