//! Things of the map: houses, walls, poles and rocks. They stop vehicles, shots and sight, and fall or are destroyed, but unlike units they do nothing by themselves, so that a step costs the same however many there are.

use crate::damage::{BLAST_PENETRATION, passes};
use crate::unit::{MotionState, UnitId};
use crate::vehicle::block::{Block, clip, flat};
use crate::world::World;
use glam::{DVec2, DVec3};
use kazakiri_data::prop::{Obstacle, Prop};
use kazakiri_data::unit::component::Warhead;
use kazakiri_data::{Id, Library};
use kazakiri_terrain::Terrain;
use kazakiri_terrain::layout::{ThingId, solids};
use std::collections::BTreeMap;
use std::sync::Arc;

/// Side of the squares in which things are looked up, and cells along it.
const SQUARE: f64 = 256.0;
const CELLS: usize = 8;
/// Way beyond a thing within which lines and places still find it.
const GRACE: f64 = 4.0;
/// Stands for a square without things and for a thing of which nothing is left.
const NONE: u32 = u32::MAX;
/// What a thing does with lines: it stops shots, hides, and throws a shadow for radars.
const SHOTS: u8 = 1;
const SIGHT: u8 = 2;
const ECHOES: u8 = 4;
/// Least height above the ground, length and width of a body that stops the waves of a radar.
const LARGE: [f64; 3] = [8.0, 8.0, 4.0];
/// Height above the foot of a thing up to which vehicles drive over it, and from which they drive below it.
pub(crate) const CURB: f64 = 0.35;
const HEADROOM: f64 = 3.2;
/// Height for lines on the map that meet everything whatever its height.
const FLAT: f64 = -1e6;
/// Thickness from which a body shelters from a blast, and the share of the damage that reaches what stands behind it.
const THICK: f64 = 0.05;
const SHELTER: f64 = 0.25;
/// Distance from a body at which a warhead counts as set off by it.
const TOUCH: f64 = 0.02;
/// Health up to which things break without harm to an aircraft that flies into them, and the damage that a crash does to all others.
const FRANGIBLE: f64 = 3.0;
const CRASH: f64 = 120.0;
/// Speed up to which an aircraft only scrapes along things.
const SCRAPING: f64 = 3.0;
/// Half of the thickness of a wing.
const WING: f64 = 0.3;

/// Definition of a thing, or of what may be left of it.
struct Kind {
    id: Id,
    prop: Arc<Prop>,
    /// Index of the kind that remains after the destruction.
    ruin: Option<usize>,
}

/// Present state of a thing, small enough that thousands of them are looked through quickly.
#[derive(Clone, Copy)]
struct Stand {
    /// Middle and radius of an upright cylinder around all bodies, and the height of its top above the sea.
    at: [f32; 2],
    reach: f32,
    top: f32,
    /// Its bodies among those of all things.
    first: u32,
    count: u16,
    /// What it does with lines.
    does: u8,
    /// Index of its kind, or `NONE`.
    kind: u32,
}

/// Square with things: where its cells begin, and its highest top.
#[derive(Clone, Copy)]
struct Square {
    first: u32,
    top: f32,
}

/// First thing that a line meets, with the share of the line at which it does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Met {
    pub thing: ThingId,
    pub share: f64,
}

/// End of a thing.
#[derive(Clone, Debug, PartialEq)]
pub struct Loss {
    pub thing: ThingId,
    /// Prop that is left at the same place with the same heading and size, or nothing.
    pub ruin: Option<Id>,
    /// Direction, clockwise from north, in which something has run it over. Without one it was shot or blown up.
    pub push: Option<f64>,
}

/// Everything that stands on the map, with what has become of it.
pub struct Statics {
    terrain: Arc<Terrain>,
    kinds: Vec<Kind>,
    /// In the order of the ids.
    stands: Vec<Stand>,
    /// Bodies of all things in the world. Those of ruins are added behind the others.
    bodies: Vec<Block>,
    corner: DVec2,
    columns: usize,
    squares: Vec<Square>,
    /// Where the items of every cell begin, with `CELLS` rows of cells for every square with things, and one more entry at the end.
    starts: Vec<u32>,
    items: Vec<u32>,
    top: f64,
    /// Health of damaged things.
    health: BTreeMap<ThingId, f64>,
    losses: Vec<Loss>,
    /// Number of things that threw a shadow for radars and no longer stand.
    opened: usize,
}

/// Hands the cells of a grid that a line passes to a function, with the shares of the line at which it enters and leaves them. The line begins at `a` and goes by `line`, both counted in cells. It ends when the function returns false.
fn pass(a: DVec2, line: DVec2, [start, end]: [f64; 2], mut each: impl FnMut(DVec2, [f64; 2]) -> bool) {
    let mut cell = (a + line * start).floor();
    let step = DVec2::new(if line.x < 0.0 { -1.0 } else { 1.0 }, if line.y < 0.0 { -1.0 } else { 1.0 });
    let border = |i: usize| if line[i] == 0.0 { f64::INFINITY } else { (cell[i] + if line[i] > 0.0 { 1.0 } else { 0.0 } - a[i]) / line[i] };
    let mut next = DVec2::new(border(0), border(1));
    let wide = line.abs().recip();
    let mut at = start;
    loop {
        let leaves = next.min_element().min(end);
        if !each(cell, [at, leaves]) || leaves >= end {
            return;
        }
        let axis = usize::from(next.y < next.x);
        cell[axis] += step[axis];
        next[axis] += wide[axis];
        at = leaves;
    }
}

/// Square of the distance of a point from a line between two others.
fn beside(p: DVec2, a: DVec2, line: DVec2) -> f64 {
    let share = ((p - a).dot(line) / line.length_squared().max(1e-12)).clamp(0.0, 1.0);
    p.distance_squared(a + line * share)
}

impl Stand {
    fn at(&self) -> DVec2 {
        DVec2::new(self.at[0] as f64, self.at[1] as f64)
    }
}

impl Statics {
    /// Prepares the things of a map. The library knows the props that are left after a destruction.
    pub fn new(terrain: Arc<Terrain>, library: &Library) -> Statics {
        let layout = terrain.layout();
        let mut kinds: Vec<Kind> = layout.props.iter().map(|p| Kind { id: p.id.clone(), prop: p.value.clone(), ruin: None }).collect();
        // The ruins of the ruins are added while the list grows.
        let mut i = 0;
        while i < kinds.len() {
            let ruin = kinds[i].prop.ruin.as_ref().and_then(|id| Some((id.clone(), library.props.get(id)?.value.clone())));
            kinds[i].ruin = ruin.map(|(id, prop)| {
                kinds.iter().position(|k| k.id == id).unwrap_or_else(|| {
                    kinds.push(Kind { id, prop, ruin: None });
                    kinds.len() - 1
                })
            });
            i += 1;
        }
        let mut statics = Statics { terrain: terrain.clone(), kinds, stands: vec![], bodies: vec![], corner: DVec2::ZERO, columns: 0, squares: vec![], starts: vec![], items: vec![], top: f64::NEG_INFINITY, health: BTreeMap::new(), losses: vec![], opened: 0 };
        for thing in &layout.things {
            let stand = statics.stand(thing.id, thing.prop);
            statics.stands.push(stand);
        }
        let reaches: Vec<Option<(DVec2, f64, f64)>> = layout.things.iter().map(|t| statics.farthest(t.id)).collect();
        statics.arrange(&reaches);
        statics
    }

    /// Land on which everything stands.
    pub(crate) fn terrain(&self) -> &Terrain {
        &self.terrain
    }

    /// State of a thing as a given kind, whose bodies are added to the others.
    fn stand(&mut self, id: ThingId, kind: usize) -> Stand {
        let thing = self.terrain.layout().thing(id);
        let (at, first) = (flat(thing.at), self.bodies.len());
        let prop = &self.kinds[kind].prop;
        self.bodies.extend(solids(prop, thing).map(Block::from));
        let bodies = &self.bodies[first..];
        let reach = bodies.iter().map(|b| b.center.distance(at) + b.reach()).fold(0.0, f64::max);
        let top = bodies.iter().map(|b| b.height[1]).fold(f64::NEG_INFINITY, f64::max);
        let large = |b: &Block| b.height[1] - thing.at.y >= LARGE[0] && 2.0 * b.half.max_element() >= LARGE[1] && 2.0 * b.half.min_element() >= LARGE[2];
        let does = if prop.stops_shots { SHOTS } else { 0 } | if prop.blocks_sight { SIGHT } else { 0 } | if prop.stops_shots && prop.blocks_sight && bodies.iter().any(large) { ECHOES } else { 0 };
        // Rounding must not make the cylinder smaller.
        Stand { at: [at.x as f32, at.y as f32], reach: reach as f32 + 0.05, top: top as f32 + 0.05, first: first as u32, count: bodies.len() as u16, does, kind: kind as u32 }
    }

    /// Middle, reach and top of a thing and of everything that may be left of it, or `None` if it has no body.
    fn farthest(&self, id: ThingId) -> Option<(DVec2, f64, f64)> {
        let (stand, thing) = (&self.stands[id.0 as usize], self.terrain.layout().thing(id));
        let (at, mut reach, mut top) = (stand.at(), stand.reach as f64, stand.top as f64);
        let mut ruin = self.kinds[stand.kind as usize].ruin;
        // A chain that comes back to itself has nothing new after as many kinds as there are.
        for _ in 0..self.kinds.len() {
            let Some(kind) = ruin.map(|r| &self.kinds[r]) else { break };
            for body in solids(&kind.prop, thing).map(Block::from) {
                reach = reach.max(body.center.distance(at) + body.reach());
                top = top.max(body.height[1]);
            }
            ruin = kind.ruin;
        }
        top.is_finite().then_some((at, reach, top))
    }

    /// Sorts things into squares and cells, given how far each of them reaches.
    fn arrange(&mut self, reaches: &[Option<(DVec2, f64, f64)>]) {
        let boxes = || reaches.iter().enumerate().filter_map(|(i, r)| r.map(|(at, reach, top)| (i as u32, at - reach - GRACE, at + reach + GRACE, top)));
        let low = boxes().fold(DVec2::INFINITY, |low, b| low.min(b.1));
        let high = boxes().fold(DVec2::NEG_INFINITY, |high, b| high.max(b.2));
        if !low.is_finite() {
            return;
        }
        // What a mistake in the map puts far beyond it takes the squares at the rim.
        let rim = DVec2::splat(self.terrain.limit());
        let [low, high] = [low, high].map(|p| p.clamp(-rim, rim));
        let size = ((high - low) / SQUARE).floor().as_usizevec2() + 1;
        (self.corner, self.columns) = (low, size.x);
        self.squares = vec![Square { first: NONE, top: f32::NEG_INFINITY }; size.x * size.y];
        // Every thing with the square and the cell that it reaches into.
        let mut entries: Vec<(u32, u32, u32)> = vec![];
        for (thing, from, to, top) in boxes() {
            let [from, to] = [from, to].map(|p| ((p.clamp(low, high) - low) / (SQUARE / CELLS as f64)).floor().as_usizevec2());
            for (x, z) in (from.x..=to.x).flat_map(|x| (from.y..=to.y).map(move |z| (x, z))) {
                let square = z / CELLS * size.x + x / CELLS;
                entries.push((square as u32, (z % CELLS * CELLS + x % CELLS) as u32, thing));
                self.squares[square].top = self.squares[square].top.max(top as f32);
                self.top = self.top.max(top);
            }
        }
        entries.sort_unstable();
        let mut next = 0;
        for same in entries.chunk_by(|a, b| a.0 == b.0) {
            self.squares[same[0].0 as usize].first = self.starts.len() as u32;
            for cell in 0..(CELLS * CELLS) as u32 {
                self.starts.push(next);
                next += same.iter().filter(|e| e.1 == cell).count() as u32;
            }
        }
        self.starts.push(next);
        self.items = entries.into_iter().map(|e| e.2).collect();
    }

    fn cell(&self, square: &Square, x: usize, z: usize) -> &[u32] {
        let i = square.first as usize + z.min(CELLS - 1) * CELLS + x.min(CELLS - 1);
        &self.items[self.starts[i] as usize..self.starts[i + 1] as usize]
    }

    /// Hands the things near a line to a function, cell by cell, with the share of the line at which it leaves the cell. The function returns whether it wants more. A thing may appear more than once.
    fn follow(&self, from: DVec3, to: DVec3, mut each: impl FnMut(&[u32], f64) -> bool) {
        // A map without things has no squares.
        if self.squares.is_empty() || from.y.min(to.y) > self.top + GRACE {
            return;
        }
        let rows = self.squares.len() / self.columns.max(1);
        let (a, line) = ((flat(from) - self.corner) / SQUARE, flat(to - from) / SQUARE);
        let inside = clip([0.0, 1.0], a.x, a.x + line.x, [0.0, self.columns as f64]).and_then(|span| clip(span, a.y, a.y + line.y, [0.0, rows as f64]));
        let Some(span) = inside else { return };
        let height = |share: f64| from.y + (to.y - from.y) * share;
        pass(a, line, span, |at, [enters, leaves]| {
            let (x, z) = (at.x.max(0.0) as usize, at.y.max(0.0) as usize);
            let square = &self.squares[z.min(rows - 1) * self.columns + x.min(self.columns - 1)];
            if square.first == NONE || height(enters).min(height(leaves)) > square.top as f64 + GRACE {
                return true;
            }
            let mut more = true;
            pass((a - at) * CELLS as f64, line * CELLS as f64, [enters, leaves], |c, [_, leaves]| {
                let items = self.cell(square, c.x.max(0.0) as usize, c.y.max(0.0) as usize);
                more = items.is_empty() || each(items, leaves);
                more
            });
            more
        });
    }

    /// First wanted thing with a body that a line meets, if the part of the line inside of the body counts. The bodies are grown by a frame of at most `GRACE`.
    fn first(&self, from: DVec3, to: DVec3, frame: f64, wants: impl Fn(ThingId, &Stand) -> bool, counts: impl Fn([f64; 2]) -> bool) -> Option<Met> {
        let mut best: Option<Met> = None;
        let (a, line, lowest) = (flat(from), flat(to - from), from.y.min(to.y) - frame);
        self.follow(from, to, |items, leaves| {
            for thing in items {
                let (stand, thing) = (&self.stands[*thing as usize], ThingId(*thing));
                if stand.count == 0 || lowest > stand.top as f64 || beside(stand.at(), a, line) > (stand.reach as f64 + 1.5 * frame).powi(2) || !wants(thing, stand) {
                    continue;
                }
                for body in self.bodies(thing) {
                    let Some(span) = body.grown(frame).passage(from, to).filter(|s| counts(*s)) else { continue };
                    if best.is_none_or(|b| span[0] < b.share) {
                        best = Some(Met { thing, share: span[0] });
                    }
                }
            }
            // Whatever comes later lies behind the end of this cell.
            best.is_none_or(|b| b.share > leaves)
        });
        best
    }

    /// First thing that stops a shell, a missile or a round on the way of a step, between two shares of it. The share of the answer is that of the whole way. Whatever contains the beginning lets the shot out.
    pub(crate) fn meet(&self, from: DVec3, way: DVec3, [start, end]: [f64; 2]) -> Option<Met> {
        let met = self.first(from + way * start, from + way * end, 0.0, |_, s| s.does & SHOTS != 0, |span| span[0] > 0.0)?;
        Some(Met { share: start + (end - start) * met.share, ..met })
    }

    /// Whether anything that stops shots stands so near a straight line that a shot along it could meet it. Without anything there, the path of the shot need not be followed.
    pub(crate) fn flank(&self, from: DVec3, to: DVec3) -> bool {
        /// Height below the straight line that shots may reach.
        const SWAY: f64 = 3.0;
        let (a, line, mut found) = (flat(from), flat(to - from), false);
        self.follow(from - DVec3::Y * SWAY, to - DVec3::Y * SWAY, |items, _| {
            found = items.iter().map(|t| &self.stands[*t as usize]).any(|s| s.count > 0 && s.does & SHOTS != 0 && beside(s.at(), a, line) < (s.reach as f64 + GRACE).powi(2));
            !found
        });
        found
    }

    /// First thing that hides one end of a line from the other. Whatever contains the beginning, such as a net, lets the eye look out.
    pub(crate) fn hides(&self, from: DVec3, to: DVec3) -> Option<Met> {
        self.first(from, to, 0.0, |_, s| s.does & SIGHT != 0, |span| span[0] > 0.0)
    }

    /// Whether a large building lies between two antennas.
    pub(crate) fn shadows(&self, from: DVec3, to: DVec3) -> bool {
        self.first(from, to, 0.0, |_, s| s.does & ECHOES != 0, |span| span[0] > 0.0).is_some()
    }

    /// Whether anything is higher than a height above the sea.
    pub(crate) fn rises_to(&self, height: f64) -> bool {
        self.top > height
    }

    /// Number that changes whenever something that threw a shadow for radars has fallen.
    pub(crate) fn opened(&self) -> usize {
        self.opened
    }

    /// Share of a blast that reaches a point, which is less behind things that stop shots. The thing itself does not count.
    pub(crate) fn exposure(&self, blast: DVec3, point: DVec3, own: Option<ThingId>) -> f64 {
        let length = blast.distance(point);
        let covered = self.first(blast, point, 0.0, |t, s| s.does & SHOTS != 0 && Some(t) != own, |span| (span[1] - span[0]) * length > THICK);
        if covered.is_some() { SHELTER } else { 1.0 }
    }

    /// Whether a thing whose definition is wanted stands on the straight line between two places on the ground.
    pub(crate) fn hinders(&self, from: DVec2, to: DVec2, wants: impl Fn(&Prop) -> bool) -> bool {
        let (mut found, up) = (false, |p: DVec2| DVec3::new(p.x, FLAT, p.y));
        self.follow(up(from), up(to), |items, _| {
            let near = |s: &Stand| s.count > 0 && beside(s.at(), from, to - from) <= (s.reach as f64).powi(2);
            found = items.iter().filter(|i| near(&self.stands[**i as usize])).map(|i| ThingId(*i)).any(|t| self.prop(t).is_some_and(&wants) && self.obstacles(t).any(|b| b.crosses(from, to, 0.0)));
            !found
        });
        found
    }

    /// Things that stand on the sea in the way of a ship between two places.
    pub(crate) fn bars_ships(&self, from: DVec3, to: DVec3) -> bool {
        let stops = |t: ThingId, _: &Stand| self.prop(t).is_some_and(|p| p.vehicles == Obstacle::Stops);
        self.first(from.with_y(1.0), to.with_y(1.0), 0.0, stops, |_| true).is_some()
    }

    /// Standing things with a body within a distance of a place, whatever their height, in the order of their ids.
    pub(crate) fn near(&self, at: DVec2, reach: f64) -> Vec<ThingId> {
        let side = SQUARE / CELLS as f64;
        let [low, high] = [-reach, reach].map(|r| ((at + r - self.corner) / side).floor());
        let most = DVec2::new(self.columns as f64, (self.squares.len() / self.columns.max(1)) as f64) * CELLS as f64 - 1.0;
        if self.items.is_empty() || high.cmplt(DVec2::ZERO).any() || low.cmpgt(most).any() {
            return vec![];
        }
        let mut found: Vec<u32> = vec![];
        let (low, high) = (low.max(DVec2::ZERO).as_usizevec2(), high.min(most).as_usizevec2());
        for (i, k) in (low.y / CELLS..=high.y / CELLS).flat_map(|k| (low.x / CELLS..=high.x / CELLS).map(move |i| (i, k))) {
            let square = &self.squares[k * self.columns + i];
            if square.first == NONE {
                continue;
            }
            for z in low.y.max(k * CELLS)..=high.y.min(k * CELLS + CELLS - 1) {
                for x in low.x.max(i * CELLS)..=high.x.min(i * CELLS + CELLS - 1) {
                    found.extend(self.cell(square, x % CELLS, z % CELLS).iter().copied().filter(|t| {
                        let s = &self.stands[*t as usize];
                        s.count > 0 && s.at().distance_squared(at) <= (reach + s.reach as f64).powi(2)
                    }));
                }
            }
        }
        found.sort_unstable();
        found.dedup();
        found.into_iter().map(ThingId).collect()
    }

    /// Present bodies of a thing.
    pub(crate) fn bodies(&self, thing: ThingId) -> &[Block] {
        let s = &self.stands[thing.0 as usize];
        &self.bodies[s.first as usize..s.first as usize + s.count as usize]
    }

    /// Those of them that are neither so low that vehicles drive over them nor so high that they drive below.
    pub(crate) fn obstacles(&self, thing: ThingId) -> impl Iterator<Item = &Block> {
        let foot = self.terrain.layout().thing(thing).at.y;
        self.bodies(thing).iter().filter(move |b| b.height[1] > foot + CURB && b.height[0] < foot + HEADROOM)
    }

    /// Definition of what stands in the place of a thing now, or `None` if nothing is left.
    pub fn prop(&self, thing: ThingId) -> Option<&Prop> {
        self.kinds.get(self.stands[thing.0 as usize].kind as usize).map(|k| &*k.prop)
    }

    /// Height that no thing near a place exceeds, or minus infinity without any.
    pub(crate) fn roof(&self, x: f64, z: f64) -> f64 {
        let at = (DVec2::new(x, z) - self.corner) / SQUARE;
        if self.columns == 0 || at.min_element() < 0.0 || at.x >= self.columns as f64 {
            return f64::NEG_INFINITY;
        }
        self.squares.get(at.y as usize * self.columns + at.x as usize).map_or(f64::NEG_INFINITY, |s| s.top as f64)
    }

    /// Everything that has fallen or been destroyed, in this order. The list only grows, so that a reader finds what is new behind the number of losses that it already knows. A thing whose ruin is destroyed as well appears again.
    pub fn losses(&self) -> &[Loss] {
        &self.losses
    }

    /// Whether a thing is among the losses after the given number of them.
    pub(crate) fn changed(&self, thing: ThingId, since: usize) -> bool {
        self.losses[since..].iter().any(|l| l.thing == thing)
    }

    /// Damages a thing as far as its armor lets it, and destroys it when nothing of its health is left. Returns the share of the damage that got through.
    pub(crate) fn batter(&mut self, thing: ThingId, damage: f64, penetration: f64) -> f64 {
        let Some(prop) = self.prop(thing) else { return 0.0 };
        let (share, whole) = (passes(penetration, prop.armor), prop.health);
        let left = self.health.entry(thing).or_insert(whole);
        *left -= damage * share;
        if *left <= 0.0 {
            self.raze(thing, None);
        }
        share
    }

    /// Ends a thing, which leaves its ruin if it has one. The direction is that of something that has run it over.
    pub(crate) fn raze(&mut self, thing: ThingId, push: Option<f64>) {
        let i = thing.0 as usize;
        let Some(kind) = self.kinds.get(self.stands[i].kind as usize) else { return };
        let ruin = kind.ruin;
        self.health.remove(&thing);
        self.opened += usize::from(self.stands[i].does & ECHOES != 0);
        self.stands[i] = match ruin {
            Some(ruin) => self.stand(thing, ruin),
            None => Stand { count: 0, does: 0, kind: NONE, ..self.stands[i] },
        };
        self.losses.push(Loss { thing, ruin: ruin.map(|r| self.kinds[r].id.clone()), push });
    }
}

impl World {
    /// Things of the map with what has become of them.
    pub fn statics(&self) -> &Statics {
        &self.statics
    }

    /// Damages the things around an explosion. One that has set the warhead off meets its full penetration.
    pub(crate) fn blast_things(&mut self, warhead: &Warhead, at: DVec3) {
        let mut hit = vec![];
        for thing in self.statics.near(flat(at), *warhead.radius) {
            let nearest = self.statics.bodies(thing).iter().map(|b| b.nearest(at)).min_by(|a, b| a.distance_squared(at).total_cmp(&b.distance_squared(at)));
            let Some((point, distance)) = nearest.map(|p| (p, p.distance(at))) else { continue };
            let damage = warhead.damage * (1.0 - distance / *warhead.radius);
            if damage <= 0.0 {
                continue;
            }
            hit.push(if distance < TOUCH { (thing, damage, warhead.penetration) } else { (thing, damage * self.statics.exposure(at, point, Some(thing)), BLAST_PENETRATION * warhead.penetration) });
        }
        for (thing, damage, penetration) in hit {
            self.statics.batter(thing, damage, penetration);
        }
    }

    /// Lets aircraft that have flown into something during the last step crash. Light things break instead.
    pub(crate) fn fly_into_things(&mut self) {
        let mut crashed: Vec<(UnitId, f64, ThingId)> = vec![];
        let mut broken: Vec<(ThingId, f64)> = vec![];
        for unit in &self.units {
            let MotionState::Aircraft(state) = &unit.motion else { continue };
            let (p, hull) = (unit.position, &unit.kind.hull);
            if !unit.alive() || state.crash.is_some() || p.y - hull.reach() > self.statics.roof(p.x, p.z) || unit.velocity.length() < SCRAPING {
                continue;
            }
            let points = unit.kind.aircraft.iter().flat_map(|a| a.spec.hull.iter().map(|h| *h - a.spec.center));
            let ends = |axis: usize| {
                let mut all: Vec<DVec3> = points.clone().collect();
                all.sort_by(|a, b| a[axis].total_cmp(&b[axis]));
                Some((unit.place(*all.first()?), unit.place(*all.last()?)))
            };
            // The lines from wing to wing and from nose to tail are as thick as the way of a step.
            let frame = (unit.velocity.length() * crate::STEP / 2.0 + WING).min(GRACE);
            for (a, b) in [ends(0), ends(2)].into_iter().flatten() {
                let solid = |t: ThingId, _: &Stand| self.statics.prop(t).is_some_and(|p| p.vehicles != Obstacle::Yields) && !broken.iter().any(|(b, _)| *b == t);
                let Some(met) = self.statics.first(a, b, frame, solid, |_| true) else { continue };
                let prop = self.statics.prop(met.thing).expect("only standing things are met");
                if prop.vehicles == Obstacle::Falls && prop.health <= FRANGIBLE {
                    broken.push((met.thing, crate::ship::heading(unit.velocity)));
                } else {
                    crashed.push((unit.id, unit.health, met.thing));
                    break;
                }
            }
        }
        for (thing, push) in broken {
            self.statics.raze(thing, Some(push));
        }
        for (unit, health, thing) in crashed {
            self.statics.batter(thing, CRASH, f64::INFINITY);
            self.hurt(unit, health, None, None);
        }
    }
}
