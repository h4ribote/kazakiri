//! Plants: where they grow, how far one sees through them, and which trees have fallen. They are not stored, but computed for every place again.

use crate::Terrain;
use crate::noise::{Dice, layered, smooth};
use glam::{DVec2, DVec3};
use std::collections::BTreeMap;

/// Side of the square areas in which plants are placed, in metres.
pub const GROVE: f64 = 64.0;
/// Trees per square kilometre in a wood that hinders vehicles as much as woods do.
pub(crate) const WOODS: f64 = 380.0;
/// Distance between two looks at the plants along a line of sight.
const LOOK: f64 = 16.0;
/// Share of a line of sight below which nothing is seen any more.
const DARK: f64 = 0.01;

/// Plants of one kind that grow together.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Stand {
    /// Index in `Layout::plants`.
    pub plant: usize,
    pub habitat: Habitat,
    pub order: Order,
    /// Beginning of its dice, which does not depend on any other stand.
    pub seed: u64,
}

/// Where the plants of a stand grow.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Habitat {
    /// Natural land outside of the natural woods.
    Open,
    Woods,
    /// The cover with this index.
    Cover(usize),
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum Order {
    /// At places by chance, with this number per square kilometre.
    Chance(f64),
    /// In rows with these distances between the rows and between the plants of a row.
    Rows { spacing: [f64; 2], origin: DVec2, along: DVec2 },
}

/// Share of woods from 0 to 1 that grow without being planned by the map.
fn natural_woods(p: DVec2) -> f64 {
    smooth((layered(p / 640.0, 3) - 0.50) / 0.12)
}

/// Names a plant on its map. The same definition of the map always gives the same names.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TreeId {
    /// Area of the side `GROVE`, counted eastward and southward from the center of the map.
    pub grove: [i32; 2],
    stand: u32,
    number: u32,
}

/// Tree or bush.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tree {
    pub id: TreeId,
    /// Index in `Layout::plants`.
    pub plant: usize,
    /// Where the trunk leaves the ground.
    pub foot: DVec3,
    /// From the roots, which reach half a metre into the ground, to the top.
    pub height: f64,
    /// Individual look from 0 to 1.
    pub tone: f32,
    /// Number from 0 to 1 by chance. Distant views show only the plants with the lowest ones.
    pub rank: f64,
}

/// Plants around a place, as far as they hide what is behind them.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Foliage {
    /// Usual height of the highest kind above the ground.
    pub top: f64,
    /// Share of a line of sight below the top that is lost per metre.
    pub loss: f64,
}

/// Place that was chosen for a plant, whether or not it can grow there.
struct Seed {
    id: TreeId,
    place: DVec2,
    luck: f64,
    /// Height from 0 for the smallest to 1 for the largest of its kind.
    size: f64,
    tone: f32,
    rank: f64,
}

impl Terrain {
    /// Uphill direction with the slope as its length, measured over the size of a clearing.
    pub fn slope(&self, p: DVec2) -> DVec2 {
        const REACH: f64 = 12.0;
        DVec2::new(self.ground(p.x + REACH, p.y) - self.ground(p.x - REACH, p.y), self.ground(p.x, p.y + REACH) - self.ground(p.x, p.y - REACH)) / (2.0 * REACH)
    }

    /// Share of woods from 0 to 1, natural and planned.
    pub fn woods(&self, p: DVec2) -> f64 {
        self.layout.covers.iter().filter(|c| c.wooded > 0.0).map(|c| c.wooded * c.share(p)).fold(natural_woods(p), f64::max)
    }

    /// Passes from 0 to 1 around the tree line, which is irregular.
    pub fn bareness(&self, p: DVec2, height: f64) -> f64 {
        let line = self.tree_line + (layered(p / 1500.0 + 70.0, 2) - 0.5) * 220.0 + (layered(p / 130.0 + 70.0, 2) - 0.5) * 120.0;
        ((height - line) / 160.0 + 0.5).clamp(0.0, 1.0)
    }

    /// Whether a plant can grow on ground of the given height.
    fn fertile(&self, p: DVec2, height: f64) -> bool {
        height > 5.5 && self.bareness(p, height) < 0.25 && self.strips.iter().all(|s| s.outside(p.x, p.y) > 20.0) && self.slope(p).length() < 0.6
    }

    /// Share from 0 to 1 of the plants of a habitat that grow at a place. Covers displace wild plants and the covers before them.
    fn chance(&self, habitat: Habitat, p: DVec2) -> f64 {
        let covers = &self.layout.covers;
        let (own, first) = match habitat {
            Habitat::Open => (1.0 - natural_woods(p), 0),
            Habitat::Woods => (natural_woods(p), 0),
            Habitat::Cover(i) => (covers[i].share(p), i + 1),
        };
        if own == 0.0 { 0.0 } else { covers[first..].iter().fold(own, |share, c| share * (1.0 - c.share(p))) }
    }

    /// Hands the seeds in a grove to a function, either of every stand or only of those with trunks.
    fn seeds(&self, grove: [i32; 2], trunks: bool, mut each: impl FnMut(Seed)) {
        let from = DVec2::new(grove[0] as f64, grove[1] as f64) * GROVE;
        let wanted = |s: &Stand| !trunks || self.layout.plants[s.plant].value.trunk.is_some();
        for (stand, s) in self.layout.stands.iter().enumerate().filter(|(_, s)| wanted(s)) {
            if let Habitat::Cover(i) = s.habitat
                && let cover = &self.layout.covers[i]
                && (cover.high.cmplt(from).any() || cover.low.cmpgt(from + GROVE).any())
            {
                continue;
            }
            let id = |number: u32| TreeId { grove, stand: stand as u32, number };
            match s.order {
                Order::Chance(density) => {
                    let mut dice = Dice::at(grove[0] as i64, grove[1] as i64, s.seed);
                    // The fraction of a plant decides by chance.
                    let count = (density * (GROVE / 1000.0).powi(2) + dice.roll() as f64) as u32;
                    for number in 0..count {
                        let place = from + DVec2::new(dice.roll() as f64, dice.roll() as f64) * GROVE;
                        each(Seed { id: id(number), place, luck: dice.roll() as f64, size: dice.roll() as f64, tone: dice.roll(), rank: dice.roll() as f64 });
                    }
                }
                Order::Rows { spacing, origin, along } => {
                    let steps = |p: DVec2| DVec2::new((p - origin).dot(along.perp()) / spacing[0], (p - origin).dot(along) / spacing[1]);
                    let corners = [DVec2::ZERO, DVec2::X, DVec2::Y, DVec2::ONE].map(|c| steps(from + c * GROVE));
                    let low = corners.iter().fold(DVec2::INFINITY, |a, b| a.min(*b)).ceil().as_ivec2();
                    let high = corners.iter().fold(DVec2::NEG_INFINITY, |a, b| a.max(*b)).floor().as_ivec2();
                    for (row, k) in (low.x..=high.x).flat_map(|row| (low.y..=high.y).map(move |k| (row, k))) {
                        let place = origin + along.perp() * (row as f64 * spacing[0]) + along * (k as f64 * spacing[1]);
                        if (place / GROVE).floor().as_ivec2().to_array() == grove {
                            let mut dice = Dice::at(row as i64, k as i64, s.seed);
                            // Every plant of a row grows where most of the ground belongs to its cover.
                            each(Seed { id: id((row as u16 as u32) << 16 | k as u16 as u32), place, luck: 0.5, size: dice.roll() as f64, tone: dice.roll(), rank: dice.roll() as f64 });
                        }
                    }
                }
            }
        }
    }

    fn grow(&self, seed: Seed) -> Option<Tree> {
        let (p, stand) = (seed.place, &self.layout.stands[seed.id.stand as usize]);
        if seed.luck >= self.chance(stand.habitat, p) || self.layout.is_taken(p) {
            return None;
        }
        let [least, most] = self.layout.plants[stand.plant].value.height;
        let height = self.ground(p.x, p.y);
        self.fertile(p, height).then(|| Tree { id: seed.id, plant: stand.plant, foot: DVec3::new(p.x, height, p.y), height: *least + (most - *least) * seed.size, tone: seed.tone, rank: seed.rank })
    }

    /// Plants of a grove whose rank lies below the given share, always in the same order.
    pub fn grove(&self, grove: [i32; 2], share: f64) -> impl Iterator<Item = Tree> {
        let mut found = vec![];
        self.seeds(grove, false, |s| if s.rank < share { found.extend(self.grow(s)) });
        found.into_iter()
    }

    /// Plants with a trunk whose foot lies within a horizontal distance of a place, always in the same order. Only the conditions around these few are computed, so that every vehicle can ask at each step.
    pub fn trees_near(&self, x: f64, z: f64, reach: f64) -> impl Iterator<Item = Tree> {
        let at = DVec2::new(x, z);
        let (low, high) = (((at - reach) / GROVE).floor().as_ivec2(), ((at + reach) / GROVE).floor().as_ivec2());
        let mut found = vec![];
        for grove in (low.x..=high.x).flat_map(|i| (low.y..=high.y).map(move |k| [i, k])) {
            self.seeds(grove, true, |s| if s.place.distance_squared(at) <= reach * reach { found.extend(self.grow(s)) });
        }
        found.into_iter()
    }

    /// How the plants around a place hide what is behind them.
    pub fn foliage(&self, p: DVec2) -> Foliage {
        let mut foliage = Foliage::default();
        for stand in &self.layout.stands {
            let chance = self.chance(stand.habitat, p);
            if chance > 0.0 {
                let plant = &self.layout.plants[stand.plant].value;
                let height = (plant.height[0] + *plant.height[1]) / 2.0;
                let density = match stand.order {
                    Order::Chance(density) => density / 1e6,
                    Order::Rows { spacing, .. } => 1.0 / (spacing[0] * spacing[1]),
                };
                foliage.loss += chance * density * height * plant.width * plant.opacity;
                foliage.top = foliage.top.max(height);
            }
        }
        if foliage.top > 0.0 && (!self.fertile(p, self.ground(p.x, p.y)) || self.layout.is_taken(p)) { Foliage::default() } else { foliage }
    }

    /// Share from 0 to 1 of a line of sight that plants leave over. `look` returns the height of the ground and the plants at a place, exactly or as the caller remembers them, because finding them out takes most of the time.
    pub fn sight_through_plants(&self, a: DVec3, b: DVec3, mut look: impl FnMut(DVec2) -> (f64, Foliage)) -> f64 {
        let highest = self.layout.plants.iter().map(|p| *p.value.height[1]).fold(0.0, f64::max);
        let length = a.distance(b);
        if highest == 0.0 || self.overlooks(a - DVec3::Y * highest, b - DVec3::Y * highest) {
            return 1.0;
        }
        let (mut way, mut loss) = (LOOK / 2.0, 0.0);
        while way < length && loss < -DARK.ln() {
            let p = a.lerp(b, way / length);
            let (ground, foliage) = look(DVec2::new(p.x, p.z));
            let above = p.y - ground;
            loss += if above < foliage.top { foliage.loss * LOOK.min(length) } else { 0.0 };
            way += LOOK.max((above - highest) / 2.0);
        }
        if loss < -DARK.ln() { (-loss).exp() } else { 0.0 }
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
