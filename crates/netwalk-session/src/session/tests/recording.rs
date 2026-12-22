//! Recording games, in temporary directories.

use super::*;
use crate::runner::run;
use crate::script::load_script;
use std::fs::{self, File};
use std::path::PathBuf;
use tempfile::TempDir;

fn locations(root: &TempDir) -> Locations {
    Locations::under(root.path(), root.path(), root.path())
}

/// A session with a client in control, with the record setting as given.
fn open(root: &TempDir, record: bool) -> (Session, Peer) {
    let (inbox, _) = mpsc::channel();
    let config = Config {
        settings: Settings {
            player: "Ada".to_string(),
            record,
        },
        locations: Some(locations(root)),
        ..Config::default()
    };
    let mut session = Session::new(None, Clock::real(PlayTime::ZERO), config, inbox);
    let peer = Peer::connect(&mut session, 1);
    peer.hello(&mut session);
    (session, peer)
}

fn example(session: &mut Session, peer: &Peer) {
    let source = StartSource::Snapshot(EXAMPLE.to_string());
    peer.ask(session, start_game(100, source, true));
}

fn recording(id: u64, on: bool) -> ClientMessage {
    ClientMessage::Recording { id, on }
}

/// The recording files, oldest first.
fn files(root: &TempDir) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(locations(root).recordings_dir()) else {
        return Vec::new();
    };
    let mut files: Vec<_> = entries.map(|entry| entry.unwrap().path()).collect();
    files.sort_by_key(|path| fs::metadata(path).unwrap().modified().unwrap());
    files
}

fn only_text(root: &TempDir) -> String {
    let [file] = files(root).try_into().unwrap();
    fs::read_to_string(file).unwrap()
}

#[test]
fn recording_is_off_until_asked_for() {
    let root = tempfile::tempdir().unwrap();
    let (mut session, peer) = open(&root, false);
    example(&mut session, &peer);
    peer.ask(&mut session, rotate(1, 0, 0));

    assert_eq!(files(&root), Vec::<PathBuf>::new());
    assert!(!session.view().recording);
}

#[test]
fn turning_it_on_writes_everything_so_far_and_then_each_change() {
    let root = tempfile::tempdir().unwrap();
    let (mut session, peer) = open(&root, false);
    example(&mut session, &peer);
    wait(&mut session, 1_000);
    peer.ask(&mut session, rotate(1, 0, 0));

    let (reply, update) = peer.ask(&mut session, recording(2, true));

    assert!(matches!(reply, ServerMessage::Accepted { .. }), "{reply:?}");
    assert!(update.unwrap().recording);
    let begun = only_text(&root);
    assert!(begun.starts_with("replay 1\n"), "{begun}");
    assert!(
        begun.ends_with("end snapshot\n0:01.000 rotate 0,0 left\n"),
        "{begun}"
    );

    // Refused and empty attempts are not written.
    wait(&mut session, 500);
    peer.ask(&mut session, rotate(3, 2, 1));
    peer.ask(&mut session, act(4, protocol::Action::Resume));
    peer.ask(&mut session, recording(5, true));
    assert_eq!(only_text(&root), begun);
    peer.ask(&mut session, act(6, protocol::Action::Undo));

    assert_eq!(only_text(&root), format!("{begun}0:01.500 undo\n"));
}

#[test]
fn playing_a_recording_reproduces_the_game() {
    let root = tempfile::tempdir().unwrap();
    let (mut session, peer) = open(&root, true);
    example(&mut session, &peer);
    let mark = protocol::Action::Mark {
        x: 0,
        y: 0,
        mark: protocol::Mark::Tentative,
    };
    let actions = [
        rotate(1, 0, 0),
        act(2, mark),
        act(3, protocol::Action::Undo),
        act(4, protocol::Action::Pause),
        act(5, protocol::Action::Resume),
        rotate(6, 1, 0),
    ];
    for action in actions {
        wait(&mut session, 700);
        peer.ask(&mut session, action);
    }
    assert_eq!(status(&session), View::Won);
    let played = session.current.as_ref().unwrap().game.clone();

    let [file] = files(&root).try_into().unwrap();
    let script = load_script(&file).unwrap();
    let summary = run(&script.replay, &script.start).unwrap();

    assert_eq!(summary.status, Status::Won);
    assert_eq!(summary.moves, played.moves());
    assert_eq!(summary.elapsed, played.elapsed());
    assert_eq!(script.replay.origin(), Some(Origin::Snapshot));
}

#[test]
fn each_game_gets_its_own_file_and_off_stops_writing() {
    let root = tempfile::tempdir().unwrap();
    let (mut session, peer) = open(&root, true);
    example(&mut session, &peer);
    example(&mut session, &peer);
    assert_eq!(files(&root).len(), 2);
    let before: Vec<_> = files(&root)
        .iter()
        .map(|file| fs::read_to_string(file).unwrap())
        .collect();

    let (_, update) = peer.ask(&mut session, recording(1, false));
    peer.ask(&mut session, rotate(2, 0, 0));

    assert!(!update.unwrap().recording);
    let after: Vec<_> = files(&root)
        .iter()
        .map(|file| fs::read_to_string(file).unwrap())
        .collect();
    assert_eq!(after, before);
}

#[test]
fn a_restored_game_is_recorded_from_its_first_action() {
    let root = tempfile::tempdir().unwrap();
    let (mut session, peer) = open(&root, false);
    example(&mut session, &peer);
    peer.ask(&mut session, rotate(1, 0, 0));
    peer.ask(
        &mut session,
        ClientMessage::Quit {
            id: 2,
            discard: false,
        },
    );
    drop(session);

    let (session, _peer) = open(&root, true);

    assert!(session.view().recording);
    let text = only_text(&root);
    assert!(
        text.ends_with("0:00.000 rotate 0,0 left\n0:00.000 pause\n"),
        "{text}"
    );
}

#[test]
fn a_failed_write_stops_recording_and_the_game_goes_on() {
    let root = tempfile::tempdir().unwrap();
    let (mut session, peer) = open(&root, true);
    example(&mut session, &peer);
    // A file opened for reading refuses every write.
    let [file] = files(&root).try_into().unwrap();
    session.recording.as_mut().unwrap().file = File::open(file).unwrap();

    let (reply, update) = peer.ask(&mut session, rotate(1, 0, 0));

    assert!(matches!(reply, ServerMessage::Accepted { .. }), "{reply:?}");
    let update = update.unwrap();
    assert_eq!(update.moves, Some(1));
    assert!(!update.recording);
    assert!(update.warnings[0].contains("recording stopped"));
}

#[test]
fn recording_that_cannot_start_is_refused() {
    let root = tempfile::tempdir().unwrap();
    let (mut session, peer) = open(&root, false);
    example(&mut session, &peer);
    // A file where the directory should be.
    let directory = locations(&root).recordings_dir();
    fs::create_dir_all(directory.parent().unwrap()).unwrap();
    fs::write(&directory, "").unwrap();

    let (reply, update) = peer.ask(&mut session, recording(1, true));

    assert!(
        matches!(
            reply,
            ServerMessage::Refused {
                refusal: Refusal::Failed { .. },
                ..
            }
        ),
        "{reply:?}"
    );
    assert!(!update.unwrap().recording);
}

#[test]
fn a_session_without_files_cannot_record() {
    let (mut session, peer) = controlled();

    let (reply, _) = peer.ask(&mut session, recording(1, true));

    assert_eq!(reply, refused(1, Refusal::Unsupported));
}
