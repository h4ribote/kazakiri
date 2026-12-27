//! Towns: houses along the streets with their plots, and what stands on these and beside the streets.

use super::build::{Furnishing, Row, find, heading, index, seed};
use super::roads::Track;
use super::shape::{Slab, Taken, outlines};
use super::{Cover, Patch, Region, flat};
use crate::noise::Dice;
use crate::trees::Habitat;
use anyhow::Result;
use glam::{DVec2, DVec3};
use kazakiri_data::map::Town;
use kazakiri_data::problem::Item;
use kazakiri_data::style::{House, Spot, Style};
use kazakiri_data::{Id, Prop};
use std::f64::consts::FRAC_PI_2;
use std::sync::Arc;

/// Way along a street between two tries to find room.
const TRY: f64 = 2.0;
/// Width of the gate in the fence in front of a house.
const GATE: f64 = 3.2;
/// Distance from the houses to which the ground of the town reaches.
const AROUND: f64 = 30.0;

/// Side of a part of a road that lies in the town.
pub(super) struct Front {
    road: usize,
    track: Arc<Track>,
    /// Distance of the outer edge of the road from its middle, and that of the roadway.
    edge: f64,
    half: f64,
    /// 1 for the right side and -1 for the left one.
    side: f64,
}

impl Front {
    /// Middle of the road and the direction away from it, measured over the width of what stands there.
    fn pose(&self, way: f64, width: f64) -> (DVec2, DVec2) {
        let (street, ahead) = self.track.pose(way, width);
        (street, ahead.perp() * self.side)
    }
}

/// House that has found its place.
pub(super) struct Lot {
    house: usize,
    road: usize,
    /// Outline of its walls. Its front looks at the street.
    slab: Slab,
    /// Middle of the road in front of it, and half of the width of the roadway.
    street: DVec2,
    half: f64,
    /// Distances from the outer edge of the road and between the houses.
    setback: f64,
    gap: f64,
    /// Distance from the middle of the town, with a share by chance.
    rank: f64,
}

/// Town whose houses have their places.
pub(super) struct Settled<'a> {
    style: &'a Style,
    center: DVec2,
    kinds: Vec<Kind<'a>>,
    fronts: Vec<Front>,
    lots: Vec<Lot>,
    /// Distance from the middle to the edge of the town.
    pub reach: f64,
}

impl Settled<'_> {
    /// Roads at which houses stand.
    pub fn roads(&self) -> impl Iterator<Item = usize> {
        self.lots.iter().map(|l| l.road)
    }
}

/// Kind of house with its size.
pub(super) struct Kind<'a> {
    house: &'a House,
    /// Extent of its solids to the right and to the rear.
    low: DVec2,
    high: DVec2,
}

impl Kind<'_> {
    fn is_near(&self, share: f64) -> bool {
        (self.house.within[0]..=self.house.within[1]).contains(&share)
    }
}

/// Extent of the solids of a prop to the right and to the rear.
pub(super) fn footprint(prop: &Prop) -> (DVec2, DVec2) {
    let corners = prop.solids.values().flat_map(|s| {
        let ahead = DVec2::new(s.heading.sin(), -s.heading.cos());
        Slab { center: DVec2::new(s.at.x, s.at.z), ahead, half: DVec2::new(*s.size[0], *s.size[2]) / 2.0 }.corners()
    });
    let (low, high) = corners.fold((DVec2::INFINITY, DVec2::NEG_INFINITY), |(low, high), p| (low.min(p), high.max(p)));
    if low.x > high.x { (DVec2::ZERO, DVec2::ZERO) } else { (low, high) }
}

/// Usual way along a street that a house takes, with the gap to its neighbour.
pub(super) fn usual_width(style: &Style, prop: impl Fn(&Id) -> Option<(DVec2, DVec2)>) -> f64 {
    /// Rings around the middle in which the choice of houses is looked at.
    const RINGS: usize = 20;
    let gap = (*style.gap[0] + *style.gap[1]) / 2.0;
    let all: Vec<_> = style.houses.values().filter(|h| h.count.is_none()).filter_map(|h| prop(&h.prop).map(|(low, high)| (h, high.x - low.x + if h.row { 0.0 } else { gap }))).collect();
    // Houses per metre of street, for which the outer rings count more, because they have more streets.
    let (mut houses, mut streets) = (0.0, 0.0);
    for share in (0..RINGS).map(|i| (i as f64 + 0.5) / RINGS as f64) {
        let here = all.iter().filter(|(h, _)| (h.within[0]..=h.within[1]).contains(&share));
        let (weights, widths) = here.fold((0.0, 0.0), |(weights, widths), (h, width)| (weights + h.weight, widths + h.weight * width));
        streets += share;
        houses += if widths > 0.0 { share * weights / widths } else { 0.0 };
    }
    if houses > 0.0 { streets / houses } else { gap.max(10.0) }
}

impl Furnishing<'_> {
    /// Finds places for the houses of a town along the roads and streets in it.
    pub(super) fn houses<'s>(&self, name: &str, town: &Town, style: &'s Style, center: DVec2) -> Result<Settled<'s>> {
        let mut kinds = vec![];
        for house in style.houses.values() {
            let (low, high) = footprint(&find(&self.library.props, "prop", &house.prop)?.value);
            kinds.push(Kind { house, low, high });
        }
        let fronts = self.fronts(center, *town.radius);
        // The town reaches just as far as its houses need, and at most to its radius. How many of them find a place depends on the reach, because rows only stand in the middle.
        let wanted = town.houses as usize;
        let within = |reach: f64| {
            let mut dice = Dice::new(seed("houses", name));
            let mut lots = self.landmarks(&kinds, &fronts, style, center, reach, town.houses, &mut dice);
            let single = lots.len();
            self.rows(&kinds, &fronts, style, center, reach, &mut lots, &mut dice);
            lots[single..].sort_by(|a, b| a.rank.total_cmp(&b.rank));
            lots
        };
        let radius = *town.radius;
        let mut reach = *self.terrain.layout().reaches.get(name).unwrap_or(&(12.0 * (wanted as f64).sqrt()).clamp(30.0f64.min(radius), radius));
        let mut lots = within(reach);
        let mut low = 0.0;
        while lots.len() < wanted && reach < radius {
            low = reach;
            reach = (reach * 1.3).min(radius);
            lots = within(reach);
        }
        while lots.len() > wanted + wanted / 16 && reach - low > 6.0 {
            let middle = (low + reach) / 2.0;
            let fewer = within(middle);
            if fewer.len() >= wanted {
                (reach, lots) = (middle, fewer);
            } else {
                low = middle;
            }
        }
        lots.truncate(wanted);
        Ok(Settled { style, center, kinds, fronts, lots, reach })
    }

    /// Builds a town whose houses have their places.
    pub(super) fn town(&mut self, name: &str, town: &Town, settled: Settled) -> Result<()> {
        let mut dice = Dice::new(seed("towns", name));
        let Settled { style, center, kinds, fronts, mut lots, reach } = settled;
        // Another town may have taken the same ground.
        lots.retain(|lot| self.walls.is_free(&lot.slab.grown(-0.1), None) && self.yards.is_free(&lot.slab, None));
        if lots.len() < town.houses as usize {
            let message = format!("only {} of {} houses find a place within {:.0}m; raise the radius, lead more roads through the town, or choose more level ground", lots.len(), town.houses, *town.radius);
            self.remark(Item::default().key("towns").key(name).key("houses"), message);
        }

        let walls: Vec<u32> = lots.iter().map(|lot| self.walls.add(lot.slab)).collect();
        for lot in &lots {
            let kind = &kinds[lot.house];
            let height = self.stand(&lot.slab).unwrap_or(0.0);
            let middle = (kind.low + kind.high) / 2.0;
            let at = lot.slab.at(-middle.x, middle.y);
            let prop = self.prop(&kind.house.prop)?;
            self.place(prop, DVec3::new(at.x, height, at.y), heading(lot.slab.ahead), &mut dice);
        }
        for (lot, own) in lots.iter().zip(walls) {
            self.yard(style, lot, own, kinds[lot.house].house.row, &mut dice)?;
        }
        self.along_streets(style, &fronts, center, reach, &mut dice)?;

        // One surface lies between the houses and around the composition in the middle.
        let squares = self.terrain.layout().squares.iter().filter(|(town, _)| town == name).flat_map(|(_, s)| {
            let corners = s.slab.corners();
            (0..4).flat_map(move |i| [corners[i], corners[i].midpoint(corners[(i + 1) % 4])])
        });
        let points: Vec<DVec2> = lots.iter().flat_map(|l| l.slab.corners().into_iter().chain([l.street])).chain(squares).collect();
        let surface = index(&mut self.surfaces, &self.library.surfaces, "surface", &style.ground)?;
        let color = self.color(surface, &mut dice);
        let value = self.surfaces[surface].value.clone();
        for (i, outline) in outlines(&points, AROUND).into_iter().enumerate() {
            self.covers.push(Cover::new(name, surface, color, Region::Outline(outline), *value.fade, 0.0));
            self.grow(&format!("towns.{name}.{i}"), &value.growth, 1.0, Habitat::Cover(self.covers.len() - 1))?;
        }
        Ok(())
    }

    /// Both sides of all parts of roads within a distance of the middle.
    fn fronts(&self, center: DVec2, radius: f64) -> Vec<Front> {
        let mut out = vec![];
        for (r, road) in self.terrain.layout().roads.iter().enumerate() {
            let points: Vec<DVec2> = road.points.iter().map(|p| flat(p.at)).collect();
            for run in points.split(|p| p.distance(center) > radius).filter(|run| run.len() > 1) {
                let track = Arc::new(Track::new(run.to_vec()));
                for side in [1.0, -1.0] {
                    out.push(Front { road: r, track: track.clone(), edge: road.half + road.shoulder, half: road.half, side });
                }
            }
        }
        out
    }

    /// Puts a house of a kind in front of a way on a street, if there is room and the ground is level enough.
    fn lot(&self, kind: &Kind, house: usize, front: &Front, way: f64, setback: f64, gap: f64, taken: &Taken) -> Option<Lot> {
        let half = (kind.high - kind.low) / 2.0;
        let (street, away) = front.pose(way, 2.0 * half.x);
        let slab = Slab { center: street + away * (front.edge + setback + half.y), ahead: -away, half };
        let wide = slab.grown(if kind.house.row { -0.1 } else { 0.8 });
        let free = taken.is_free(&wide, None) && self.walls.is_free(&wide, None) && self.yards.is_free(&slab, None) && !self.meets_road(&slab.grown(-0.25), 0.0);
        (free && self.stand(&slab).is_some()).then_some(Lot { house, road: front.road, slab, street, half: front.half, setback, gap, rank: 0.0 })
    }

    /// Houses with an exact number, each at the best of all places in its part of the town.
    #[expect(clippy::too_many_arguments)]
    fn landmarks(&self, kinds: &[Kind], fronts: &[Front], style: &Style, center: DVec2, reach: f64, most: u32, dice: &mut Dice) -> Vec<Lot> {
        let mut lots: Vec<Lot> = vec![];
        let mut taken = Taken::default();
        let single = kinds.iter().enumerate().flat_map(|(i, k)| (0..k.house.count.unwrap_or(0)).map(move |_| (i, k)));
        for (i, kind) in single.take(most as usize) {
            let wanted = dice.within(kind.house.within);
            let setback = if kind.house.row { 0.0 } else { dice.within(style.setback.map(|s| *s)) };
            let mut best: Option<Lot> = None;
            for front in fronts {
                for way in (0..(front.track.length() / 5.0) as usize).map(|i| i as f64 * 5.0) {
                    let share = front.track.at(way).distance(center) / reach;
                    let rank = (share - wanted).abs() + 0.05 * dice.roll() as f64;
                    if !kind.is_near(share) || best.as_ref().is_some_and(|b| b.rank <= rank) {
                        continue;
                    }
                    if let Some(lot) = self.lot(kind, i, front, way, setback, *style.gap[0], &taken) {
                        best = Some(Lot { rank, ..lot });
                    }
                }
            }
            best.iter().for_each(|lot| _ = taken.add(lot.slab));
            lots.extend(best);
        }
        lots
    }

    /// Rows of houses and single houses on both sides of all streets.
    fn rows(&self, kinds: &[Kind], fronts: &[Front], style: &Style, center: DVec2, reach: f64, lots: &mut Vec<Lot>, dice: &mut Dice) {
        let mut taken = Taken::default();
        lots.iter().for_each(|l| _ = taken.add(l.slab));
        // Streets close to the middle are built up first.
        let mut order: Vec<(f64, &Front)> = fronts.iter().map(|f| (f.track.distance(center), f)).collect();
        order.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (_, front) in order {
            let (mut way, mut left, mut in_row, mut chance, mut last) = (0.0, 0, false, 1.0, None);
            while way < front.track.length() {
                let share = front.track.at(way).distance(center) / reach;
                let usual = |row: bool| kinds.iter().map(move |k| if k.house.count.is_none() && k.house.row == row && k.is_near(share) { k.house.weight } else { 0.0 });
                let (row, single) = (usual(true).sum::<f64>(), usual(false).sum::<f64>());
                if share > 1.0 || row + single == 0.0 {
                    way += TRY;
                    continue;
                }
                // Rows and single houses change after some houses.
                if left == 0 || (if in_row { row } else { single }) == 0.0 {
                    in_row = dice.within([0.0, row + single]) < row;
                    left = 2 + (dice.roll() * if in_row { 7.0 } else { 3.0 }) as usize;
                    chance = dice.within([0.85, 1.15]);
                }
                let mut house = dice.choose(usual(in_row));
                if house == last {
                    house = dice.choose(usual(in_row));
                }
                let Some(house) = house else { break };
                let kind = &kinds[house];
                let (gap, setback) = match in_row {
                    // Passages interrupt rows here and there.
                    true => (if dice.roll() < 0.12 { dice.within([2.5, 5.0]) } else { 0.0 }, 0.0),
                    false => (dice.within(style.gap.map(|g| *g)), dice.within(style.setback.map(|s| *s))),
                };
                let width = kind.high.x - kind.low.x;
                let middle = way + gap + width / 2.0;
                let found = if middle + width / 2.0 > front.track.length() + front.edge { None } else { self.lot(kind, house, front, middle, setback, gap, &taken) };
                match found {
                    Some(mut lot) => {
                        // Single houses do not stand exactly along the street.
                        let turned = Slab { ahead: DVec2::from_angle(dice.within([-0.07, 0.07])).rotate(lot.slab.ahead), ..lot.slab };
                        if !in_row && self.stand(&turned).is_some() {
                            lot.slab = turned;
                        }
                        taken.add(lot.slab);
                        lot.rank = lot.street.distance(center) * chance;
                        lots.push(lot);
                        way = middle + width / 2.0;
                        left -= 1;
                        last = Some(house);
                    }
                    None => way += TRY,
                }
            }
        }
    }

    /// Lays out the plot of a house, whose walls have the given number, with its fence, plants and things.
    fn yard(&mut self, style: &Style, lot: &Lot, own: u32, in_row: bool, dice: &mut Dice) -> Result<()> {
        let extras: Vec<_> = style.extras.values().filter(|e| (!in_row || e.place == Spot::Street) && (dice.roll() as f64) < e.share).collect();
        for extra in extras.iter().filter(|e| e.place == Spot::Street) {
            let prop = self.prop(&extra.prop)?;
            let (low, high) = footprint(&self.props[prop].value);
            let half = (high - low) / 2.0;
            let along = lot.slab.ahead.perp() * if dice.roll() < 0.5 { 1.0 } else { -1.0 };
            for _ in 0..4 {
                // It stands on the shoulder or beyond it, and never on the roadway.
                let at = lot.street - lot.slab.ahead * (lot.half + 0.15 + half.x) + along * dice.within([-0.4, 0.4]) * lot.slab.half.x * 2.0;
                let slab = Slab { center: at, ahead: along, half };
                if self.walls.is_free(&slab.grown(0.2), None) && !self.meets_roadway(&slab) && self.stand(&slab).is_some() {
                    self.walls.add(slab);
                    self.single(prop, slab.at(-(low.x + high.x) / 2.0, (low.y + high.y) / 2.0), heading(along), 0.0, 1.0, dice);
                    break;
                }
            }
        }
        if in_row {
            return Ok(());
        }

        // The plot reaches from the street to behind the house, as far as there is room.
        let (back, reach) = (dice.within(style.back.map(|b| *b)), lot.slab.half.y * 2.0 + lot.setback - 0.3);
        let tries = [1.0, 0.7, 0.45, 0.2].into_iter().flat_map(|depth| [1.0, 0.5, 0.1].map(|side| (depth, side)));
        let away = -lot.slab.ahead;
        let front = lot.slab.at(0.0, lot.slab.half.y + lot.setback - 0.3);
        let slabs = tries.map(|(depth, side)| {
            let half = DVec2::new(lot.slab.half.x + (lot.gap * side / 2.0).max(0.6), (reach + (back * depth).max(1.0)) / 2.0);
            Slab { center: front + away * half.y, ahead: lot.slab.ahead, half }
        });
        let free = |slab: &Slab| self.yards.is_free(&slab.grown(-0.2), None) && self.walls.is_free(&slab.grown(-0.2), Some(own)) && !self.meets_road(&slab.grown(-0.4), 0.0);
        let Some(plot) = slabs.into_iter().find(free) else { return Ok(()) };
        self.yards.add(plot);
        let fence = dice.roll() as f64;
        let mut sum = 0.0;
        let border = style.fences.values().find(|b| {
            sum += b.share;
            fence < sum
        });
        // Open plots show the ground of the town.
        if let Some(yard) = style.yard.as_ref().filter(|_| border.is_some() || style.fences.is_empty()) {
            let surface = index(&mut self.surfaces, &self.library.surfaces, "surface", yard)?;
            let color = self.color(surface, dice);
            self.patches.push(Patch::new(surface, color, plot.corners().to_vec()));
        }
        if let Some(border) = border {
            let row = Row { prop: border.prop.as_ref(), plant: border.plant.as_ref(), spacing: border.spacing };
            // The whole width of the fence stands on the plot.
            let width = border.prop.as_ref().and_then(|id| self.library.props.get(id)).map_or(0.5, |p| footprint(&p.value).1.x);
            let beside = plot.half.x - lot.slab.half.x;
            let plot = plot.grown(-width - 0.15);
            let [front_left, front_right, back_right, back_left] = plot.corners();
            if beside < 2.0 * width + 0.8 {
                // There is no room between the house and the edge of the plot.
            } else if lot.setback > 2.5 {
                // The gate lies before the door.
                let gate = |side: f64| plot.at(side * GATE / 2.0, plot.half.y);
                self.fence(&row, &[gate(-1.0), front_left, back_left, back_right, front_right, gate(1.0)], dice)?;
            } else {
                let wall = |side: f64| lot.slab.at(side * lot.slab.half.x, 0.0);
                let corner = |side: f64| plot.at(side * plot.half.x, (lot.slab.center - plot.center).dot(plot.ahead));
                self.fence(&row, &[wall(-1.0), corner(-1.0), back_left, back_right, corner(1.0), wall(1.0)], dice)?;
            }
        }

        // Things and plants stand on the plot beside the house.
        let house_rear = (lot.slab.center - plot.center).dot(plot.ahead) - lot.slab.half.y;
        for extra in extras.iter().filter(|e| e.place != Spot::Street) {
            let prop = self.prop(&extra.prop)?;
            let (low, high) = footprint(&self.props[prop].value);
            let half = (high - low) / 2.0;
            for _ in 0..10 {
                let turn = (dice.roll() * 4.0).floor() as f64 * FRAC_PI_2 + dice.within([-0.12, 0.12]);
                let ahead = DVec2::from_angle(turn).rotate(plot.ahead);
                let mut slab = Slab { center: plot.center, ahead, half };
                let (_, high_corner) = Slab { center: DVec2::ZERO, ahead: DVec2::from_angle(turn).rotate(DVec2::NEG_Y), half }.bounds();
                let room = plot.half - high_corner - 0.7;
                let range = if extra.place == Spot::Back { [-room.y, room.y.min(house_rear - high_corner.y)] } else { [(house_rear - high_corner.y).max(-room.y), room.y] };
                if room.x < 0.0 || range[0] > range[1] {
                    continue;
                }
                slab.center = plot.at(dice.within([-room.x, room.x]), dice.within(range));
                if self.walls.is_free(&slab.grown(0.4), None) && self.stand(&slab).is_some() {
                    self.walls.add(slab);
                    self.single(prop, slab.at(-(low.x + high.x) / 2.0, (low.y + high.y) / 2.0), heading(ahead), 0.0, 1.0, dice);
                    break;
                }
            }
        }
        for growth in style.garden.values() {
            let plant = self.plant(&growth.plant)?;
            let room = plot.half - 1.2;
            let count = growth.density.unwrap_or(0.0) * 4.0 * plot.half.element_product() / 1e6 + dice.roll() as f64;
            for _ in 0..count as usize {
                let at = plot.at(dice.within([-room.x, room.x]), dice.within([-room.y, room.y]));
                let slab = Slab { center: at, ahead: plot.ahead, half: DVec2::splat(1.6) };
                if room.min_element() > 0.0 && self.walls.is_free(&slab, None) {
                    self.plant_at(plant, at, None, dice);
                }
            }
        }
        Ok(())
    }

    /// Puts lamps, trees and poles beside the streets.
    fn along_streets(&mut self, style: &Style, fronts: &[Front], center: DVec2, reach: f64, dice: &mut Dice) -> Result<()> {
        for furniture in style.furniture.values() {
            let prop = furniture.prop.as_ref().map(|id| self.prop(id)).transpose()?;
            let plant = furniture.plant.as_ref().map(|id| self.plant(id)).transpose()?;
            let is_wired = prop.is_some_and(|p| !self.props[p].value.wires.is_empty());
            // Sides follow each other in pairs.
            for pair in fronts.chunks(2) {
                let mut right = dice.roll() < 0.5;
                let mut last = None;
                let mut way = dice.within([0.2, 0.8]) * *furniture.spacing;
                while way < pair[0].track.length() {
                    let share = pair[0].track.at(way).distance(center) / reach;
                    let front = &pair[right as usize];
                    // Something in the way is passed by a little.
                    let place = [0.0, 1.5, -1.5, 3.0, -3.0].into_iter().find_map(|shift| {
                        let (street, away) = front.pose(way + shift, 2.0);
                        // Wide shoulders are sidewalks, on which things stand at the rim.
                        let offset = if front.edge - front.half > 1.2 { front.half + 0.5 } else { front.edge + 0.6 };
                        let slab = Slab { center: street + away * offset, ahead: -away, half: DVec2::splat(0.4) };
                        (self.walls.is_free(&slab, None) && !self.meets_roadway(&slab)).then_some(slab)
                    });
                    if let Some(slab) = place.filter(|_| (furniture.within[0]..=furniture.within[1]).contains(&share)) {
                        self.walls.add(slab);
                        if let Some(prop) = prop {
                            let along = slab.ahead.perp() * front.side;
                            let thing = self.single(prop, slab.center, heading(if is_wired { along } else { slab.ahead }), 0.0, 1.0, dice);
                            last.replace(thing).filter(|_| is_wired).into_iter().for_each(|before| self.wire(before, thing));
                        }
                        plant.into_iter().for_each(|plant| self.plant_at(plant, slab.center, None, dice));
                    }
                    right ^= !is_wired;
                    way += *furniture.spacing;
                }
            }
        }
        Ok(())
    }
}
