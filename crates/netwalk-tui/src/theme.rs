//! Every color and symbol the game draws with, in one place.
//!
//! The values come from the look that was checked in Ghostty with `FiraCode`
//! Nerd Font (TASK-0001.01).

use ratatui::style::Color;

/// Which colors the terminal can show.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Depth {
    /// The 256 standard colors.
    #[default]
    Indexed,
    /// 24-bit color.
    TrueColor,
}

impl Depth {
    /// Reads the value of `COLORTERM`, by which terminals report 24-bit color.
    pub(crate) fn detect(colorterm: Option<&str>) -> Depth {
        match colorterm {
            Some("truecolor" | "24bit") => Depth::TrueColor,
            _ => Depth::Indexed,
        }
    }
}

/// What a line or icon stands for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Ink {
    Dead,
    Live,
    Server,
    Mark,
    /// Whatever a pulse is passing.
    Pulse,
}

/// What a background says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Ground {
    Plain,
    Locked,
    Tentative,
    /// The block behind the full-size server icon.
    Server,
}

/// How much a background is brightened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Glow {
    None,
    /// The wrap hint.
    Hint,
    Selected,
}

/// One color in both depths. The indexed ones are picked by hand, because the
/// nearest of the 256 colors is the same gray for a locked cell, a tentative
/// cell, and a selected plain one.
struct Shade {
    rgb: (u8, u8, u8),
    index: u8,
}

const fn shade(red: u8, green: u8, blue: u8, index: u8) -> Shade {
    Shade {
        rgb: (red, green, blue),
        index,
    }
}

const fn ink(ink: Ink) -> Shade {
    match ink {
        Ink::Dead => shade(0x72, 0x69, 0x6A, 242),
        Ink::Live => shade(0xFF, 0xD8, 0x66, 221),
        Ink::Server => shade(0x78, 0xDC, 0xE8, 116),
        Ink::Mark => shade(0xFF, 0xF1, 0xF3, 255),
        Ink::Pulse => shade(0xFF, 0xFF, 0xFF, 231),
    }
}

/// A background without glow, under the wrap hint, and selected.
const fn ground(ground: Ground) -> [Shade; 3] {
    match ground {
        Ground::Plain => [
            shade(0x2C, 0x25, 0x25, 235),
            shade(0x3D, 0x36, 0x36, 237),
            shade(0x4E, 0x47, 0x47, 239),
        ],
        Ground::Locked => [
            shade(0x4A, 0x2E, 0x3A, 52),
            shade(0x5B, 0x3F, 0x4B, 53),
            shade(0x6C, 0x50, 0x5C, 89),
        ],
        Ground::Tentative => [
            shade(0x2E, 0x3A, 0x4E, 17),
            shade(0x3F, 0x4B, 0x5F, 18),
            shade(0x50, 0x5C, 0x70, 19),
        ],
        Ground::Server => [
            shade(0x1F, 0x4A, 0x52, 23),
            shade(0x30, 0x5B, 0x63, 29),
            shade(0x5F, 0x8A, 0x92, 30),
        ],
    }
}

/// The colors as this terminal shows them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Theme {
    depth: Depth,
}

impl Theme {
    pub(crate) const fn new(depth: Depth) -> Theme {
        Theme { depth }
    }

    fn color(self, shade: &Shade) -> Color {
        match self.depth {
            Depth::Indexed => Color::Indexed(shade.index),
            Depth::TrueColor => Color::Rgb(shade.rgb.0, shade.rgb.1, shade.rgb.2),
        }
    }

    pub(crate) fn ink(self, what: Ink) -> Color {
        self.color(&ink(what))
    }

    pub(crate) fn ground(self, what: Ground, glow: Glow) -> Color {
        let [none, hint, selected] = ground(what);
        self.color(match glow {
            Glow::None => &none,
            Glow::Hint => &hint,
            Glow::Selected => &selected,
        })
    }
}

// Pieces are indexed by their open sides: north 1, east 2, south 4, west 8.

/// Dead cable, which is also how the protocol writes pieces.
pub(crate) const LIGHT: [char; 16] = [
    ' ', '╵', '╶', '└', '╷', '│', '┌', '├', '╴', '┘', '─', '┴', '┐', '┤', '┬', '┼',
];
/// Live cable.
pub(crate) const HEAVY: [char; 16] = [
    ' ', '╹', '╺', '┗', '╻', '┃', '┏', '┣', '╸', '┛', '━', '┻', '┓', '┫', '┳', '╋',
];
/// The compact server. A single open side has no double-line stub, so it is a
/// triangle pointing that way.
pub(crate) const SERVER_COMPACT: [char; 16] = [
    ' ', '▲', '▶', '╚', '▼', '║', '╔', '╠', '◀', '╝', '═', '╩', '╗', '╣', '╦', '╬',
];

/// `md-server`.
pub(crate) const SERVER_ICON: char = '\u{f048b}';
/// `md-lightbulb`, a live terminal.
pub(crate) const BULB_LIT: char = '\u{f0335}';
/// `md-lightbulb_outline`, a dead one.
pub(crate) const BULB_DARK: char = '\u{f0336}';
/// `md-lock`.
pub(crate) const LOCK_ICON: char = '\u{f033e}';
/// `md-help`.
pub(crate) const TENTATIVE_ICON: char = '\u{f02d6}';

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn only_a_reported_truecolor_terminal_gets_24_bit_color() {
        assert_eq!(Depth::detect(Some("truecolor")), Depth::TrueColor);
        assert_eq!(Depth::detect(Some("24bit")), Depth::TrueColor);
        assert_eq!(Depth::detect(Some("yes")), Depth::Indexed);
        assert_eq!(Depth::detect(None), Depth::Indexed);
    }

    #[test]
    fn every_background_is_its_own_color_in_both_depths() {
        for depth in [Depth::Indexed, Depth::TrueColor] {
            let theme = Theme::new(depth);
            let mut seen = HashSet::new();
            for what in [
                Ground::Plain,
                Ground::Locked,
                Ground::Tentative,
                Ground::Server,
            ] {
                for glow in [Glow::None, Glow::Hint, Glow::Selected] {
                    assert!(
                        seen.insert(theme.ground(what, glow)),
                        "{depth:?} {what:?} {glow:?}"
                    );
                }
            }
        }
    }
}
