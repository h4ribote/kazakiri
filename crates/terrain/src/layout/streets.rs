//! Streets of towns: they branch off the roads, bend with the ground, and end where they meet each other or where the town ends.

use super::distance_to_segment;
use super::shape::Slab;
use crate::noise::Dice;
use glam::{DVec2, IVec2};
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};
use std::f64::consts::FRAC_PI_2;

/// Way between two looks at the ground.
const STEP: f64 = 6.0;
/// Way ahead over which the slope of a street is measured.
const LOOK: f64 = 12.0;
/// Shortest street.
const SHORTEST: f64 = 28.0;
/// Way on which a street does not mind the one from which it branches off.
const DEPART: f64 = 36.0;
/// How often further branches are searched along the streets of a town that has too few.
const ROUNDS: usize = 6;
/// How often a branch without a way is moved along its street.
const TRIES: usize = 5;

/// Middle line of a street or a road with the distance of its outer edge.
#[derive(Clone, Debug)]
pub(super) struct Street {
    pub points: Vec<DVec2>,
    pub edge: f64,
}

/// Place on a street.
struct Near {
    distance: f64,
    place: DVec2,
    ahead: DVec2,
    street: usize,
}

/// Place and direction in which a street may begin.
struct Branch {
    from: DVec2,
    ahead: DVec2,
    parent: usize,
    /// How often it may be moved along its street if it finds no way.
    tries: usize,
}

/// What the planner knows of a town.
pub(super) struct Site<'a> {
    pub center: DVec2,
    pub radius: f64,
    /// Smallest and largest distance between streets that run side by side.
    pub block: [f64; 2],
    /// Distances of the outer edges of streets in the inner and in the outer half from the middle.
    pub edges: [f64; 2],
    /// Slopes that streets can follow in the inner and in the outer half.
    pub steepest: [f64; 2],
    /// Length of streets that has room for all houses on both sides.
    pub needed: f64,
    /// Rectangle around the composition in the middle, as `[right, ahead]` from its origin.
    pub extent: Option<(DVec2, DVec2)>,
    /// Height of the ground, or nothing where no house may stand.
    pub ground: &'a dyn Fn(DVec2) -> Option<f64>,
}

/// Composition in the middle of a town.
#[derive(Clone, Copy, Debug)]
pub(super) struct Square {
    /// Origin of the composition.
    pub at: DVec2,
    pub ahead: DVec2,
    pub slab: Slab,
    /// Height of the road in front of it.
    pub height: f64,
}

pub(super) struct Plan {
    /// New streets, each with whether it lies in the outer half of the town.
    pub streets: Vec<(Street, bool)>,
    pub square: Option<Square>,
}

struct Planner<'a> {
    site: Site<'a>,
    /// Roads that were there before, and after them the new streets.
    streets: Vec<Street>,
    /// Street and number of the pieces that reach into every cell.
    pieces: HashMap<IVec2, Vec<[u32; 2]>>,
    /// Largest distance of an outer edge from the middle of its street.
    widest: f64,
    square: Option<Square>,
    open: BinaryHeap<Reverse<(u64, usize)>>,
    branches: Vec<Branch>,
}

/// Square cells that a rectangle touches.
fn cells(low: DVec2, high: DVec2) -> impl Iterator<Item = IVec2> {
    const SIDE: f64 = 32.0;
    let [low, high] = [low, high].map(|p| (p / SIDE).floor().as_ivec2());
    (low.x..=high.x).flat_map(move |x| (low.y..=high.y).map(move |y| IVec2::new(x, y)))
}

fn length(points: &[DVec2]) -> f64 {
    points.windows(2).map(|w| w[0].distance(w[1])).sum()
}

/// Plans the streets of a town around the roads that lead through it.
pub(super) fn plan(site: Site, roads: Vec<Street>, dice: &mut Dice) -> Plan {
    let given = roads.len();
    let mut planner = Planner { site, streets: vec![], pieces: HashMap::new(), widest: 0.0, square: None, open: BinaryHeap::new(), branches: vec![] };
    roads.into_iter().for_each(|road| planner.add(road));
    planner.begin(dice);
    planner.place_square(dice);
    planner.grow(dice);
    let (center, half) = (planner.site.center, planner.site.radius / 2.0);
    let outer = |s: &Street| s.points.iter().all(|p| p.distance(center) > half);
    Plan { streets: planner.streets.split_off(given).into_iter().map(|s| (outer(&s), s)).map(|(outer, s)| (s, outer)).collect(), square: planner.square }
}

impl Planner<'_> {
    fn ground(&self, p: DVec2) -> Option<f64> {
        let inside = p.distance(self.site.center) < self.site.radius && self.square.is_none_or(|s| !s.slab.grown(self.site.edges[0]).touches(&Slab { center: p, ahead: DVec2::X, half: DVec2::splat(0.1) }));
        if inside { (self.site.ground)(p) } else { None }
    }

    /// 0 in the inner half of the town and 1 in the outer one.
    fn half(&self, p: DVec2) -> usize {
        (p.distance(self.site.center) > self.site.radius / 2.0) as usize
    }

    fn edge(&self, p: DVec2) -> f64 {
        self.site.edges[self.half(p)]
    }

    /// Whether a straight piece of a street touches the composition in the middle.
    fn crosses_square(&self, a: DVec2, b: DVec2) -> bool {
        self.square.is_some_and(|s| s.slab.touches(&Slab::along(a, b, self.edge(a))))
    }

    /// Adds a street and notes where its pieces lie.
    fn add(&mut self, street: Street) {
        let number = self.streets.len() as u32;
        for (i, w) in street.points.windows(2).enumerate() {
            for cell in cells(w[0].min(w[1]), w[0].max(w[1])) {
                self.pieces.entry(cell).or_default().push([number, i as u32]);
            }
        }
        self.widest = self.widest.max(street.edge);
        self.streets.push(street);
    }

    /// Pieces of streets that may come within a distance of a place, each once and in the order of the streets.
    fn around(&self, p: DVec2, reach: f64) -> Vec<[u32; 2]> {
        let mut found: Vec<[u32; 2]> = cells(p - reach, p + reach).filter_map(|cell| self.pieces.get(&cell)).flatten().copied().collect();
        found.sort_unstable();
        found.dedup();
        found
    }

    /// Nearest place on the streets closer than a distance, without those that are left out.
    fn nearest(&self, p: DVec2, reach: f64, without: &[usize]) -> Option<Near> {
        let pieces = self.around(p, reach).into_iter().map(|piece| piece.map(|i| i as usize)).filter(|[street, _]| !without.contains(street));
        let places = pieces.map(|[street, i]| {
            let [a, b] = [i, i + 1].map(|i| self.streets[street].points[i]);
            let (distance, share) = distance_to_segment(p, a, b);
            Near { distance, place: a.lerp(b, share), ahead: (b - a).normalize_or(DVec2::X), street }
        });
        places.min_by(|a, b| a.distance.total_cmp(&b.distance)).filter(|n| n.distance < reach)
    }

    /// Whether no street but those that are left out comes within a distance of a place.
    fn is_clear(&self, p: DVec2, reach: f64, without: &[usize]) -> bool {
        self.nearest(p, reach, without).is_none()
    }

    /// Notes a place at which a street may branch off. Those that stay close to the middle come first.
    fn offer(&mut self, branch: Branch, dice: &mut Dice) {
        let next = branch.from + branch.ahead * self.site.block[1];
        let rank = (branch.from.distance(self.site.center) + next.distance(self.site.center)) * dice.within([0.85, 1.15]);
        self.open.push(Reverse(((rank * 16.0) as u64, self.branches.len())));
        self.branches.push(branch);
    }

    /// Offers branches to both sides along a street, the first of them at some distance from its beginning.
    fn offer_along(&mut self, street: usize, first: f64, dice: &mut Dice) {
        let points = self.streets[street].points.clone();
        let mut left = first;
        for w in points.windows(2) {
            let (whole, ahead) = (w[0].distance(w[1]), (w[1] - w[0]).normalize_or(DVec2::X));
            while left < whole {
                let from = w[0] + ahead * left;
                for side in [-1.0, 1.0] {
                    if dice.roll() < 0.85 {
                        let turn = DVec2::from_angle(dice.within([-0.2, 0.2]));
                        self.offer(Branch { from, ahead: turn.rotate(ahead.perp() * side), parent: street, tries: TRIES }, dice);
                    }
                }
                left += dice.within(self.site.block);
            }
            left -= whole;
        }
    }

    /// Makes sure that there is a street, and offers its first branches.
    fn begin(&mut self, dice: &mut Dice) {
        let center = self.site.center;
        if self.is_clear(center, self.site.radius * 0.6, &[]) {
            // The first street runs level through the middle.
            let height = |p: DVec2| self.ground(p).unwrap_or(0.0);
            let uphill = DVec2::new(height(center + DVec2::X * LOOK) - height(center - DVec2::X * LOOK), height(center + DVec2::Y * LOOK) - height(center - DVec2::Y * LOOK));
            let along = if uphill.length() > 0.02 * LOOK { uphill.normalize().perp() } else { DVec2::from_angle(dice.within([0.0, 3.0])) };
            let half = |ahead: DVec2, dice: &mut Dice| self.trace(center, ahead, (self.site.needed * 0.3).min(self.site.radius).max(SHORTEST), dice).unwrap_or(vec![center]);
            let mut points = half(-along, dice);
            points.reverse();
            points.extend(half(along, dice).into_iter().skip(1));
            if points.len() < 2 {
                return;
            }
            let edge = self.edge(center);
            self.add(Street { points, edge });
        }
        for street in 0..self.streets.len() {
            let first = dice.within([0.3, 1.0]) * self.site.block[0];
            self.offer_along(street, first, dice);
            // The town also grows beyond the end of a road.
            let points = &self.streets[street].points;
            for (end, before) in [(points[0], points[1]), (points[points.len() - 1], points[points.len() - 2])] {
                if end.distance(center) < self.site.radius * 0.6 && self.is_clear(end, 1.0, &[street]) {
                    let ahead = (end - before).normalize_or(DVec2::X);
                    for turn in [-FRAC_PI_2, 0.0, FRAC_PI_2] {
                        self.offer(Branch { from: end, ahead: DVec2::from_angle(turn + dice.within([-0.2, 0.2])).rotate(ahead), parent: street, tries: 0 }, dice);
                    }
                }
            }
        }
    }

    /// Finds a place for the composition beside a street, and leads another street around it.
    fn place_square(&mut self, dice: &mut Dice) {
        /// Way along the street between two tries.
        const TRY: f64 = 8.0;
        let Some((low, high)) = self.site.extent else { return };
        let (half, reach) = ((high - low) / 2.0, self.site.radius * 0.6);
        let mut best: Option<(f64, Square, usize)> = None;
        for (street, s) in self.streets.iter().enumerate() {
            for w in s.points.windows(2) {
                let ahead = (w[1] - w[0]).normalize_or(DVec2::X);
                let count = (w[0].distance(w[1]) / TRY).ceil() as usize;
                for (at, side) in (0..count).map(|i| w[0] + ahead * (i as f64 + 0.5) * TRY).filter(|p| p.distance(self.site.center) < reach).flat_map(|p| [(p, -1.0), (p, 1.0)]) {
                    // The front of the composition looks at the street.
                    let away = ahead.perp() * side;
                    let slab = Slab { center: at + away * (s.edge + 0.5 + half.y), ahead: -away, half };
                    let heights: Vec<f64> = slab.grown(2.0 * self.site.edges[0]).corners().into_iter().chain([slab.center]).filter_map(|p| self.ground(p)).collect();
                    let clear = self.streets.iter().all(|other| other.points.windows(2).all(|w| !Slab::along(w[0], w[1], other.edge).touches(&slab)));
                    let Some(height) = self.ground(at).filter(|_| heights.len() == 5 && clear) else { continue };
                    let uneven = heights.iter().map(|h| (h - height).abs()).fold(0.0, f64::max);
                    let cost = at.distance(self.site.center) + 12.0 * uneven;
                    if uneven < 0.16 * half.length() && best.as_ref().is_none_or(|b| cost < b.0) {
                        let origin = slab.center - slab.ahead.perp() * (low.x + half.x) - slab.ahead * (low.y + half.y);
                        best = Some((cost, Square { at: origin, ahead: slab.ahead, slab, height }, street));
                    }
                }
            }
        }
        let Some((_, square, street)) = best else { return };
        self.square = Some(square);
        let edge = self.site.edges[0];
        let around = square.slab.grown(edge + 0.5);
        let [front_left, front_right, back_right, back_left] = around.corners();
        let on_street = |p: DVec2| {
            let near = self.streets[street].points.windows(2).map(|w| {
                let (distance, share) = distance_to_segment(p, w[0], w[1]);
                (distance, w[0].lerp(w[1], share))
            });
            near.min_by(|a, b| a.0.total_cmp(&b.0)).map_or(p, |n| n.1)
        };
        let points = vec![on_street(front_left), back_left, back_right, on_street(front_right)];
        let free = |p: DVec2| (self.site.ground)(p).is_some() && self.is_clear(p, 2.0 * edge + 4.0, &[street]);
        let level = points.windows(2).all(|w| match ((self.site.ground)(w[0]), (self.site.ground)(w[1])) {
            (Some(a), Some(b)) => (a - b).abs() < 1.5 * self.site.steepest[0] * w[0].distance(w[1]),
            _ => false,
        });
        if level && points.windows(2).all(|w| (0..=8).all(|i| free(w[0].lerp(w[1], i as f64 / 8.0)))) && points[0].distance(points[3]) > SHORTEST {
            self.add(Street { points, edge });
            let first = square.slab.half.y * 2.0 * dice.within([0.6, 1.2]) + edge;
            self.offer_along(self.streets.len() - 1, first, dice);
        }
    }

    /// Lets streets branch off until there is room for all houses.
    fn grow(&mut self, dice: &mut Dice) {
        let inside = self.streets.iter().flat_map(|s| s.points.windows(2)).filter(|w| w[0].midpoint(w[1]).distance(self.site.center) < self.site.radius);
        let mut whole: f64 = inside.map(length).sum();
        let mut rounds = 0;
        while whole < self.site.needed {
            let Some(Reverse((_, i))) = self.open.pop() else {
                // Other places along the same streets may have more room.
                rounds += 1;
                if rounds > ROUNDS {
                    break;
                }
                for street in 0..self.streets.len() {
                    let first = dice.within([0.1, 1.0]) * self.site.block[0];
                    self.offer_along(street, first, dice);
                }
                continue;
            };
            let Branch { from, ahead, .. } = self.branches[i];
            let wanted = dice.within(self.site.block) * [1.0, 1.0, 1.0, 2.0][(dice.roll() * 4.0) as usize % 4];
            let Some(points) = self.trace(from, ahead, wanted, dice) else {
                self.move_on(i, dice);
                continue;
            };
            whole += length(&points);
            let edge = self.edge((from + points[points.len() - 1]) / 2.0);
            self.add(Street { points, edge });
            let street = self.streets.len() - 1;
            let first = dice.within(self.site.block);
            self.offer_along(street, first, dice);
            // Open ends may go on to both sides.
            let points = &self.streets[street].points;
            let (end, last) = (points[points.len() - 1], points[points.len() - 2]);
            if self.is_clear(end, 1.0, &[street]) {
                for side in [-1.0, 1.0] {
                    if dice.roll() < 0.45 {
                        self.offer(Branch { from: end, ahead: (end - last).normalize_or(DVec2::X).perp() * side, parent: street, tries: 0 }, dice);
                    }
                }
            }
        }
    }

    /// Offers a branch again at another place on its street.
    fn move_on(&mut self, branch: usize, dice: &mut Dice) {
        let Branch { from, ahead, parent, tries } = self.branches[branch];
        let aim = from + ahead.perp() * dice.within([-0.5, 0.5]) * self.site.block[0];
        let places = self.streets[parent].points.windows(2).map(|w| {
            let (distance, share) = distance_to_segment(aim, w[0], w[1]);
            (distance, w[0].lerp(w[1], share), (w[1] - w[0]).normalize_or(DVec2::X).perp())
        });
        if let Some((_, from, across)) = places.min_by(|a, b| a.0.total_cmp(&b.0)).filter(|_| tries > 0) {
            // On a slope, streets climb at an angle.
            let turn = DVec2::from_angle(dice.within([-0.9, 0.9]));
            let ahead = turn.rotate(if across.dot(ahead) < 0.0 { -across } else { across });
            self.offer(Branch { from, ahead, parent, tries: tries - 1 }, dice);
        }
    }

    /// Follows the ground from a place in a direction until a length is reached or another street is met. Streets that would be too short or run beside another one are given up.
    fn trace(&self, from: DVec2, ahead: DVec2, wanted: f64, dice: &mut Dice) -> Option<Vec<DVec2>> {
        // A street does not mind the others at the crossing where it begins, unless one of them leaves in the same direction.
        let mut fellows = vec![];
        for [i, piece] in self.around(from, 1.0).into_iter().map(|piece| piece.map(|i| i as usize)) {
            let w = &self.streets[i].points[piece..piece + 2];
            if distance_to_segment(from, w[0], w[1]).0 < 1.0 {
                if w.iter().any(|end| end.distance(from) > 1.0 && (end - from).normalize().dot(ahead) > 0.7) {
                    return None;
                }
                fellows.push(i);
            }
        }
        let (mut p, mut direction, mut way) = (from, ahead, 0.0);
        let mut points = vec![from];
        // Some streets are straight, and others give way to the ground.
        let stiffness = dice.within([0.3, 1.5]);
        let mut wanted = wanted;
        loop {
            if way >= wanted {
                // A street goes on a little if it can meet another one.
                let meets = |s: f64| !self.is_clear(p + direction * s, STEP, &fellows);
                match (1..=(self.site.block[1] / STEP) as usize).map(|i| i as f64 * STEP).find(|s| meets(*s)) {
                    Some(s) if way < wanted + 1.0 => wanted = way + s + STEP,
                    _ => break,
                }
            }
            let height = (self.site.ground)(p);
            let turns = [0.0, -0.05, 0.05, -0.11, 0.11, -0.18, 0.18].into_iter().filter_map(|turn| {
                let next = DVec2::from_angle(turn).rotate(direction);
                let grade = (self.ground(p + next * LOOK)? - height?).abs() / LOOK / self.site.steepest[self.half(p)];
                let cost = grade * grade + 2.0 * f64::abs(turn) + stiffness * next.angle_to(ahead).abs();
                (grade < 1.2).then_some((cost, next))
            });
            let Some((_, next)) = turns.min_by(|a, b| a.0.total_cmp(&b.0)) else { break };
            direction = next;
            if self.ground(p + direction * STEP).is_none() || self.crosses_square(p, p + direction * STEP) {
                break;
            }
            p += direction * STEP;
            way += STEP;
            let reach = (self.widest + self.edge(p) + STEP).max(self.site.block[0] * 0.55);
            let near = self.nearest(p, reach, if way < DEPART { &fellows } else { &[] });
            if let Some(near) = near {
                let across = near.ahead.perp_dot(direction).abs();
                let edges = self.streets[near.street].edge + self.edge(p);
                if near.distance < edges + STEP && across > 0.6 {
                    // Streets meet about at right angles, unless the way would be too short.
                    points.push(near.place);
                    return (way + near.distance >= SHORTEST && !self.crosses_square(p, near.place)).then_some(points);
                }
                if near.distance < self.site.block[0] * 0.55 && across < 0.6 {
                    return None;
                }
            }
            points.push(p);
        }
        (way >= SHORTEST).then_some(points)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn site<'a>(ground: &'a dyn Fn(DVec2) -> Option<f64>, needed: f64) -> Site<'a> {
        Site { center: DVec2::ZERO, radius: 400.0, block: [60.0, 90.0], edges: [4.0, 3.0], steepest: [0.12, 0.12], needed, extent: Some((DVec2::new(-20.0, -14.0), DVec2::new(20.0, 14.0))), ground }
    }

    fn all(plan: &Plan) -> Vec<&Street> {
        plan.streets.iter().map(|(s, _)| s).collect()
    }

    #[test]
    fn streets_begin_at_streets_and_keep_their_distance() {
        let level = |_: DVec2| Some(20.0);
        for seed in 0..12 {
            let road = Street { points: vec![DVec2::new(-600.0, 30.0), DVec2::new(0.0, 0.0), DVec2::new(600.0, 40.0)], edge: 5.0 };
            let plan = plan(site(&level, 4000.0), vec![road.clone()], &mut Dice::new(seed));
            let new = all(&plan);
            let whole: f64 = new.iter().map(|s| length(&s.points)).sum();
            assert!(new.len() > 10 && whole > 2500.0, "{} streets of {whole:.0} m", new.len());
            let distance = |p: DVec2, s: &Street| s.points.windows(2).map(|w| distance_to_segment(p, w[0], w[1]).0).fold(f64::INFINITY, f64::min);
            for (i, s) in new.iter().enumerate() {
                let others = || new.iter().enumerate().filter(|(k, _)| *k != i).map(|(_, s)| *s).chain([&road]);
                assert!(others().any(|o| distance(s.points[0], o) < 1e-6), "street {i} begins nowhere");
                // Halfway along a street, only streets that cross it are near.
                for w in s.points.windows(2) {
                    let (ahead, middle) = ((w[1] - w[0]).normalize_or_zero(), w[0].midpoint(w[1]));
                    // A street may meet the end or the corner of another one head on.
                    if [s.points[0], s.points[s.points.len() - 1]].into_iter().any(|p| p.distance(middle) < 20.0) {
                        continue;
                    }
                    for o in others() {
                        let beside = o.points.windows(2).any(|v| distance_to_segment(middle, v[0], v[1]).0 < 8.0 && (v[1] - v[0]).normalize_or_zero().dot(ahead).abs() > 0.95);
                        assert!(!beside, "street {i} runs beside another one:\n{:?}\n{:?}", s.points, o.points);
                    }
                }
            }
            let square = plan.square.unwrap();
            for s in new.iter().copied().chain([&road]) {
                assert!(s.points.windows(2).all(|w| !Slab::along(w[0], w[1], s.edge - 0.1).touches(&square.slab)), "a street crosses the square");
            }
            assert!(distance(square.slab.at(0.0, square.slab.half.y), &road) < 6.0 || new.iter().any(|s| distance(square.slab.at(0.0, square.slab.half.y), s) < 6.0));
        }
    }

    #[test]
    fn streets_follow_the_ground() {
        // A slope of a quarter that rises to the north, and the sea in the south.
        let slope = |p: DVec2| (p.y < 100.0).then_some(30.0 - p.y * 0.25);
        let plan = plan(Site { extent: None, ..site(&slope, 2000.0) }, vec![], &mut Dice::new(5));
        let new = all(&plan);
        assert!(new.iter().map(|s| length(&s.points)).sum::<f64>() > 300.0);
        for w in new.iter().flat_map(|s| s.points.windows(2)) {
            assert!(slope(w[1]).is_some() && (w[1].y - w[0].y).abs() * 0.25 <= 0.16 * w[0].distance(w[1]) + 1e-9);
        }
    }

    #[test]
    fn places_smaller_than_a_street_get_none() {
        let level = |_: DVec2| Some(20.0);
        for radius in [0.5, 20.0, 27.9] {
            assert!(plan(Site { radius, ..site(&level, 300.0) }, vec![], &mut Dice::new(1)).streets.is_empty(), "{radius}");
        }
        assert!(!plan(Site { radius: 60.0, extent: None, ..site(&level, 300.0) }, vec![], &mut Dice::new(1)).streets.is_empty());
    }

    #[test]
    fn small_places_need_few_streets() {
        let level = |_: DVec2| Some(20.0);
        let road = Street { points: vec![DVec2::new(-600.0, 0.0), DVec2::new(600.0, 0.0)], edge: 5.0 };
        assert!(plan(Site { extent: None, ..site(&level, 300.0) }, vec![road], &mut Dice::new(1)).streets.is_empty());
    }
}
