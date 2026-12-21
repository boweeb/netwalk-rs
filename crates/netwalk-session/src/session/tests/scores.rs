//! Ranking won games, in temporary directories.

use super::*;
use netwalk_core::{PuzzleCode, Turn, builtin_levels, parse_levels, solve};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use tempfile::TempDir;

fn locations(root: &TempDir) -> Locations {
    Locations::under(root.path(), root.path(), root.path())
}

/// A session with a client in control, offering these levels.
fn open(root: &TempDir, levels: Levels) -> (Session, Peer, Receiver<Message>) {
    let (inbox, reports) = mpsc::channel();
    let config = Config {
        levels,
        settings: Settings {
            player: "Ada".to_string(),
            record: false,
        },
        locations: Some(locations(root)),
    };
    let mut session = Session::new(None, Clock::real(PlayTime::ZERO), config, inbox);
    session.seed = || Ok(4);
    let peer = Peer::connect(&mut session, 1);
    peer.hello(&mut session);
    (session, peer, reports)
}

/// Rotates the current puzzle into its solution.
fn win(session: &mut Session, peer: &Peer) {
    let board = session.current.as_ref().unwrap().game.board().clone();
    let netwalk_core::Outcome::Unique(solution) = solve(&board, Limits::CURRENT.solver_steps)
    else {
        panic!("these levels make unique puzzles");
    };
    let mut id = 1000;
    for pos in board.positions() {
        let Some(mut piece) = board.piece_at(pos) else {
            continue;
        };
        let wanted = solution.board().piece_at(pos).unwrap();
        while piece != wanted {
            wait(session, 1_000);
            id += 1;
            peer.ask(session, rotate(id, pos.col, pos.row));
            piece = piece.rotated(Turn::CounterClockwise);
        }
    }
    assert_eq!(status(session), View::Won);
}

fn play(source: StartSource, levels: Levels, root: &TempDir) -> (Session, Peer) {
    let (mut session, peer, reports) = open(root, levels);
    let generates = !matches!(source, StartSource::Snapshot(_));
    peer.say(&mut session, start_game(1, source, true));
    if generates {
        finish_generation(&mut session, &reports);
    }
    win(&mut session, &peer);
    (session, peer)
}

fn scores(id: u64, level: &str) -> ClientMessage {
    ClientMessage::Scores {
        id,
        level: level.to_string(),
    }
}

fn table(session: &mut Session, peer: &Peer, level: &str) -> Vec<protocol::ScoreEntry> {
    match peer.ask(session, scores(1, level)).0 {
        ServerMessage::Accepted {
            payload: Some(Payload::Scores(entries)),
            ..
        } => entries,
        other => panic!("expected scores, got {other:?}"),
    }
}

fn rank(session: &Session) -> Option<u32> {
    session.view().result.unwrap().rank
}

#[test]
fn a_won_puzzle_is_ranked_and_listed() {
    let root = tempfile::tempdir().unwrap();
    let source = StartSource::Level("newbie".to_string());

    let (mut session, peer) = play(source, Levels::default(), &root);

    assert_eq!(rank(&session), Some(1));
    let view = session.view();
    let entries = table(&mut session, &peer, "newbie");
    let [entry] = entries.as_slice() else {
        panic!("expected one entry, got {entries:?}");
    };
    assert_eq!(entry.name, "Ada");
    assert_eq!(Some(entry.score), view.result.unwrap().score);
    assert_eq!(Some(entry.time_ms), view.elapsed_ms);
    assert_eq!(Some(entry.moves), view.moves);
    assert_eq!(Some(entry.par), view.par);
    assert_eq!(Some(&entry.puzzle), view.puzzle.as_ref());
    assert_eq!(entry.date.len(), "2026-01-01".len());
}

#[test]
fn a_snapshot_is_never_ranked() {
    let root = tempfile::tempdir().unwrap();
    let rules = *builtin_levels()[0].rules();
    let puzzle = netwalk_core::generate(&rules, 4, &Limits::CURRENT).unwrap();
    let source = StartSource::Snapshot(puzzle.snapshot().to_string());

    let (session, _peer) = play(source, Levels::default(), &root);

    assert!(session.view().result.unwrap().score.is_some());
    assert_eq!(rank(&session), None);
    assert!(!locations(&root).scores_file().exists());
}

/// Two custom levels with the same rules.
fn twins() -> Levels {
    let text = "[[level]]\nid = \"first\"\nname = \"F\"\nwidth = 4\nheight = 4\n\
                [[level]]\nid = \"second\"\nname = \"S\"\nwidth = 4\nheight = 4\n";
    let mut levels = Levels::default();
    levels
        .levels
        .extend(parse_levels(text, &[]).unwrap().levels);
    levels
}

#[test]
fn a_puzzle_code_counts_toward_the_first_matching_level() {
    let root = tempfile::tempdir().unwrap();
    let levels = twins();
    let code = PuzzleCode::new(*levels.levels[3].rules(), 4).to_string();

    let (mut session, peer) = play(StartSource::Puzzle(code), levels.clone(), &root);

    assert_eq!(table(&mut session, &peer, "first").len(), 1);
    assert_eq!(table(&mut session, &peer, "second"), []);
    drop(session);

    // Choosing a level puts the game there, whatever else matches.
    let source = StartSource::Level("second".to_string());
    let (mut session, peer) = play(source, levels, &root);

    assert_eq!(table(&mut session, &peer, "second").len(), 1);
}

#[test]
fn a_puzzle_code_matching_no_level_is_scored_but_not_ranked() {
    let root = tempfile::tempdir().unwrap();
    let code = PuzzleCode::new(netwalk_core::LevelRules::new(4, 4).unwrap(), 4).to_string();

    let (session, _peer) = play(StartSource::Puzzle(code), Levels::default(), &root);

    assert!(session.view().result.unwrap().score.is_some());
    assert_eq!(rank(&session), None);
    assert!(!locations(&root).scores_file().exists());
}

#[test]
fn an_unreadable_file_is_kept_and_warned_about() {
    let root = tempfile::tempdir().unwrap();
    let file = locations(&root).scores_file();
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(&file, "nonsense").unwrap();
    let source = StartSource::Level("newbie".to_string());

    let (mut session, peer) = play(source, Levels::default(), &root);

    assert_eq!(rank(&session), None);
    let warnings = session.view().warnings;
    assert!(warnings[0].contains("not being saved"), "{warnings:?}");
    let (reply, _) = peer.ask(&mut session, scores(1, "newbie"));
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
    assert_eq!(fs::read_to_string(&file).unwrap(), "nonsense");

    // Once fixed, the warning goes.
    fs::remove_file(&file).unwrap();
    let (_, update) = peer.ask(&mut session, scores(2, "newbie"));
    assert_eq!(update.unwrap().warnings, Vec::<String>::new());
}

#[test]
fn a_failed_write_is_warned_about_until_a_write_succeeds() {
    let root = tempfile::tempdir().unwrap();
    let directory = locations(&root)
        .scores_file()
        .parent()
        .unwrap()
        .to_path_buf();
    let allow = |mode| fs::set_permissions(&directory, fs::Permissions::from_mode(mode)).unwrap();
    let source = StartSource::Level("newbie".to_string());
    let (mut session, peer, reports) = open(&root, Levels::default());
    let start = |session: &mut Session, reports: &Receiver<Message>| {
        peer.say(session, start_game(1, source.clone(), true));
        finish_generation(session, reports);
    };
    start(&mut session, &reports);
    // The lock file is there already, so the file can still be read.
    allow(0o500);

    win(&mut session, &peer);
    assert_eq!(table(&mut session, &peer, "newbie"), []);

    let warnings = session.view().warnings;
    assert!(warnings[0].contains("not being saved"), "{warnings:?}");
    assert_eq!(rank(&session), None);

    allow(0o700);
    start(&mut session, &reports);
    win(&mut session, &peer);

    assert_eq!(rank(&session), Some(1));
    assert_eq!(session.view().warnings, Vec::<String>::new());
}

#[test]
fn scores_need_a_known_level_and_a_session_with_files() {
    let root = tempfile::tempdir().unwrap();
    let (mut with_files, peer, _reports) = open(&root, Levels::default());
    let (mut without, other) = controlled();

    let (reply, _) = peer.ask(&mut with_files, scores(1, "nope"));
    assert!(
        matches!(
            reply,
            ServerMessage::Refused {
                refusal: Refusal::Invalid { .. },
                ..
            }
        ),
        "{reply:?}"
    );
    let (reply, _) = other.ask(&mut without, scores(1, "newbie"));
    assert_eq!(reply, refused(1, Refusal::Unsupported));
}
