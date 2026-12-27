//! Ways over land that avoid steep ground, deep water and boxes, and prefer roads.
//!
//! Long ways come from a search over a coarse grid that starts at the goal, so that all vehicles with the same goal share it. It is spread over many ticks. Ways around boxes come from a search over a fine grid in the surroundings of a vehicle.

use super::block::Block;
use super::lane::{self, Knot};
use super::maneuver::{Outcome, Search};
use super::plane::Plane;
use crate::statics::Statics;
use crate::unit::UnitId;
use glam::{DVec2, Vec2};
use kazakiri_data::Prop;
use kazakiri_data::prop::Obstacle;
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
/// Work of all searches per tick, counted in visited cells, and the additional work of looking at the ground of a cell for the first time.
const BUDGET: usize = 3800;
const FRESH: usize = 4;
/// Cells that are sorted again within the work of a visit, and cells by which a vehicle may move before the search follows it.
const SORTED: usize = 8;
const ASIDE: u32 = 5;
/// Cells whose ground is remembered.
const REMEMBERED: usize = 2_000_000;
/// Cells that are visited to find a way out of impassable ground, and the cost of such ground relative to level ground.
const ESCAPE: usize = 3000;
const RISKY: f64 = 3.0;
/// Distance over which slopes are measured, and between two looks at the ground along a line.
const BASE: f64 = 5.0;
/// Costs are counted in shares of a metre.
const UNIT: f64 = 16.0;
/// Additional cost of the steepest passable ground relative to level ground.
const EFFORT: f64 = 4.0;
/// Effort of swimming in shares of that of the steepest passable ground, which makes water six times as costly as level ground.
const SWIMMING: f64 = 1.118;
/// Cells that a search for a vehicle that swims visits at most, because the sea has no end.
const VOYAGE: usize = 400_000;
/// Additional cost of a dense wood relative to open ground for vehicles on tracks and on wheels.
const WOODS: [f64; 2] = [0.6, 2.0];
/// Cost of a road relative to open level ground.
const ROAD: f64 = 0.4;
/// Places along the side of a cell that are looked at for houses, the share of them from which a cell is closed, and the additional cost for that of every open one.
const LOOKS: i32 = 4;
const FULL: f32 = 0.5;
const CROWDED: f64 = 3.0;
/// Additional way in metres that a vehicle goes to pass beside something that stops it, and beside something that it would run over.
const HURDLE: f64 = 1000.0;
const NUISANCE: f64 = 15.0;
/// Additional way in metres that a vehicle goes for every failure of one to get through a place, and the time for which it counts.
const BARRED: f64 = 300.0;
const FADING: f64 = 60.0;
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
/// Most places per tick that the searches for moves in tight places visit, of which the oldest one takes what it needs, the work of such a visit, and the time after which a search that nobody asks for ends.
const MOVES: usize = 400;
const MOVE: usize = 4;
const DROPPED: f64 = 1.0;
/// Ways around boxes that are looked for per tick, and the work of one.
const DETOURS: usize = 1;
const DETOUR: usize = 1500;

pub(super) type Cell = (i32, i32);

/// Mixes the bits of small numbers.
#[derive(Default)]
pub(super) struct Mixer(u64);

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

pub(super) type Table<T> = HashMap<Cell, T, BuildHasherDefault<Mixer>>;

/// Land with the things on it.
#[derive(Clone, Copy)]
pub(crate) struct Site<'a> {
    terrain: &'a Terrain,
    statics: &'a Statics,
}

impl<'a> Site<'a> {
    pub fn of(statics: &'a Statics) -> Site<'a> {
        Site { terrain: statics.terrain(), statics }
    }

    /// Place that stands for a cell: the middle of the road in it, or else that of the cell.
    fn spot(&self, cell: Cell) -> DVec2 {
        lane::spot(self.terrain.layout(), middle(cell))
    }

    /// Share of a cell that is taken by houses and other things that no vehicle passes.
    fn taken(&self, cell: Cell) -> f32 {
        let at = middle(cell);
        let things = self.statics.near(at, COARSE * std::f64::consts::FRAC_1_SQRT_2);
        let blocks: Vec<&Block> = things.into_iter().filter(|t| self.statics.prop(*t).is_some_and(|p| p.vehicles == Obstacle::Stops)).flat_map(|t| self.statics.obstacles(t)).collect();
        if blocks.is_empty() {
            return 0.0;
        }
        let place = |i: i32| at + (DVec2::new((i % LOOKS) as f64, (i / LOOKS) as f64) + 0.5 - LOOKS as f64 / 2.0) * COARSE / LOOKS as f64;
        (0..LOOKS * LOOKS).filter(|i| blocks.iter().any(|b| b.margin(place(*i)) == 0.0)).count() as f32 / (LOOKS * LOOKS) as f32
    }

    /// Lowest cost of a way relative to open level ground.
    fn cheapest(&self) -> f64 {
        if self.terrain.layout().roads.is_empty() { 1.0 } else { ROAD }
    }
}

/// What limits the ways of a vehicle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Gait {
    /// Steepest slope as rise per metre.
    slope: f64,
    ford: f64,
    /// Depth from which the vehicle floats, if it swims.
    draft: Option<f64>,
    /// Half of the length of the vehicle.
    half: f64,
    /// Half of the width of the narrowest free way, and of one on which the vehicle can turn everywhere.
    pub width: f64,
    pub room: f64,
    /// Additional cost of a dense wood relative to open ground.
    woods: f64,
    /// Fences, hedges and garden walls do not stop it.
    tracks: bool,
}

impl Gait {
    pub fn new(spec: &Vehicle) -> Gait {
        let (length, width) = (*spec.length / 2.0, *spec.width / 2.0);
        let tracks = matches!(spec.steering, Steering::Pivot(_));
        let woods = if tracks { WOODS[0] } else { WOODS[1] };
        // What floats has no water that is too deep for it.
        let (ford, draft) = spec.swims.map_or((*spec.ford, None), |s| (f64::INFINITY, Some(*s.draft)));
        Gait { slope: (0.9 * *spec.climb).tan(), ford, draft, half: length, width: width + BESIDE, room: length.hypot(width) + CORNER, woods, tracks }
    }

    /// Whether a driver goes around a thing instead of driving over it or through it. Wheels could break a fence, but a driver does not count on it.
    pub fn avoids(&self, prop: &Prop) -> bool {
        prop.vehicles == Obstacle::Stops || prop.vehicles == Obstacle::Falls && !self.tracks
    }

    /// Cost of a way over a cell relative to open level ground, or `None` where the vehicle cannot go.
    fn price(&self, lot: &Lot) -> Option<f64> {
        let effort = self.strain(lot.height as f64, lot.slope as f64)?;
        let slope = 1.0 + EFFORT * effort * effort;
        if lot.road {
            return Some(ROAD * slope);
        }
        (lot.taken < FULL).then_some(slope + self.woods * lot.woods as f64 + CROWDED * lot.taken as f64)
    }

    /// Additional way in metres that a step to a cell beside is worth because of the things that it meets.
    fn hurdle(&self, lot: &Lot, direction: usize) -> f64 {
        let meets = |steps: u8| steps >> direction & 1 == 1;
        if meets(lot.stops) || !self.tracks && meets(lot.falls) {
            HURDLE
        } else if meets(lot.falls) {
            NUISANCE
        } else {
            0.0
        }
    }

    /// The same vehicle with more reserve on slopes, for ways that it takes by choice.
    pub fn careful(self) -> Gait {
        Gait { slope: 0.85 * self.slope, ..self }
    }

    /// Whether the vehicle swims above ground of a height.
    fn floats(&self, height: f64) -> bool {
        self.draft.is_some_and(|d| height < -d)
    }

    /// Slope at a place as a share of the steepest passable one, or that which swimming is worth, or `None` where the vehicle cannot go.
    fn effort(&self, terrain: &Terrain, p: DVec2) -> Option<f64> {
        let height = terrain.ground(p.x, p.y);
        if height < -self.ford { None } else { self.strain(height, if self.floats(height) { 0.0 } else { steepness(terrain, p, height) }) }
    }

    /// The same for ground of a height and a slope.
    fn strain(&self, height: f64, slope: f64) -> Option<f64> {
        if self.floats(height) {
            return Some(SWIMMING);
        }
        (slope <= self.slope && height - slope * self.half > -self.ford).then_some(slope / self.slope)
    }

    /// Whether a line leads from the shore into water in which the vehicle swims, and out again. Such a line looks short, but the way around may be better.
    pub fn crosses_water(&self, terrain: &Terrain, from: DVec2, to: DVec2) -> bool {
        if self.draft.is_none() || [from, to].iter().any(|p| self.floats(terrain.ground(p.x, p.y))) {
            return false;
        }
        let parts = (from.distance(to) / BASE).ceil().max(1.0) as usize;
        (1..parts).map(|i| from.lerp(to, i as f64 / parts as f64)).any(|p| self.floats(terrain.ground(p.x, p.y)))
    }

    /// Whether the ground is passable along a line. The place at its start does not count.
    pub fn passes(&self, terrain: &Terrain, from: DVec2, to: DVec2) -> bool {
        let parts = (from.distance(to) / BASE).ceil().max(1.0) as usize;
        (1..=parts).all(|i| self.effort(terrain, from.lerp(to, i as f64 / parts as f64)).is_some())
    }
}

/// Rise per metre of the ground at a place with a height.
fn steepness(terrain: &Terrain, p: DVec2, height: f64) -> f64 {
    (terrain.ground(p.x + BASE, p.y) - height).hypot(terrain.ground(p.x, p.y + BASE) - height) / BASE
}

/// Smallest cost of a way between two cells, with the costs of a step to the side and across on the cheapest ground.
fn least(a: Cell, b: Cell, [side, across]: [u32; 2]) -> u32 {
    let (x, y) = (a.0.abs_diff(b.0), a.1.abs_diff(b.1));
    x.max(y).saturating_sub(x.min(y)) * side + x.min(y) * across
}

/// The eight neighbors of a cell and whether they lie across.
const AROUND: [(Cell, usize); 8] = [((0, -1), 0), ((1, 0), 0), ((0, 1), 0), ((-1, 0), 0), ((1, -1), 1), ((1, 1), 1), ((-1, 1), 1), ((-1, -1), 1)];

/// Place in it of the step back, which lies on the other side of the circle.
fn back(step: usize) -> usize {
    (step + 2) % 4 + step / 4 * 4
}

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

/// What a search over the coarse grid knows about a cell.
#[derive(Clone, Copy, Default)]
struct Mark {
    cost: u32,
    /// Next cell on the way to the goal, as its place in `AROUND`. The goal itself has none.
    next: Option<u8>,
    stage: Stage,
}

#[derive(Clone, Copy, Default, PartialEq)]
enum Stage {
    #[default]
    Unknown,
    Open,
    Closed,
}

/// Cells in which vehicles have not got through, with the number of failures and the time of the last one.
type Barred = Table<(u32, f64)>;

/// Search from one goal for one kind of vehicle.
struct Field {
    gait: Gait,
    /// Cell of the wanted place, and the one near it to which the ways lead.
    to: Cell,
    goal: Cell,
    /// Costs of a step to the side and across on the cheapest ground of the map.
    cheapest: [u32; 2],
    marks: Plane<Mark>,
    open: BinaryHeap<Open>,
    /// Cells from which vehicles want a way, and the cell to which the search is directed, which follows the first of them.
    wanted: Vec<(UnitId, Cell)>,
    toward: Cell,
    barred: Barred,
    /// Number of visited cells.
    visited: usize,
    /// Time of the last question.
    used: f64,
}

/// Result of a question for a way.
pub(crate) enum Answer {
    /// The search still goes on.
    Pending,
    /// Points of a way to the goal, which end at the goal itself or at the passable place nearest to it. Those of `lead` come first and lead out of ground on which the vehicle cannot go everywhere.
    Way { lead: Vec<DVec2>, way: Vec<Knot> },
    /// There is no way out of the place where the vehicle is.
    Trapped,
    /// There is no way to the goal.
    Never,
}

/// Ground of a cell, whatever drives there.
#[derive(Clone, Copy, Default)]
struct Lot {
    /// The values below are known, and those of the steps as well.
    known: bool,
    walked: bool,
    height: f32,
    slope: f32,
    /// Density of the wood, and the share that is taken by things that no vehicle passes.
    woods: f32,
    taken: f32,
    road: bool,
    /// Place that stands for the cell, relative to its middle.
    spot: Vec2,
    /// Steps to the cells around that meet a thing that stops everything, and those that only meet things that fall to tracks, as bits in the order of `AROUND`.
    stops: u8,
    falls: u8,
}

impl Lot {
    fn new(site: &Site, cell: Cell) -> Lot {
        let place = middle(cell);
        let road = lane::paved(site.terrain.layout(), place);
        let spot = road.unwrap_or(place);
        let height = site.terrain.ground(spot.x, spot.y);
        let lot = Lot { known: true, height: height as f32, slope: steepness(site.terrain, spot, height) as f32, road: road.is_some(), spot: (spot - place).as_vec2(), ..Lot::default() };
        if lot.road { lot } else { Lot { woods: site.terrain.woods(place) as f32, taken: site.taken(cell), ..lot } }
    }

    /// Looks for things on the steps to the cells around, whose own steps may be known already.
    fn walk(&mut self, site: &Site, cell: Cell, around: [Lot; 8]) {
        self.walked = true;
        let mut met = [0; 2];
        let place = |lot: &Lot, cell: Cell| middle(cell) + lot.spot.as_dvec2();
        let from = place(self, cell);
        for thing in site.statics.near(middle(cell), 2.0 * COARSE) {
            let kind = match site.statics.prop(thing).map(|p| p.vehicles) {
                Some(Obstacle::Stops) => 0,
                Some(Obstacle::Falls) => 1,
                _ => continue,
            };
            for (i, (offset, _)) in AROUND.into_iter().enumerate() {
                if !around[i].walked && met[kind] >> i & 1 == 0 {
                    let to = place(&around[i], beside(cell, offset));
                    met[kind] |= u8::from(site.statics.obstacles(thing).any(|b| b.crosses(from, to, 0.0))) << i;
                }
            }
        }
        for (i, there) in around.iter().enumerate().filter(|(_, there)| there.walked) {
            met[0] |= (there.stops >> back(i) & 1) << i;
            met[1] |= (there.falls >> back(i) & 1) << i;
        }
        (self.stops, self.falls) = (met[0], met[1] & !met[0]);
    }
}

/// Ground that has been looked at.
#[derive(Default)]
struct Lots {
    lots: Plane<Lot>,
    /// Work of the present tick.
    work: usize,
}

impl Lots {
    /// Ground of a cell.
    fn at(&mut self, site: &Site, cell: Cell) -> Lot {
        let lot = self.lots.slot(cell);
        if !lot.known {
            self.work += FRESH;
            *lot = Lot::new(site, cell);
        }
        *lot
    }

    /// The same with the things on the steps from it.
    fn walked(&mut self, site: &Site, cell: Cell) -> Lot {
        let mut lot = self.at(site, cell);
        if !lot.walked {
            self.work += 1;
            let around = AROUND.map(|(offset, _)| self.at(site, beside(cell, offset)));
            lot.walk(site, cell, around);
            *self.lots.slot(cell) = lot;
        }
        lot
    }

    /// Whether the ground of a cell carries a kind of vehicle.
    fn carries(&mut self, site: &Site, gait: Gait, cell: Cell) -> bool {
        let lot = self.at(site, cell);
        gait.strain(lot.height as f64, lot.slope as f64).is_some()
    }
}

/// What is known about the land for one kind of vehicle.
struct Land {
    gait: Gait,
    /// Cells that are known to lie in a hollow or on open land.
    hollows: Table<bool>,
}

/// Searches for ways, which all vehicles share.
#[derive(Default)]
pub(crate) struct Ways {
    /// Searches in the order of the first questions.
    fields: Vec<Field>,
    lots: Lots,
    lands: Vec<Land>,
    /// Searches for moves in tight places.
    maneuvers: Vec<(UnitId, Search)>,
    /// Ways around boxes that may still be looked for in this tick.
    detours: usize,
}

fn cell(p: DVec2) -> Cell {
    ((p.x / COARSE).floor() as i32, (p.y / COARSE).floor() as i32)
}

fn middle(cell: Cell) -> DVec2 {
    (DVec2::new(cell.0 as f64, cell.1 as f64) + 0.5) * COARSE
}

/// Cells around a place, the nearest one first.
fn nearby(p: DVec2) -> Vec<Cell> {
    let own = cell(p);
    let mut cells: Vec<Cell> = (-NEARBY..=NEARBY).flat_map(|x| (-NEARBY..=NEARBY).map(move |y| beside(own, (x, y)))).collect();
    cells.sort_by(|a, b| middle(*a).distance_squared(p).total_cmp(&middle(*b).distance_squared(p)).then(a.cmp(b)));
    cells
}

/// Whether a cell lies in a hollow, which is a small area without a way out of it. All visited cells are noted.
fn is_hollow(site: &Site, lots: &mut Lots, Land { gait, hollows: land }: &mut Land, start: Cell) -> bool {
    if let Some(hollow) = land.get(&start) {
        return *hollow;
    }
    let (mut visited, mut next) = (vec![start], 0);
    let mut seen: HashSet<Cell, BuildHasherDefault<Mixer>> = [start].into_iter().collect();
    let mut hollow = true;
    'spread: while next < visited.len() {
        for (offset, _) in AROUND {
            let there = beside(visited[next], offset);
            if visited.len() > HOLLOW || land.get(&there) == Some(&false) {
                hollow = false;
                break 'spread;
            }
            if seen.insert(there) && lots.carries(site, *gait, there) {
                visited.push(there);
            }
        }
        next += 1;
    }
    land.extend(visited.into_iter().map(|c| (c, hollow)));
    hollow
}

/// Way out of ground on which a vehicle cannot go everywhere: downhill on slopes, toward the shore in water, and over passable ground wherever that is. It ends at a passable cell outside of hollows.
fn escape(site: &Site, lots: &mut Lots, land: &mut Land, from: DVec2) -> Option<Vec<Cell>> {
    let (gait, start) = (land.gait, cell(from));
    let mut nodes: Table<(u32, Cell, bool)> = [(start, (0, start, false))].into_iter().collect();
    let mut open: BinaryHeap<(Reverse<u32>, Cell)> = [(Reverse(0), start)].into();
    for _ in 0..ESCAPE {
        let (_, here) = open.pop()?;
        let (cost, _, closed) = nodes.get_mut(&here).unwrap();
        if std::mem::replace(closed, true) {
            continue;
        }
        let cost = *cost;
        if here != start && lots.carries(site, gait, here) && !is_hollow(site, lots, land, here) {
            let mut way = vec![here];
            while way[way.len() - 1] != start {
                way.push(nodes[&way[way.len() - 1]].1);
            }
            way.pop();
            way.reverse();
            return Some(way);
        }
        lots.work += 1;
        let own = if here == start { site.terrain.ground(from.x, from.y) } else { lots.at(site, here).height as f64 };
        for (offset, across) in AROUND {
            let there = beside(here, offset);
            let length = COARSE * if across == 1 { std::f64::consts::SQRT_2 } else { 1.0 };
            let (height, passable) = (lots.at(site, there).height as f64, lots.carries(site, gait, there));
            let (rise, drowned) = (height - own, height < -gait.ford);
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
    fn new(gait: Gait, to: Cell, goal: Cell, cheapest: [u32; 2], barred: Barred, now: f64) -> Field {
        let mut marks = Plane::default();
        *marks.slot(goal) = Mark { stage: Stage::Open, ..Mark::default() };
        Field { gait, to, goal, cheapest, marks, open: vec![(Reverse(0), Reverse(0), goal)].into(), wanted: vec![], toward: goal, barred, visited: 0, used: now }
    }

    /// Barred cells that count at a time, because vehicles that stood in the way may have gone on.
    fn still_barred(&self, now: f64) -> Barred {
        self.barred.iter().filter(|(_, (_, last))| now - last < FADING).map(|(c, b)| (*c, *b)).collect()
    }

    /// Directs the search toward another cell, and returns the number of open cells before.
    fn turn(&mut self, toward: Cell) -> usize {
        let (marks, cheapest, count) = (&self.marks, self.cheapest, self.open.len());
        let open = self.open.drain().filter_map(|(.., c)| {
            let (mark, left) = (marks.get(c), least(c, toward, cheapest));
            (mark.stage == Stage::Open).then_some((Reverse(mark.cost + left), Reverse(left), c))
        });
        self.open = open.collect();
        self.toward = toward;
        count
    }

    fn closed(&self, cell: Cell) -> bool {
        self.marks.get(cell).stage == Stage::Closed
    }

    /// Visits the most promising cell.
    fn visit(&mut self, site: &Site, lots: &mut Lots) {
        let Some((.., here)) = self.open.pop() else { return };
        let mark = self.marks.slot(here);
        if std::mem::replace(&mut mark.stage, Stage::Closed) == Stage::Closed {
            return;
        }
        lots.work += 1;
        self.visited += 1;
        if self.visited > VOYAGE && self.gait.draft.is_some() {
            return self.open.clear();
        }
        let (cost, steps, gait, lot) = (mark.cost, steps(COARSE), self.gait, lots.walked(site, here));
        let own = gait.price(&lot).unwrap_or(1.0);
        for (i, (offset, across)) in AROUND.into_iter().enumerate() {
            let there = beside(here, offset);
            let mark = self.marks.slot(there);
            let known = |cost: u32| mark.stage == Stage::Closed || mark.stage == Stage::Open && mark.cost <= cost;
            // Most cells around are known at a cost that even the best ground cannot beat.
            if known(cost + self.cheapest[across]) {
                continue;
            }
            let Some(its) = gait.price(&lots.at(site, there)) else { continue };
            let bar = self.barred.get(&there).map_or(0, |(times, _)| times * (BARRED * UNIT) as u32);
            let cost = cost + (steps[across] as f64 * (own + its) / 2.0).ceil() as u32 + bar + (gait.hurdle(&lot, i) * UNIT) as u32;
            if known(cost) {
                continue;
            }
            *mark = Mark { cost, next: Some(back(i) as u8), stage: Stage::Open };
            let left = least(there, self.toward, self.cheapest);
            self.open.push((Reverse(cost + left), Reverse(left), there));
        }
    }

    /// Searches for the wanted ways until the work of the tick has grown to a limit.
    fn advance(&mut self, site: &Site, lots: &mut Lots, limit: usize) {
        while let Some((_, wanted)) = self.wanted.first().copied() {
            if self.open.is_empty() {
                self.wanted.clear();
            } else if self.closed(wanted) {
                let marks = &self.marks;
                self.wanted.retain(|(_, c)| marks.get(*c).stage != Stage::Closed);
            } else if lots.work >= limit {
                break;
            } else if self.closed(self.toward) || least(wanted, self.toward, [1, 1]) > ASIDE {
                // The estimates hold for any direction, so that a vehicle that moves on a little is still found.
                lots.work += 1 + self.turn(wanted) / SORTED;
            } else {
                self.visit(site, lots);
            }
        }
    }

    /// Middles of the cells on the way from a cell to the goal.
    fn way(&self, from: Cell) -> Vec<DVec2> {
        let mut way = vec![middle(from)];
        let mut at = from;
        while let Some(next) = self.marks.get(at).next {
            at = beside(at, AROUND[next as usize].0);
            way.push(middle(at));
        }
        way
    }
}

impl Ways {
    /// Way from one place to another for a vehicle. The answer may take several ticks, during which the question has to be repeated. The way may end within a distance of the wanted place if another one is known that does.
    pub fn ask(&mut self, site: Site, gait: Gait, who: UnitId, from: DVec2, to: DVec2, slack: f64, now: f64) -> Answer {
        // The questions of a tick may take half of its work.
        if self.lots.work >= BUDGET / 2 {
            return Answer::Pending;
        }
        let Some((lead, start)) = self.leave(site, gait, from) else { return Answer::Trapped };
        let gait = gait.careful();
        let Some(i) = self.find(gait, to, slack).or_else(|| {
            let goal = self.stand(site, gait, to)?;
            self.fields.push(Field::new(gait, cell(to), goal, steps(COARSE * site.cheapest()), Table::default(), now));
            Some(self.fields.len() - 1)
        }) else {
            return Answer::Never;
        };
        let field = &mut self.fields[i];
        let barred = field.still_barred(now);
        if barred.len() < field.barred.len() {
            *field = Field::new(gait, field.to, field.goal, field.cheapest, barred, now);
        }
        field.used = now;
        if field.closed(start) {
            let end = site.spot(field.goal);
            let end = if gait.passes(site.terrain, end, to) { to } else { end };
            let way = lane::follow(site.terrain.layout(), &field.way(start), end, gait.width - BESIDE);
            field.wanted.retain(|(w, _)| *w != who);
            return Answer::Way { lead: lead.into_iter().map(|c| site.spot(c)).collect(), way };
        }
        if field.open.is_empty() {
            return Answer::Never;
        }
        // A vehicle that moves on while it waits wants the way from its new place only.
        match field.wanted.iter().position(|(w, _)| *w == who) {
            Some(i) => field.wanted[i].1 = start,
            None => field.wanted.push((who, start)),
        }
        Answer::Pending
    }

    /// Cell from which the ways of a vehicle begin, after the cells that lead to it where the ground in between is impassable. The nearest one counts if nothing better is known.
    fn leave(&mut self, site: Site, gait: Gait, from: DVec2) -> Option<(Vec<Cell>, Cell)> {
        let careful = gait.careful();
        let near = self.stand(site, careful, from);
        let (lots, land) = self.land(careful);
        if let Some(near) = near
            && gait.passes(site.terrain, from, site.spot(near))
            && !is_hollow(&site, lots, land, near)
        {
            return Some((vec![], near));
        }
        let way = escape(&site, lots, land, from);
        way.and_then(|way| Some((way.last().copied()?, way))).map(|(end, way)| (way, end)).or(near.map(|near| (vec![], near)))
    }

    /// What is known about the ground, and about the land for one kind of vehicle.
    fn land(&mut self, gait: Gait) -> (&mut Lots, &mut Land) {
        let i = self.lands.iter().position(|l| l.gait == gait).unwrap_or_else(|| {
            self.lands.push(Land { gait, hollows: Table::default() });
            self.lands.len() - 1
        });
        (&mut self.lots, &mut self.lands[i])
    }

    /// Makes a place worth a long way around for the ways to a goal, after a vehicle has not got through. It stays the best way if there is no other one.
    pub fn bar(&mut self, gait: Gait, to: DVec2, slack: f64, [from, place]: [DVec2; 2], now: f64) {
        let gait = gait.careful();
        let Some(i) = self.find(gait, to, slack) else { return };
        let field = &mut self.fields[i];
        let mut barred = field.still_barred(now);
        // A road may pass the place on both sides of the line between two cells. Every way begins in the cell of the vehicle.
        let around = (-1..=1).flat_map(|x| (-1..=1).map(move |y| beside(cell(place), (x, y))));
        around.filter(|c| *c != cell(from) && middle(*c).distance(place) < 0.75 * COARSE).for_each(|c| {
            let times = barred.get(&c).map_or(0, |b| b.0);
            barred.insert(c, (times + 1, now));
        });
        *field = Field::new(gait, field.to, field.goal, field.cheapest, barred, now);
    }

    /// Search for ways to a place, or to one within a distance of it.
    fn find(&self, gait: Gait, to: DVec2, slack: f64) -> Option<usize> {
        let near = |f: &Field| f.to == cell(to) || middle(f.to).distance(to) < slack;
        self.fields.iter().position(|f| f.gait == gait && near(f))
    }

    /// Passable cell nearest to a place, outside of hollows if there is one.
    fn stand(&mut self, site: Site, gait: Gait, p: DVec2) -> Option<Cell> {
        let ((lots, land), mut nearest) = (self.land(gait), None);
        for c in nearby(p) {
            if gait.price(&lots.at(&site, c)).is_none() {
                continue;
            }
            if !is_hollow(&site, lots, land, c) {
                return Some(c);
            }
            nearest = nearest.or(Some(c));
        }
        nearest
    }

    /// Corners of a way around the boxes to a place in the surroundings, with room to turn if possible, and whether it gets there. `None` if other vehicles have used up the searches of this tick.
    pub fn detour(&mut self, terrain: &Terrain, gait: Gait, around: &Surroundings, ends: [DVec2; 2]) -> Option<(Vec<DVec2>, bool)> {
        self.detours = self.detours.checked_sub(1)?;
        self.lots.work += DETOUR;
        let mut efforts = vec![];
        let (way, reached) = detour(terrain, gait, gait.room, around, ends, &mut efforts);
        Some(if reached { (way, true) } else { detour(terrain, gait, gait.width, around, ends, &mut efforts) })
    }

    /// Begins a search for the moves of a vehicle, in place of an earlier one.
    pub fn plan(&mut self, who: UnitId, search: Search) {
        self.maneuvers.retain(|(w, _)| *w != who);
        self.maneuvers.push((who, search));
    }

    /// Moves of a vehicle that a search has been begun for. The question has to be repeated until the answer comes.
    pub fn planned(&mut self, who: UnitId, now: f64) -> Outcome {
        let Some(i) = self.maneuvers.iter().position(|(w, _)| *w == who) else { return Outcome::Nothing };
        self.maneuvers[i].1.used = now;
        let outcome = self.maneuvers[i].1.outcome();
        if !matches!(outcome, Outcome::Pending) {
            self.maneuvers.remove(i);
        }
        outcome
    }

    /// Continues the searches after the questions of a tick, and makes ready for the next one.
    pub fn work(&mut self, site: Site, now: f64) {
        self.detours = DETOURS;
        self.maneuvers.retain(|(_, s)| now - s.used < DROPPED);
        let mut moves = MOVES;
        for (_, search) in self.maneuvers.iter_mut().filter(|(_, s)| s.pending()) {
            if moves > 0 {
                moves = moves.saturating_sub(search.advance(site.terrain, moves));
            }
        }
        self.lots.work += MOVE * (MOVES - moves);
        self.fields.retain(|f| now - f.used < FORGOTTEN);
        self.search(site);
        self.lots.work = 0;
        if self.lots.lots.len() > REMEMBERED {
            self.lots = Lots::default();
        }
    }

    /// Continues the searches for ways. Half of the work that the questions have left goes to the oldest search, and the rest to the shortest ones.
    fn search(&mut self, site: Site) {
        let mut order: Vec<(u32, usize)> = self.fields.iter().enumerate().filter_map(|(i, f)| Some((least(f.goal, f.wanted.first()?.1, [1, 1]), i))).collect();
        let Some(oldest) = order.first().map(|(_, i)| *i) else { return };
        order.sort_unstable();
        let half = (self.lots.work + BUDGET) / 2;
        self.fields[oldest].advance(&site, &mut self.lots, half);
        for (_, i) in order {
            self.fields[i].advance(&site, &mut self.lots, BUDGET);
        }
    }
}

/// Boxes around a vehicle, each with the most space that a way keeps from it. The vehicle may stay as close to a box as it is.
pub(crate) struct Surroundings(Vec<(Block, f64)>);

impl Surroundings {
    /// Takes boxes with the most space that matters beside them.
    pub fn new(blocks: impl IntoIterator<Item = (Block, f64)>, at: DVec2) -> Surroundings {
        Surroundings(blocks.into_iter().map(|(b, most)| (b, (b.margin(at) - 0.05).clamp(0.0, most))).collect())
    }

    pub fn boxes(&self) -> impl Iterator<Item = Block> {
        self.0.iter().map(|(b, _)| *b)
    }

    /// Whether a line keeps a space from all boxes.
    pub fn free(&self, from: DVec2, to: DVec2, space: f64) -> bool {
        !self.0.iter().any(|(b, now)| b.crosses(from, to, space.min(*now)))
    }

    /// Whether a place keeps a space from all boxes.
    pub fn holds(&self, p: DVec2, space: f64) -> bool {
        self.0.iter().all(|(b, now)| b.margin(p) >= space.min(*now))
    }

    /// Notes for every cell of a fine grid around a place, row by row, whether it keeps a first and a second space from all boxes. Every box is only compared with the cells near it.
    fn shade(&self, from: DVec2, edge: i32, spaces: [f64; 2]) -> Vec<[bool; 2]> {
        let side = 2 * edge + 1;
        let mut held = vec![[true; 2]; (side * side) as usize];
        for (b, now) in &self.0 {
            // The frame reaches farther at its corners than along its sides.
            let reach = (b.half + spaces[0].max(spaces[1])).length();
            let [low, high] = [-reach, reach].map(|r| ((b.center + r - from) / FINE).round().clamp(DVec2::splat(-edge as f64 - 1.0), DVec2::splat(edge as f64 + 1.0)).as_ivec2());
            for (x, y) in (low.y.max(-edge)..=high.y.min(edge)).flat_map(|y| (low.x.max(-edge)..=high.x.min(edge)).map(move |x| (x, y))) {
                let margin = b.margin(from + DVec2::new(x as f64, y as f64) * FINE);
                let cell = &mut held[((y + edge) * side + x + edge) as usize];
                (0..2).for_each(|i| cell[i] &= margin >= spaces[i].min(*now));
            }
        }
        held
    }
}

/// Efforts of the ground at the cells of a fine grid, as far as they are known.
type Efforts = Vec<Option<Option<f64>>>;

/// Corners of a way to a place in the surroundings that keeps a space from the boxes. If there is none, it leads to the reachable place nearest to it, and the second value is false.
fn detour(terrain: &Terrain, gait: Gait, space: f64, around: &Surroundings, [from, to]: [DVec2; 2], efforts: &mut Efforts) -> (Vec<DVec2>, bool) {
    const EDGE: i32 = (WINDOW / FINE) as i32;
    const SIDE: i32 = 2 * EDGE + 1;
    let place = |c: Cell| from + DVec2::new(c.0 as f64, c.1 as f64) * FINE;
    let index = |c: Cell| ((c.1 + EDGE) * SIDE + c.0 + EDGE) as usize;
    let inside = |c: Cell| c.0.abs() <= EDGE && c.1.abs() <= EDGE;
    let offset = ((to - from) / FINE).round();
    let goal = ((offset.x as i32).clamp(-EDGE, EDGE), (offset.y as i32).clamp(-EDGE, EDGE));
    let steps = steps(FINE);

    // Cost of a cell relative to free level ground, or nothing where the vehicle cannot go.
    efforts.resize((SIDE * SIDE) as usize, None);
    let held = around.shade(from, EDGE, [space, space + COMFORT]);
    let mut price = |c: Cell| {
        let [passable, comfortable] = held[index(c)];
        let effort = if passable { (*efforts[index(c)].get_or_insert_with(|| gait.effort(terrain, place(c))))? } else { return None };
        Some(1.0 + EFFORT * effort * effort + if comfortable { 0.0 } else { 1.0 })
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
            let Some(price) = price(there) else { continue };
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
    use kazakiri_testing::entry;
    use std::sync::Arc;

    /// Map for tests with further entries.
    fn land(map: &str, more: &str) -> Statics {
        let mut library = kazakiri_testing::library();
        if !more.is_empty() {
            library.maps.insert(map.into(), entry(more));
        }
        Statics::new(Arc::new(Terrain::new(&library.maps[&map.into()], &library).unwrap()), &library)
    }

    const TANK: Gait = Gait { slope: 0.51, ford: 1.2, draft: None, half: 3.5, width: 2.5, room: 4.3, woods: 0.6, tracks: true };
    const TRUCK: Gait = Gait { woods: 2.0, tracks: false, ..TANK };

    /// Asks until the search has ended. Returns the way and the number of ticks.
    fn search(ways: &mut Ways, site: Site, gait: Gait, from: DVec2, to: DVec2) -> (Option<Vec<DVec2>>, usize) {
        for tick in 0..2000 {
            match ways.ask(site, gait, UnitId(0), from, to, 0.0, 0.0) {
                Answer::Pending => ways.work(site, 0.0),
                Answer::Way { lead, way } => {
                    assert!(lead.is_empty(), "starts on impassable ground");
                    return (Some(way.iter().map(|k| k.at).collect()), tick);
                }
                Answer::Never | Answer::Trapped => return (None, tick),
            }
        }
        panic!("the search does not end");
    }

    #[test]
    fn ways_lead_around_mountains_and_are_shared() {
        let statics = land("test:archipelago", "");
        let (site, mut ways) = (Site::of(&statics), Ways::default());
        // From the airfield to the other side of the main island.
        let (from, to) = (DVec2::new(400.0, 500.0), DVec2::new(14_800.0, 400.0));
        let (way, ticks) = search(&mut ways, site, TANK, from, to);
        let way = way.expect("there is a way");
        let length: f64 = way.windows(2).map(|w| w[0].distance(w[1])).sum();
        println!("way of {length:.0} m found after {ticks} ticks");
        assert!(way[0].distance(from) < 2.0 * COARSE && way[way.len() - 1].distance(to) < 1.0 && length < 2.0 * from.distance(to));
        assert!(way.iter().all(|p| TANK.effort(site.terrain, *p).is_some()));
        assert!(!TANK.passes(site.terrain, from, to), "the direct way is not a test");
        let (second, more) = search(&mut ways, site, TANK, from + DVec2::new(-30.0, 40.0), to);
        assert!(second.is_some() && more <= 1, "a neighbor waits for {more} ticks");
        // Another island cannot be reached.
        assert!(search(&mut ways, site, TANK, DVec2::new(-15_500.0, -13_000.0), to).0.is_none());
    }

    /// Level land with a road in an arc from the west to the east that is half as long again as the straight line, and with further entries.
    fn arc(more: &str) -> Statics {
        let text = format!(
            "name = 'Arc'\nsize = '10km'\nlayers.land = {{ type = 'plateau', at = [0, 0], radius = '3km', height = '50m', blend = '500m' }}\nroads.arc = {{ surface = 'std:main_road', through = [[-1000, 0], [-700, 600], [0, 850], [700, 600], [1000, 0]] }}\n{more}"
        );
        land("test:arc", &text)
    }

    #[test]
    fn a_long_way_on_a_road_is_better_than_a_short_one_beside_it() {
        let statics = arc("");
        let (site, mut ways) = (Site::of(&statics), Ways::default());
        let (from, to) = (DVec2::new(-1000.0, 0.0), DVec2::new(1000.0, 0.0));
        let way = search(&mut ways, site, TANK, from, to).0.unwrap();
        let layout = site.terrain.layout();
        let on_road = way.iter().filter(|p| layout.road_at(**p, 0.0).is_some()).count();
        assert!(on_road + 3 > way.len() && way.iter().any(|p| p.y < -800.0), "{on_road} of {} points on the road", way.len());
        // Without a road at hand the straight way is the best.
        let (from, to) = (DVec2::new(-900.0, 1200.0), DVec2::new(900.0, 1200.0));
        assert!(search(&mut ways, site, TANK, from, to).0.unwrap().iter().all(|p| layout.road_at(*p, 0.0).is_none()));
    }

    #[test]
    fn the_estimate_never_exceeds_the_cost_of_a_way() {
        let statics = arc("objects.a = { prop = 'std:house_3', at = [0, 400] }\nlines.b = { prop = 'test:wall', points = [[-300, 300], [300, 500]] }");
        let site = Site::of(&statics);
        // The search with an estimate finds ways as cheap as those of a search without one.
        for (from, to) in [([-1000.0, 0.0], [1000.0, 0.0]), ([-900.0, 1200.0], [500.0, -900.0]), ([0.0, 0.0], [0.0, -1500.0]), ([-500.0, -200.0], [600.0, -500.0])] {
            let (from, to) = (DVec2::from(from), DVec2::from(to));
            let best = |cheapest: [u32; 2]| {
                let (mut field, mut lots) = (Field::new(TANK, cell(to), cell(to), cheapest, Table::default(), 0.0), Lots::default());
                field.wanted.push((UnitId(0), cell(from)));
                field.advance(&site, &mut lots, usize::MAX);
                (field.marks.get(cell(from)).cost, lots.work)
            };
            let (fast, full) = (best(steps(COARSE * site.cheapest())), best([0, 0]));
            assert!(fast.0 == full.0 && fast.1 < full.1, "{fast:?} instead of {full:?} from {from} to {to}");
        }
    }

    #[test]
    fn walls_are_gone_around_and_closed_blocks_of_houses_avoided() {
        // A wall of 1.2 km across the straight way with a gap of 60 m near its end, and a block of houses side by side behind it.
        let wall = |prop: &str| format!("lines.a = {{ prop = '{prop}', points = [[-900, 0], [240, 0]] }}\nlines.b = {{ prop = '{prop}', points = [[300, 0], [360, 0]] }}\n");
        let houses = "lines.c = { prop = 'std:house_3', spacing = '10m', points = [[-60, -300], [60, -300]] }\nlines.d = { prop = 'std:house_3', spacing = '10m', points = [[-60, -309], [60, -309]] }\nlines.e = { prop = 'std:house_3', spacing = '10m', points = [[-60, -318], [60, -318]] }\n";
        let (from, to) = (DVec2::new(0.0, 700.0), DVec2::new(0.0, -200.0));
        for (prop, gait, through) in [("test:wall", TANK, false), ("test:wall", TRUCK, false), ("test:hedge", TANK, true), ("test:hedge", TRUCK, false)] {
            let statics = land("test:walled", &format!("name = 'Walled'\nsize = '10km'\nlayers.land = {{ type = 'plateau', at = [0, 0], radius = '3km', height = '50m', blend = '500m' }}\n{}{houses}", wall(prop)));
            let site = Site::of(&statics);
            let way = search(&mut Ways::default(), site, gait, from, to).0.unwrap();
            let across = way.windows(2).find(|w| w[0].y > 0.0 && w[1].y <= 0.0).unwrap()[0].x;
            assert_eq!(across < 200.0, through, "{prop}: crosses at {across:.0} m");
            assert!(way.iter().all(|p| site.taken(cell(*p)) < FULL), "{prop}: through a house");
            assert!(site.taken(cell(DVec2::new(0.0, 309.0))) >= FULL, "the houses close no cell");
        }
    }

    #[test]
    fn many_searches_share_the_work_of_a_tick() {
        let statics = land("test:archipelago", "");
        let (site, mut ways) = (Site::of(&statics), Ways::default());
        let from = DVec2::new(400.0, 500.0);
        let ends: Vec<DVec2> = (0..20).map(|i| DVec2::new(14_800.0 - 700.0 * i as f64, 400.0)).collect();
        let ask = |ways: &mut Ways| ends.iter().enumerate().filter(|(i, to)| matches!(ways.ask(site, TANK, UnitId(*i as u32), from, **to, 0.0, 0.0), Answer::Pending)).count();
        let (mut ticks, mut most, mut half) = (0, 0, None);
        loop {
            let left = ask(&mut ways);
            if left <= ends.len() / 2 {
                half.get_or_insert(ticks);
            }
            if left == 0 {
                break;
            }
            ways.search(site);
            (most, ticks) = (most.max(std::mem::take(&mut ways.lots.work)), ticks + 1);
        }
        // The last visit may look at the ground of the cells around, and the short ways come before the long ones.
        assert!(most < BUDGET + 100 && half.unwrap() * 2 < ticks, "{most} visits in a tick, half of the ways after {half:?} of {ticks} ticks");
        // Only one vehicle per tick looks for a way around boxes.
        ways.work(site, 0.0);
        let around = Surroundings::new([], from);
        let mut look = || ways.detour(site.terrain, TANK, &around, [from, from + 40.0]).is_some();
        assert!(look() && !look());
    }

    #[test]
    fn a_barred_place_is_avoided() {
        let statics = land("test:archipelago", "");
        let (site, mut ways) = (Site::of(&statics), Ways::default());
        let (from, to) = (DVec2::new(100.0, 900.0), DVec2::new(100.0, -900.0));
        let way = search(&mut ways, site, TANK, from, to).0.unwrap();
        let place = way[way.len() / 2];
        ways.bar(TANK, to, 0.0, [from, place], 0.0);
        let other = search(&mut ways, site, TANK, from, to).0.unwrap();
        assert!(way.iter().any(|p| cell(*p) == cell(place)) && other.iter().all(|p| cell(*p) != cell(place)));
    }

    #[test]
    fn detours_keep_clear_of_boxes() {
        let statics = land("test:archipelago", "");
        let terrain = statics.terrain();
        // A wall across the airfield with a gap.
        let wall = |x: f64, half: f64| Block { center: DVec2::new(x, 0.0), ahead: DVec2::NEG_Y, half: DVec2::new(half, 5.0), height: [0.0, 30.0] };
        let (from, to) = (DVec2::new(130.0, 40.0), DVec2::new(130.0, -40.0));
        let around = |gap: f64| Surroundings::new([wall(130.0, 25.0), wall(155.0 + gap + 60.0, 60.0), wall(30.0, 75.0)].map(|w| (w, f64::INFINITY)), from);
        for (gap, space, passes) in [(16.0, TANK.room, true), (10.0, TANK.width, true), (7.0, TANK.room, false), (3.0, TANK.width, false)] {
            let (way, reached) = detour(terrain, TANK, space, &around(gap), [from, to], &mut vec![]);
            assert_eq!(reached, passes, "gap of {gap} m for a half width of {space} m");
            if passes {
                assert!(way[way.len() - 1] == to && [from].iter().chain(&way).zip(&way).all(|(a, b)| around(gap).free(*a, *b, space)));
            } else {
                assert!(way.last().is_none_or(|p| p.y > 5.0));
            }
        }
    }
}
