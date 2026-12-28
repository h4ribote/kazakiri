//! Ways of helicopters behind hills. A search over a grid compares the ways to several places by their length and by how much of them known enemies see.

use super::hover::Flight;
use crate::world::World;
use glam::DVec3;
use std::cmp::Reverse;
use std::collections::BinaryHeap;

/// Least side of a cell, and most cells along a side of the grid.
const CELL: f64 = 250.0;
const MOST: usize = 64;
/// Room around the beginning and the ends of the ways.
const MARGIN: f64 = 1500.0;
/// Cells from which the search goes on in one moment.
const AT_ONCE: usize = 12;
/// Length that a metre counts for more for every enemy that sees it, and near one, as well as the distances up to which both hold.
const SEEN: f64 = 3.0;
const FAR: f64 = 8000.0;
const NEAR: f64 = 12.0;
const DANGER: f64 = 1500.0;
/// Height above the ground of the eyes of a crew that might see the helicopter.
const EYES: f64 = 2.5;

#[derive(Clone, Copy, Debug)]
struct Cell {
    /// Least cost of a way to its middle so far, and the cell from which it comes.
    cost: f64,
    from: usize,
    done: bool,
    /// Cost of a metre in it, as soon as somebody has asked for it.
    strain: Option<f64>,
}

/// Search for the best way to one of several places.
#[derive(Clone, Debug)]
pub(super) struct Sneak {
    /// Corner with the least coordinates, side of a cell, and cells along the two sides of the grid.
    corner: DVec3,
    side: f64,
    size: [usize; 2],
    cells: Vec<Cell>,
    /// Cells to go on from, by their cost in millimetres of a way that nobody sees.
    open: BinaryHeap<Reverse<(u64, usize)>>,
    start: DVec3,
    /// Places with what each of them costs apart from the way.
    ends: Vec<(DVec3, f64)>,
    /// Eyes of the enemies.
    eyes: Vec<DVec3>,
    /// Least cost including a place, and the number of that place.
    best: Option<(f64, usize)>,
}

/// Whether land leaves a line from the eyes of an enemy to a point free.
pub(super) fn sees(world: &World, enemy: DVec3, point: DVec3) -> bool {
    !world.terrain.blocks(eyes(world, enemy), point)
}

fn eyes(world: &World, enemy: DVec3) -> DVec3 {
    enemy.with_y(world.terrain.surface(enemy.x, enemy.z) + EYES)
}

impl Sneak {
    /// Begins a search from a place to others, each with its own cost, past enemies at known places.
    pub fn new(world: &World, start: DVec3, ends: Vec<(DVec3, f64)>, enemies: &[DVec3]) -> Sneak {
        let all = || ends.iter().map(|e| e.0).chain([start]);
        let low = all().fold(DVec3::INFINITY, DVec3::min) - MARGIN;
        let high = all().fold(DVec3::NEG_INFINITY, DVec3::max) + MARGIN;
        let side = CELL.max((high - low).with_y(0.0).max_element() / MOST as f64);
        let size = [high.x - low.x, high.z - low.z].map(|l| ((l / side).ceil() as usize).max(1));
        let cells = vec![Cell { cost: f64::INFINITY, from: 0, done: false, strain: None }; size[0] * size[1]];
        let mut s = Sneak { corner: low, side, size, cells, open: BinaryHeap::new(), start, ends, eyes: enemies.iter().map(|e| eyes(world, *e)).collect(), best: None };
        let first = s.cell(start);
        (s.cells[first].cost, s.cells[first].from) = (0.0, first);
        s.open.push(Reverse((0, first)));
        s
    }

    fn cell(&self, p: DVec3) -> usize {
        let along = |v: f64, i: usize| ((v / self.side) as usize).min(self.size[i] - 1);
        along(p.z - self.corner.z, 1) * self.size[0] + along(p.x - self.corner.x, 0)
    }

    fn middle(&self, cell: usize) -> DVec3 {
        let [x, z] = [cell % self.size[0], cell / self.size[0]].map(|i| (i as f64 + 0.5) * self.side);
        DVec3::new(self.corner.x + x, 0.0, self.corner.z + z)
    }

    /// Cost of a metre of flight in a cell.
    fn strain(&mut self, world: &World, flight: &Flight, cell: usize) -> f64 {
        if let Some(s) = self.cells[cell].strain {
            return s;
        }
        let p = self.middle(cell);
        let p = p.with_y(flight.floor(p));
        let seen = self.eyes.iter().filter(|e| e.distance(p) < FAR && !world.terrain.blocks(**e, p)).count() as f64;
        let near = self.eyes.iter().any(|e| e.distance(p) < DANGER);
        let strain = 1.0 + SEEN * seen + if near { NEAR } else { 0.0 };
        self.cells[cell].strain = Some(strain);
        strain
    }

    /// Goes on for one moment. Gives the number of the best place and the points of the way there as soon as it is found.
    pub fn go_on(&mut self, world: &World, flight: &Flight) -> Option<(usize, Vec<DVec3>)> {
        for _ in 0..AT_ONCE {
            let next = self.open.pop().map(|Reverse((_, cell))| cell);
            let bound = self.best.map_or(f64::INFINITY, |b| b.0);
            let Some(cell) = next.filter(|c| self.cells[*c].cost < bound) else {
                return self.best.map(|(_, end)| (end, self.way(world, flight, end)));
            };
            if std::mem::replace(&mut self.cells[cell].done, true) {
                continue;
            }
            let cost = self.cells[cell].cost;
            for (i, (end, own)) in self.ends.iter().enumerate() {
                if self.cell(*end) == cell && self.best.is_none_or(|b| cost + own < b.0) {
                    self.best = Some((cost + own, i));
                }
            }
            let strain = self.strain(world, flight, cell);
            let (column, row) = (cell % self.size[0], cell / self.size[0]);
            for z in row.saturating_sub(1)..=(row + 1).min(self.size[1] - 1) {
                for x in column.saturating_sub(1)..=(column + 1).min(self.size[0] - 1) {
                    let other = z * self.size[0] + x;
                    if self.cells[other].done {
                        continue;
                    }
                    let length = self.side * if x != column && z != row { 2f64.sqrt() } else { 1.0 };
                    let sum = cost + length * (strain + self.strain(world, flight, other)) / 2.0;
                    if sum < self.cells[other].cost {
                        (self.cells[other].cost, self.cells[other].from) = (sum, cell);
                        self.open.push(Reverse(((sum * 1000.0) as u64, other)));
                    }
                }
            }
        }
        None
    }

    /// Cost of a straight line.
    fn straight(&mut self, world: &World, flight: &Flight, a: DVec3, b: DVec3) -> f64 {
        let length = (b - a).with_y(0.0).length();
        let parts = (2.0 * length / self.side).ceil().max(1.0) as usize;
        let mut sum = 0.0;
        for i in 0..parts {
            let cell = self.cell(a.lerp(b, (i as f64 + 0.5) / parts as f64));
            sum += self.strain(world, flight, cell);
        }
        length * sum / parts as f64
    }

    /// Points of the way to a place, of which those that a straight line can leave out are gone.
    fn way(&mut self, world: &World, flight: &Flight, end: usize) -> Vec<DVec3> {
        let goal = self.ends[end].0;
        let (mut cell, first) = (self.cell(goal), self.cell(self.start));
        let mut points = vec![goal];
        while cell != first {
            cell = self.cells[cell].from;
            points.push(if cell == first { self.start } else { self.middle(cell) });
        }
        if points.len() == 1 {
            return points;
        }
        points.reverse();
        let costs: Vec<f64> = points.windows(2).map(|p| self.straight(world, flight, p[0], p[1])).collect();
        let (mut way, mut at) = (vec![], 0);
        while at + 1 < points.len() {
            let shorter = |j: &usize| *j == at + 1 || self.straight(world, flight, points[at], points[*j]) <= costs[at..*j].iter().sum::<f64>() * 1.02;
            let next = (at + 1..points.len()).rev().find(shorter).unwrap();
            way.push(points[next]);
            at = next;
        }
        way
    }
}
