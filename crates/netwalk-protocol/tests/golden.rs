//! The JSON form of every message. A client written in another language
//! depends on it, so a change here is a protocol change.

use netwalk_protocol::{
    Action, BoardView, Cell, ClientMessage, Event, GameResult, LevelInfo, LevelRef, Mark,
    PROTOCOL_VERSION, Payload, Refusal, Rejection, Role, Rules, ScoreEntry, ServerMessage,
    ServerPlacement, StartSource, Status, Turn, Update,
};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::fmt::Debug;

/// Checks both directions.
#[allow(clippy::unwrap_used, reason = "a failure here is a failed test")]
fn golden<T: Serialize + DeserializeOwned + PartialEq + Debug>(message: &T, json: &str) {
    assert_eq!(serde_json::to_string(message).unwrap(), json);
    assert_eq!(&serde_json::from_str::<T>(json).unwrap(), message, "{json}");
}

#[allow(clippy::too_many_lines, reason = "one row per message")]
fn client_messages() -> Vec<(ClientMessage, &'static str)> {
    let action = |action| ClientMessage::Action { id: 7, action };
    let start = |source, discard| ClientMessage::Start {
        id: 2,
        source,
        discard,
    };
    vec![
        (
            ClientMessage::Hello {
                protocol: PROTOCOL_VERSION,
                role: Role::Interactive,
            },
            r#"{"type":"hello","protocol":1,"role":"interactive"}"#,
        ),
        (
            ClientMessage::Hello {
                protocol: 1,
                role: Role::Observer,
            },
            r#"{"type":"hello","protocol":1,"role":"observer"}"#,
        ),
        (
            action(Action::Rotate {
                x: 2,
                y: 0,
                turn: Turn::Left,
            }),
            r#"{"type":"action","id":7,"action":{"rotate":{"x":2,"y":0,"turn":"left"}}}"#,
        ),
        (
            action(Action::Rotate {
                x: 0,
                y: 1,
                turn: Turn::Right,
            }),
            r#"{"type":"action","id":7,"action":{"rotate":{"x":0,"y":1,"turn":"right"}}}"#,
        ),
        (
            action(Action::Mark {
                x: 1,
                y: 2,
                mark: Mark::Tentative,
            }),
            r#"{"type":"action","id":7,"action":{"mark":{"x":1,"y":2,"mark":"tentative"}}}"#,
        ),
        (
            action(Action::Mark {
                x: 1,
                y: 2,
                mark: Mark::None,
            }),
            r#"{"type":"action","id":7,"action":{"mark":{"x":1,"y":2,"mark":"none"}}}"#,
        ),
        (
            action(Action::LockTentative),
            r#"{"type":"action","id":7,"action":"lock_tentative"}"#,
        ),
        (
            action(Action::ClearTentative),
            r#"{"type":"action","id":7,"action":"clear_tentative"}"#,
        ),
        (
            action(Action::ClearMarks),
            r#"{"type":"action","id":7,"action":"clear_marks"}"#,
        ),
        (
            action(Action::Undo),
            r#"{"type":"action","id":7,"action":"undo"}"#,
        ),
        (
            action(Action::Pause),
            r#"{"type":"action","id":7,"action":"pause"}"#,
        ),
        (
            action(Action::Resume),
            r#"{"type":"action","id":7,"action":"resume"}"#,
        ),
        (
            start(StartSource::Level("newbie".into()), false),
            r#"{"type":"start","id":2,"source":{"level":"newbie"},"discard":false}"#,
        ),
        (
            start(StartSource::Puzzle("0410".into()), true),
            r#"{"type":"start","id":2,"source":{"puzzle":"0410"},"discard":true}"#,
        ),
        (
            start(StartSource::Snapshot("snapshot 1\n".into()), false),
            r#"{"type":"start","id":2,"source":{"snapshot":"snapshot 1\n"},"discard":false}"#,
        ),
        (
            ClientMessage::Cancel { id: 3 },
            r#"{"type":"cancel","id":3}"#,
        ),
        (
            ClientMessage::Levels { id: 4 },
            r#"{"type":"levels","id":4}"#,
        ),
        (
            ClientMessage::Scores {
                id: 5,
                level: "nerd".into(),
            },
            r#"{"type":"scores","id":5,"level":"nerd"}"#,
        ),
        (
            ClientMessage::Snapshot { id: 6 },
            r#"{"type":"snapshot","id":6}"#,
        ),
        (
            ClientMessage::Recording { id: 8, on: true },
            r#"{"type":"recording","id":8,"on":true}"#,
        ),
        (
            ClientMessage::Quit {
                id: 9,
                discard: false,
            },
            r#"{"type":"quit","id":9,"discard":false}"#,
        ),
    ]
}

#[test]
fn client_messages_keep_their_form() {
    for (message, json) in client_messages() {
        golden(&message, json);
    }
}

#[test]
fn discard_may_be_left_out() {
    let parsed: ClientMessage = serde_json::from_str(r#"{"type":"quit","id":9}"#).unwrap();
    assert_eq!(
        parsed,
        ClientMessage::Quit {
            id: 9,
            discard: false
        }
    );
}

#[test]
fn no_client_message_accepts_a_time() {
    for (_, json) in client_messages() {
        for field in ["at", "time", "elapsed_ms"] {
            let timed = format!(r#"{},"{field}":5}}"#, json.strip_suffix('}').unwrap());
            assert!(
                serde_json::from_str::<ClientMessage>(&timed).is_err(),
                "{timed}"
            );
        }
    }
    for action in [
        r#"{"rotate":{"x":0,"y":0,"turn":"left","at":5}}"#,
        r#"{"mark":{"x":0,"y":0,"mark":"none","at":5}}"#,
        r#"{"undo":{"at":5}}"#,
    ] {
        let message = format!(r#"{{"type":"action","id":1,"action":{action}}}"#);
        assert!(
            serde_json::from_str::<ClientMessage>(&message).is_err(),
            "{message}"
        );
    }
}

#[test]
fn greetings_keep_their_form() {
    golden(
        &ServerMessage::Welcome {
            protocol: 1,
            session: "4f2a".into(),
        },
        r#"{"type":"welcome","protocol":1,"session":"4f2a"}"#,
    );
    for (reason, word) in [
        (Rejection::UnsupportedProtocol, "unsupported_protocol"),
        (Rejection::ControlTaken, "control_taken"),
        (Rejection::UnsupportedRole, "unsupported_role"),
        (Rejection::GreetingExpected, "greeting_expected"),
    ] {
        golden(
            &ServerMessage::Rejected {
                protocol: 1,
                reason,
            },
            &format!(r#"{{"type":"rejected","protocol":1,"reason":"{word}"}}"#),
        );
    }
}

#[test]
fn accepted_replies_keep_their_form() {
    let accepted = |payload| ServerMessage::Accepted {
        id: 7,
        update: 42,
        payload,
    };
    golden(&accepted(None), r#"{"type":"accepted","id":7,"update":42}"#);
    golden(
        &accepted(Some(Payload::Events(vec![
            Event::Rotated { x: 2, y: 0 },
            Event::Marked {
                x: 1,
                y: 1,
                mark: Mark::Locked,
            },
            Event::MarksChanged {
                cells: vec![Cell { x: 1, y: 1 }],
            },
            Event::Undone,
            Event::PowerChanged {
                lit: vec![Cell { x: 0, y: 0 }],
                unlit: vec![],
            },
            Event::Won,
            Event::Paused,
            Event::Resumed,
        ]))),
        concat!(
            r#"{"type":"accepted","id":7,"update":42,"events":[{"rotated":{"x":2,"y":0}},"#,
            r#"{"marked":{"x":1,"y":1,"mark":"locked"}},"#,
            r#"{"marks_changed":{"cells":[{"x":1,"y":1}]}},"undone","#,
            r#"{"power_changed":{"lit":[{"x":0,"y":0}],"unlit":[]}},"won","paused","resumed"]}"#,
        ),
    );
    golden(
        &accepted(Some(Payload::Levels(vec![LevelInfo {
            id: "newbie".into(),
            name: "Newbie".into(),
            description: String::new(),
            rules: Rules {
                width: 5,
                height: 5,
                wrap: false,
                four_way_tiles: true,
                four_way_server: true,
                server: ServerPlacement::Centered,
                unique: true,
                empty_cells: false,
            },
        }]))),
        concat!(
            r#"{"type":"accepted","id":7,"update":42,"levels":[{"id":"newbie","name":"Newbie","#,
            r#""description":"","rules":{"width":5,"height":5,"wrap":false,"four_way_tiles":true,"#,
            r#""four_way_server":true,"server":"centered","unique":true,"empty_cells":false}}]}"#,
        ),
    );
    golden(
        &accepted(Some(Payload::Scores(vec![ScoreEntry {
            name: "jo".into(),
            score: 960,
            time_ms: 180_000,
            moves: 100,
            par: 80,
            puzzle: "0410".into(),
            date: "2026-12-21".into(),
        }]))),
        concat!(
            r#"{"type":"accepted","id":7,"update":42,"scores":[{"name":"jo","score":960,"#,
            r#""time_ms":180000,"moves":100,"par":80,"puzzle":"0410","date":"2026-12-21"}]}"#,
        ),
    );
    golden(
        &accepted(Some(Payload::Snapshot("snapshot 1\n".into()))),
        r#"{"type":"accepted","id":7,"update":42,"snapshot":"snapshot 1\n"}"#,
    );
}

#[test]
fn refusals_keep_their_form() {
    let message = || "why".to_string();
    for (refusal, json) in [
        (Refusal::Busy, r#""busy""#),
        (Refusal::NoGame, r#""no_game""#),
        (Refusal::UnfinishedGame, r#""unfinished_game""#),
        (Refusal::NotGenerating, r#""not_generating""#),
        (Refusal::Canceled, r#""canceled""#),
        (Refusal::Paused, r#""paused""#),
        (Refusal::GameOver, r#""game_over""#),
        (
            Refusal::OutsideBoard { x: 9, y: 0 },
            r#"{"outside_board":{"x":9,"y":0}}"#,
        ),
        (
            Refusal::EmptyCell { x: 1, y: 0 },
            r#"{"empty_cell":{"x":1,"y":0}}"#,
        ),
        (
            Refusal::Locked { x: 2, y: 1 },
            r#"{"locked":{"x":2,"y":1}}"#,
        ),
        (Refusal::BoardHidden, r#""board_hidden""#),
        (Refusal::Unsupported, r#""unsupported""#),
        (
            Refusal::Invalid { message: message() },
            r#"{"invalid":{"message":"why"}}"#,
        ),
        (
            Refusal::Failed { message: message() },
            r#"{"failed":{"message":"why"}}"#,
        ),
    ] {
        golden(
            &ServerMessage::Refused { id: 7, refusal },
            &format!(r#"{{"type":"refused","id":7,"refusal":{json}}}"#),
        );
    }
}

#[test]
fn updates_keep_their_form() {
    golden(
        &ServerMessage::Update(Box::new(Update {
            number: 1,
            ..Update::default()
        })),
        r#"{"type":"update","number":1,"status":"no_game","clock_running":false,"recording":false,"warnings":[]}"#,
    );
    golden(
        &ServerMessage::Update(Box::new(Update {
            number: 42,
            status: Status::Won,
            board: Some(BoardView {
                wrap: false,
                server: Cell { x: 1, y: 1 },
                pieces: vec!["╶┐╷".into()],
                live: vec!["##.".into()],
                marks: vec![".?L".into()],
            }),
            moves: Some(2),
            elapsed_ms: Some(3000),
            clock_running: false,
            recording: true,
            level: Some(LevelRef {
                id: "newbie".into(),
                name: "Newbie".into(),
            }),
            par: Some(2),
            puzzle: Some("0410".into()),
            result: Some(GameResult {
                score: Some(1500),
                efficiency_thousandths: Some(1000),
                speed_thousandths: Some(1500),
                rank: Some(1),
            }),
            warnings: vec!["a level was skipped".into()],
        })),
        concat!(
            r#"{"type":"update","number":42,"status":"won","board":{"wrap":false,"#,
            r###""server":{"x":1,"y":1},"pieces":["╶┐╷"],"live":["##."],"marks":[".?L"]},"###,
            r#""moves":2,"elapsed_ms":3000,"clock_running":false,"recording":true,"#,
            r#""level":{"id":"newbie","name":"Newbie"},"par":2,"puzzle":"0410","#,
            r#""result":{"score":1500,"efficiency_thousandths":1000,"speed_thousandths":1500,"#,
            r#""rank":1},"warnings":["a level was skipped"]}"#,
        ),
    );
    for (status, word) in [
        (Status::Generating, "generating"),
        (Status::Playing, "playing"),
        (Status::Paused, "paused"),
    ] {
        golden(&status, &format!(r#""{word}""#));
    }
}
