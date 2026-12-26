//! Searches the way of a road between two places: around steep slopes and water, and in wide bends up a mountain.

use super::distance_to_segment;
use glam::{DVec2, IVec2};
use std::cmp::Reverse;
use std::collections::BinaryHeap;

/// Steps from one crossing of the grid to others, clockwise, beginning with the direction of the goal. Their directions differ by about a sixteenth of a full turn.
const STEPS: [IVec2; 16] = [
    IVec2::new(1, 0),
    IVec2::new(2, 1),
    IVec2::new(1, 1),
    IVec2::new(1, 2),
    IVec2::new(0, 1),
    IVec2::new(-1, 2),
    IVec2::new(-1, 1),
    IVec2::new(-2, 1),
    IVec2::new(-1, 0),
    IVec2::new(-2, -1),
    IVec2::new(-1, -1),
    IVec2::new(-1, -2),
    IVec2::new(0, -1),
    IVec2::new(1, -2),
    IVec2::new(1, -1),
    IVec2::new(2, -1),
];
/// Largest turn from one step to the next, in sixteenths.
const TURN: usize = 2;
/// Smallest side of the cells of the grid, and the largest number of cells between both places.
const CELL: f64 = 24.0;
const CELLS: f64 = 120.0;
/// Ground below this height needs a dam.
const DRY: f64 = 2.0;
/// Marks a first step.
const FIRST: u8 = u8::MAX;

/// Rectangular part of a grid whose first axis leads from one place to another.
struct Field<G> {
    from: DVec2,
    /// Way to the next crossing in the direction of the goal.
    ahead: DVec2,
    side: f64,
    low: IVec2,
    size: IVec2,
    goal: IVec2,
    /// Slope that the road can follow.
    steepest: f64,
    ground: G,
    heights: Vec<f32>,
}

impl<G: Fn(DVec2) -> Option<f64>> Field<G> {
    fn place(&self, c: IVec2) -> DVec2 {
        self.from + self.ahead * c.x as f64 + self.ahead.perp() * c.y as f64
    }

    fn index(&self, c: IVec2) -> usize {
        ((c.y - self.low.y) * self.size.x + c.x - self.low.x) as usize
    }

    fn at(&self, index: usize) -> IVec2 {
        self.low + IVec2::new(index as i32 % self.size.x, index as i32 / self.size.x)
    }

    /// Height of the ground, or infinity where no road may lead.
    fn height(&mut self, c: IVec2) -> f64 {
        let i = self.index(c);
        if self.heights[i].is_nan() {
            self.heights[i] = (self.ground)(self.place(c)).map_or(f32::INFINITY, |h| h as f32);
        }
        self.heights[i] as f64
    }

    /// Cost of a step in metres of level road, if it is possible.
    fn step(&mut self, c: IVec2, d: usize) -> Option<f64> {
        let next = c + STEPS[d];
        if next.cmplt(self.low).any() || next.cmpge(self.low + self.size).any() {
            return None;
        }
        let (mut a, mut b) = (self.height(c), self.height(next));
        // Roads may begin and end where none may lead through.
        if a.is_infinite() && c == IVec2::ZERO {
            a = b;
        }
        if b.is_infinite() && next == self.goal {
            b = a;
        }
        if a.is_infinite() || b.is_infinite() {
            return None;
        }
        let length = STEPS[d].as_dvec2().length() * self.side;
        let effort = (b.max(DRY) - a.max(DRY)).abs() / length / self.steepest;
        // Cuts and dams lead over short steep places, and the more of them are needed the more they cost.
        let slope = 0.6 * effort * effort + 4.0 * (effort - 1.0).max(0.0) + 15.0 * (effort - 1.8).max(0.0);
        Some(length * (1.0 + slope + if b < DRY { 5.0 } else { 0.0 }))
    }

    /// Least cost from a crossing to the goal.
    fn rest(&self, c: IVec2) -> f64 {
        (self.goal - c).as_dvec2().length() * self.side
    }
}

/// Finds the best way as points without the first one. `ground` gives the height of the ground, or nothing where no road may lead. The way begins about in the given direction.
pub(super) fn search(from: DVec2, to: DVec2, steepest: f64, heading: Option<DVec2>, ground: impl Fn(DVec2) -> Option<f64>) -> Option<Vec<DVec2>> {
    let cells = (from.distance(to) / CELL).round().clamp(1.0, CELLS);
    let ahead = (to - from) / cells;
    let goal = IVec2::new(cells as i32, 0);
    let (margin, aside) = ((cells * 0.4).max(20.0) as i32, (cells * 0.7).max(20.0) as i32);
    let (low, size) = (IVec2::new(-margin, -aside), IVec2::new(goal.x + 2 * margin + 1, 2 * aside + 1));
    let count = (size.x * size.y) as usize;
    let mut field = Field { from, ahead, side: ahead.length(), low, size, goal, steepest, ground, heights: vec![f32::NAN; count] };

    // A state is a crossing with the direction of the last step.
    let mut costs = vec![f32::INFINITY; count * STEPS.len()];
    let mut before = vec![FIRST; costs.len()];
    let mut done = vec![false; costs.len()];
    let mut open: BinaryHeap<Reverse<(u64, usize)>> = BinaryHeap::new();
    let rank = |cost: f64, rest: f64| ((cost + rest) * 16.0) as u64;
    let bend = field.side * 0.12;
    for (d, step) in STEPS.into_iter().enumerate() {
        let way = ahead * step.x as f64 + ahead.perp() * step.y as f64;
        if heading.is_some_and(|h| h.angle_to(way).abs() > 0.9) {
            continue;
        }
        if let Some(cost) = field.step(IVec2::ZERO, d) {
            let state = field.index(step) * STEPS.len() + d;
            costs[state] = cost as f32;
            open.push(Reverse((rank(cost, field.rest(step)), state)));
        }
    }
    while let Some(Reverse((_, state))) = open.pop() {
        if std::mem::replace(&mut done[state], true) {
            continue;
        }
        let (c, d) = (field.at(state / STEPS.len()), state % STEPS.len());
        if c == goal {
            let mut points = vec![to];
            let (mut c, mut d) = (c, d);
            loop {
                let last = before[field.index(c) * STEPS.len() + d];
                c -= STEPS[d];
                points.push(field.place(c));
                if last == FIRST {
                    break;
                }
                d = last as usize;
            }
            points.reverse();
            return Some(simplify(&points, field.side * 0.3).split_off(1));
        }
        for turn in 0..=2 * TURN {
            let next = (d + STEPS.len() + turn - TURN) % STEPS.len();
            let Some(cost) = field.step(c, next) else { continue };
            let cost = costs[state] as f64 + cost + bend * turn.abs_diff(TURN).pow(2) as f64;
            let reached = c + STEPS[next];
            let target = field.index(reached) * STEPS.len() + next;
            if (cost as f32) < costs[target] {
                costs[target] = cost as f32;
                before[target] = d as u8;
                open.push(Reverse((rank(cost, field.rest(reached)), target)));
            }
        }
    }
    None
}

/// Leaves out points that lie closer to the remaining line than a distance.
pub(super) fn simplify(points: &[DVec2], distance: f64) -> Vec<DVec2> {
    let (a, b) = (points[0], points[points.len() - 1]);
    let far = (1..points.len() - 1).map(|i| (i, distance_to_segment(points[i], a, b).0)).max_by(|x, y| x.1.total_cmp(&y.1)).filter(|(_, d)| *d > distance);
    match far {
        None => vec![a, b],
        Some((i, _)) => {
            let mut out = simplify(&points[..=i], distance);
            out.pop();
            out.extend(simplify(&points[i..], distance));
            out
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Length of a way and the steepest slope of a hill on it, measured over a hundred metres, because roads smooth the ground in tight bends.
    fn measure(points: &[DVec2], hill: impl Fn(DVec2) -> f64) -> (f64, f64) {
        let length: f64 = points.windows(2).map(|w| w[0].distance(w[1])).sum();
        let track = super::super::roads::Track::new(points.to_vec());
        let slopes = (0..(length / 10.0) as usize - 10).map(|i| i as f64 * 10.0).map(|way| (hill(track.at(way + 100.0)) - hill(track.at(way))).abs() / 100.0);
        (length, slopes.fold(0.0, f64::max))
    }

    #[test]
    fn ways_lead_around_what_no_road_can_cross() {
        let (from, to) = (DVec2::new(-900.0, 100.0), DVec2::new(800.0, -200.0));
        // Straight on level ground, and around a lake with a gap in the north.
        let straight = search(from, to, 0.1, None, |_| Some(5.0)).unwrap();
        assert_eq!(straight, [to]);
        let lake = |p: DVec2| (p.x.abs() > 60.0 || p.y < -400.0).then_some(5.0);
        let mut around = vec![from];
        around.extend(search(from, to, 0.1, None, lake).unwrap());
        assert!(around.windows(2).all(|w| (0..=20).all(|i| lake(w[0].lerp(w[1], i as f64 / 20.0)).is_some())));
        let length = measure(&around, |_| 0.0).0;
        assert!((1850.0..2300.0).contains(&length), "{length:.0} m");
        assert!(search(from, to, 0.1, None, |p| (p.x.abs() > 60.0).then_some(5.0)).is_none());
    }

    #[test]
    fn mountains_are_climbed_in_wide_bends() {
        // A slope of a quarter, on which the road may climb by a tenth.
        let hill = |p: DVec2| 5.0 - p.y * 0.25;
        let (from, to) = (DVec2::ZERO, DVec2::new(0.0, -600.0));
        let mut points = vec![from];
        points.extend(search(from, to, 0.1, None, |p| (p.x.abs() < 400.0).then(|| hill(p))).unwrap());
        let (length, slope) = measure(&points, hill);
        assert!((1200.0..2400.0).contains(&length) && slope < 0.2, "{length:.0} m with a slope of {slope:.2}");
    }

    #[test]
    fn ways_go_on_in_the_direction_from_which_they_come() {
        let to = DVec2::new(600.0, 0.0);
        let points = search(DVec2::ZERO, to, 0.1, Some(DVec2::NEG_X), |_| Some(5.0)).unwrap();
        assert!(points[0].x < 0.0 && points[points.len() - 1] == to);
    }
}
