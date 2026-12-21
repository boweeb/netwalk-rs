//! The session driven directly, without its thread, so that every test is
//! deterministic.

use super::*;
use crate::outbox::REPLY_CAPACITY;
use netwalk_protocol::{self as protocol, Event, Status as View};

/// The PRD's example position, two turns from solved.
const EXAMPLE: &str = "\
snapshot 1
wrap no
server 1,1
moves 0
time 0:00.000
par 2
board
  ╷┘╷
  ┌┼┘
  ╵└╴
locked 2,1
tentative 0,2
";

/// A client of a session under test.
struct Peer {
    id: ConnectionId,
    outbox: Arc<Outbox>,
}

impl Peer {
    fn connect(session: &mut Session, id: ConnectionId) -> Peer {
        let outbox = Arc::new(Outbox::default());
        session.handle(Message::Connect {
            id,
            client: Client {
                outbox: Arc::clone(&outbox),
                greeted: false,
            },
        });
        Peer { id, outbox }
    }

    fn say(&self, session: &mut Session, message: ClientMessage) {
        session.handle(Message::Client {
            id: self.id,
            message,
        });
    }

    fn hello(&self, session: &mut Session) {
        self.say(
            session,
            ClientMessage::Hello {
                protocol: PROTOCOL_VERSION,
                role: Role::Interactive,
            },
        );
    }

    /// Everything waiting, replies first.
    fn take(&self) -> Vec<ServerMessage> {
        std::iter::from_fn(|| self.outbox.try_receive()).collect()
    }

    /// Sends a request and returns its reply and any newer update.
    fn ask(
        &self,
        session: &mut Session,
        request: ClientMessage,
    ) -> (ServerMessage, Option<Update>) {
        self.take();
        self.say(session, request);
        let mut messages = self.take().into_iter();
        let reply = messages.next().unwrap();
        let update = messages.next().map(|message| match message {
            ServerMessage::Update(update) => *update,
            other => panic!("expected an update, got {other:?}"),
        });
        (reply, update)
    }
}

fn session_with(clock: Clock) -> Session {
    let start = Snapshot::parse(EXAMPLE).unwrap();
    let current = Current::from_snapshot(start.into_game().unwrap(), &start);
    Session::new(Some(current), clock)
}

/// A real clock, whose instants the tests choose.
fn session() -> Session {
    session_with(Clock::real(PlayTime::ZERO))
}

/// Lets time pass, without waiting for it.
fn wait(session: &mut Session, millis: u64) {
    session.tick(session.now + Duration::from_millis(millis));
}

/// A session with one client in control.
fn controlled() -> (Session, Peer) {
    let mut session = session();
    let peer = Peer::connect(&mut session, 1);
    peer.hello(&mut session);
    (session, peer)
}

fn act(id: u64, action: protocol::Action) -> ClientMessage {
    ClientMessage::Action { id, action }
}

fn rotate(id: u64, x: u8, y: u8) -> ClientMessage {
    act(
        id,
        protocol::Action::Rotate {
            x,
            y,
            turn: protocol::Turn::Left,
        },
    )
}

fn rejection(messages: &[ServerMessage]) -> Option<Rejection> {
    match messages {
        [ServerMessage::Rejected { reason, .. }] => Some(*reason),
        _ => None,
    }
}

fn status(session: &Session) -> View {
    session.view().status
}

#[test]
fn a_greeting_is_welcomed_and_followed_by_the_state() {
    let (_session, peer) = controlled();

    let messages = peer.take();

    assert!(matches!(
        messages.as_slice(),
        [ServerMessage::Welcome { .. }, ServerMessage::Update(update)]
            if update.status == View::Playing && update.par == Some(2)
    ));
}

#[test]
fn control_is_granted_to_one_client_at_a_time() {
    let (mut session, first) = controlled();
    let second = Peer::connect(&mut session, 2);

    second.hello(&mut session);

    assert_eq!(rejection(&second.take()), Some(Rejection::ControlTaken));
    assert!(second.outbox.is_closed());
    // The first client is unaffected.
    assert_eq!(status(&session), View::Playing);
    assert!(matches!(
        first.ask(&mut session, rotate(1, 0, 0)).0,
        ServerMessage::Accepted { .. }
    ));
}

#[test]
fn a_bad_greeting_gets_only_the_reason() {
    for (message, reason) in [
        (
            ClientMessage::Hello {
                protocol: PROTOCOL_VERSION + 1,
                role: Role::Interactive,
            },
            Rejection::UnsupportedProtocol,
        ),
        (
            ClientMessage::Hello {
                protocol: PROTOCOL_VERSION,
                role: Role::Observer,
            },
            Rejection::UnsupportedRole,
        ),
        (rotate(1, 0, 0), Rejection::GreetingExpected),
    ] {
        let mut session = session();
        let peer = Peer::connect(&mut session, 1);

        peer.say(&mut session, message);

        assert_eq!(rejection(&peer.take()), Some(reason));
        assert!(peer.outbox.is_closed());
        assert_eq!(session.controller, None);
        assert_eq!(session.view().moves, Some(0), "nothing was carried out");
    }
}

#[test]
fn a_second_greeting_drops_the_client_and_pauses() {
    let (mut session, peer) = controlled();
    peer.take();

    peer.hello(&mut session);

    assert_eq!(rejection(&peer.take()), Some(Rejection::GreetingExpected));
    assert_eq!(status(&session), View::Paused);
}

#[test]
fn losing_the_client_pauses_the_game() {
    let (mut session, peer) = controlled();

    session.handle(Message::Disconnect { id: peer.id });

    assert_eq!(status(&session), View::Paused);
    assert!(peer.outbox.is_closed());
}

#[test]
fn a_disconnected_client_can_connect_again_and_take_control() {
    let (mut session, first) = controlled();
    session.handle(Message::Disconnect { id: first.id });

    let second = Peer::connect(&mut session, 2);
    second.hello(&mut session);

    assert_eq!(session.controller, Some(2));
    let (reply, update) = second.ask(&mut session, act(1, protocol::Action::Resume));
    assert!(matches!(reply, ServerMessage::Accepted { .. }));
    assert_eq!(update.unwrap().status, View::Playing);
}

#[test]
fn filling_the_reply_queue_loses_the_client_and_pauses() {
    let (mut session, peer) = controlled();
    peer.take();

    for id in 0..=REPLY_CAPACITY as u64 {
        peer.say(&mut session, ClientMessage::Snapshot { id });
    }

    assert_eq!(session.controller, None);
    assert_eq!(status(&session), View::Paused);
    assert!(peer.outbox.is_closed());
    // The replies that fit are still there, and the closed connection tells
    // the client that the last one is missing.
    let replies = peer
        .take()
        .into_iter()
        .filter(|message| matches!(message, ServerMessage::Accepted { .. }))
        .count();
    assert_eq!(replies, REPLY_CAPACITY);
}

#[test]
fn unsent_updates_are_replaced_and_replies_are_kept() {
    let (mut session, peer) = controlled();
    peer.take();

    peer.say(&mut session, rotate(1, 0, 0));
    peer.say(&mut session, act(2, protocol::Action::Undo));

    let messages = peer.take();
    assert!(
        matches!(
            messages.as_slice(),
            [
                ServerMessage::Accepted { id: 1, .. },
                ServerMessage::Accepted { id: 2, .. },
                ServerMessage::Update(update),
            ] if update.moves == Some(0)
        ),
        "{messages:?}"
    );
}

#[test]
fn a_reply_names_the_first_update_with_its_effect() {
    let (mut session, peer) = controlled();

    let (reply, update) = peer.ask(&mut session, rotate(1, 0, 0));

    let update = update.unwrap();
    assert_eq!(update.moves, Some(1));
    assert_eq!(
        reply,
        ServerMessage::Accepted {
            id: 1,
            update: update.number,
            payload: Some(Payload::Events(vec![Event::Rotated { x: 0, y: 0 }])),
        }
    );
}

#[test]
fn a_request_that_changes_nothing_publishes_nothing() {
    let (mut session, peer) = controlled();
    let number = session.number;

    let (reply, update) = peer.ask(&mut session, act(1, protocol::Action::Resume));

    assert_eq!(update, None);
    assert_eq!(
        reply,
        ServerMessage::Accepted {
            id: 1,
            update: number,
            payload: Some(Payload::Events(Vec::new())),
        }
    );
}

#[test]
fn updates_omit_the_board_while_paused() {
    let (mut session, peer) = controlled();

    let (_, update) = peer.ask(&mut session, act(1, protocol::Action::Pause));

    let update = update.unwrap();
    assert_eq!(update.status, View::Paused);
    assert_eq!(update.board, None);
    assert_eq!(update.moves, Some(0));
}

#[test]
fn the_board_is_three_layers_of_rows() {
    let (session, _peer) = controlled();

    let board = session.view().board.unwrap();

    assert_eq!(board.pieces, ["╷┘╷", "┌┼┘", "╵└╴"]);
    assert_eq!(board.marks, ["...", "..L", "?.."]);
    // The two cells that the PRD's example lists as not live.
    assert_eq!(board.live, ["..#", "###", "###"]);
}

#[test]
fn the_snapshot_request_returns_the_text_unless_the_board_is_hidden() {
    let (mut session, peer) = controlled();

    let (reply, _) = peer.ask(&mut session, ClientMessage::Snapshot { id: 1 });
    let ServerMessage::Accepted {
        payload: Some(Payload::Snapshot(text)),
        ..
    } = reply
    else {
        panic!("expected a snapshot, got {reply:?}");
    };
    assert_eq!(Snapshot::parse(&text), Snapshot::parse(EXAMPLE));

    peer.ask(&mut session, act(2, protocol::Action::Pause));
    let (reply, _) = peer.ask(&mut session, ClientMessage::Snapshot { id: 3 });
    assert_eq!(
        reply,
        ServerMessage::Refused {
            id: 3,
            refusal: Refusal::BoardHidden
        }
    );
}

#[test]
fn a_snapshot_records_the_time_at_which_it_is_taken() {
    let (mut session, peer) = controlled();
    wait(&mut session, 90_000);

    let (reply, _) = peer.ask(&mut session, ClientMessage::Snapshot { id: 1 });

    let ServerMessage::Accepted {
        payload: Some(Payload::Snapshot(text)),
        ..
    } = reply
    else {
        panic!("expected a snapshot, got {reply:?}");
    };
    assert_eq!(
        Snapshot::parse(&text).unwrap().elapsed(),
        PlayTime::from_millis(90_000)
    );
}

#[test]
fn requests_without_a_game_are_refused() {
    let mut session = Session::new(None, Clock::real(PlayTime::ZERO));
    let peer = Peer::connect(&mut session, 1);
    peer.hello(&mut session);

    for request in [rotate(1, 0, 0), ClientMessage::Snapshot { id: 1 }] {
        let (reply, _) = peer.ask(&mut session, request);
        assert_eq!(
            reply,
            ServerMessage::Refused {
                id: 1,
                refusal: Refusal::NoGame
            }
        );
    }
    assert_eq!(status(&session), View::NoGame);
}

#[test]
fn a_refused_action_publishes_nothing() {
    let (mut session, peer) = controlled();

    let (reply, update) = peer.ask(&mut session, rotate(1, 2, 1));

    assert_eq!(update, None);
    assert_eq!(
        reply,
        ServerMessage::Refused {
            id: 1,
            refusal: Refusal::Locked { x: 2, y: 1 }
        }
    );
}

#[test]
fn a_won_game_reports_its_result() {
    let (mut session, peer) = controlled();

    peer.ask(&mut session, rotate(1, 0, 0));
    let (_, update) = peer.ask(&mut session, rotate(2, 1, 0));

    let update = update.unwrap();
    assert_eq!(update.status, View::Won);
    let result = update.result.unwrap();
    assert_eq!(result.efficiency_thousandths, Some(1000));
    assert!(result.score.is_some());
}

#[test]
fn a_snapshot_loaded_already_solved_has_no_score() {
    let solved = EXAMPLE.replace("╷┘╷", "╶┐╷").replace("moves 0", "moves 5");
    let start = Snapshot::parse(&solved).unwrap();
    let mut session = session();
    session.current = Some(Current::from_snapshot(start.into_game().unwrap(), &start));

    let view = session.view();

    assert_eq!(view.status, View::Won);
    assert_eq!(view.result.unwrap().score, None);
}

#[test]
fn dropping_the_handle_ends_the_session() {
    let start = Snapshot::parse(EXAMPLE).unwrap();
    let handle = SessionHandle::playback(start.into_game().unwrap(), &start).unwrap();
    let (_sender, receiver) = handle.connect();

    drop(handle);

    assert_eq!(receiver.receive(), None);
}

#[test]
fn a_repeated_id_after_reconnecting_is_not_recognized() {
    let (mut session, first) = controlled();
    first.ask(&mut session, rotate(7, 0, 0));
    session.handle(Message::Disconnect { id: first.id });
    let second = Peer::connect(&mut session, 2);
    second.hello(&mut session);

    // The new connection learns from the update that the move took effect,
    // and its id 7 is a new request, carried out on its own merits.
    let messages = second.take();
    assert!(matches!(
        messages.last(),
        Some(ServerMessage::Update(update)) if update.moves == Some(1)
    ));
    second.ask(&mut session, act(1, protocol::Action::Resume));
    let (reply, update) = second.ask(&mut session, rotate(7, 0, 0));
    assert!(matches!(reply, ServerMessage::Accepted { id: 7, .. }));
    assert_eq!(update.unwrap().moves, Some(2));
}

#[test]
fn quitting_ends_the_session_after_its_reply() {
    let (mut session, peer) = controlled();

    let (reply, _) = peer.ask(
        &mut session,
        ClientMessage::Quit {
            id: 1,
            discard: false,
        },
    );

    assert!(matches!(reply, ServerMessage::Accepted { id: 1, .. }));
    assert!(session.quit);
}

#[test]
fn dropping_the_session_closes_every_connection() {
    let (session, peer) = controlled();

    drop(session);

    assert!(peer.outbox.is_closed());
}

#[test]
fn the_clock_runs_while_playing_and_stops_while_paused() {
    let (mut session, peer) = controlled();
    wait(&mut session, 1_500);
    assert_eq!(session.view().elapsed_ms, Some(1_500));
    assert!(session.view().clock_running);

    let (_, update) = peer.ask(&mut session, act(1, protocol::Action::Pause));
    let update = update.unwrap();
    assert_eq!(
        (update.elapsed_ms, update.clock_running),
        (Some(1_500), false)
    );
    wait(&mut session, 60_000);
    assert_eq!(session.view().elapsed_ms, Some(1_500));

    peer.ask(&mut session, act(2, protocol::Action::Resume));
    wait(&mut session, 250);
    assert_eq!(session.view().elapsed_ms, Some(1_750));
}

#[test]
fn the_clock_stops_at_a_win() {
    let (mut session, peer) = controlled();
    wait(&mut session, 1_000);
    peer.ask(&mut session, rotate(1, 0, 0));
    wait(&mut session, 1_000);
    peer.ask(&mut session, rotate(2, 1, 0));

    wait(&mut session, 60_000);

    let update = session.view();
    assert_eq!(update.status, View::Won);
    assert_eq!(
        (update.elapsed_ms, update.clock_running),
        (Some(2_000), false)
    );
}

#[test]
fn losing_the_client_stops_the_clock() {
    let (mut session, peer) = controlled();
    wait(&mut session, 500);

    session.handle(Message::Disconnect { id: peer.id });
    wait(&mut session, 60_000);

    assert_eq!(session.view().elapsed_ms, Some(500));
    assert!(!session.view().clock_running);
}

#[test]
fn a_supplied_clock_is_never_running() {
    let mut session = session_with(Clock::supplied(PlayTime::ZERO));
    let peer = Peer::connect(&mut session, 1);
    peer.hello(&mut session);

    wait(&mut session, 5_000);

    assert_eq!(session.view().status, View::Playing);
    assert!(!session.view().clock_running);
    assert_eq!(session.view().elapsed_ms, Some(0));
}

#[test]
fn an_idle_state_is_published_once_per_second() {
    let (mut session, peer) = controlled();
    let number = session.number;
    peer.take();

    wait(&mut session, 999);
    assert_eq!(peer.take(), []);

    wait(&mut session, 1);
    assert!(matches!(
        peer.take().as_slice(),
        [ServerMessage::Update(update)]
            if update.number == number + 1 && update.elapsed_ms == Some(1_000)
    ));

    wait(&mut session, 999);
    assert_eq!(peer.take(), []);
}

/// The same path an embedded frontend takes, through the thread.
#[test]
fn a_client_of_a_running_session_is_served_and_then_closed() {
    let handle = start().unwrap();
    let (sender, receiver) = handle.connect();
    sender
        .send(ClientMessage::Hello {
            protocol: PROTOCOL_VERSION,
            role: Role::Interactive,
        })
        .unwrap();
    assert!(matches!(
        receiver.receive(),
        Some(ServerMessage::Welcome { .. })
    ));
    assert!(matches!(receiver.receive(), Some(ServerMessage::Update(_))));
    sender
        .send(ClientMessage::Quit {
            id: 1,
            discard: false,
        })
        .unwrap();
    assert!(matches!(
        receiver.receive(),
        Some(ServerMessage::Accepted { id: 1, .. })
    ));
    assert_eq!(receiver.receive(), None);

    // The thread is ending or gone, so a new connection is closed at once.
    let (late, late_receiver) = handle.connect();
    assert_eq!(handle.shutdown(), Ok(()));
    assert_eq!(late_receiver.receive(), None);
    assert_eq!(
        late.send(ClientMessage::Cancel { id: 2 }),
        Err(crate::client::Disconnected)
    );
}
