//! Farmland and scattered things: areas are cut along the roads through them and divided into fields, whose long sides run level on slopes.

use super::build::{Furnishing, Row, dice, heading, in_parallel};
use super::grid::Grid;
use super::roads::Track;
use super::shape::{Convex, Side, Slab, convex_parts};
use super::town::footprint;
use super::way::simplify;
use super::{CELL, Cover, Patch, Region, flat};
use crate::At;
use crate::noise::Dice;
use anyhow::{Context, Result, anyhow};
use glam::DVec2;
use kazakiri_data::Map;
use kazakiri_data::surface::{Plots, Surface, Terraces};

/// Distance from the middle line of a road within which its simplified course stays.
const COURSE: f64 = 3.0;
/// Way between the edge of a road and a field.
const VERGE: f64 = 1.5;
/// Smallest width of a field.
const NARROWEST: f64 = 14.0;
/// Way over which the slope of a field is measured.
const LOOK: f64 = 20.0;
/// Fields of their usual size for which the areas of a map may have room.
const MOST_FIELDS: f64 = 200_000.0;

/// Straight part of a road from which fields keep a distance.
#[derive(Clone, Copy)]
struct Cut {
    from: DVec2,
    to: DVec2,
    inset: f64,
}

impl Cut {
    /// Part of it inside of an area.
    fn inside(&self, part: &Convex) -> Option<Cut> {
        let (mut enter, mut leave) = (0.0f64, 1.0f64);
        for (a, b, _) in part.sides() {
            let (from, to) = ((b - a).perp_dot(self.from - a), (b - a).perp_dot(self.to - a));
            if from < 0.0 && to < 0.0 {
                return None;
            }
            let share = from / (from - to);
            if from < 0.0 {
                enter = enter.max(share);
            } else if to < 0.0 {
                leave = leave.min(share);
            }
        }
        (enter < leave).then(|| Cut { from: self.from.lerp(self.to, enter), to: self.from.lerp(self.to, leave), ..*self })
    }

    fn length(&self) -> f64 {
        self.from.distance(self.to)
    }
}

/// Divides an area along the roads through it. Longer parts of roads cut first.
fn cut(part: Convex, cuts: &[Cut], out: &mut Vec<Convex>) {
    let inside: Vec<Cut> = cuts.iter().filter_map(|c| c.inside(&part)).filter(|c| c.length() > 1.0).collect();
    // A cut along a side of the area only keeps the distance of this side.
    let Some(longest) = inside.iter().max_by(|a, b| a.length().total_cmp(&b.length())) else {
        out.push(part);
        return;
    };
    let along = (longest.to - longest.from).normalize();
    let rest: Vec<Cut> = inside.iter().filter(|c| !std::ptr::eq(*c, longest)).copied().collect();
    for side in part.split(longest.from, along, longest.inset) {
        if side.0.len() > 2 && side.area() > NARROWEST * NARROWEST {
            cut(side, &rest, out);
        }
    }
}

/// Field that has been found, with the direction of its rows.
struct Plot {
    area: Convex,
    along: DVec2,
    slope: f64,
}

impl Furnishing<'_> {
    /// Rise of the ground per metre.
    fn rise(&self, p: DVec2) -> DVec2 {
        let ground = |p: DVec2| self.terrain.ground(p.x, p.y);
        DVec2::new(ground(p + DVec2::X * LOOK) - ground(p - DVec2::X * LOOK), ground(p + DVec2::Y * LOOK) - ground(p - DVec2::Y * LOOK)) / (2.0 * LOOK)
    }

    /// Whether plants and fields can be at a place.
    fn is_arable(&self, p: DVec2) -> bool {
        let height = self.terrain.ground(p.x, p.y);
        height > 3.0 && self.terrain.bareness(p, height) < 0.25 && self.terrain.strips.iter().all(|s| s.outside(p.x, p.y) > 40.0)
    }

    /// Whether a road leads through an area.
    fn is_crossed(&self, area: &Convex) -> bool {
        let layout = self.terrain.layout();
        let (low, high) = area.around().bounds();
        layout.pieces_in(low, high).any(|(road, piece)| {
            let road = &layout.roads[road];
            area.touches(&Slab::along(flat(road.points[piece].at), flat(road.points[piece + 1].at), road.half + road.shoulder + VERGE / 2.0))
        })
    }

    /// Divides the areas of the map into fields, if their surfaces ask for it, and scatters things on them.
    pub(super) fn cultivate(&mut self, map: &Map) {
        // Every area with its convex parts, as far as it is divided. Nothing lies beyond the edge of the map.
        let half = self.terrain.half_size;
        let (mut areas, mut fields) = (vec![], 0.0);
        for (area, cover) in self.covers[..self.areas].iter().enumerate() {
            let plots = self.surfaces[cover.surface].value.plots.as_ref();
            let parts: Vec<Convex> = plots.map_or(vec![], |_| match &cover.region {
                Region::Circle { center, radius } => convex_parts(&(0..32).map(|i| center + DVec2::from_angle(i as f64 / 32.0 * std::f64::consts::TAU) * *radius).collect::<Vec<_>>()),
                Region::Outline(outline) => convex_parts(outline),
            });
            let parts: Vec<Convex> = parts.into_iter().map(|part| part.within(half)).filter(|part| part.0.len() > 2).collect();
            fields += plots.map_or(0.0, |plots| parts.iter().map(Convex::area).sum::<f64>() / (*plots.size[0] * *plots.size[1]));
            if fields > MOST_FIELDS {
                self.flaws.add(anyhow!("with this area the map has room for more than {MOST_FIELDS} fields; use larger plots or smaller areas").context(At("areas", cover.name.clone())));
                break;
            }
            areas.push((area, cover.name.clone(), parts));
        }
        let work = |(area, name, parts): &(usize, String, Vec<Convex>)| {
            let mut dice = dice("fields", name);
            let plots = self.surfaces[self.covers[*area].surface].value.plots.as_ref();
            let found = plots.filter(|_| !parts.is_empty()).map(|plots| self.divide(plots, *area, parts, &mut dice));
            (found.unwrap_or_default(), dice)
        };
        let found = in_parallel(&areas, work);
        for ((area, name, _), (fields, mut dice)) in areas.iter().zip(found) {
            let filled = self.fill(&self.covers[*area].clone(), map.areas[name].density, fields, &mut dice);
            self.flaws.take(filled.with_context(|| At("areas", name.clone())));
        }
    }

    /// Makes the fields of an area and scatters things on it, whose number per area is changed by a factor.
    fn fill(&mut self, cover: &Cover, density: f64, fields: Vec<Plot>, dice: &mut Dice) -> Result<()> {
        let half = self.terrain.half_size;
        let surface = self.surfaces[cover.surface].value.clone();
        if let Some(plots) = &surface.plots {
            for plot in fields {
                self.field(plots, plot, dice)?;
            }
        }
        let low = cover.low.max(DVec2::splat(-half));
        let size = (cover.high.min(DVec2::splat(half)) - low).max(DVec2::ZERO);
        let count = size.x * size.y / 1e6 * density;
        let place = |dice: &mut Dice| Some(low + size * DVec2::new(dice.roll() as f64, dice.roll() as f64)).filter(|p| cover.share(*p) > 0.5);
        self.scatter(&surface, count, place, dice)
    }

    /// Finds the fields in an area, which is given by its convex parts.
    fn divide(&self, plots: &Plots, area: usize, whole: &[Convex], dice: &mut Dice) -> Vec<Plot> {
        // Roads through the area as long straight parts.
        let mut cuts = vec![];
        let (low, high) = self.covers[area].region.bounds();
        for road in &self.terrain.layout().roads {
            let points: Vec<DVec2> = road.points.iter().map(|p| flat(p.at)).collect();
            let is_near = |p: &DVec2| p.cmpgt(low - 60.0).all() && p.cmplt(high + 60.0).all();
            for run in points.split(|p| !is_near(p)).filter(|run| run.len() > 1) {
                let inset = road.half + road.shoulder + COURSE + VERGE;
                cuts.extend(simplify(run, COURSE).windows(2).map(|w| Cut { from: w[0], to: w[1], inset }));
            }
        }
        let mut parts = vec![];
        for part in whole {
            cut(part.clone(), &cuts, &mut parts);
        }
        // Towns and later areas cover this one, and its own edge may be irregular.
        let above: Vec<&Cover> = self.covers[area + 1..].iter().filter(|c| c.low.cmplt(high).all() && c.high.cmpgt(low).all()).collect();
        let is_own = |p: DVec2| self.covers[area].share(p) > 0.5 && above.iter().all(|c| c.share(p) < 0.5);
        let mut found = vec![];
        for part in parts {
            self.part(plots, &is_own, part, 0, dice, &mut found);
        }
        found
    }

    /// Divides a convex area until its parts have about the size of a field. Parts on steep or taken ground are divided further, and the smallest of them are left out.
    fn part(&self, plots: &Plots, is_own: &dyn Fn(DVec2) -> bool, mut part: Convex, depth: usize, dice: &mut Dice, out: &mut Vec<Plot>) {
        // Lines along which a road has cut the area lead on where the road has ended or turned away.
        let has_road = |a: DVec2, b: DVec2, inset: f64| (0..=8).any(|i| self.terrain.layout().road_at(a.lerp(b, i as f64 / 8.0), inset).is_some());
        let insets: Vec<f64> = part.sides().map(|(a, b, inset)| if inset > 0.0 && has_road(a, b, COURSE + VERGE) { inset } else { 0.0 }).collect();
        part.0.iter_mut().zip(insets).for_each(|(side, inset)| side.inset = inset);
        let area = part.inner();
        if area.is_empty() || area.area() < NARROWEST * NARROWEST {
            return;
        }
        let center = area.center();
        let rise = self.rise(center);
        let slope = rise.length();
        let longest = area.sides().map(|(a, b, _)| b - a).max_by(|a, b| a.length_squared().total_cmp(&b.length_squared())).unwrap_or(DVec2::X);
        let along = if slope > 0.07 { rise.perp().normalize() } else { longest.normalize_or(DVec2::X) };
        let across = along.perp();
        let ([west, east], [near, far]) = (area.extent(along), area.extent(across));
        let (length, width) = (east - west, far - near);
        let [usual_width, usual_length] = [0, 1].map(|i| *plots.size[i] * dice.within([0.75, 1.3]));

        let share = dice.within([0.4, 0.6]);
        let turn = DVec2::from_angle(dice.within([-0.05, 0.05]));
        let cross = |part: &Convex| part.split(along * (west + length * share) + across * (near + width / 2.0), turn.rotate(across), 0.0);
        let lengthwise = |part: &Convex| part.split(along * (west + length / 2.0) + across * (near + width * share), turn.rotate(along), 0.0);
        let halves = if length > 1.45 * usual_length && length / usual_length >= width / usual_width {
            Some(cross(&part))
        } else if width > 1.45 * usual_width {
            Some(lengthwise(&part))
        } else {
            let middles = area.sides().map(|(a, b, _)| a.midpoint(b).lerp(center, 0.3));
            let sound = |p: DVec2| is_own(p) && self.is_arable(p) && self.rise(p).length() < plots.steepest.tan();
            let free = slope < plots.steepest.tan() && self.walls.leaves(&area) && self.yards.leaves(&area) && !self.is_crossed(&area);
            if width < NARROWEST || length < NARROWEST {
                None
            } else if free && middles.chain([center]).all(sound) {
                out.push(Plot { area, along, slope });
                None
            } else if length.max(width) > 2.0 * NARROWEST && depth < 24 {
                Some(if length >= width { cross(&part) } else { lengthwise(&part) })
            } else {
                None
            }
        };
        for half in halves.into_iter().flatten().filter(|h| h.0.len() > 2) {
            self.part(plots, is_own, half, depth + 1, dice, out);
        }
    }

    /// Makes a field with its borders and terraces.
    fn field(&mut self, plots: &Plots, plot: Plot, dice: &mut Dice) -> Result<()> {
        let kinds: Vec<_> = plots.fields.values().collect();
        let slope = plot.slope.atan();
        let weights = kinds.iter().map(|f| if (*f.slope[0]..=*f.slope[1]).contains(&slope) { f.weight } else { 0.0 });
        let Some(kind) = dice.choose(weights) else { return Ok(()) };
        let surface = self.surface(&kinds[kind].surface)?;
        let color = self.color(surface, dice);
        self.patches.push(Patch { along: plot.along, ..Patch::new(surface, color, plot.area.corners().collect()) });

        for (a, b, _) in plot.area.sides().filter(|(a, b, _)| a.distance(*b) > 6.0) {
            // Both fields beside a side choose, so that each of them has half of a chance.
            let (chance, mut sum) = (dice.roll() as f64, 0.0);
            let border = plots.borders.values().find(|b| {
                sum += b.share * 0.55;
                chance < sum
            });
            if let Some(border) = border {
                let row = Row { prop: border.prop.as_ref(), plant: border.plant.as_ref(), spacing: border.spacing };
                self.fence(&row, &[a, b], dice)?;
            }
        }
        if let Some(terraces) = plots.terraces.as_ref().filter(|t| slope >= *t.from) {
            self.terraces(terraces, &plot, dice)?;
        }
        let value = self.surfaces[surface].value.clone();
        let area = Convex(plot.area.0.iter().map(|s| Side { inset: 2.5, ..*s }).collect()).inner();
        if area.is_empty() {
            return Ok(());
        }
        let (low, high) = super::bounds(&area.corners().collect::<Vec<_>>());
        let size = high - low;
        self.scatter(&value, size.x * size.y / 1e6, |dice| Some(low + size * DVec2::new(dice.roll() as f64, dice.roll() as f64)).filter(|p| area.contains(*p)), dice)
    }

    /// Walls along the lines of equal height through a field.
    fn terraces(&mut self, terraces: &Terraces, plot: &Plot, dice: &mut Dice) -> Result<()> {
        const STEP: f64 = 8.0;
        let prop = self.prop(&terraces.prop)?;
        let Some(joint) = self.props[prop].value.joint else { return Ok(()) };
        let center = plot.area.center();
        let up = self.rise(center).normalize_or(DVec2::X);
        // The right side of a wall faces downhill.
        let along = up.perp();
        let ground = |p: DVec2| self.terrain.ground(p.x, p.y);
        let ([low, high], [west, east]) = (plot.area.extent(up), plot.area.extent(along));
        let place = |along_way: f64, up_way: f64| along * along_way + up * up_way;
        let middle = center.dot(along);
        let (from, to) = (ground(place(middle, low)), ground(place(middle, high)));
        let count = ((to - from) / *terraces.rise) as usize;
        let mut lines = vec![];
        for level in (1..count).map(|i| from + *terraces.rise * (i as f64 + 0.3 * (dice.roll() as f64 - 0.5))) {
            let mut line = vec![];
            for i in 0..=((east - west) / STEP) as usize {
                let x = west + i as f64 * STEP;
                // The ground rises about evenly along this line, so that a few steps lead close to the height.
                let mut y = line.last().map_or(low + (high - low) * (level - from) / (to - from), |p: &DVec2| p.dot(up));
                for _ in 0..3 {
                    y = (y + (level - ground(place(x, y))) / plot.slope).clamp(low, high);
                }
                line.push(place(x, y));
            }
            lines.push(line);
        }
        let inner = Convex(plot.area.0.iter().map(|s| Side { inset: 1.5, ..*s }).collect()).inner();
        for line in lines {
            for w in line.windows(2).filter(|w| w.iter().all(|p| inner.0.len() > 2 && inner.contains(*p)) && w[0].distance(w[1]) < 2.0 * STEP) {
                let pieces = (w[0].distance(w[1]) / *joint).round().max(1.0);
                self.ask(pieces, Some(prop), 1.0)?;
                for i in 0..pieces as usize {
                    self.piece(prop, *joint, w[0].lerp(w[1], i as f64 / pieces), w[0].lerp(w[1], (i + 1) as f64 / pieces), dice);
                }
            }
        }
        Ok(())
    }

    /// Lets props of a surface lie around at places that a function finds, for a number of square kilometres.
    fn scatter(&mut self, surface: &Surface, extent: f64, place: impl Fn(&mut Dice) -> Option<DVec2>, dice: &mut Dice) -> Result<()> {
        for scatter in surface.scatter.values() {
            let prop = self.prop(&scatter.prop)?;
            let (low, high) = footprint(&self.props[prop].value);
            let count = scatter.density * extent + dice.roll() as f64;
            self.ask(count, Some(prop), scatter.scale[1])?;
            for _ in 0..count as usize {
                let (at, ahead, scale) = (place(dice), DVec2::from_angle(dice.within([0.0, std::f64::consts::TAU])), dice.within(scatter.scale));
                let Some(at) = at else { continue };
                let slab = Slab { center: at, ahead, half: (high - low) / 2.0 * scale };
                let free = self.walls.is_free(&slab.grown(1.0), None) && self.yards.is_free(&slab, None) && !self.meets_road(&slab, 1.0);
                let dry = self.terrain.ground(at.x, at.y) > 0.5 && self.terrain.strips.iter().all(|s| s.outside(at.x, at.y) > 30.0);
                if free && dry {
                    self.walls.add(slab);
                    let middle = (low + high) / 2.0 * scale;
                    self.single(prop, slab.at(-middle.x, middle.y), heading(ahead), 0.0, scale, dice);
                }
            }
        }
        Ok(())
    }

    /// Puts guard rails where the ground falls away beside roads, and signs where they meet wider ones.
    pub(super) fn roadsides(&mut self) {
        /// Fall of the ground beside the road, the way over which it is measured, and the length of the shortest rail.
        const FALL: f64 = 2.4;
        const REACH: f64 = 7.0;
        const SHORTEST: usize = 4;
        /// Way from the rim of a crossing within which no rail stands.
        const OPEN: f64 = 8.0;
        let terrain = self.terrain;
        let layout = terrain.layout();
        let mut dice = dice("roadsides", "");
        let crossings = Grid::new(CELL, terrain.limit(), &layout.crossings.iter().map(|c| (flat(c.at) - c.radius - OPEN, flat(c.at) + c.radius + OPEN)).collect::<Vec<_>>());
        let is_crossed = |p: DVec2| crossings.at(p).iter().map(|c| &layout.crossings[*c as usize]).any(|c| flat(c.at).distance(p) < c.radius + OPEN);
        for road in &layout.roads {
            let value = self.surfaces[road.surface].value.clone();
            let Some(rail) = value.road.as_ref().and_then(|p| p.rail.as_ref()) else { continue };
            let found = self.prop(rail);
            let Some(prop) = self.flaws.take(found) else { continue };
            let Some(joint) = self.props[prop].value.joint else { continue };
            let track = Track::of(road);
            let edge = road.half + road.shoulder;
            let count = (track.length() / *joint) as usize;
            let along: Vec<(DVec2, DVec2)> = (0..=count).map(|i| track.pose(i as f64 * *joint, 1.0)).collect();
            for side in [-1.0, 1.0] {
                let falls = |(p, ahead): &(DVec2, DVec2)| {
                    let away = ahead.perp() * side;
                    let [near, far] = [edge * 0.9, edge + REACH].map(|d| p + away * d).map(|p| terrain.ground(p.x, p.y));
                    near - far > FALL && !is_crossed(*p)
                };
                let steep: Vec<bool> = along.iter().map(falls).collect();
                // Short gaps are closed, and single pieces are left out.
                let wide = |i: usize, reach: usize, wanted: bool| steep[i.saturating_sub(reach)..(i + reach + 1).min(steep.len())].contains(&wanted);
                let covered: Vec<bool> = (0..steep.len()).map(|i| wide(i, 2, true)).collect();
                for run in along.iter().zip(&covered).collect::<Vec<_>>().split(|(_, covered)| !**covered).filter(|run| run.len() > SHORTEST) {
                    // The rail has its better side on the right.
                    let mut line: Vec<DVec2> = run.iter().map(|((p, ahead), _)| p + ahead.perp() * side * (edge + 0.25)).collect();
                    if side > 0.0 {
                        line.reverse();
                    }
                    let asked = self.ask(line.len() as f64, Some(prop), 1.0);
                    if self.flaws.take(asked.with_context(|| At::road(&road.name))).is_none() {
                        return;
                    }
                    for w in line.windows(2).filter(|w| w[0].distance(w[1]) > 0.5) {
                        let slab = Slab::along(w[0], w[1], 0.2);
                        if self.walls.is_free(&slab, None) && !self.meets_roadway(&slab) {
                            self.walls.add(slab);
                            self.piece(prop, *joint, w[0], w[1], &mut dice);
                        }
                    }
                }
            }
        }
        for crossing in &layout.crossings {
            let widest = crossing.arms.iter().map(|a| layout.roads[a.road].half).fold(0.0, f64::max);
            for arm in crossing.arms.iter().filter(|a| layout.roads[a.road].half < widest) {
                let road = &layout.roads[arm.road];
                let value = self.surfaces[road.surface].value.clone();
                let Some(sign) = value.road.as_ref().and_then(|p| p.sign.as_ref()) else { continue };
                let found = self.prop(sign);
                let Some(prop) = self.flaws.take(found) else { continue };
                // It stands on the right of those who come toward the crossing.
                let at = flat(crossing.at) + arm.away * (crossing.radius + 7.0) - arm.away.perp() * (road.half + road.shoulder + 0.7);
                let slab = Slab { center: at, ahead: arm.away, half: DVec2::splat(0.4) };
                if self.walls.is_free(&slab, None) && !self.meets_roadway(&slab) {
                    self.walls.add(slab);
                    self.single(prop, at, heading(arm.away), 0.0, 1.0, &mut dice);
                }
            }
        }
    }

    /// Puts props and plants along a road of the map, except on the plots of houses.
    pub(super) fn beside(&mut self, name: &str, all: &kazakiri_data::IndexMap<String, kazakiri_data::map::Beside>) -> Result<()> {
        let terrain = self.terrain;
        let parts = terrain.layout().roads.iter().filter(|r| r.name == name);
        for (road, (entry, beside)) in parts.flat_map(|road| all.iter().map(move |entry| (road, entry))) {
            let track = Track::of(road);
            let mut dice = dice(&format!("roads.{name}"), entry);
            let prop = beside.prop.as_ref().map(|id| self.prop(id)).transpose()?;
            let plant = beside.plant.as_ref().map(|id| self.plant(id)).transpose()?;
            let joint = prop.and_then(|p| self.props[p].value.joint);
            let is_wired = prop.is_some_and(|p| !self.props[p].value.wires.is_empty());
            let Some(spacing) = joint.or(beside.spacing) else { continue };
            for side in beside.side.signs() {
                let mut last = None;
                let count = (track.length() / *spacing) as usize;
                self.ask(count as f64, prop, 1.0)?;
                let place = |i: usize, shift: f64| {
                    let (p, ahead) = track.pose((i as f64 + 0.5) * *spacing + shift, 1.0);
                    let away = ahead.perp() * *side;
                    (p + away * (road.half + road.shoulder + *beside.offset), ahead, away)
                };
                for i in 0..count {
                    if let (Some(prop), Some(joint)) = (prop, joint) {
                        let (a, b) = (place(i, -*joint / 2.0).0, place(i, *joint / 2.0).0);
                        let slab = Slab::along(a, b, 0.3);
                        if a.distance(b) > 0.5 && self.walls.is_free(&slab, None) && self.yards.is_free(&slab, None) && !self.meets_road(&slab, 0.0) {
                            self.walls.add(slab);
                            self.piece(prop, *joint, a, b, &mut dice);
                        }
                        continue;
                    }
                    // Something in the way is passed by a little.
                    let free = |(p, ahead, _): &(DVec2, DVec2, DVec2)| {
                        let slab = Slab { center: *p, ahead: *ahead, half: DVec2::splat(0.5) };
                        self.walls.is_free(&slab, None) && self.yards.is_free(&slab, None) && !self.meets_road(&slab, 0.0) && terrain.ground(p.x, p.y) > 0.5
                    };
                    let Some((p, ahead, away)) = [0.0, 0.1, -0.1, 0.25, -0.25].into_iter().map(|share| place(i, share * *spacing)).find(free) else { continue };
                    self.walls.add(Slab { center: p, ahead, half: DVec2::splat(0.5) });
                    if let Some(prop) = prop {
                        let thing = self.single(prop, p, heading(if is_wired { ahead } else { -away }), 0.0, 1.0, &mut dice);
                        last.replace(thing).filter(|_| is_wired).into_iter().for_each(|before| self.wire(before, thing));
                    }
                    plant.into_iter().for_each(|plant| self.plant_at(plant, p, Some(heading(ahead)), &mut dice));
                }
            }
        }
        Ok(())
    }
}
