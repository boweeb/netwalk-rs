//! Suspending and restoring, in temporary directories.

use super::*;
use std::fs;
use std::path::{Path, PathBuf};
use tempfile::TempDir;

fn locations(root: &Path) -> Locations {
    Locations::under(
        &root.join("config"),
        &root.join("data"),
        &root.join("state"),
    )
}

fn saved_file(root: &TempDir) -> PathBuf {
    locations(root.path()).suspended_file()
}

/// A session keeping its files under this directory, with a client in control.
fn open(root: &TempDir) -> (Session, Peer, Receiver<Message>) {
    let (inbox, reports) = mpsc::channel();
    let config = Config {
        locations: Some(locations(root.path())),
        ..Config::default()
    };
    let mut session = Session::new(None, Clock::real(PlayTime::ZERO), config, inbox);
    session.seed = || Ok(4);
    let peer = Peer::connect(&mut session, 1);
    peer.hello(&mut session);
    (session, peer, reports)
}

fn example(session: &mut Session, peer: &Peer) {
    let source = StartSource::Snapshot(EXAMPLE.to_string());
    peer.ask(session, start_game(100, source, true));
}

fn quit(id: u64, discard: bool) -> ClientMessage {
    ClientMessage::Quit { id, discard }
}

fn accepted(reply: &ServerMessage) -> bool {
    matches!(reply, ServerMessage::Accepted { .. })
}

fn current(session: &Session) -> &Current {
    session.current.as_ref().unwrap()
}

#[test]
fn a_quit_game_comes_back_whole_and_paused() {
    let root = tempfile::tempdir().unwrap();
    let (mut session, peer, reports) = open(&root);
    peer.say(&mut session, newbie(1, false));
    finish_generation(&mut session, &reports);
    let cells: Vec<_> = current(&session).game.board().positions().collect();
    for (id, pos) in (2..).zip(&cells[..3]) {
        wait(&mut session, 1_000);
        peer.ask(&mut session, rotate(id, pos.col, pos.row));
    }
    let mark = protocol::Action::Mark {
        x: cells[4].col,
        y: cells[4].row,
        mark: protocol::Mark::Locked,
    };
    peer.ask(&mut session, act(5, mark));
    wait(&mut session, 2_500);
    let before = current(&session).game.clone();
    let identity = (
        current(&session).par,
        current(&session).puzzle.clone(),
        current(&session).level.clone(),
    );

    let (reply, _) = peer.ask(&mut session, quit(6, false));
    assert!(accepted(&reply), "{reply:?}");
    drop(session);
    let (mut session, peer, _reports) = open(&root);

    let restored = current(&session);
    assert_eq!(restored.game.status(), Status::Paused);
    assert_eq!(restored.game.board(), before.board());
    assert_eq!(restored.game.moves(), before.moves());
    assert_eq!(restored.game.elapsed(), PlayTime::from_millis(5_500));
    for pos in cells {
        assert_eq!(restored.game.annotation_at(pos), before.annotation_at(pos));
    }
    assert_eq!(
        (
            restored.par,
            restored.puzzle.clone(),
            restored.level.clone()
        ),
        identity
    );
    assert_eq!(restored.origin, Origin::Puzzle);
    assert_eq!(session.view().warnings, Vec::<String>::new());
    // Time does not pass until the player resumes, and undo still works.
    wait(&mut session, 9_000);
    assert_eq!(session.view().elapsed_ms, Some(5_500));
    peer.ask(&mut session, act(1, protocol::Action::Resume));
    for id in 2..6 {
        let (reply, _) = peer.ask(&mut session, act(id, protocol::Action::Undo));
        assert!(accepted(&reply), "{reply:?}");
    }
    assert_eq!(
        current(&session).game.board(),
        current(&session).start.board()
    );
    assert_eq!(current(&session).game.moves(), 0);
}

#[test]
fn a_game_from_a_snapshot_stays_one() {
    let root = tempfile::tempdir().unwrap();
    let (mut session, peer, _reports) = open(&root);
    example(&mut session, &peer);
    peer.ask(&mut session, quit(1, false));
    drop(session);

    let (session, ..) = open(&root);

    assert_eq!(current(&session).origin, Origin::Snapshot);
    assert_eq!(current(&session).par, Some(2));
}

#[test]
fn a_code_from_another_generator_is_still_restored() {
    let root = tempfile::tempdir().unwrap();
    let code = netwalk_core::PuzzleCode::new(*netwalk_core::builtin_levels()[0].rules(), 4)
        .with_generator(netwalk_core::GENERATOR_VERSION + 1)
        .to_string();
    let (mut session, peer, _reports) = open(&root);
    let source = StartSource::Snapshot(format!("{EXAMPLE}puzzle {code}\n"));
    peer.ask(&mut session, start_game(1, source, false));
    peer.ask(&mut session, quit(2, false));
    drop(session);

    let (session, ..) = open(&root);

    assert_eq!(current(&session).puzzle, Some(code));
}

#[test]
fn only_the_first_session_holds_the_slot() {
    let root = tempfile::tempdir().unwrap();
    let (mut first, peer, _reports) = open(&root);
    example(&mut first, &peer);
    peer.ask(&mut first, quit(1, false));
    drop(first);
    let (holder, ..) = open(&root);
    let saved = fs::read_to_string(saved_file(&root)).unwrap();

    let (mut second, peer, _reports) = open(&root);

    assert_eq!(
        status(&second),
        View::NoGame,
        "the game is not its to restore"
    );
    let warnings = second.view().warnings;
    assert!(warnings[0].contains("another session"), "{warnings:?}");
    // It can play, but cannot suspend, and leaves the other's save alone.
    example(&mut second, &peer);
    let (reply, _) = peer.ask(&mut second, quit(2, false));
    assert!(
        matches!(
            &reply,
            ServerMessage::Refused {
                refusal: Refusal::Failed { message },
                ..
            } if message.contains("another session")
        ),
        "{reply:?}"
    );
    assert!(!second.quit);
    assert_eq!(fs::read_to_string(saved_file(&root)).unwrap(), saved);
    let (reply, _) = peer.ask(&mut second, quit(3, true));
    assert!(accepted(&reply), "{reply:?}");
    assert_eq!(fs::read_to_string(saved_file(&root)).unwrap(), saved);
    drop(holder);
}

/// A directory where the file should be makes writing it fail.
fn block_saving(root: &TempDir) {
    fs::create_dir_all(saved_file(root).join("in-the-way")).unwrap();
}

#[test]
fn a_quit_that_cannot_save_is_refused_and_a_signal_reports_it() {
    let root = tempfile::tempdir().unwrap();
    let (mut session, peer, _reports) = open(&root);
    example(&mut session, &peer);
    block_saving(&root);
    peer.say(&mut session, newbie(1, true));
    peer.take();

    let (reply, _) = peer.ask(&mut session, quit(2, false));

    assert!(
        matches!(
            reply,
            ServerMessage::Refused {
                id: 2,
                refusal: Refusal::Failed { .. }
            }
        ),
        "{reply:?}"
    );
    assert!(!session.quit);
    assert_eq!(status(&session), View::Generating, "it continues");

    session.handle(Message::Shutdown);

    assert!(session.quit);
    let why = session.unsaved.unwrap();
    assert!(why.contains("cannot save"), "{why}");
}

#[test]
fn a_discarding_quit_keeps_an_earlier_save() {
    let root = tempfile::tempdir().unwrap();
    let (mut session, peer, _reports) = open(&root);
    example(&mut session, &peer);
    peer.ask(&mut session, quit(1, false));
    drop(session);
    let saved = fs::read_to_string(saved_file(&root)).unwrap();
    let (mut session, peer, _reports) = open(&root);
    peer.ask(&mut session, act(1, protocol::Action::Resume));
    peer.ask(&mut session, rotate(2, 0, 0));

    let (reply, _) = peer.ask(&mut session, quit(3, true));

    assert!(accepted(&reply), "{reply:?}");
    assert_eq!(fs::read_to_string(saved_file(&root)).unwrap(), saved);
}

#[test]
fn a_shutdown_during_generation_saves_the_previous_game() {
    for message in [
        Message::Shutdown,
        Message::Client {
            id: 1,
            message: quit(2, false),
        },
    ] {
        let root = tempfile::tempdir().unwrap();
        let (mut session, peer, _reports) = open(&root);
        example(&mut session, &peer);
        peer.ask(&mut session, rotate(1, 0, 0));
        peer.say(&mut session, newbie(2, true));
        peer.take();

        session.handle(message);

        assert!(session.quit);
        assert_eq!(session.unsaved, None);
        assert!(matches!(
            peer.take().first(),
            Some(ServerMessage::Refused {
                id: 2,
                refusal: Refusal::Canceled
            })
        ));
        drop(session);
        let (session, ..) = open(&root);
        assert_eq!(current(&session).game.moves(), 1);
    }
}

#[test]
fn a_file_that_cannot_be_restored_is_set_aside() {
    let root = tempfile::tempdir().unwrap();
    let file = saved_file(&root);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    let other_rules = format!("replay 1\nrules 99\nstart snapshot\n{EXAMPLE}end snapshot\n");
    let impossible =
        format!("replay 1\nstart snapshot\n{EXAMPLE}end snapshot\n0:01.000 rotate 2,1 left\n");
    let cases = ["nonsense\n", &other_rules, &impossible];

    for (number, text) in (1..).zip(cases) {
        fs::write(&file, text).unwrap();

        let (session, ..) = open(&root);

        assert_eq!(status(&session), View::NoGame);
        let warnings = session.view().warnings;
        assert!(warnings[0].contains("set aside"), "{warnings:?}");
        assert!(!file.exists());
        let aside = file.with_file_name(format!("suspended.replay.bad-{number}"));
        assert_eq!(fs::read_to_string(aside).unwrap(), text);
    }
}

#[test]
fn the_save_is_deleted_once_won_or_replaced() {
    for won in [true, false] {
        let root = tempfile::tempdir().unwrap();
        let (mut session, peer, _reports) = open(&root);
        example(&mut session, &peer);
        peer.ask(&mut session, quit(1, false));
        drop(session);
        let (mut session, peer, _reports) = open(&root);
        assert!(saved_file(&root).exists(), "restoring keeps it");

        if won {
            peer.ask(&mut session, act(1, protocol::Action::Resume));
            peer.ask(&mut session, rotate(2, 0, 0));
            peer.ask(&mut session, rotate(3, 1, 0));
            assert_eq!(status(&session), View::Won);
        } else {
            example(&mut session, &peer);
        }

        assert!(!saved_file(&root).exists());
        // A won game is not saved again.
        if won {
            peer.ask(&mut session, quit(4, false));
            assert!(!saved_file(&root).exists());
        }
    }
}

#[test]
fn a_session_without_files_quits_without_saving() {
    let (mut session, peer) = controlled();

    let (reply, _) = peer.ask(&mut session, quit(1, false));

    assert!(accepted(&reply), "{reply:?}");
}

/// The thread saves when it is shut down, and says when it cannot.
#[test]
fn shutting_down_a_running_session_saves_the_game() {
    for blocked in [false, true] {
        let root = tempfile::tempdir().unwrap();
        let handle = start(Config {
            locations: Some(locations(root.path())),
            ..Config::default()
        })
        .unwrap();
        let (sender, receiver) = handle.connect();
        sender
            .send(ClientMessage::Hello {
                protocol: PROTOCOL_VERSION,
                role: Role::Interactive,
            })
            .unwrap();
        let source = StartSource::Snapshot(EXAMPLE.to_string());
        sender.send(start_game(1, source, false)).unwrap();
        while !matches!(
            receiver.receive().unwrap(),
            ServerMessage::Accepted { id: 1, .. }
        ) {}
        if blocked {
            block_saving(&root);
        }

        let result = handle.shutdown();

        if blocked {
            assert!(
                matches!(result, Err(ShutdownError::NotSaved(_))),
                "{result:?}"
            );
        } else {
            assert_eq!(result, Ok(()));
            assert!(saved_file(&root).is_file());
        }
    }
}
