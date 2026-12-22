//! The `NetWalk` terminal frontend.
//!
//! It knows the protocol and nothing behind it. The host gives it a function
//! that opens a connection, so it cannot tell an embedded session from a
//! remote one.
//!
//! Two threads, one for input and one for the session's messages, feed a small
//! bounded channel, and one loop reads it. When the channel is full only those
//! threads wait, and the session goes on replacing old updates with new ones.

mod app;
mod board;
mod controls;
mod inbox;
mod logging;
mod pulse;
mod screens;
mod status;
mod terminal;
mod theme;
mod view;

use app::App;
use inbox::{Inbox, Message};
use netwalk_protocol::{ClientMessage, Rejection, ServerMessage, StartSource};
use std::fmt;
use std::io;
use std::path::PathBuf;
use std::time::Instant;
use terminal::Screen;
use theme::{Depth, Theme};

/// One connection to a session, as the host provides it.
pub struct Connection {
    /// Sends one message without waiting. `false` once the connection is
    /// closed.
    pub send: Box<dyn Fn(ClientMessage) -> bool>,
    /// Waits for the next message. `None` once the connection is over.
    pub receive: Box<dyn FnMut() -> Option<ServerMessage> + Send>,
}

impl fmt::Debug for Connection {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Connection").finish_non_exhaustive()
    }
}

/// Keeps snapshot text the player asked to save, and says where it went.
pub type SaveSnapshot = Box<dyn FnMut(&str) -> io::Result<PathBuf>>;

/// Reads the snapshot text in a file the player named.
pub type LoadSnapshot = Box<dyn FnMut(&str) -> io::Result<String>>;

/// What the host gives the frontend.
pub struct Options {
    /// Opens a connection to the session. It is called again when a
    /// connection is lost.
    pub connect: Box<dyn FnMut() -> Connection>,
    /// Called when the player saves a snapshot.
    pub save_snapshot: SaveSnapshot,
    /// Called when the player starts from a snapshot file.
    pub load_snapshot: LoadSnapshot,
    /// A game to start once the session has said where it stands. Replacing
    /// an unfinished game asks the player first.
    pub start: Option<StartSource>,
    /// Where to write `netwalk.log`. Nothing is logged without it, because
    /// standard error would corrupt the display.
    pub log_dir: Option<PathBuf>,
}

impl fmt::Debug for Options {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Options")
            .field("log_dir", &self.log_dir)
            .finish_non_exhaustive()
    }
}

/// Why the frontend returned without an error.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Exit {
    /// The player quit, and the session agreed.
    Quit,
    /// The session ended by itself, as it does on a signal. The host learns
    /// how it went from the session.
    SessionEnded,
}

/// Why the frontend could not go on.
#[derive(Debug)]
pub enum Error {
    /// The terminal could not be set up, read, or drawn to.
    Terminal(io::Error),
    /// The session turned the greeting down.
    Rejected(Rejection),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Terminal(error) => write!(f, "the terminal failed: {error}"),
            Error::Rejected(reason) => {
                write!(f, "the session turned the connection down: {reason:?}")
            }
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Terminal(error) => Some(error),
            Error::Rejected(_) => None,
        }
    }
}

impl From<io::Error> for Error {
    fn from(error: io::Error) -> Error {
        Error::Terminal(error)
    }
}

/// Takes over the terminal and plays until the player quits or the session
/// ends. The terminal is restored before this returns, and after a panic.
///
/// # Errors
///
/// Fails when the terminal cannot be used, or the session refuses the
/// connection.
pub fn run(options: Options) -> Result<Exit, Error> {
    let Options {
        mut connect,
        save_snapshot,
        load_snapshot,
        start,
        log_dir,
    } = options;
    let colorterm = std::env::var("COLORTERM").ok();
    let mut app = App::new(Theme::new(Depth::detect(colorterm.as_deref())));
    app.start_with(start);
    if let Some(directory) = log_dir
        && let Err(error) = logging::to_file(&directory)
    {
        // The game matters more than its log.
        app.notice(format!("not logging: {error}"));
    }
    let mut screen = Screen::open()?;
    let mut files = Files {
        save_snapshot,
        load_snapshot,
    };
    let outcome = play(&mut app, &mut screen, &mut connect, &mut files);
    screen.close();
    if let Err(error) = &outcome {
        tracing::error!("{error}");
    }
    outcome
}

/// What the host does with files for the frontend.
struct Files {
    save_snapshot: SaveSnapshot,
    load_snapshot: LoadSnapshot,
}

/// The loop: draw when something changed, then wait for the next message.
fn play(
    app: &mut App,
    screen: &mut Screen,
    connect: &mut dyn FnMut() -> Connection,
    files: &mut Files,
) -> Result<Exit, Error> {
    let inbox = Inbox::new()?;
    let mut connection = open(&inbox, connect)?;
    let size = screen.terminal.size()?;
    app.resize(size.width, size.height);
    let mut changed = true;
    loop {
        if changed {
            let now = Instant::now();
            screen.terminal.draw(|frame| view::draw(app, frame, now))?;
            app.drawn(now);
        }
        let message = inbox.wait(app.next_tick(Instant::now()));
        let now = Instant::now();
        let effect = match message {
            Some(Message::Input(event)) => app.input(&event, now),
            Some(Message::InputFailed(error)) => return Err(error.into()),
            Some(Message::Server(message)) => app.server(message, now),
            Some(Message::Closed) => app.closed(),
            None => app.tick(now),
        };
        changed = effect.redraw;
        match effect.action {
            None => {}
            Some(app::Action::Send(message)) => {
                // A closed connection is reported by its receiving end.
                let _ = (connection.send)(message);
            }
            Some(app::Action::Save(text)) => {
                app.saved((files.save_snapshot)(&text));
                changed = true;
            }
            Some(app::Action::Load(path)) => {
                if let Some(message) = app.loaded((files.load_snapshot)(&path)) {
                    let _ = (connection.send)(message);
                }
                changed = true;
            }
            Some(app::Action::Reconnect) => connection = open(&inbox, connect)?,
            Some(app::Action::Exit(exit)) => return Ok(exit),
            Some(app::Action::Reject(reason)) => return Err(Error::Rejected(reason)),
        }
    }
}

/// Connects, greets, and starts forwarding what the session says. Only the
/// sending end is kept here. Dropping it disconnects.
fn open(inbox: &Inbox, connect: &mut dyn FnMut() -> Connection) -> io::Result<Sending> {
    let Connection { send, receive } = connect();
    inbox.forward(receive)?;
    let _ = send(App::greeting());
    Ok(Sending { send })
}

/// The half of a connection the loop keeps.
struct Sending {
    send: Box<dyn Fn(ClientMessage) -> bool>,
}
