//! The pulses of a won game, which travel outward from the server along the
//! cables.

use crate::board::{self, At};
use netwalk_protocol::BoardView;
use std::collections::{BTreeSet, VecDeque};
use std::time::{Duration, Instant};

/// How long a pulse stays on the cells at one distance.
const FRAME: Duration = Duration::from_millis(70);

/// The most pulses in flight, so that a held key cannot pile them up.
const MOST: usize = 16;

/// The most frames a pulse takes, so that the results of a large board are not
/// kept waiting. A longer path lights several distances at once.
const FRAMES: usize = 40;

const NORTH: u8 = 1;
const EAST: u8 = 2;
const SOUTH: u8 = 4;
const WEST: u8 = 8;

/// The cells by how many connections they are from the server.
fn rings(view: &BoardView) -> Vec<Vec<At>> {
    let (width, height) = board::dimensions(view);
    let step = |at: u8, forward: bool, length: u8| {
        let next = if forward {
            at.checked_add(1).filter(|&next| next < length)
        } else {
            at.checked_sub(1)
        };
        let around = if forward { 0 } else { length.saturating_sub(1) };
        next.or(view.wrap.then_some(around))
    };
    let start = (view.server.x, view.server.y);
    let mut seen = BTreeSet::from([start]);
    let mut queue = VecDeque::from([(start, 0usize)]);
    let mut rings: Vec<Vec<At>> = Vec::new();
    while let Some(((x, y), distance)) = queue.pop_front() {
        if rings.len() == distance {
            rings.push(Vec::new());
        }
        if let Some(ring) = rings.get_mut(distance) {
            ring.push((x, y));
        }
        let sides = board::piece(view, (x, y)).sides;
        let neighbors = [
            (NORTH, SOUTH, step(y, false, height).map(|y| (x, y))),
            (EAST, WEST, step(x, true, width).map(|x| (x, y))),
            (SOUTH, NORTH, step(y, true, height).map(|y| (x, y))),
            (WEST, EAST, step(x, false, width).map(|x| (x, y))),
        ];
        for (side, facing, neighbor) in neighbors {
            let Some(at) = neighbor else { continue };
            let connected = sides & side != 0 && board::piece(view, at).sides & facing != 0;
            if connected && seen.insert(at) {
                queue.push_back((at, distance + 1));
            }
        }
    }
    rings
}

/// What each frame of a pulse lights.
fn frames_of(view: &BoardView) -> Vec<Vec<At>> {
    let rings = rings(view);
    let together = rings.len().div_ceil(FRAMES).max(1);
    rings.chunks(together).map(<[_]>::concat).collect()
}

/// The pulses in flight.
#[derive(Debug, Default)]
pub(crate) struct Pulses {
    /// When each one left the server.
    launched: Vec<Instant>,
    /// The frame of each as last drawn.
    drawn: Vec<u128>,
}

impl Pulses {
    fn frame(launched: Instant, now: Instant) -> u128 {
        now.saturating_duration_since(launched).as_nanos() / FRAME.as_nanos()
    }

    fn frames(&self, now: Instant) -> Vec<u128> {
        self.launched
            .iter()
            .map(|&launched| Pulses::frame(launched, now))
            .collect()
    }

    pub(crate) fn launch(&mut self, now: Instant) {
        if self.launched.len() < MOST {
            self.launched.push(now);
        }
    }

    pub(crate) fn clear(&mut self) {
        self.launched.clear();
        self.drawn.clear();
    }

    pub(crate) fn is_moving(&self) -> bool {
        !self.launched.is_empty()
    }

    /// The cells lit by a pulse now.
    pub(crate) fn lit(&self, view: &BoardView, now: Instant) -> Vec<At> {
        if !self.is_moving() {
            return Vec::new();
        }
        let lit = frames_of(view);
        self.frames(now)
            .into_iter()
            .filter_map(|frame| lit.get(usize::try_from(frame).ok()?))
            .flatten()
            .copied()
            .collect()
    }

    /// Forgets the pulses that have passed the last cell, and says whether the
    /// screen is out of date.
    pub(crate) fn advance(&mut self, view: &BoardView, now: Instant) -> bool {
        if !self.is_moving() {
            return false;
        }
        let length = u128::try_from(frames_of(view).len()).unwrap_or(u128::MAX);
        self.launched
            .retain(|&launched| Pulses::frame(launched, now) < length);
        self.frames(now) != self.drawn
    }

    pub(crate) fn drawn(&mut self, now: Instant) {
        self.drawn = self.frames(now);
    }

    /// How long until the next frame, while a pulse is moving.
    pub(crate) fn next_frame(&self, now: Instant) -> Option<Duration> {
        if self.frames(now) != self.drawn {
            return Some(Duration::ZERO);
        }
        let frame = FRAME.as_nanos();
        self.launched
            .iter()
            .map(|&launched| {
                let past = now.saturating_duration_since(launched).as_nanos() % frame;
                Duration::from_nanos(u64::try_from(frame - past).unwrap_or(u64::MAX))
            })
            .min()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use netwalk_protocol::Cell;

    fn view(wrap: bool, pieces: &[&str], server: (u8, u8)) -> BoardView {
        let blank = |row: &&str| ".".repeat(row.chars().count());
        BoardView {
            wrap,
            server: Cell {
                x: server.0,
                y: server.1,
            },
            pieces: pieces.iter().map(ToString::to_string).collect(),
            live: pieces.iter().map(blank).collect(),
            marks: pieces.iter().map(blank).collect(),
        }
    }

    #[test]
    fn rings_follow_the_cables_and_not_mere_neighbors() {
        // The lower row connects to the upper one only at the right.
        let board = view(false, &["╶─┐", "╶─┘"], (0, 0));

        assert_eq!(
            rings(&board),
            [[(0, 0)], [(1, 0)], [(2, 0)], [(2, 1)], [(1, 1)], [(0, 1)]]
        );
    }

    #[test]
    fn a_pulse_crosses_the_edge_of_a_wrapping_board() {
        let board = view(true, &["───"], (0, 0));

        assert_eq!(rings(&board), [vec![(0, 0)], vec![(1, 0), (2, 0)]]);
    }

    #[test]
    fn a_long_path_takes_no_more_frames_than_a_short_one() {
        let row = format!("╶{}╴", "─".repeat(198));
        let board = view(false, &[&row], (0, 0));

        let lit = frames_of(&board);

        assert_eq!(lit.len(), FRAMES);
        assert_eq!(lit.concat().len(), 200);
    }

    #[test]
    fn a_pulse_moves_a_ring_a_frame_and_then_ends() {
        let board = view(false, &["╶─╴"], (0, 0));
        let start = Instant::now();
        let mut pulses = Pulses::default();
        assert_eq!(pulses.next_frame(start), None);

        pulses.launch(start);
        for (frame, cell) in [(0, 0), (1, 1), (2, 2)] {
            let now = start + FRAME * frame;
            assert!(pulses.advance(&board, now));
            assert_eq!(pulses.lit(&board, now), [(cell, 0)]);
            pulses.drawn(now);
            assert_eq!(pulses.next_frame(now), Some(FRAME));
            assert!(!pulses.advance(&board, now + FRAME / 2));
        }

        // The last frame takes the light off the screen.
        assert!(pulses.advance(&board, start + FRAME * 3));
        pulses.drawn(start + FRAME * 3);
        assert_eq!(pulses.next_frame(start + FRAME * 3), None);
    }
}
