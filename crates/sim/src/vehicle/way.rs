//! Ways over land that avoid steep ground, deep water and boxes.
//!
//! Long ways come from a search over a coarse grid that starts at the goal, so that all vehicles with the same goal share it. It is spread over many ticks. Ways around boxes come from a search over a fine grid in the surroundings of a vehicle.

use super::block::Block;
use crate::unit::UnitId;
use glam::DVec2;
use kazakiri_data::unit::motion::{Steering, Vehicle};
use kazakiri_terrain::Terrain;
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap, HashSet};
use std::hash::{BuildHasherDefault, Hasher};

/// Side of a cell of the coarse and of the fine grid.
const COARSE: f64 = 20.0;
const FINE: f64 = 4.0;
/// Distance from the vehicle to the edge of the fine grid.
pub(crate) const WINDOW: f64 = 96.0;
/// Work of the searches per tick, counted in visited cells, and that of a cell whose ground is looked at for the first time.
const BUDGET: usize = 7500;
const FRESH: usize = 4;
/// Cells whose ground is remembered for one kind of vehicle.
const REMEMBERED: usize = 1_000_000;
/// Cells that are visited to find a way out of impassable ground, and the cost of such ground relative to level ground.
const ESCAPE: usize = 3000;
const RISKY: f64 = 3.0;
/// Distance over which slopes are measured, and between two looks at the ground along a line.
const BASE: f64 = 5.0;
/// Costs are counted in shares of a metre.
const UNIT: f64 = 16.0;
/// Additional cost of the steepest passable ground relative to level ground.
const EFFORT: f64 = 4.0;
/// Additional cost of a dense wood relative to open ground for vehicles on tracks and on wheels.
const WOODS: [f64; 2] = [0.6, 2.0];
/// Free space beside a vehicle that drives straight, and around one that turns.
const BESIDE: f64 = 0.7;
const CORNER: f64 = 0.4;
/// Additional distance from boxes below which a way costs more.
const COMFORT: f64 = 2.0;
/// Cells around a place among which a passable one is chosen for it.
const NEARBY: i32 = 4;
/// Most cells of a hollow.
const HOLLOW: usize = 300;
/// Time after which a search that nobody asks for is forgotten.
const FORGOTTEN: f64 = 60.0;

type Cell = (i32, i32);

/// Mixes the bits of small numbers.
#[derive(Default)]
struct Mixer(u64);

impl Hasher for Mixer {
    fn finish(&self) -> u64 {
        self.0 ^ (self.0 >> 32)
    }

    fn write(&mut self, bytes: &[u8]) {
        bytes.iter().for_each(|b| self.write_i32(*b as i32));
    }

    fn write_i32(&mut self, n: i32) {
        self.0 = (self.0.rotate_left(23) ^ n as u32 as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    }
}

type Table<T> = HashMap<Cell, T, BuildHasherDefault<Mixer>>;
type Barred = HashSet<Cell, BuildHasherDefault<Mixer>>;

/// What limits the ways of a vehicle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Gait {
    /// Steepest slope as rise per metre.
    slope: f64,
    ford: f64,
    /// Half of the length of the vehicle.
    half: f64,
    /// Half of the width of the narrowest free way, and of one on which the vehicle can turn everywhere.
    pub width: f64,
    pub room: f64,
    /// Additional cost of a dense wood relative to open ground.
    woods: f64,
}

impl Gait {
    pub fn new(spec: &Vehicle) -> Gait {
        let (length, width) = (*spec.length / 2.0, *spec.width / 2.0);
        let woods = if matches!(spec.steering, Steering::Pivot(_)) { WOODS[0] } else { WOODS[1] };
        Gait { slope: (0.9 * *spec.climb).tan(), ford: *spec.ford, half: length, width: width + BESIDE, room: length.hypot(width) + CORNER, woods }
    }

    /// Cost of a way over a place relative to open level ground, or `None` where the vehicle cannot go.
    fn price(&self, terrain: &Terrain, p: DVec2) -> Option<f64> {
        let effort = self.effort(terrain, p)?;
        Some(1.0 + EFFORT * effort * effort + self.woods * terrain.woods(p))
    }

    /// The same vehicle with more reserve on slopes, for ways that it takes by choice.
    pub fn careful(self) -> Gait {
        Gait { slope: 0.85 * self.slope, ..self }
    }

    /// Slope at a place as a share of the steepest passable one, or `None` where the vehicle cannot go.
    fn effort(&self, terrain: &Terrain, p: DVec2) -> Option<f64> {
        let height = terrain.ground(p.x, p.y);
        if height < -self.ford {
            return None;
        }
        let slope = (terrain.ground(p.x + BASE, p.y) - height).hypot(terrain.ground(p.x, p.y + BASE) - height) / BASE;
        (slope <= self.slope && height - slope * self.half > -self.ford).then_some(slope / self.slope)
    }

    /// Whether the ground is passable along a line. The place at its start does not count.
    pub fn passes(&self, terrain: &Terrain, from: DVec2, to: DVec2) -> bool {
        let parts = (from.distance(to) / BASE).ceil().max(1.0) as usize;
        (1..=parts).all(|i| self.effort(terrain, from.lerp(to, i as f64 / parts as f64)).is_some())
    }
}

/// Smallest cost of a way between two cells on level ground, with the costs of a step to the side and across.
fn least(a: Cell, b: Cell, [side, across]: [u32; 2]) -> u32 {
    let (x, y) = (a.0.abs_diff(b.0), a.1.abs_diff(b.1));
    x.max(y).saturating_sub(x.min(y)) * side + x.min(y) * across
}

/// The eight neighbors of a cell and whether they lie across.
const AROUND: [(Cell, usize); 8] = [((0, -1), 0), ((1, 0), 0), ((0, 1), 0), ((-1, 0), 0), ((1, -1), 1), ((1, 1), 1), ((-1, 1), 1), ((-1, -1), 1)];

fn steps(cell: f64) -> [u32; 2] {
    [(cell * UNIT) as u32, (cell * UNIT * std::f64::consts::SQRT_2) as u32]
}

fn beside(cell: Cell, offset: Cell) -> Cell {
    (cell.0 + offset.0, cell.1 + offset.1)
}

#[derive(Clone, Copy)]
struct Node {
    cost: u32,
    /// Next cell on the way to the goal.
    next: Cell,
    closed: bool,
}

/// Cell that waits to be visited: the cost of a way through it to the wanted cell, and the part of it that is only estimated. The best one compares highest.
type Open = (Reverse<u32>, Reverse<u32>, Cell);

/// Search from one goal for one kind of vehicle.
struct Field {
    gait: Gait,
    /// Cell of the wanted place, and the one near it to which the ways lead.
    to: Cell,
    goal: Cell,
    nodes: Table<Node>,
    open: BinaryHeap<Open>,
    /// Cells from which vehicles want a way. The first one directs the search.
    wanted: Vec<(UnitId, Cell)>,
    barred: Barred,
    /// Time of the last question.
    used: f64,
}

/// Result of a question for a way.
pub(crate) enum Answer {
    /// The search still goes on.
    Pending,
    /// Points of a way to the goal, which end at the goal itself or at the passable place nearest to it. Those of `lead` come first and lead out of ground on which the vehicle cannot go everywhere.
    Way { lead: Vec<DVec2>, way: Vec<DVec2> },
    /// There is no way out of the place where the vehicle is.
    Trapped,
    /// There is no way to the goal.
    Never,
}

/// Cost of the ground of cells for one kind of vehicle, or nothing where it cannot go.
type Prices = Table<Option<f64>>;

/// What is known about the ground for one kind of vehicle.
struct Land {
    gait: Gait,
    prices: Prices,
    /// Cells that are known to lie in a hollow or on open land.
    hollows: Table<bool>,
}

/// Searches for ways, which all vehicles share.
#[derive(Default)]
pub(crate) struct Ways {
    fields: Vec<Field>,
    /// Field that is continued first in the next tick.
    turn: usize,
    lands: Vec<Land>,
}

fn cell(p: DVec2) -> Cell {
    ((p.x / COARSE).floor() as i32, (p.y / COARSE).floor() as i32)
}

fn middle(cell: Cell) -> DVec2 {
    (DVec2::new(cell.0 as f64, cell.1 as f64) + 0.5) * COARSE
}

/// Passable cells around a place, the nearest one first.
fn passable(terrain: &Terrain, gait: Gait, p: DVec2) -> impl Iterator<Item = Cell> {
    let own = cell(p);
    let mut cells: Vec<Cell> = (-NEARBY..=NEARBY).flat_map(|x| (-NEARBY..=NEARBY).map(move |y| beside(own, (x, y)))).collect();
    cells.sort_by(|a, b| middle(*a).distance_squared(p).total_cmp(&middle(*b).distance_squared(p)).then(a.cmp(b)));
    cells.into_iter().filter(move |c| gait.effort(terrain, middle(*c)).is_some())
}

/// Whether a cell lies in a hollow, which is a small area without a way out of it. All visited cells are noted.
fn is_hollow(terrain: &Terrain, gait: Gait, land: &mut Table<bool>, start: Cell) -> bool {
    if let Some(hollow) = land.get(&start) {
        return *hollow;
    }
    let (mut visited, mut next) = (vec![start], 0);
    let mut seen: Barred = [start].into_iter().collect();
    let mut hollow = true;
    'spread: while next < visited.len() {
        for (offset, _) in AROUND {
            let there = beside(visited[next], offset);
            if visited.len() > HOLLOW || land.get(&there) == Some(&false) {
                hollow = false;
                break 'spread;
            }
            if seen.insert(there) && gait.effort(terrain, middle(there)).is_some() {
                visited.push(there);
            }
        }
        next += 1;
    }
    land.extend(visited.into_iter().map(|c| (c, hollow)));
    hollow
}

/// Way out of ground on which a vehicle cannot go everywhere: downhill on slopes, toward the shore in water, and over passable ground wherever that is. It ends at a passable cell outside of hollows.
fn escape(terrain: &Terrain, land: &mut Land, from: DVec2) -> Option<Vec<Cell>> {
    let gait = land.gait;
    let height = |c: Cell| terrain.ground(middle(c).x, middle(c).y);
    let start = cell(from);
    let mut nodes: Table<(u32, Cell, bool)> = [(start, (0, start, false))].into_iter().collect();
    let mut open: BinaryHeap<(Reverse<u32>, Cell)> = [(Reverse(0), start)].into();
    for _ in 0..ESCAPE {
        let (_, here) = open.pop()?;
        let (cost, _, closed) = nodes.get_mut(&here).unwrap();
        if std::mem::replace(closed, true) {
            continue;
        }
        let cost = *cost;
        if here != start && gait.effort(terrain, middle(here)).is_some() && !is_hollow(terrain, gait, &mut land.hollows, here) {
            let mut way = vec![here];
            while way[way.len() - 1] != start {
                way.push(nodes[&way[way.len() - 1]].1);
            }
            way.pop();
            way.reverse();
            return Some(way);
        }
        let own = if here == start { terrain.ground(from.x, from.y) } else { height(here) };
        for (offset, across) in AROUND {
            let there = beside(here, offset);
            let length = COARSE * if across == 1 { std::f64::consts::SQRT_2 } else { 1.0 };
            let (rise, passable) = (height(there) - own, gait.effort(terrain, middle(there)).is_some());
            let drowned = height(there) < -gait.ford;
            let allowed = if passable { rise <= gait.slope * length } else if drowned { rise >= 0.0 } else { rise <= 0.0 };
            let cost = cost + (length * UNIT * if passable { 1.0 } else { RISKY }) as u32;
            if allowed && nodes.get(&there).is_none_or(|n| !n.2 && n.0 > cost) {
                nodes.insert(there, (cost, here, false));
                open.push((Reverse(cost), there));
            }
        }
    }
    None
}

impl Field {
    /// Search for ways to a cell near the wanted one.
    fn new(gait: Gait, to: Cell, goal: Cell, barred: Barred, now: f64) -> Field {
        let nodes = [(goal, Node { cost: 0, next: goal, closed: false })].into_iter().collect();
        Field { gait, to, goal, nodes, open: vec![(Reverse(0), Reverse(0), goal)].into(), wanted: vec![], barred, used: now }
    }

    /// Directs the search toward the first wanted cell.
    fn turn(&mut self) {
        let Some((_, wanted)) = self.wanted.first() else { return };
        let nodes = &self.nodes;
        self.open = self.open.drain().filter(|(.., c)| !nodes[c].closed).map(|(.., c)| (Reverse(nodes[&c].cost + least(c, *wanted, steps(COARSE))), Reverse(least(c, *wanted, steps(COARSE))), c)).collect();
    }

    fn closed(&self, cell: Cell) -> bool {
        self.nodes.get(&cell).is_some_and(|n| n.closed)
    }

    /// Visits the most promising cell, and returns the work that it took.
    fn visit(&mut self, terrain: &Terrain, prices: &mut Prices) -> usize {
        let Some((.., here)) = self.open.pop() else { return 0 };
        let node = self.nodes.get_mut(&here).unwrap();
        if std::mem::replace(&mut node.closed, true) {
            return 0;
        }
        let (cost, gait, steps, (_, wanted)) = (node.cost, self.gait, steps(COARSE), self.wanted[0]);
        let mut work = 1;
        let mut price = |c: Cell| {
            let known = *prices.entry(c).or_insert_with(|| {
                work += FRESH;
                gait.price(terrain, middle(c))
            });
            known.filter(|_| !self.barred.contains(&c))
        };
        let own = price(here).unwrap_or(1.0);
        for (offset, across) in AROUND {
            let there = beside(here, offset);
            let Some(its) = price(there) else { continue };
            let cost = cost + (steps[across] as f64 * (own + its) / 2.0).ceil() as u32;
            if self.nodes.get(&there).is_some_and(|n| n.closed || n.cost <= cost) {
                continue;
            }
            self.nodes.insert(there, Node { cost, next: here, closed: false });
            let left = least(there, wanted, steps);
            self.open.push((Reverse(cost + left), Reverse(left), there));
        }
        work
    }

    /// Searches for the wanted ways until a share of work is used up, and returns how much it was.
    fn advance(&mut self, terrain: &Terrain, prices: &mut Prices, share: usize) -> usize {
        let mut work = 0;
        while let Some((_, wanted)) = self.wanted.first() {
            if self.open.is_empty() {
                self.wanted.clear();
            } else if self.closed(*wanted) {
                let nodes = &self.nodes;
                self.wanted.retain(|(_, c)| !nodes.get(c).is_some_and(|n| n.closed));
                self.turn();
            } else if work >= share {
                break;
            } else {
                work += self.visit(terrain, prices);
            }
        }
        work
    }

    fn way(&self, from: Cell) -> Vec<DVec2> {
        let mut way = vec![middle(from)];
        let mut at = from;
        while at != self.goal {
            at = self.nodes[&at].next;
            way.push(middle(at));
        }
        way
    }
}

impl Ways {
    /// Way from one place to another for a vehicle. The answer may take several ticks, during which the question has to be repeated. The way may end within a distance of the wanted place if another one is known that does.
    pub fn ask(&mut self, terrain: &Terrain, gait: Gait, who: UnitId, from: DVec2, to: DVec2, slack: f64, now: f64) -> Answer {
        let Some((lead, start)) = self.leave(terrain, gait, from) else { return Answer::Trapped };
        let gait = gait.careful();
        let Some(i) = self.find(gait, to, slack).or_else(|| {
            let goal = self.stand(terrain, gait, to)?;
            self.fields.push(Field::new(gait, cell(to), goal, Barred::default(), now));
            Some(self.fields.len() - 1)
        }) else {
            return Answer::Never;
        };
        let field = &mut self.fields[i];
        field.used = now;
        if field.closed(start) {
            let mut way = field.way(start);
            if gait.passes(terrain, middle(field.goal), to) {
                *way.last_mut().unwrap() = to;
            }
            field.wanted.retain(|(w, _)| *w != who);
            return Answer::Way { lead: lead.into_iter().map(middle).collect(), way };
        }
        if field.open.is_empty() {
            return Answer::Never;
        }
        // A vehicle that moves on while it waits wants the way from its new place only.
        match field.wanted.iter().position(|(w, _)| *w == who) {
            Some(i) if field.wanted[i].1 == start => {}
            Some(i) => {
                field.wanted[i].1 = start;
                if i == 0 {
                    field.turn();
                }
            }
            None => {
                field.wanted.push((who, start));
                if field.wanted.len() == 1 {
                    field.turn();
                }
            }
        }
        Answer::Pending
    }

    /// Cell from which the ways of a vehicle begin, after the cells that lead to it where the ground in between is impassable. The nearest one counts if nothing better is known.
    fn leave(&mut self, terrain: &Terrain, gait: Gait, from: DVec2) -> Option<(Vec<Cell>, Cell)> {
        let careful = gait.careful();
        let near = self.stand(terrain, careful, from);
        let land = self.land(careful);
        if let Some(near) = near
            && gait.passes(terrain, from, middle(near))
            && !is_hollow(terrain, careful, &mut land.hollows, near)
        {
            return Some((vec![], near));
        }
        let way = escape(terrain, land, from);
        way.and_then(|way| Some((way.last().copied()?, way))).map(|(end, way)| (way, end)).or(near.map(|near| (vec![], near)))
    }

    fn land(&mut self, gait: Gait) -> &mut Land {
        let i = self.lands.iter().position(|l| l.gait == gait).unwrap_or_else(|| {
            self.lands.push(Land { gait, prices: Table::default(), hollows: Table::default() });
            self.lands.len() - 1
        });
        &mut self.lands[i]
    }

    /// Closes the surroundings of a place for the ways to a goal, after a vehicle has not got through.
    pub fn bar(&mut self, gait: Gait, to: DVec2, slack: f64, place: DVec2, now: f64) {
        let gait = gait.careful();
        let Some(i) = self.find(gait, to, slack) else { return };
        let field = &mut self.fields[i];
        let mut barred = std::mem::take(&mut field.barred);
        barred.insert(cell(place));
        *field = Field::new(gait, field.to, field.goal, barred, now);
    }

    /// Search for ways to a place, or to one within a distance of it.
    fn find(&self, gait: Gait, to: DVec2, slack: f64) -> Option<usize> {
        let near = |f: &Field| f.to == cell(to) || middle(f.to).distance(to) < slack;
        self.fields.iter().position(|f| f.gait == gait && near(f))
    }

    /// Passable cell nearest to a place, outside of hollows if there is one.
    fn stand(&mut self, terrain: &Terrain, gait: Gait, p: DVec2) -> Option<Cell> {
        let hollows = &mut self.land(gait).hollows;
        passable(terrain, gait, p).find(|c| !is_hollow(terrain, gait, hollows, *c)).or_else(|| passable(terrain, gait, p).next())
    }

    /// Continues the searches for one tick. All of them get an equal share of the work.
    pub fn work(&mut self, terrain: &Terrain, now: f64) {
        self.fields.retain(|f| now - f.used < FORGOTTEN);
        let count = self.fields.len();
        let mut left = self.fields.iter().filter(|f| !f.wanted.is_empty()).count();
        let mut budget = BUDGET;
        for n in 0..count {
            let i = (self.turn + n) % count;
            if self.fields[i].wanted.is_empty() {
                continue;
            }
            let gait = self.fields[i].gait;
            self.land(gait);
            let land = self.lands.iter_mut().find(|l| l.gait == gait).unwrap();
            if land.prices.len() > REMEMBERED {
                land.prices.clear();
            }
            let share = budget.div_ceil(left);
            budget = budget.saturating_sub(self.fields[i].advance(terrain, &mut land.prices, share));
            left -= 1;
        }
        self.turn = if count > 0 { (self.turn + 1) % count } else { 0 };
    }
}

/// Boxes around a vehicle, each with the most space that a way keeps from it. The vehicle may stay as close to a box as it is.
pub(crate) struct Surroundings(Vec<(Block, f64)>);

impl Surroundings {
    /// Takes boxes with the most space that matters beside them.
    pub fn new(blocks: impl IntoIterator<Item = (Block, f64)>, at: DVec2) -> Surroundings {
        Surroundings(blocks.into_iter().map(|(b, most)| (b, (b.margin(at) - 0.05).clamp(0.0, most))).collect())
    }

    /// Whether a line keeps a space from all boxes.
    pub fn free(&self, from: DVec2, to: DVec2, space: f64) -> bool {
        !self.0.iter().any(|(b, now)| b.crosses(from, to, space.min(*now)))
    }

    /// Whether a place keeps a space from all boxes.
    pub fn holds(&self, p: DVec2, space: f64) -> bool {
        self.0.iter().all(|(b, now)| b.margin(p) >= space.min(*now))
    }
}

/// Corners of a way to a place in the surroundings that keeps a space from the boxes. If there is none, it leads to the reachable place nearest to it, and the second value is false.
pub(crate) fn detour(terrain: &Terrain, gait: Gait, space: f64, around: &Surroundings, from: DVec2, to: DVec2) -> (Vec<DVec2>, bool) {
    const EDGE: i32 = (WINDOW / FINE) as i32;
    const SIDE: i32 = 2 * EDGE + 1;
    let place = |c: Cell| from + DVec2::new(c.0 as f64, c.1 as f64) * FINE;
    let index = |c: Cell| ((c.1 + EDGE) * SIDE + c.0 + EDGE) as usize;
    let inside = |c: Cell| c.0.abs() <= EDGE && c.1.abs() <= EDGE;
    let offset = ((to - from) / FINE).round();
    let goal = ((offset.x as i32).clamp(-EDGE, EDGE), (offset.y as i32).clamp(-EDGE, EDGE));
    let steps = steps(FINE);

    // Cost of a cell relative to free level ground, or nothing where the vehicle cannot go.
    let mut costs: Vec<Option<Option<f64>>> = vec![None; (SIDE * SIDE) as usize];
    let price = |p: DVec2| {
        let effort = if around.holds(p, space) { gait.effort(terrain, p)? } else { return None };
        Some(1.0 + EFFORT * effort * effort + if around.holds(p, space + COMFORT) { 0.0 } else { 1.0 })
    };
    let mut nodes: Vec<Option<Node>> = vec![None; (SIDE * SIDE) as usize];
    let mut open: BinaryHeap<Open> = BinaryHeap::new();
    let first = least((0, 0), goal, steps);
    let mut best = (first, (0, 0));
    nodes[index((0, 0))] = Some(Node { cost: 0, next: (0, 0), closed: false });
    open.push((Reverse(first), Reverse(first), (0, 0)));
    while let Some((_, Reverse(left), here)) = open.pop() {
        let node = nodes[index(here)].as_mut().unwrap();
        if std::mem::replace(&mut node.closed, true) {
            continue;
        }
        best = best.min((left, here));
        if here == goal {
            break;
        }
        let cost = node.cost;
        for (offset, across) in AROUND {
            let there = beside(here, offset);
            if !inside(there) || nodes[index(there)].is_some_and(|n| n.closed) {
                continue;
            }
            let Some(price) = *costs[index(there)].get_or_insert_with(|| price(place(there))) else { continue };
            let cost = cost + (steps[across] as f64 * price).ceil() as u32;
            if nodes[index(there)].is_some_and(|n| n.cost <= cost) {
                continue;
            }
            nodes[index(there)] = Some(Node { cost, next: here, closed: false });
            let left = least(there, goal, steps);
            open.push((Reverse(cost + left), Reverse(left), there));
        }
    }
    let mut way = vec![];
    let mut at = best.1;
    while at != (0, 0) {
        way.push(place(at));
        at = nodes[index(at)].unwrap().next;
    }
    way.reverse();
    let reached = best.1 == goal;
    if reached && around.holds(to, space) && let Some(last) = way.last_mut() {
        *last = to;
    }
    // Only the corners remain of the steps from cell to cell.
    let (mut corners, mut at, mut next) = (vec![], from, 0);
    while next < way.len() {
        let mut far = (next + 1..way.len()).take_while(|i| around.free(at, way[*i], space)).last().unwrap_or(next);
        while far > next && !gait.passes(terrain, at, way[far]) {
            far = (next + far) / 2;
        }
        at = way[far];
        corners.push(at);
        next = far + 1;
    }
    (corners, reached)
}

#[cfg(test)]
mod tests {
    use super::*;
    use kazakiri_data::Library;
    use std::path::Path;

    fn archipelago() -> Terrain {
        let library = Library::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packs")).unwrap();
        Terrain::new(&library.maps[&"std:archipelago".into()]).unwrap()
    }

    const TANK: Gait = Gait { slope: 0.51, ford: 1.2, half: 3.5, width: 2.5, room: 4.3, woods: 0.6 };

    /// Asks until the search has ended. Returns the way and the number of ticks.
    fn search(ways: &mut Ways, terrain: &Terrain, from: DVec2, to: DVec2) -> (Option<Vec<DVec2>>, usize) {
        for tick in 0..2000 {
            match ways.ask(terrain, TANK, UnitId(0), from, to, 0.0, 0.0) {
                Answer::Pending => ways.work(terrain, 0.0),
                Answer::Way { lead, way } => {
                    assert!(lead.is_empty(), "starts on impassable ground");
                    return (Some(way), tick);
                }
                Answer::Never | Answer::Trapped => return (None, tick),
            }
        }
        panic!("the search does not end");
    }

    #[test]
    fn ways_lead_around_mountains_and_are_shared() {
        let terrain = archipelago();
        let mut ways = Ways::default();
        // From the airfield to the other side of the main island.
        let (from, to) = (DVec2::new(400.0, 500.0), DVec2::new(14_800.0, 400.0));
        let (way, ticks) = search(&mut ways, &terrain, from, to);
        let way = way.expect("there is a way");
        let length: f64 = way.windows(2).map(|w| w[0].distance(w[1])).sum();
        println!("way of {length:.0} m found after {ticks} ticks");
        assert!(way[0].distance(from) < 2.0 * COARSE && way[way.len() - 1].distance(to) < 1.0 && length < 2.0 * from.distance(to));
        assert!(way.iter().all(|p| TANK.effort(&terrain, *p).is_some()));
        assert!(!TANK.passes(&terrain, from, to), "the direct way is not a test");
        let (second, more) = search(&mut ways, &terrain, from + DVec2::new(-30.0, 40.0), to);
        assert!(second.is_some() && more <= 1, "a neighbor waits for {more} ticks");
        // Another island cannot be reached.
        assert!(search(&mut ways, &terrain, DVec2::new(-15_500.0, -13_000.0), to).0.is_none());
    }

    #[test]
    fn a_barred_place_is_avoided() {
        let terrain = archipelago();
        let mut ways = Ways::default();
        let (from, to) = (DVec2::new(100.0, 900.0), DVec2::new(100.0, -900.0));
        let way = search(&mut ways, &terrain, from, to).0.unwrap();
        let place = way[way.len() / 2];
        ways.bar(TANK, to, 0.0, place, 0.0);
        let other = search(&mut ways, &terrain, from, to).0.unwrap();
        assert!(way.iter().any(|p| cell(*p) == cell(place)) && other.iter().all(|p| cell(*p) != cell(place)));
    }

    #[test]
    fn detours_keep_clear_of_boxes() {
        let terrain = archipelago();
        // A wall across the airfield with a gap.
        let wall = |x: f64, half: f64| Block { center: DVec2::new(x, 0.0), ahead: DVec2::NEG_Y, half: DVec2::new(half, 5.0), height: [0.0, 30.0] };
        let (from, to) = (DVec2::new(130.0, 40.0), DVec2::new(130.0, -40.0));
        let around = |gap: f64| Surroundings::new([wall(130.0, 25.0), wall(155.0 + gap + 60.0, 60.0), wall(30.0, 75.0)].map(|w| (w, f64::INFINITY)), from);
        for (gap, space, passes) in [(16.0, TANK.room, true), (10.0, TANK.width, true), (7.0, TANK.room, false), (3.0, TANK.width, false)] {
            let (way, reached) = detour(&terrain, TANK, space, &around(gap), from, to);
            assert_eq!(reached, passes, "gap of {gap} m for a half width of {space} m");
            if passes {
                assert!(way[way.len() - 1] == to && [from].iter().chain(&way).zip(&way).all(|(a, b)| around(gap).free(*a, *b, space)));
            } else {
                assert!(way.last().is_none_or(|p| p.y > 5.0));
            }
        }
    }
}
