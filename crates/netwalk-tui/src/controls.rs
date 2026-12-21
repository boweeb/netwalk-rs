//! The one table of what each key does.

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

/// A step of the selection or of the view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Direction {
    Up,
    Down,
    Left,
    Right,
}

/// Something the player asks for, by key or by mouse.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Command {
    Select(Direction),
    SwitchSize,
    Quit,
}

/// Keys are matched as typed, so `l` moves right.
const KEYS: &[(KeyCode, Command)] = &[
    (KeyCode::Up, Command::Select(Direction::Up)),
    (KeyCode::Down, Command::Select(Direction::Down)),
    (KeyCode::Left, Command::Select(Direction::Left)),
    (KeyCode::Right, Command::Select(Direction::Right)),
    (KeyCode::Char('k'), Command::Select(Direction::Up)),
    (KeyCode::Char('j'), Command::Select(Direction::Down)),
    (KeyCode::Char('h'), Command::Select(Direction::Left)),
    (KeyCode::Char('l'), Command::Select(Direction::Right)),
    (KeyCode::Char('z'), Command::SwitchSize),
    (KeyCode::Char('q'), Command::Quit),
];

/// What a key press asks for.
pub(crate) fn command(key: KeyEvent) -> Option<Command> {
    if key
        .modifiers
        .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
    {
        // Raw mode turns Ctrl-C into a key, so it has to be honored here.
        let interrupt = key.modifiers == KeyModifiers::CONTROL && key.code == KeyCode::Char('c');
        return interrupt.then_some(Command::Quit);
    }
    KEYS.iter()
        .find(|(code, _)| *code == key.code)
        .map(|&(_, command)| command)
}
