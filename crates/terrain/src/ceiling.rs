//! Heights that the ground does not exceed within the squares of a grid, with which long lines pass over the sea and over low land in a few steps.

use glam::DVec2;
use std::sync::atomic::{AtomicU32, Ordering};

/// Shortest side of a square, and most squares along the side of the map.
const SIDE: f64 = 250.0;
const MOST: f64 = 512.0;

/// Every height is found when it is needed for the first time. It depends on nothing but the place.
pub struct Ceilings {
    side: f64,
    count: usize,
    /// Bits of a number, which is none as long as the height is unknown.
    heights: Vec<AtomicU32>,
}

impl Ceilings {
    /// Grid over a square around the middle of the map.
    pub fn new(half_size: f64) -> Ceilings {
        let side = SIDE.max(2.0 * half_size / MOST);
        let count = (2.0 * half_size / side).ceil() as usize;
        Ceilings { side, count, heights: (0..count * count).map(|_| AtomicU32::new(f32::NAN.to_bits())).collect() }
    }

    /// Place in squares from the corner of the grid.
    fn squares(&self, p: DVec2) -> DVec2 {
        p / self.side + self.count as f64 / 2.0
    }

    /// Ceiling of a square. `find` returns it with the middle and the side of the square. Outside of the grid there is only sea.
    fn of(&self, square: DVec2, find: impl Fn(DVec2, f64) -> f64) -> f64 {
        if square.min_element() < 0.0 || square.max_element() >= self.count as f64 {
            return 0.0;
        }
        let known = &self.heights[square.y as usize * self.count + square.x as usize];
        let height = f32::from_bits(known.load(Ordering::Relaxed));
        if !height.is_nan() {
            return height as f64;
        }
        let height = (find((square + 0.5 - self.count as f64 / 2.0) * self.side, self.side) as f32).next_up();
        known.store(height.to_bits(), Ordering::Relaxed);
        height as f64
    }

    /// Ceiling at a place.
    pub fn at(&self, p: DVec2, find: impl Fn(DVec2, f64) -> f64) -> f64 {
        self.of(self.squares(p).floor(), find)
    }

    /// Way along a line from a place up to a limit on which all squares satisfy a condition, given their ceiling and the ways at which the line enters and leaves them.
    pub fn follow(&self, from: DVec2, direction: DVec2, limit: f64, find: impl Fn(DVec2, f64) -> f64, passes: impl Fn(f64, f64, f64) -> bool) -> f64 {
        /// Way beyond the edge of a square that lies in the next one for certain.
        const NUDGE: f64 = 1e-3;
        let mut way = 0.0;
        while way < limit {
            let place = self.squares(from + direction * way);
            let square = place.floor();
            let edge = |place: f64, square: f64, direction: f64| match direction {
                d if d > 0.0 => (square + 1.0 - place) * self.side / d,
                d if d < 0.0 => (square - place) * self.side / d,
                _ => f64::INFINITY,
            };
            let next = (way + edge(place.x, square.x, direction.x).min(edge(place.y, square.y, direction.y)) + NUDGE).min(limit);
            if !passes(self.of(square, &find), way, next) {
                break;
            }
            way = next;
        }
        way
    }
}
