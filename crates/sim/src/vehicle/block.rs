//! Upright boxes: the solid parts of things on the map, buildings, wrecks, parked aircraft and vehicles.
//!
//! Points on the map are `DVec2` with x to the east and y to the south, like the axes x and z of the world.

use crate::kind::Hull;
use crate::ship::heading;
use crate::unit::{MotionState, Unit};
use glam::{DVec2, DVec3};
use kazakiri_terrain::layout::Solid;

/// Angle between two faces below which they meet along their length instead of at a corner.
const FLUSH: f64 = 0.05;

/// Horizontal direction of a heading on the map.
pub(crate) fn ahead(heading: f64) -> DVec2 {
    DVec2::new(heading.sin(), -heading.cos())
}

/// Direction to the right of another one on the map.
pub(crate) fn right_of(ahead: DVec2) -> DVec2 {
    DVec2::new(-ahead.y, ahead.x)
}

pub(crate) fn flat(p: DVec3) -> DVec2 {
    DVec2::new(p.x, p.z)
}

/// Part of a span of a line, given in shares of its length, in which a coordinate that goes from `a` to `b` lies between two limits.
pub(crate) fn clip([start, end]: [f64; 2], a: f64, b: f64, [low, high]: [f64; 2]) -> Option<[f64; 2]> {
    let way = b - a;
    if way.abs() < 1e-9 {
        return (low < a && a < high && start < end).then_some([start, end]);
    }
    let (s, t) = ((low - a) / way, (high - a) / way);
    let (start, end) = (start.max(s.min(t)), end.min(s.max(t)));
    (start < end).then_some([start, end])
}

/// Upright box on the map.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Block {
    pub center: DVec2,
    pub ahead: DVec2,
    /// Half of the width and of the length.
    pub half: DVec2,
    /// Lowest and highest point.
    pub height: [f64; 2],
}

/// How a box touches another one.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Touch {
    /// Direction in which the box leaves the other one the soonest, and the way until then.
    pub normal: DVec2,
    pub depth: f64,
    /// Point of the contact relative to the center of the box.
    pub arm: DVec2,
}

impl From<Solid> for Block {
    fn from(s: Solid) -> Block {
        Block { center: s.center, ahead: s.ahead, half: s.half, height: s.height }
    }
}

impl Block {
    /// Box around a hull whose center is at a position.
    pub fn new(hull: &Hull, position: DVec3, heading: f64) -> Block {
        let (middle, half) = ((hull.low + hull.high) / 2.0, (hull.high - hull.low) / 2.0);
        let ahead = ahead(heading);
        Block { center: flat(position) + right_of(ahead) * middle.x - ahead * middle.z, ahead, half: DVec2::new(half.x, half.z), height: [position.y + hull.low.y, position.y + hull.high.y] }
    }

    /// Box of a unit that blocks the way of vehicles.
    pub fn of(unit: &Unit) -> Option<Block> {
        let blocks = match &unit.motion {
            MotionState::Fixed => unit.alive(),
            MotionState::Vehicle(_) => true,
            MotionState::Aircraft(_) | MotionState::Helicopter(_) => unit.grounded() || unit.crash().is_some(),
            // A hovercraft on land.
            MotionState::Ship(_) => unit.hovers().is_some_and(|height| height > 0.0),
            _ => false,
        };
        blocks.then(|| Block::new(&unit.kind.hull, unit.position, heading(unit.forward())))
    }

    /// Half of the extent along a direction.
    pub fn extent(&self, direction: DVec2) -> f64 {
        self.ahead.dot(direction).abs() * self.half.y + right_of(self.ahead).dot(direction).abs() * self.half.x
    }

    /// Distance from the center to a corner.
    pub fn reach(&self) -> f64 {
        self.half.length()
    }

    /// Point on the map measured to the right of the center and ahead of it.
    fn own(&self, p: DVec2) -> DVec2 {
        DVec2::new((p - self.center).dot(right_of(self.ahead)), (p - self.center).dot(self.ahead))
    }

    /// Width of a frame around the box that just reaches a point, which is zero inside of the box.
    pub fn margin(&self, p: DVec2) -> f64 {
        (self.own(p).abs() - self.half).max_element().max(0.0)
    }

    /// Space between two boxes on the map along the axis on which they lie farthest apart, negative if they overlap.
    pub fn gap(&self, other: &Block) -> f64 {
        let offset = self.center - other.center;
        let along = |axis: DVec2| offset.dot(axis).abs() - self.extent(axis) - other.extent(axis);
        [self.ahead, right_of(self.ahead), other.ahead, right_of(other.ahead)].into_iter().map(along).fold(f64::NEG_INFINITY, f64::max)
    }

    /// Length of the shortest way on the map from one box to the other, which is zero if they touch.
    pub fn distance(&self, other: &Block) -> f64 {
        if self.gap(other) <= 0.0 {
            return 0.0;
        }
        // The shortest way between two boxes ends at a corner of one of them.
        let nearest = |a: &Block, b: &Block| {
            let corners = [(1.0, 1.0), (1.0, -1.0), (-1.0, 1.0), (-1.0, -1.0)].map(|(x, y)| a.center + right_of(a.ahead) * a.half.x * x + a.ahead * a.half.y * y);
            corners.into_iter().map(|c| (b.own(c).abs() - b.half).max(DVec2::ZERO).length()).fold(f64::INFINITY, f64::min)
        };
        nearest(self, other).min(nearest(other, self))
    }

    /// Whether a line meets the box with a frame of a given width around it.
    pub fn crosses(&self, from: DVec2, to: DVec2, frame: f64) -> bool {
        let (a, b, half) = (self.own(from), self.own(to), self.half + frame);
        let across = |i: usize, span| clip(span, a[i], b[i], [-half[i], half[i]]);
        across(0, [0.0, 1.0]).and_then(|s| across(1, s)).is_some()
    }

    /// Share of a line in the world after which it enters the box, or `None` if it passes beside, above or below.
    pub fn entry(&self, from: DVec3, to: DVec3) -> Option<f64> {
        self.passage(from, to).map(|span| span[0])
    }

    /// Shares of a line in the world between which it is inside of the box.
    pub fn passage(&self, from: DVec3, to: DVec3) -> Option<[f64; 2]> {
        let (a, b) = (self.own(flat(from)), self.own(flat(to)));
        let across = |i: usize, span| clip(span, a[i], b[i], [-self.half[i], self.half[i]]);
        across(0, [0.0, 1.0]).and_then(|s| across(1, s)).and_then(|s| clip(s, from.y, to.y, self.height))
    }

    /// The same box with a frame of a given width on all sides.
    pub fn grown(&self, frame: f64) -> Block {
        Block { half: self.half + frame, height: [self.height[0] - frame, self.height[1] + frame], ..*self }
    }

    /// Point of the box nearest to a place in the world, which is the place itself inside of it.
    pub fn nearest(&self, p: DVec3) -> DVec3 {
        let own = self.own(flat(p)).clamp(-self.half, self.half);
        let at = self.center + right_of(self.ahead) * own.x + self.ahead * own.y;
        DVec3::new(at.x, p.y.clamp(self.height[0], self.height[1]), at.y)
    }

    /// Farthest point relative to the center in a direction, which moves from one corner to the other while a face turns through it.
    fn support(&self, direction: DVec2) -> DVec2 {
        let along = |axis: DVec2, half: f64| axis * half * (axis.dot(direction) / FLUSH).clamp(-1.0, 1.0);
        along(right_of(self.ahead), self.half.x) + along(self.ahead, self.half.y)
    }

    pub fn touch(&self, other: &Block) -> Option<Touch> {
        let offset = self.center - other.center;
        if offset.length_squared() > (self.reach() + other.reach()).powi(2) || self.height[0] >= other.height[1] || other.height[0] >= self.height[1] {
            return None;
        }
        let axes = [(right_of(other.ahead), false), (other.ahead, false), (right_of(self.ahead), true), (self.ahead, true)];
        let mut least: Option<(DVec2, f64, bool)> = None;
        for (axis, own) in axes {
            let along = offset.dot(axis);
            let depth = self.extent(axis) + other.extent(axis) - along.abs();
            if depth <= 0.0 {
                return None;
            }
            if least.is_none_or(|(_, d, _)| depth < d) {
                least = Some((if along < 0.0 { -axis } else { axis }, depth, own));
            }
        }
        let (normal, depth, own) = least?;
        // The corner of one box lies in the face of the other one, and flush faces meet in the middle of what they share.
        let corner = if own { other.support(normal) - offset } else { self.support(-normal) };
        let side = right_of(normal);
        let (mine, its) = (self.extent(side), other.extent(side));
        let at = -offset.dot(side);
        let shared = ((at - its).max(-mine) + (at + its).min(mine)) / 2.0;
        let turned = if own { other } else { self };
        let skew = [turned.ahead, right_of(turned.ahead)].iter().map(|a| a.dot(normal).abs()).fold(1.0, f64::min);
        let share = (skew / FLUSH).min(1.0);
        let arm = normal * corner.dot(normal) + side * (shared + (corner.dot(side) - shared) * share);
        Some(Touch { normal, depth, arm })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block(x: f64, y: f64, heading: f64, half: [f64; 2]) -> Block {
        Block { center: DVec2::new(x, y), ahead: ahead(heading), half: half.into(), height: [0.0, 2.0] }
    }

    #[test]
    fn boxes_touch_at_corners_and_along_faces() {
        let wall = block(0.0, 0.0, 0.0, [10.0, 5.0]);
        // Flush below the wall, a little to the right.
        let touch = block(9.0, 7.5, 0.0, [2.0, 3.0]).touch(&wall).unwrap();
        assert!((touch.normal - DVec2::Y).length() < 1e-9 && (touch.depth - 0.5).abs() < 1e-9);
        assert!((touch.arm - DVec2::new(-0.5, -3.0)).length() < 1e-9, "{touch:?}");
        // The front left corner of a box that comes in at an angle.
        let slanted = block(0.0, 8.0, 0.5, [2.0, 3.0]);
        let touch = slanted.touch(&wall).unwrap();
        let corner = ahead(0.5) * 3.0 - right_of(ahead(0.5)) * 2.0;
        assert!((touch.normal - DVec2::Y).length() < 1e-9 && (touch.arm - corner).length() < 1e-9, "{touch:?}");
        assert!(block(0.0, 9.0, 0.5, [2.0, 3.0]).touch(&wall).is_none());
        // The corner of the other box in the own front.
        let touch = block(0.0, 9.0, 0.0, [2.0, 3.0]).touch(&block(1.0, 3.0, 0.785, [3.0, 3.0])).unwrap();
        assert!((touch.normal - DVec2::Y).length() < 1e-9 && (touch.arm.x - 1.0).abs() < 0.01, "{touch:?}");
        // One passes above the other.
        assert!(Block { height: [2.0, 4.0], ..slanted }.touch(&wall).is_none());
    }

    #[test]
    fn boxes_are_as_far_apart_as_their_nearest_points() {
        let wall = block(0.0, 0.0, 0.0, [10.0, 5.0]);
        let away = |x: f64, y: f64, heading: f64| wall.distance(&block(x, y, heading, [2.0, 3.0]));
        assert_eq!([away(0.0, 20.0, 0.0), away(15.0, 12.0, 0.0), away(11.0, 7.0, 0.0)], [12.0, 5.0, 0.0], "ahead, across the corners, and touching");
        // The corner of a turned box points at the middle of the wall.
        assert!((away(0.0, 20.0, 0.785) - (15.0 - 5.0 / 2f64.sqrt())).abs() < 1e-3);
    }

    #[test]
    fn ways_keep_their_width_from_boxes() {
        let house = block(0.0, 0.0, 0.0, [5.0, 5.0]);
        let crosses = |x: f64| house.crosses(DVec2::new(x, 20.0), DVec2::new(x, -20.0), 2.0);
        assert!(crosses(0.0) && crosses(6.9) && !crosses(7.1));
        assert!(!house.crosses(DVec2::new(0.0, 20.0), DVec2::new(0.0, 7.5), 2.0));
        assert_eq!((house.margin(DVec2::new(8.0, 9.0)), house.margin(DVec2::new(1.0, 1.0))), (4.0, 0.0));
    }

    #[test]
    fn lines_enter_boxes_only_at_their_height() {
        let house = block(0.0, 0.0, 0.0, [5.0, 5.0]);
        let entry = |from: [f64; 3], to: [f64; 3]| house.entry(from.into(), to.into());
        assert_eq!(entry([0.0, 1.0, 20.0], [0.0, 1.0, -20.0]), Some(0.375));
        assert_eq!(entry([0.0, 3.0, 20.0], [0.0, 3.0, -20.0]), None, "above the roof");
        assert_eq!(entry([0.0, 9.0, 20.0], [0.0, 1.0, -20.0]), None, "it comes down behind the house");
        assert_eq!(entry([0.0, 4.0, 20.0], [0.0, 0.0, -20.0]), Some(0.5), "through the roof");
        assert_eq!(entry([6.0, 1.0, 20.0], [6.0, 1.0, -20.0]), None, "beside it");
        assert_eq!(entry([0.0, 1.0, 20.0], [0.0, 1.0, 6.0]), None, "short of it");
    }
}
