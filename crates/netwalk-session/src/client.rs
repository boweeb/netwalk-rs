//! The two ends an embedded client holds: one to send requests, and one to
//! wait for what the session says. Dropping either disconnects the client.

use crate::outbox::Outbox;
use crate::session::Message;
use netwalk_protocol::{ClientMessage, ServerMessage};
use std::fmt;
use std::sync::Arc;
use std::sync::mpsc::Sender;

/// Which connection a message belongs to.
pub(crate) type ConnectionId = u64;

/// The connection is over: the session ended, or it dropped this client.
/// Connect again to go on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Disconnected;

impl fmt::Display for Disconnected {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "the connection to the session is closed")
    }
}

impl std::error::Error for Disconnected {}

/// Sends a client's messages to the session.
#[derive(Debug)]
pub struct ClientSender {
    pub(crate) id: ConnectionId,
    pub(crate) inbox: Sender<Message>,
    pub(crate) outbox: Arc<Outbox>,
}

impl ClientSender {
    /// Sends one message. The reply arrives at the receiver.
    ///
    /// # Errors
    ///
    /// Fails when the connection is closed.
    pub fn send(&self, message: ClientMessage) -> Result<(), Disconnected> {
        if self.outbox.is_closed() {
            return Err(Disconnected);
        }
        self.inbox
            .send(Message::Client {
                id: self.id,
                message,
            })
            .map_err(|_| Disconnected)
    }
}

impl Drop for ClientSender {
    fn drop(&mut self) {
        // The session may be gone already, and then there is nothing to tell.
        let _ = self.inbox.send(Message::Disconnect { id: self.id });
    }
}

/// Waits for the session's messages.
#[derive(Debug)]
pub struct ClientReceiver {
    pub(crate) id: ConnectionId,
    pub(crate) inbox: Sender<Message>,
    pub(crate) outbox: Arc<Outbox>,
}

impl ClientReceiver {
    /// Waits for the next message. `None` when the connection is over.
    #[must_use]
    pub fn receive(&self) -> Option<ServerMessage> {
        self.outbox.receive()
    }
}

impl Drop for ClientReceiver {
    fn drop(&mut self) {
        let _ = self.inbox.send(Message::Disconnect { id: self.id });
    }
}
