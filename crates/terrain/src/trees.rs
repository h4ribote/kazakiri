//! Trees: where they grow, and which of them have fallen.

use crate::Terrain;
use crate::noise::{Dice, layered, noise, smooth};
use glam::{DVec2, DVec3};
use kazakiri_data::map::Map;
use std::collections::BTreeMap;

/// Side of the square areas in which trees are planted, in metres.
pub const GROVE: f64 = 256.0;
/// Trees per square kilometre on open land and in natural woods.
const OPEN: f64 = 40.0;
const WOODS: f64 = 380.0;

/// What the map says about its vegetation.
pub(crate) struct Plants {
    /// Height at which vegetation gives way to bare ground.
    tree_line: f64,
    forests: Vec<Forest>,
}

struct Forest {
    center: DVec2,
    radius: f64,
    density: f64,
}

impl Plants {
    pub fn new(map: &Map) -> Plants {
        let forests = map.forests.values().map(|f| Forest { center: DVec2::from(f.at.xz()), radius: *f.radius, density: f.density }).collect();
        Plants { tree_line: *map.ground.tree_line, forests }
    }

    /// Land on which only the natural vegetation grows.
    pub fn wild() -> Plants {
        Plants { tree_line: f64::INFINITY, forests: vec![] }
    }
}

impl Forest {
    /// Density at a place from 0 to 1, with an irregular edge.
    fn share(&self, p: DVec2) -> f64 {
        let edge = p.distance(self.center) / self.radius + (noise(p / 260.0) - 0.5) * 0.4;
        smooth((1.0 - edge) / 0.12)
    }
}

/// Share of woods from 0 to 1 that grow without being planned by the map.
fn natural_woods(p: DVec2) -> f64 {
    smooth((layered(p / 640.0, 3) - 0.50) / 0.12)
}

/// Names a tree on its map. The same definition of the map always gives the same names.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TreeId {
    /// Area of the side `GROVE`, counted eastward and southward from the center of the map.
    pub grove: [i32; 2],
    /// Zero for natural growth, followed by the forests of the map.
    stand: u32,
    number: u32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tree {
    pub id: TreeId,
    /// Where the trunk leaves the ground.
    pub foot: DVec3,
    /// From the roots, which reach half a metre into the ground, to the top.
    pub height: f64,
    /// Individual look from 0 to 1.
    pub tone: f32,
    /// Position from 0 to 1 among the trees that were planted together, of which distant views show only the first ones.
    pub rank: f64,
}

/// Place that was chosen for a tree, whether or not it can grow there.
struct Seed {
    id: TreeId,
    place: DVec2,
    luck: f64,
    height: f64,
    tone: f32,
    rank: f64,
}

impl Terrain {
    /// Uphill direction with the slope as its length, measured over the size of a clearing.
    pub fn slope(&self, p: DVec2) -> DVec2 {
        const REACH: f64 = 12.0;
        DVec2::new(self.ground(p.x + REACH, p.y) - self.ground(p.x - REACH, p.y), self.ground(p.x, p.y + REACH) - self.ground(p.x, p.y - REACH)) / (2.0 * REACH)
    }

    /// Share of forest from 0 to 1, natural and planted.
    pub fn woods(&self, p: DVec2) -> f64 {
        self.plants.forests.iter().map(|f| f.share(p)).fold(natural_woods(p), f64::max)
    }

    /// Passes from 0 to 1 around the tree line, which is irregular.
    pub fn bareness(&self, p: DVec2, height: f64) -> f64 {
        let line = self.plants.tree_line + (layered(p / 1500.0 + 70.0, 2) - 0.5) * 220.0 + (layered(p / 130.0 + 70.0, 2) - 0.5) * 120.0;
        ((height - line) / 160.0 + 0.5).clamp(0.0, 1.0)
    }

    /// Whether a tree can grow on ground of the given height.
    fn fertile(&self, p: DVec2, height: f64) -> bool {
        height > 5.5 && self.bareness(p, height) < 0.25 && self.strips.iter().all(|s| s.outside(p.x, p.y) > 20.0) && self.slope(p).length() < 0.6
    }

    /// The first seeds of every stand in a grove, up to the given share.
    fn seeds(&self, grove: [i32; 2], share: f64) -> impl Iterator<Item = Seed> {
        let from = DVec2::new(grove[0] as f64, grove[1] as f64) * GROVE;
        let near = move |f: &Forest| (from + GROVE / 2.0).distance(f.center) < f.radius * 1.2 + GROVE;
        let forests = self.plants.forests.iter().enumerate().filter(move |(_, f)| near(f)).map(|(i, f)| (1 + i as u32, f.density));
        std::iter::once((0, WOODS)).chain(forests).flat_map(move |(stand, density)| {
            let mut dice = Dice::at(grove[0] as i64, grove[1] as i64, 100 + stand as u64);
            // The fraction of a tree decides by chance.
            let count = (density * (GROVE / 1000.0).powi(2) + dice.roll() as f64) as u32;
            (0..count).take_while(move |n| (*n as f64) < count as f64 * share).map(move |number| Seed {
                id: TreeId { grove, stand, number },
                place: from + DVec2::new(dice.roll() as f64, dice.roll() as f64) * GROVE,
                luck: dice.roll() as f64,
                height: dice.between(5.0, 12.0) as f64,
                tone: dice.roll(),
                rank: number as f64 / count as f64,
            })
        })
    }

    fn grow(&self, seed: Seed) -> Option<Tree> {
        let p = seed.place;
        let chance = match seed.id.stand {
            0 => (OPEN + (WOODS - OPEN) * natural_woods(p)) / WOODS,
            n => self.plants.forests[n as usize - 1].share(p),
        };
        if seed.luck >= chance {
            return None;
        }
        let height = self.ground(p.x, p.y);
        self.fertile(p, height).then(|| Tree { id: seed.id, foot: DVec3::new(p.x, height, p.y), height: seed.height, tone: seed.tone, rank: seed.rank })
    }

    /// Trees of a grove whose rank lies below the given share, always in the same order.
    pub fn grove(&self, grove: [i32; 2], share: f64) -> impl Iterator<Item = Tree> {
        self.seeds(grove, share).filter_map(|s| self.grow(s))
    }

    /// Trees whose foot lies within a horizontal distance of a place, always in the same order. Only the conditions around these few are computed, so that every vehicle can ask at each step.
    pub fn trees_near(&self, x: f64, z: f64, reach: f64) -> impl Iterator<Item = Tree> {
        let at = DVec2::new(x, z);
        let (low, high) = (((at - reach) / GROVE).floor().as_ivec2(), ((at + reach) / GROVE).floor().as_ivec2());
        let groves = (low.x..=high.x).flat_map(move |i| (low.y..=high.y).map(move |k| [i, k]));
        groves.flat_map(|g| self.seeds(g, 1.0)).filter(move |s| s.place.distance_squared(at) <= reach * reach).filter_map(|s| self.grow(s))
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fall {
    pub tree: Tree,
    /// Direction in which the top points, clockwise from north.
    pub heading: f64,
}

/// Trees that no longer stand, in the order in which they fell. The set only grows, so that a reader finds what is new behind the number of falls that it already knows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Felled {
    falls: Vec<Fall>,
    index: BTreeMap<TreeId, usize>,
}

impl Felled {
    /// Notes a fall and returns whether the tree was still standing. A tree that lies already keeps its direction.
    pub fn fell(&mut self, tree: Tree, heading: f64) -> bool {
        let stood = !self.index.contains_key(&tree.id);
        if stood {
            self.index.insert(tree.id, self.falls.len());
            self.falls.push(Fall { tree, heading });
        }
        stood
    }

    pub fn get(&self, id: TreeId) -> Option<&Fall> {
        self.index.get(&id).map(|i| &self.falls[*i])
    }

    pub fn falls(&self) -> &[Fall] {
        &self.falls
    }
}
