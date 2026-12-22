//! Turns termination signals into a shutdown, so that the game is suspended.

use crate::session::Message;
use signal_hook::consts::{SIGHUP, SIGINT, SIGTERM};
use signal_hook::iterator::Signals;
use signal_hook::low_level::emulate_default_handler;
use std::io;
use std::sync::mpsc::Sender;
use std::thread;
use std::time::{Duration, Instant};

/// A terminal hangup, an interrupt, and a request to terminate.
pub(crate) const TERMINATION: [i32; 3] = [SIGHUP, SIGINT, SIGTERM];

/// How long the session has to end before another signal is taken at its
/// word. A hangup can arrive twice at once, from the terminal and the shell,
/// and the second must not cut the save short.
const PATIENCE: Duration = Duration::from_secs(5);

/// Asks the session to shut down when one of these signals arrives. A signal
/// does what it would have done without us when there is no session left to
/// ask, or when it comes later than [`PATIENCE`] after the first, so that a
/// stuck program can still be stopped.
pub(crate) fn watch(signals: &[i32], inbox: Sender<Message>) -> io::Result<()> {
    let mut incoming = Signals::new(signals)?;
    thread::Builder::new()
        .name("signals".to_string())
        .spawn(move || {
            let mut asked: Option<Instant> = None;
            for signal in incoming.forever() {
                let take_at_its_word = match asked {
                    None => {
                        asked = Some(Instant::now());
                        // Fails once the session has ended.
                        inbox.send(Message::Shutdown).is_err()
                    }
                    Some(at) => at.elapsed() >= PATIENCE,
                };
                if take_at_its_word {
                    // It fails only for a signal that cannot be emulated, and
                    // then there is nothing else to try.
                    let _ = emulate_default_handler(signal);
                }
            }
        })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use signal_hook::consts::SIGUSR1;
    use signal_hook::low_level::raise;
    use std::sync::mpsc;

    #[test]
    fn a_signal_asks_the_session_to_shut_down_once() {
        let (inbox, messages) = mpsc::channel();
        // Not a termination signal, so that nothing else in the tests reacts.
        watch(&[SIGUSR1], inbox).unwrap();

        raise(SIGUSR1).unwrap();
        let first = messages.recv_timeout(Duration::from_secs(10));
        raise(SIGUSR1).unwrap();

        assert!(matches!(first, Ok(Message::Shutdown)));
        assert!(messages.recv_timeout(Duration::from_millis(100)).is_err());
    }
}
