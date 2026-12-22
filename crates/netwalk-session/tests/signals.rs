//! Real termination signals, taken by a child process of this test.
//!
//! It has a binary to itself, because a process being spawned briefly holds
//! copies of the locks of any test running beside it.

#![expect(
    clippy::unwrap_used,
    reason = "the lint does not see that a helper here is test code"
)]

use netwalk_protocol::{ClientMessage, PROTOCOL_VERSION, Role, ServerMessage, StartSource};
use netwalk_session::{Config, Locations, start};
use signal_hook::consts::{SIGHUP, SIGTERM};
use signal_hook::low_level::raise;
use std::env;
use std::os::unix::process::ExitStatusExt;
use std::path::Path;
use std::process::Command;
use std::thread;
use std::time::Duration;

/// Set in the child to the directory it keeps its files in.
const ROOT: &str = "NETWALK_SIGNAL_ROOT";

const SNAPSHOT: &str = "snapshot 1\nwrap no\nserver 1,1\nboard\n  ╷┘╷\n  ┌┼┘\n  ╵└╴\n";

fn locations(root: &Path) -> Locations {
    Locations::under(root, root, root)
}

/// Starts a game, hangs up, and then asks to terminate with no session left.
fn child(root: &Path) {
    let handle = start(Config {
        locations: Some(locations(root)),
        ..Config::default()
    })
    .unwrap();
    handle.shut_down_on_signals().unwrap();
    let (sender, receiver) = handle.connect();
    let hello = ClientMessage::Hello {
        protocol: PROTOCOL_VERSION,
        role: Role::Interactive,
    };
    sender.send(hello).unwrap();
    let request = ClientMessage::Start {
        id: 1,
        source: StartSource::Snapshot(SNAPSHOT.to_string()),
        discard: false,
    };
    sender.send(request).unwrap();
    while !matches!(
        receiver.receive().unwrap(),
        ServerMessage::Accepted { id: 1, .. }
    ) {}

    raise(SIGHUP).unwrap();
    // The session ends, and the client sees its connection close.
    while receiver.receive().is_some() {}
    handle.shutdown().unwrap();
    assert!(locations(root).suspended_file().is_file());

    // A second signal is ignored for a while, so this child's watcher has
    // nothing to do with it. A new watcher finds no session to ask.
    let ended = start(Config::default()).unwrap();
    ended.shut_down_on_signals().unwrap();
    ended.shutdown().unwrap();
    raise(SIGTERM).unwrap();
    thread::sleep(Duration::from_secs(10));
}

#[test]
fn a_signal_suspends_the_game_and_then_ends_the_process() {
    if let Some(root) = env::var_os(ROOT) {
        child(Path::new(&root));
        return;
    }
    let root = tempfile::tempdir().unwrap();

    let status = Command::new(env::current_exe().unwrap())
        .env(ROOT, root.path())
        .output()
        .unwrap()
        .status;

    assert_eq!(status.signal(), Some(SIGTERM), "{status}");
    assert!(locations(root.path()).suspended_file().is_file());
}
