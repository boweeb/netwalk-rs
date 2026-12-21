//! The one channel the loop reads, and the threads that feed it.

use netwalk_protocol::ServerMessage;
use ratatui::crossterm::event::{self, Event};
use std::io;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

/// How many messages may wait. Small, so that a slow terminal makes the
/// session replace updates instead of queueing them.
const CAPACITY: usize = 8;

/// How long the input thread waits before looking for the end.
const POLL: Duration = Duration::from_millis(50);

/// How long the input thread has to notice the end before it is left behind.
const PATIENCE: Duration = Duration::from_millis(500);

/// Something for the loop to act on.
#[derive(Debug)]
pub(crate) enum Message {
    /// A key, the mouse, or a new terminal size.
    Input(Event),
    /// The terminal can no longer be read. A hangup is not reported this way,
    /// because reading then never returns. `SIGHUP` reports it.
    InputFailed(io::Error),
    /// The session said something.
    Server(ServerMessage),
    /// The connection is over.
    Closed,
}

/// The receiving end, and the input thread it owns.
pub(crate) struct Inbox {
    messages: Option<Receiver<Message>>,
    sender: SyncSender<Message>,
    stop: Arc<AtomicBool>,
    input: Option<JoinHandle<()>>,
}

impl Inbox {
    /// Opens the channel and starts reading the terminal.
    pub(crate) fn new() -> io::Result<Inbox> {
        let (sender, messages) = mpsc::sync_channel(CAPACITY);
        let stop = Arc::new(AtomicBool::new(false));
        let input = {
            let sender = sender.clone();
            let stop = Arc::clone(&stop);
            thread::Builder::new()
                .name("input".to_string())
                .spawn(move || read_input(&sender, &stop))?
        };
        Ok(Inbox {
            messages: Some(messages),
            sender,
            stop,
            input: Some(input),
        })
    }

    /// Starts forwarding one connection's messages. The thread ends when the
    /// connection does, and is not waited for, because only the session can
    /// wake it.
    pub(crate) fn forward(
        &self,
        mut receive: Box<dyn FnMut() -> Option<ServerMessage> + Send>,
    ) -> io::Result<()> {
        let sender = self.sender.clone();
        thread::Builder::new()
            .name("messages".to_string())
            .spawn(move || {
                while let Some(message) = receive() {
                    if sender.send(Message::Server(message)).is_err() {
                        return;
                    }
                }
                // Fails only when the loop has ended.
                let _ = sender.send(Message::Closed);
            })?;
        Ok(())
    }

    /// The next message, or `None` when `limit` passes without one.
    pub(crate) fn wait(&self, limit: Option<Duration>) -> Option<Message> {
        // The receiver is taken only while dropping.
        let messages = self.messages.as_ref()?;
        match limit {
            // The inbox holds a sender, so the channel never closes.
            None => messages.recv().ok(),
            Some(limit) => messages.recv_timeout(limit).ok(),
        }
    }
}

impl Drop for Inbox {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        // First, so that a thread waiting to send is let go.
        self.messages = None;
        if let Some(input) = self.input.take() {
            join_within(input, PATIENCE);
        }
    }
}

/// Waits for a thread for no longer than `limit`, and leaves it running after
/// that, to end with the process. On a terminal that has hung up, `crossterm`
/// never returns from `poll`, so waiting for the input thread would never end.
fn join_within(thread: JoinHandle<()>, limit: Duration) {
    let deadline = Instant::now() + limit;
    while !thread.is_finished() {
        if Instant::now() >= deadline {
            tracing::warn!("the input thread did not stop");
            return;
        }
        thread::sleep(Duration::from_millis(5));
    }
    // Its panic has already been reported by the hook.
    let _ = thread.join();
}

fn read_input(sender: &SyncSender<Message>, stop: &AtomicBool) {
    while !stop.load(Ordering::Relaxed) {
        let read = event::poll(POLL).and_then(|ready| ready.then(event::read).transpose());
        let message = match read {
            Ok(None) => continue,
            Ok(Some(event)) => Message::Input(event),
            Err(error) => Message::InputFailed(error),
        };
        let failed = matches!(message, Message::InputFailed(_));
        if sender.send(message).is_err() || failed {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_thread_that_never_stops_is_left_behind() {
        let (release, held) = mpsc::channel::<()>();
        let stuck = thread::spawn(move || {
            let _ = held.recv();
        });
        let start = Instant::now();

        join_within(stuck, Duration::from_millis(20));

        assert!(start.elapsed() < Duration::from_secs(5));
        drop(release);
    }
}
