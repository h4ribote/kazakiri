//! Moves of vehicles in tight places: turns with several changes of the direction, ways out of dead ends and past others.
//!
//! The search goes over places and headings, along the arcs that the vehicle can drive ahead and backward, and compares its real outline with the boxes around it. Like the search for ways it is spread over many ticks.

use super::block::{Block, ahead, right_of};
use super::way::{Cell, Gait, Table};
use crate::kind::Hull;
use crate::ship::wrap;
use glam::{DVec2, DVec3};
use kazakiri_data::unit::motion::Steering;
use kazakiri_terrain::Terrain;
use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::f64::consts::TAU;

/// How finely an attempt looks for a way.
struct Grain {
    /// Free space around the outline.
    space: f64,
    /// Length of one move.
    piece: f64,
    /// Side of a cell and number of headings that count as different.
    cell: f64,
    headings: i32,
}

/// Attempts one after the other, from ample space to hardly any.
const GRAINS: [Grain; 4] = [
    Grain { space: 0.4, piece: 2.0, cell: 1.0, headings: 32 },
    Grain { space: 0.15, piece: 2.0, cell: 1.0, headings: 32 },
    Grain { space: 0.1, piece: 0.8, cell: 0.4, headings: 96 },
    Grain { space: 0.02, piece: 0.4, cell: 0.2, headings: 240 },
];
/// Radius of the planned turns relative to the smallest one, which leaves the driver something to correct with.
const EASE: f64 = 1.1;
/// Farthest place from the start, and the most visits of an attempt.
const REACH: f64 = 50.0;
const LIMIT: usize = 12_000;
/// Places along a side of the table of estimated costs, the work of filling it in visits, the part of the width that it leaves out because of the distance between them, and the distance from the start within which it is always open.
const SIDE: usize = 2 * REACH as usize + 1;
const SURVEY: usize = 400;
const TIGHT: f64 = 0.4;
const ROOM: f64 = 2.5;
/// Side of the cells on which the ground counts as the same.
const GROUND: f64 = 2.0;
/// Cost of a way backward relative to one ahead, of a change of the direction in metres, and of a turn on the spot in metres per radian.
const BACKWARD: f64 = 1.5;
const SHIFTING: f64 = 4.0;
const SPINNING: f64 = 2.0;
/// Cost of the rest of the way behind the place at which the maneuver ends, relative to its length, and the weight of the estimated rest before it.
const LATER: f64 = 1.5;
const GREED: f64 = 1.3;
/// Distance along the way from a wanted place at which it is reached.
const NEAR: f64 = 1.5;
/// Costs are counted in shares of a metre.
const UNIT: f64 = 64.0;
/// Corrections of the steering: turn per metre for every radian beside the planned heading, and the angle toward the planned line for every metre beside it with its limit.
const STRAIGHTENING: f64 = 0.8;
const RETURNING: f64 = 0.25;
const SLANT: f64 = 0.5;

/// Place and heading of a vehicle.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Pose {
    pub at: DVec2,
    pub heading: f64,
}

/// Part of a maneuver without a change of the direction.
#[derive(Clone, Debug)]
pub(crate) struct Stretch {
    /// 1 ahead, -1 backward and 0 for a turn on the spot.
    pub gear: f64,
    /// Length of a move.
    piece: f64,
    /// Ends of the moves with the steering that leads to each of them.
    pub moves: Vec<(Pose, f64)>,
}

impl Stretch {
    /// Way that is left from a place, and the steering that leads along the moves. Moves that are done are dropped.
    pub fn follow(&mut self, now: Pose, radius: f64) -> (f64, f64) {
        let beside = |to: &Pose| {
            let (offset, nose) = (to.at - now.at, ahead(to.heading));
            (offset.dot(nose) * self.gear, offset.dot(right_of(nose)))
        };
        let done = self.moves.iter().take_while(|(to, _)| beside(to).0 <= 0.0).count();
        let Some((next, curve)) = self.moves.get(done).copied() else {
            self.moves.clear();
            return (0.0, 0.0);
        };
        let (along, side) = beside(&next);
        // Place and heading of the planned line beside the vehicle.
        let line = side + curve * along * along / (2.0 * radius * EASE);
        let heading = next.heading - self.gear * along * curve / (radius * EASE);
        let slant = (RETURNING * line).clamp(-SLANT, SLANT);
        let off = wrap(heading - now.heading) + self.gear * slant;
        self.moves.drain(..done);
        (along + (self.moves.len() - 1) as f64 * self.piece, curve / EASE + self.gear * radius * STRAIGHTENING * off)
    }

    /// Distance from the planned line at the next move.
    pub fn astray(&self, now: Pose) -> f64 {
        self.moves.first().map_or(0.0, |(to, _)| (to.at - now.at).dot(right_of(ahead(to.heading))).abs())
    }
}

/// Place that a maneuver may end at.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Place {
    pub at: DVec2,
    /// Direction of the way there, and the angle beside it at which the vehicle can go on.
    pub heading: f64,
    pub slack: f64,
    /// Distance to the side at which it still counts.
    pub beside: f64,
    /// Length of the way from there to the last wanted place.
    pub left: f64,
}

impl Place {
    /// Distance and angle that a vehicle is short of it, given which part of the line across the way is free.
    fn missing(&self, pose: Pose, [left, right]: [f64; 2]) -> (f64, f64) {
        let (offset, nose) = (pose.at - self.at, ahead(self.heading));
        let across = offset.dot(right_of(nose));
        let way = (offset.dot(nose).abs() - NEAR).max(0.0).hypot(across - across.clamp(left, right));
        (way, (wrap(self.heading - pose.heading).abs() - self.slack).max(0.0))
    }
}

#[derive(Clone, Copy)]
struct Node {
    pose: Pose,
    cost: u32,
    before: u32,
    gear: f64,
    curve: f64,
    closed: bool,
}

/// State of a search.
pub(crate) enum Outcome {
    Pending,
    Found(Vec<Stretch>),
    /// No wanted place can be reached.
    Nothing,
}

/// Search for the moves of one vehicle.
pub(crate) struct Search {
    hull: Hull,
    steering: Steering,
    gait: Gait,
    start: Pose,
    /// Boxes with their size and the space between them and the vehicle at the start.
    boxes: Vec<(Block, f64, f64)>,
    /// Wanted places, each with the free part of the line across the way there.
    places: Vec<(Place, [f64; 2])>,
    /// Their different headings with the angle beside them that will do, and the shortest rest of the way after them.
    headings: Vec<(f64, f64, f64)>,
    /// Estimated costs from the places around the start to the end of the way, one per metre and row by row.
    rest: Vec<u32>,
    /// Attempt that goes on, and its visits.
    attempt: usize,
    visits: usize,
    nodes: Vec<Node>,
    known: Table<u32>,
    /// Nodes that wait, with the estimated cost of the way through them. The last value marks the end of a maneuver there.
    open: BinaryHeap<(Reverse<u32>, u32, bool)>,
    /// Whether the ground of a cell is passable.
    ground: Table<bool>,
    end: Option<Option<u32>>,
    /// Time of the last question.
    pub used: f64,
}

impl Search {
    /// Search for a way from a place to one of others. A vehicle that already is closer to a box than wanted may stay so.
    pub fn new(hull: Hull, steering: Steering, gait: Gait, start: Pose, around: impl Iterator<Item = Block>, places: Vec<Place>, now: f64) -> Search {
        let own = outline(&hull, start);
        let near = around.filter(|b| b.center.distance(start.at) < REACH + b.reach() + own.reach());
        let boxes = near.map(|b| (b, b.reach() + own.reach(), own.gap(&b))).collect();
        let places = places.into_iter().map(|p| (p, [-p.beside, p.beside])).collect();
        Search { hull, steering, gait, start, boxes, places, headings: vec![], rest: vec![], attempt: 0, visits: 0, nodes: vec![], known: Table::default(), open: BinaryHeap::new(), ground: Table::default(), end: None, used: now }
    }

    /// Cell of the table of the estimated costs, or `None` outside of it.
    fn index(&self, at: DVec2) -> Option<usize> {
        let cell = (at - self.start.at).round();
        (cell.abs().max_element() <= REACH).then_some(((cell.y + REACH) * SIDE as f64 + cell.x + REACH) as usize)
    }

    /// Finds the shortest ways around the boxes from every place in reach to the wanted ones, for a vehicle that is as short as it is wide.
    fn survey(&mut self) {
        let half = (self.hull.high.x - self.hull.low.x) / 2.0 - TIGHT;
        let place = |i: usize| self.start.at + DVec2::new((i % SIDE) as f64, (i / SIDE) as f64) - REACH;
        let mut closed = vec![false; SIDE * SIDE];
        for (b, ..) in &self.boxes {
            let reach = b.half.length() + half;
            let [low, high] = [-reach, reach].map(|r| (b.center + r - self.start.at + REACH).clamp(DVec2::ZERO, DVec2::splat(SIDE as f64 - 1.0)).round().as_usizevec2());
            for i in (low.y..=high.y).flat_map(|y| (low.x..=high.x).map(move |x| y * SIDE + x)) {
                closed[i] |= b.margin(place(i)) < half;
            }
        }
        let mut rest = vec![u32::MAX; SIDE * SIDE];
        let mut open: BinaryHeap<(Reverse<u32>, usize)> = BinaryHeap::new();
        let mut places = vec![];
        for (p, _) in &self.places {
            let side = right_of(ahead(p.heading));
            let free = |k: i32| self.index(p.at + side * k as f64).filter(|i| !closed[*i]);
            // Only free places beside it that belong together count, because a wall may stand between them and others.
            let count = p.beside.floor() as i32;
            let Some(first) = (0..=count).flat_map(|k| [k, -k]).find(|k| free(*k).is_some()) else { continue };
            let [low, high] = [-1, 1].map(|s| (1..=2 * count).map(|k| first + s * k).take_while(|k| k.abs() <= count && free(*k).is_some()).last().unwrap_or(first));
            for i in (low..=high).filter_map(free) {
                let cost = (LATER * p.left * UNIT) as u32;
                if cost < rest[i] {
                    rest[i] = cost;
                    open.push((Reverse(cost), i));
                }
            }
            places.push((*p, [low as f64 - 0.5, high as f64 + 0.5]));
        }
        self.places = places;
        for (p, _) in &self.places {
            match self.headings.iter_mut().find(|(h, slack, _)| wrap(h - p.heading).abs() < 0.02 && *slack == p.slack) {
                Some(known) => known.2 = known.2.min(p.left),
                None => self.headings.push((p.heading, p.slack, p.left)),
            }
        }
        while let Some((Reverse(cost), i)) = open.pop() {
            if cost > rest[i] {
                continue;
            }
            let (x, y) = ((i % SIDE) as i32, (i / SIDE) as i32);
            for (dx, dy) in (-1..=1).flat_map(|dx| (-1..=1).map(move |dy| (dx, dy))) {
                let (x, y) = (x + dx, y + dy);
                if x.min(y) < 0 || x.max(y) >= SIDE as i32 {
                    continue;
                }
                let there = y as usize * SIDE + x as usize;
                let cost = cost + (GREED * f64::from(dx * dx + dy * dy).sqrt() * UNIT) as u32;
                // The vehicle has room where it is, whatever the table says.
                if cost < rest[there] && (!closed[there] || place(there).distance(self.start.at) < ROOM) {
                    rest[there] = cost;
                    open.push((Reverse(cost), there));
                }
            }
        }
        self.rest = rest;
    }

    fn begin(&mut self) {
        (self.nodes, self.known, self.open, self.visits) = (vec![], Table::default(), BinaryHeap::new(), 0);
        self.add(Node { pose: self.start, cost: 0, before: 0, gear: 0.0, curve: 0.0, closed: false });
    }

    /// Whether the search goes on.
    pub fn pending(&self) -> bool {
        self.end.is_none()
    }

    pub fn outcome(&self) -> Outcome {
        match self.end {
            None => Outcome::Pending,
            Some(None) => Outcome::Nothing,
            Some(Some(end)) => Outcome::Found(self.stretches(end)),
        }
    }

    fn key(&self, pose: Pose) -> Cell {
        let Grain { cell, headings, .. } = GRAINS[self.attempt];
        let turn = (pose.heading / TAU * headings as f64).round() as i32;
        let cell = ((pose.at - self.start.at) / cell).round();
        (cell.x as i32 * headings + turn.rem_euclid(headings), cell.y as i32)
    }

    /// Whether the vehicle has room at a place, on ground that carries it. Beside boxes that it is close to at the start it needs no more than there.
    fn fits(&mut self, terrain: &Terrain, pose: Pose) -> bool {
        let (space, own) = (GRAINS[self.attempt].space, outline(&self.hull, pose));
        if self.boxes.iter().any(|(b, reach, now)| b.center.distance_squared(own.center) < (reach + space).powi(2) && own.gap(b) < space.min(now - 0.02)) {
            return false;
        }
        let cell = (pose.at / GROUND).floor();
        let (gait, start) = (self.gait, self.start.at);
        // On ground that is already too bad, the ground does not decide.
        *self.ground.entry((cell.x as i32, cell.y as i32)).or_insert_with(|| gait.passes(terrain, pose.at, pose.at) || !gait.passes(terrain, start, start))
    }

    /// Estimated cost from a place to the end of the way, or `None` if no wanted place can be reached from it.
    fn estimate(&self, pose: Pose) -> Option<f64> {
        let around = self.index(pose.at).map(|i| self.rest[i]).filter(|r| *r < u32::MAX)? as f64 / UNIT;
        let turning = if let Steering::Radius(radius) = self.steering { *radius } else { SPINNING };
        let turn = |(heading, slack, left): &(f64, f64, f64)| GREED * turning * (wrap(heading - pose.heading).abs() - slack).max(0.0) + LATER * left;
        Some(self.headings.iter().map(turn).fold(f64::INFINITY, f64::min).max(around))
    }

    /// Notes a better way to a place.
    fn add(&mut self, node: Node) {
        let (i, key) = (self.nodes.len() as u32, self.key(node.pose));
        if let Some(known) = self.known.get(&key).map(|k| &self.nodes[*k as usize])
            && (known.closed || known.cost <= node.cost)
        {
            return;
        }
        let Some(rest) = self.estimate(node.pose) else { return };
        self.known.insert(key, i);
        self.nodes.push(node);
        self.open.push((Reverse(node.cost + (rest * UNIT) as u32), i, false));
    }

    /// Visits places until a share of work is used up, and returns how much it was.
    pub fn advance(&mut self, terrain: &Terrain, share: usize) -> usize {
        let mut work = 0;
        if self.pending() && self.rest.is_empty() {
            self.survey();
            self.begin();
            work += SURVEY;
        }
        while work < share && self.pending() {
            work += 1;
            self.visits += 1;
            match self.open.pop().filter(|_| self.visits <= LIMIT) {
                Some((_, i, true)) => self.end = Some(Some(i)),
                Some((_, i, false)) => self.visit(terrain, i),
                None if self.attempt + 1 < GRAINS.len() => {
                    self.attempt += 1;
                    self.begin();
                }
                None => self.end = Some(None),
            }
        }
        work
    }

    fn visit(&mut self, terrain: &Terrain, i: u32) {
        let node = self.nodes[i as usize];
        if node.closed || self.known[&self.key(node.pose)] != i {
            return;
        }
        self.nodes[i as usize].closed = true;
        let there = |(p, free): &&(Place, [f64; 2])| p.missing(node.pose, *free) == (0.0, 0.0);
        if let Some(left) = self.places.iter().filter(there).map(|(p, _)| p.left).min_by(f64::total_cmp) {
            self.open.push((Reverse(node.cost + (LATER * left * UNIT) as u32), i, true));
        }
        let moves: &[(f64, f64)] = match self.steering {
            Steering::Radius(_) => &[(1.0, 0.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 0.0), (-1.0, -1.0), (-1.0, 1.0)],
            Steering::Pivot(_) => &[(1.0, 0.0), (-1.0, 0.0), (0.0, -1.0), (0.0, 1.0)],
        };
        let Grain { piece, headings, .. } = GRAINS[self.attempt];
        let spin = TAU / headings as f64;
        for (gear, curve) in moves.iter().copied() {
            let turn = match self.steering {
                Steering::Radius(radius) => gear * piece * curve / (*radius * EASE),
                Steering::Pivot(_) => curve * spin,
            };
            let pose = Pose { at: node.pose.at + ahead(node.pose.heading + turn / 2.0) * gear * piece, heading: wrap(node.pose.heading + turn) };
            let known = self.known.get(&self.key(pose)).is_some_and(|k| self.nodes[*k as usize].closed);
            if known || pose.at.distance(self.start.at) > REACH || !self.fits(terrain, pose) {
                continue;
            }
            let length = if gear > 0.0 { piece } else if gear < 0.0 { BACKWARD * piece } else { SPINNING * spin };
            let shift = if gear * node.gear < 0.0 || node.before == i && gear < 0.0 { SHIFTING } else { 0.0 };
            self.add(Node { pose, cost: node.cost + ((length + shift) * UNIT) as u32, before: i, gear, curve, closed: false });
        }
    }

    /// The moves that lead to a node.
    fn stretches(&self, end: u32) -> Vec<Stretch> {
        let mut nodes = vec![];
        let mut i = end;
        while i != 0 {
            nodes.push(&self.nodes[i as usize]);
            i = self.nodes[i as usize].before;
        }
        let mut stretches: Vec<Stretch> = vec![];
        for node in nodes.into_iter().rev() {
            if stretches.last().is_none_or(|s| s.gear != node.gear) {
                stretches.push(Stretch { gear: node.gear, piece: GRAINS[self.attempt].piece, moves: vec![] });
            }
            stretches.last_mut().unwrap().moves.push((node.pose, node.curve));
        }
        stretches
    }
}

/// Outline of a vehicle at a place.
fn outline(hull: &Hull, pose: Pose) -> Block {
    Block::new(hull, DVec3::new(pose.at.x, 0.0, pose.at.y), pose.heading)
}

#[cfg(test)]
mod tests {
    use super::*;
    use kazakiri_data::unit::Motion;

    /// Result of a search for a truck in a street of a width that is closed in the south, with the front to the south.
    fn turn(width: f64, end: DVec2) -> (Outcome, Vec<Block>) {
        let library = kazakiri_testing::library();
        let terrain = Terrain::new(&library.maps[&"test:archipelago".into()], &library).unwrap();
        let Motion::Vehicle(spec) = &library.units[&"std:truck".into()].value.motion else { panic!("a truck is a vehicle") };
        let half = DVec3::new(*spec.width / 2.0, 1.0, *spec.length / 2.0);
        // The airfield is level, and its middle is the middle of the street.
        let middle = DVec2::new(130.0, 40.0);
        let house = |x: f64, y: f64| Block { center: middle + DVec2::new(x, y), ahead: DVec2::NEG_Y, half: DVec2::new(20.0, 30.0), height: [0.0, 9.0] };
        let houses = vec![house(-20.0 - width / 2.0, -10.0), house(20.0 + width / 2.0, -10.0), house(0.0, 40.0)];
        let place = Place { at: middle + end, heading: 0.0, slack: 0.5, beside: 1.5, left: 0.0 };
        let start = Pose { at: middle, heading: std::f64::consts::PI };
        let mut search = Search::new(Hull { low: -half, high: half }, spec.steering, Gait::new(spec), start, houses.iter().copied(), vec![place], 0.0);
        while search.pending() {
            search.advance(&terrain, 1000);
        }
        (search.outcome(), houses)
    }

    #[test]
    fn a_truck_turns_in_several_moves_clear_of_the_houses() {
        let (outcome, houses) = turn(10.0, DVec2::new(0.0, -30.0));
        let Outcome::Found(stretches) = outcome else { panic!("finds no way") };
        assert!(stretches.len() >= 3 && stretches.windows(2).all(|w| w[0].gear != w[1].gear), "{} stretches", stretches.len());
        let half = DVec3::new(1.25, 1.0, 3.6);
        let poses: Vec<Pose> = stretches.iter().flat_map(|s| s.moves.iter().map(|m| m.0)).collect();
        assert!(poses.iter().all(|p| houses.iter().all(|h| outline(&Hull { low: -half, high: half }, *p).gap(h) > 0.05)));
        assert!(poses.windows(2).all(|w| w[0].at.distance(w[1].at) < 2.01 && wrap(w[0].heading - w[1].heading).abs() < 0.3));
        assert!(wrap(poses[poses.len() - 1].heading).abs() < 0.51);
    }

    #[test]
    fn a_vehicle_on_tracks_gets_out_from_between_two_corners() {
        let library = kazakiri_testing::library();
        let terrain = Terrain::new(&library.maps[&"test:archipelago".into()], &library).unwrap();
        let Motion::Vehicle(spec) = &library.units[&"std:ifv".into()].value.motion else { panic!("an infantry fighting vehicle is a vehicle") };
        let (half, middle) = (DVec3::new(1.565, 1.0, 3.35), DVec2::new(130.0, 40.0));
        // Houses along a narrow bend of a street, of which two touch the vehicle nearly at opposite corners.
        let house = |x: f64, y: f64, heading: f64, half: [f64; 2]| Block { center: middle + DVec2::new(x, y), ahead: ahead(heading.to_radians()), half: half.into(), height: [0.0, 9.0] };
        let houses = [house(9.86, 2.88, -20.2, [3.1, 4.5]), house(-0.16, -6.84, 157.2, [3.1, 4.5]), house(-0.91, 7.65, -28.6, [3.9, 4.5]), house(-6.99, -3.53, 151.4, [3.9, 4.5]), house(5.86, -9.23, 160.0, [3.1, 4.5])];
        let place = Place { at: middle + DVec2::new(-17.0, 18.0), heading: -0.75 * std::f64::consts::PI, slack: 0.5, beside: 5.0, left: 0.0 };
        let start = Pose { at: middle, heading: -116f64.to_radians() };
        let mut search = Search::new(Hull { low: -half, high: half }, spec.steering, Gait::new(spec), start, houses.into_iter(), vec![place], 0.0);
        while search.pending() {
            search.advance(&terrain, 1000);
        }
        assert!(matches!(search.outcome(), Outcome::Found(_)), "no way in {} attempts, {} visits in the last one", search.attempt + 1, search.visits);
        assert_eq!(search.attempt, GRAINS.len() - 1, "coarser moves are enough");
    }

    #[test]
    fn a_place_behind_a_wall_is_not_reached() {
        assert!(matches!(turn(10.0, DVec2::new(25.0, -20.0)).0, Outcome::Nothing));
        assert!(matches!(turn(10.0, DVec2::new(0.0, 45.0)).0, Outcome::Nothing));
    }
}
