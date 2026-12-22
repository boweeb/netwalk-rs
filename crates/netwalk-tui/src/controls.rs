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
    /// Move the view of a board that does not fit. Only the wheel does this,
    /// because with keys the view follows the selection.
    Scroll(Direction),
    RotateLeft,
    RotateRight,
    ToggleLock,
    ToggleTentative,
    /// Step a mark through tentative, locked, and none.
    CycleMark,
    LockTentative,
    ClearTentative,
    ClearMarks,
    Undo,
    Pause,
    SwitchSize,
    Snapshot,
    Record,
    NewGame,
    Scores,
    Help,
    /// Choose what a screen has selected.
    Enter,
    /// Agree to what a screen asks.
    Yes,
    /// Cancel a generation, close a screen, or dismiss what the status line
    /// says.
    Escape,
    Quit,
}

/// The footer's buttons, in order. The view labels them by the state.
pub(crate) const BUTTONS: &[Command] = &[
    Command::NewGame,
    Command::Undo,
    Command::Pause,
    Command::SwitchSize,
    Command::LockTentative,
    Command::ClearTentative,
    Command::ClearMarks,
    Command::Snapshot,
    Command::Record,
    Command::Scores,
    Command::Help,
    Command::Quit,
    Command::Escape,
];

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
    (KeyCode::Char('a'), Command::RotateLeft),
    (KeyCode::Char('d'), Command::RotateRight),
    (KeyCode::Char(' '), Command::ToggleLock),
    (KeyCode::Char('t'), Command::ToggleTentative),
    (KeyCode::Char('L'), Command::LockTentative),
    (KeyCode::Char('T'), Command::ClearTentative),
    (KeyCode::Char('X'), Command::ClearMarks),
    (KeyCode::Char('u'), Command::Undo),
    (KeyCode::Char('p'), Command::Pause),
    (KeyCode::Char('z'), Command::SwitchSize),
    (KeyCode::Char('s'), Command::Snapshot),
    (KeyCode::Char('r'), Command::Record),
    (KeyCode::Char('n'), Command::NewGame),
    (KeyCode::Char('H'), Command::Scores),
    (KeyCode::Char('?'), Command::Help),
    (KeyCode::Enter, Command::Enter),
    (KeyCode::Char('y'), Command::Yes),
    (KeyCode::Esc, Command::Escape),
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
