//! What waits to be delivered to one client.
//!
//! Replies queue, and none is ever replaced. State updates use a single slot
//! that holds the latest one, so a briefly stalled client misses moments
//! instead of falling behind. The type exists because the standard library
//! cannot wait on two channels at once.

use netwalk_protocol::{ServerMessage, Update};
use std::collections::VecDeque;
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};

/// The most replies that may wait. A client that lets this many pile up is
/// treated as lost.
pub(crate) const REPLY_CAPACITY: usize = 64;

#[derive(Debug, Default)]
struct State {
    replies: VecDeque<ServerMessage>,
    update: Option<Box<Update>>,
    closed: bool,
}

impl State {
    /// Replies go first, so a greeting arrives before the state does.
    fn take(&mut self) -> Option<ServerMessage> {
        self.replies
            .pop_front()
            .or_else(|| self.update.take().map(ServerMessage::Update))
    }
}

/// One client's queue of replies and latest update.
#[derive(Debug, Default)]
pub(crate) struct Outbox {
    state: Mutex<State>,
    ready: Condvar,
}

impl Outbox {
    fn lock(&self) -> MutexGuard<'_, State> {
        // Nothing can panic while the lock is held, and the state is valid at
        // every step, so a poisoned lock is still safe to use.
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Queues a reply. Returns false, without queuing it, when the queue is
    /// full. Never blocks on the client.
    #[must_use]
    pub(crate) fn reply(&self, message: ServerMessage) -> bool {
        let mut state = self.lock();
        if state.replies.len() >= REPLY_CAPACITY {
            return false;
        }
        state.replies.push_back(message);
        self.ready.notify_all();
        true
    }

    /// Offers an update, replacing any that is still unsent.
    pub(crate) fn publish(&self, update: Update) {
        self.lock().update = Some(Box::new(update));
        self.ready.notify_all();
    }

    /// Ends delivery. What is already waiting can still be taken.
    pub(crate) fn close(&self) {
        self.lock().closed = true;
        self.ready.notify_all();
    }

    pub(crate) fn is_closed(&self) -> bool {
        self.lock().closed
    }

    /// Waits for the next message. `None` once closed and empty.
    pub(crate) fn receive(&self) -> Option<ServerMessage> {
        let mut state = self.lock();
        loop {
            if let Some(message) = state.take() {
                return Some(message);
            }
            if state.closed {
                return None;
            }
            state = self
                .ready
                .wait(state)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }

    /// The next message, if one is waiting.
    #[cfg(test)]
    pub(crate) fn try_receive(&self) -> Option<ServerMessage> {
        self.lock().take()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use netwalk_protocol::Refusal;

    fn reply(id: u64) -> ServerMessage {
        ServerMessage::Refused {
            id,
            refusal: Refusal::Busy,
        }
    }

    fn update(number: u64) -> Update {
        Update {
            number,
            ..Update::default()
        }
    }

    #[test]
    fn a_newer_update_replaces_an_unsent_one_and_replies_go_first() {
        let outbox = Outbox::default();
        outbox.publish(update(1));
        assert!(outbox.reply(reply(1)));
        outbox.publish(update(2));

        assert_eq!(outbox.try_receive(), Some(reply(1)));
        assert_eq!(
            outbox.try_receive(),
            Some(ServerMessage::Update(Box::new(update(2))))
        );
        assert_eq!(outbox.try_receive(), None);
    }

    #[test]
    fn a_full_queue_turns_the_next_reply_down_and_keeps_the_rest() {
        let outbox = Outbox::default();
        for id in 0..REPLY_CAPACITY as u64 {
            assert!(outbox.reply(reply(id)));
        }

        assert!(!outbox.reply(reply(999)));
        assert_eq!(outbox.try_receive(), Some(reply(0)));
    }

    #[test]
    fn closing_wakes_a_waiting_receiver_after_it_drains() {
        let outbox = std::sync::Arc::new(Outbox::default());
        let receiver = std::sync::Arc::clone(&outbox);
        let thread = std::thread::spawn(move || {
            let first = receiver.receive();
            (first, receiver.receive())
        });
        assert!(outbox.reply(reply(1)));
        outbox.close();

        assert_eq!(thread.join().unwrap(), (Some(reply(1)), None));
    }
}
