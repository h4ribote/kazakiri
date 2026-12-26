//! Cuts the triangles of a square along straight lines, which become edges of the triangles beside them. Neighbouring triangles always share whole edges, so that no gap can open between them.

use super::sheet::Facet;
use bevy::platform::collections::HashMap;
use kazakiri_sim::glam::{DVec2, DVec3};

/// Distance in metres within which a line passes through a point that is already there.
const NEAR: f64 = 0.002;
/// Stands for the missing neighbour of an edge at the border.
const NONE: u32 = u32::MAX;

/// Straight line on the map. Where the ground lies below the sea, the line keeps its own heights.
#[derive(Clone, Copy, Debug)]
pub struct Line {
    pub ends: [DVec2; 2],
    pub heights: [f64; 2],
}

impl Line {
    /// Line that lies on the ground.
    pub fn on_ground(from: DVec2, to: DVec2) -> Line {
        Line { ends: [from, to], heights: [f64::NEG_INFINITY; 2] }
    }

    /// Line at the heights of its ends.
    pub fn above_water(from: DVec3, to: DVec3) -> Line {
        Line { ends: [from, to].map(flat), heights: [from.y, to.y] }
    }

    fn height(&self, p: DVec2) -> f64 {
        let ([from, to], [a, b]) = (self.ends, self.heights);
        if a == b { a } else { a + (b - a) * ((p - from).dot(to - from) / from.distance_squared(to)).clamp(0.0, 1.0) }
    }

    /// Part of the line in a rectangle. Ends on its border get exactly the coordinate of the border, and the same other one from both sides of it.
    fn within(&self, low: DVec2, high: DVec2) -> Option<[DVec2; 2]> {
        let [from, to] = self.ends;
        let way = to - from;
        let (mut first, mut last) = ((0.0, from), (1.0, to));
        for axis in 0..2 {
            if way[axis] == 0.0 {
                if from[axis] < low[axis] || from[axis] > high[axis] {
                    return None;
                }
                continue;
            }
            let meets = |bound: f64| {
                let share = (bound - from[axis]) / way[axis];
                let mut p = from + way * share;
                p[axis] = bound;
                (share, p)
            };
            let (enter, leave) = if way[axis] > 0.0 { (meets(low[axis]), meets(high[axis])) } else { (meets(high[axis]), meets(low[axis])) };
            first = if enter.0 > first.0 { enter } else { first };
            last = if leave.0 < last.0 { leave } else { last };
        }
        (first.0 < last.0).then(|| [first.1, last.1].map(|p| p.clamp(low, high)))
    }
}

fn flat(p: DVec3) -> DVec2 {
    DVec2::new(p.x, p.z)
}

/// Twice the area of a triangle on the map, positive if its corners run counterclockwise as seen from above.
fn turn(a: DVec2, b: DVec2, c: DVec2) -> f64 {
    (c - a).perp_dot(b - a)
}

/// What a triangle shows, and how far the surface has moved there because points were removed.
#[derive(Clone, Copy)]
struct Part {
    look: u64,
    moved: f64,
}

/// Triangles that know their neighbours.
pub struct Web {
    points: Vec<DVec3>,
    facets: Vec<Facet>,
    /// Neighbours across the edges that begin at the first, second and third corner.
    across: Vec<[u32; 3]>,
    /// One of the triangles at every point.
    holders: Vec<u32>,
    /// Corners of the square that the triangles fill.
    low: DVec2,
    high: DVec2,
    /// Triangle at which the search for the next point begins.
    last: u32,
}

impl Web {
    pub fn new(points: Vec<DVec3>, facets: Vec<Facet>, low: DVec2, high: DVec2) -> Web {
        let mut edges: HashMap<[u32; 2], u32> = HashMap::with_capacity_and_hasher(facets.len() * 3, Default::default());
        let mut holders = vec![0; points.len()];
        for (f, facet) in facets.iter().enumerate() {
            for i in 0..3 {
                edges.insert([facet.corners[i], facet.corners[(i + 1) % 3]], f as u32);
                holders[facet.corners[i] as usize] = f as u32;
            }
        }
        let across = facets.iter().map(|f| [0, 1, 2].map(|i| edges.get(&[f.corners[(i + 1) % 3], f.corners[i]]).copied().unwrap_or(NONE))).collect();
        Web { points, facets, across, holders, low, high, last: 0 }
    }

    /// Makes the part of a line that lies in the square an edge of triangles.
    pub fn cut(&mut self, line: &Line) {
        let Some([from, to]) = line.within(self.low, self.high) else { return };
        if from.distance_squared(to) < NEAR * NEAR {
            return;
        }
        let (mut here, mut goal) = (self.insert(from, line), self.insert(to, line));
        // Among very flat triangles no step may lead closer to the goal. The rest of the line is then made from its other end.
        for _ in 0..2 {
            while let Some(next) = (here != goal).then(|| self.step(here, goal, line)).flatten() {
                here = next;
            }
            (here, goal) = (goal, here);
        }
    }

    /// Removes points that neither the shape nor the colors need: those among triangles with the same look, and those on a straight line between two looks. The look of a triangle is given by its middle. No removal moves the surface by more than the tolerance, together with all earlier ones at the same place.
    pub fn simplify(&mut self, tolerance: f64, look: impl Fn(DVec2, u32) -> u64) {
        /// A removed point can make its neighbours superfluous, which the next pass finds.
        const PASSES: usize = 4;
        let seen = |f: u32| if self.exists(f) { look(self.corners(f).iter().sum::<DVec2>() / 3.0, self.facets[f as usize].whole) } else { 0 };
        let mut state: Vec<Part> = (0..self.facets.len() as u32).map(|f| Part { look: seen(f), moved: 0.0 }).collect();
        let mut due: Vec<u32> = (0..self.points.len() as u32).collect();
        for _ in 0..PASSES {
            let mut next: Vec<u32> = due.iter().filter_map(|p| self.remove(*p, tolerance, &mut state)).flatten().collect();
            next.sort_unstable();
            next.dedup();
            due = next;
        }
        self.last = (0..self.facets.len() as u32).find(|f| self.exists(*f)).unwrap_or(0);
    }

    /// Points and triangles.
    pub fn finish(mut self) -> (Vec<DVec3>, Vec<Facet>) {
        self.facets.retain(|f| f.corners[0] != NONE);
        (self.points, self.facets)
    }

    /// Whether a triangle has not been left empty by the removal of a point.
    fn exists(&self, facet: u32) -> bool {
        self.facets[facet as usize].corners[0] != NONE
    }

    /// Removes a point if it is superfluous, and returns the points around it then.
    fn remove(&mut self, point: u32, tolerance: f64, state: &mut [Part]) -> Option<Vec<u32>> {
        /// Triangles around a point that is worth a search for a better division.
        const MOST: usize = 16;
        if self.holders[point as usize] == NONE {
            return None;
        }
        let around = self.around(point);
        let count = around.len();
        let look = |k: usize| state[around[k].0 as usize].look;
        // Points at the border belong to the neighbouring square as well.
        let is_inside = || around.iter().all(|(f, i)| self.across[*f as usize][*i] != NONE && self.across[*f as usize][(i + 2) % 3] != NONE);
        let mut changes = (0..count).filter(|k| look(*k) != look((k + count - 1) % count));
        let changes = [changes.next(), changes.next(), changes.next()];
        if count > MOST || changes[2].is_some() || !is_inside() {
            return None;
        }
        let rim: Vec<u32> = around.iter().map(|(f, i)| self.facets[*f as usize].corners[(i + 1) % 3]).collect();
        let beyond: Vec<u32> = around.iter().map(|(f, i)| self.across[*f as usize][(i + 1) % 3]).collect();
        let center = self.points[point as usize];
        // Numbers on the rim of the one or two polygons that take the place of the triangles.
        let polygons: Vec<Vec<usize>> = if let [Some(a), Some(b), _] = changes {
            let [p, q] = [a, b].map(|k| self.points[rim[k] as usize]);
            let (from, line) = (flat(center) - flat(p), flat(q) - flat(p));
            let share = from.dot(line) / line.length_squared();
            if from.perp_dot(line).abs() > NEAR * line.length() || !(0.0..=1.0).contains(&share) || (p.y + (q.y - p.y) * share - center.y).abs() > tolerance {
                return None;
            }
            vec![(a..=b).collect(), (b..=a + count).map(|k| k % count).collect()]
        } else {
            vec![(0..count).collect()]
        };
        let mut parts: Vec<([usize; 3], usize)> = vec![];
        for polygon in polygons {
            let first = polygon[0];
            parts.extend(self.divide(&rim, polygon)?.into_iter().map(|t| (t, first)));
        }
        let height = |t: &[usize; 3]| {
            let c = t.map(|k| self.points[rim[k] as usize]);
            let shares = [turn(flat(c[1]), flat(c[2]), flat(center)), turn(flat(c[2]), flat(c[0]), flat(center)), turn(flat(c[0]), flat(c[1]), flat(center))];
            let whole: f64 = shares.iter().sum();
            (shares.iter().fold(f64::INFINITY, |a, b| a.min(*b)) / whole, c.iter().zip(shares).map(|(p, s)| p.y * s).sum::<f64>() / whole)
        };
        let (_, new) = parts.iter().map(|(t, _)| height(t)).fold((f64::NEG_INFINITY, 0.0), |a, b| if b.0 > a.0 { b } else { a });
        // The old and the new surface differ most at the point or where a new edge crosses an old one.
        let new_edges = parts.iter().flat_map(|(t, _)| [0, 1, 2].map(|i| (t[i], t[(i + 1) % 3]))).filter(|(a, b)| a < b && *b != a + 1);
        let differences = new_edges.flat_map(|(a, b)| (0..count).filter(move |k| *k != a && *k != b).map(move |k| [a, b, k])).filter_map(|edges| {
            let [a, b, old] = edges.map(|k| self.points[rim[k] as usize]);
            let (new_way, old_way) = (flat(b) - flat(a), flat(old) - flat(center));
            let (sine, between) = (new_way.perp_dot(old_way), flat(center) - flat(a));
            let (on_new, on_old) = (between.perp_dot(old_way) / sine, between.perp_dot(new_way) / sine);
            (sine != 0.0 && (0.0..=1.0).contains(&on_new) && (0.0..=1.0).contains(&on_old)).then(|| (a.y + (b.y - a.y) * on_new - center.y - (old.y - center.y) * on_old).abs())
        });
        let most = differences.fold((new - center.y).abs(), f64::max);
        let moved = most + around.iter().map(|(f, _)| state[*f as usize].moved).fold(0.0, f64::max);
        if moved > tolerance {
            return None;
        }
        // The new triangles use the places of the old ones, two of which stay empty.
        let looks: Vec<u64> = (0..count).map(look).collect();
        let slots: Vec<u32> = around.iter().map(|(f, _)| *f).collect();
        let wholes: Vec<Facet> = slots.iter().map(|f| self.facets[*f as usize]).collect();
        for (n, (t, first)) in parts.iter().enumerate() {
            let slot = slots[n];
            self.facets[slot as usize] = Facet { corners: t.map(|k| rim[k]), ..wholes[*first] };
            state[slot as usize] = Part { look: looks[*first], moved };
            for i in 0..3 {
                let (from, to) = (t[i], t[(i + 1) % 3]);
                self.holders[rim[from] as usize] = slot;
                self.across[slot as usize][i] = if to == (from + 1) % count {
                    self.attach(beyond[from], [rim[to], rim[from]], slot);
                    beyond[from]
                } else {
                    let other = parts.iter().position(|(o, _)| (0..3).any(|k| o[k] == to && o[(k + 1) % 3] == from));
                    other.map_or(NONE, |o| slots[o])
                };
            }
        }
        for slot in &slots[parts.len()..] {
            self.facets[*slot as usize].corners = [NONE; 3];
        }
        self.holders[point as usize] = NONE;
        Some(rim)
    }

    /// Sets the neighbour across an edge of a triangle.
    fn attach(&mut self, facet: u32, edge: [u32; 2], neighbour: u32) {
        if facet != NONE {
            let c = self.facets[facet as usize].corners;
            if let Some(i) = (0..3).find(|i| [c[*i], c[(i + 1) % 3]] == edge) {
                self.across[facet as usize][i] = neighbour;
            }
        }
    }

    /// Divides a polygon into triangles that are as compact as possible, unless one of them would be too thin. The polygon is given by numbers in a list of points, counterclockwise as seen from above.
    fn divide(&self, rim: &[u32], mut polygon: Vec<usize>) -> Option<Vec<[usize; 3]>> {
        let place = |k: usize| self.at(rim[k]);
        let mut parts = Vec::with_capacity(polygon.len().saturating_sub(2));
        while polygon.len() > 2 {
            let count = polygon.len();
            let ear = |i: usize| [polygon[(i + count - 1) % count], polygon[i], polygon[(i + 1) % count]];
            let quality = |t: [usize; 3]| {
                let [a, b, c] = t.map(place);
                let (area, longest) = (turn(a, b, c), a.distance_squared(b).max(b.distance_squared(c)).max(c.distance_squared(a)));
                let holds = |p: DVec2| turn(a, b, p) >= -1e-9 && turn(b, c, p) >= -1e-9 && turn(c, a, p) >= -1e-9;
                if area < NEAR * longest.sqrt() || polygon.iter().any(|k| !t.contains(k) && holds(place(*k))) { 0.0 } else { area / longest }
            };
            let (best, value) = (0..count).map(|i| (i, quality(ear(i)))).max_by(|a, b| a.1.total_cmp(&b.1))?;
            if value == 0.0 {
                return None;
            }
            parts.push(ear(best));
            polygon.remove(best);
        }
        Some(parts)
    }

    fn at(&self, point: u32) -> DVec2 {
        flat(self.points[point as usize])
    }

    fn corners(&self, facet: u32) -> [DVec2; 3] {
        self.facets[facet as usize].corners.map(|c| self.at(c))
    }

    /// Triangle that contains a place.
    fn find(&self, p: DVec2) -> u32 {
        let mut here = self.last;
        for step in 0..self.facets.len() {
            let c = self.corners(here);
            // The first edge to look at changes with every step, so that the way cannot lead in a circle for ever.
            let beyond = [0, 1, 2].map(|i| (i + step) % 3).into_iter().find(|i| self.across[here as usize][*i] != NONE && turn(c[*i], c[(i + 1) % 3], p) < 0.0);
            match beyond {
                Some(i) => here = self.across[here as usize][i],
                None => return here,
            }
        }
        let depth = |f: u32| {
            let c = self.corners(f);
            [0, 1, 2].map(|i| turn(c[i], c[(i + 1) % 3], p)).into_iter().fold(f64::INFINITY, f64::min)
        };
        (0..self.facets.len() as u32).filter(|f| self.exists(*f)).max_by(|a, b| depth(*a).total_cmp(&depth(*b))).unwrap_or(0)
    }

    /// Point at a place, which is added if there is none.
    fn insert(&mut self, p: DVec2, line: &Line) -> u32 {
        let facet = self.find(p);
        self.last = facet;
        let c = self.corners(facet);
        // Points on the border depend on nothing but the border, so that the square beyond it gets the same ones.
        let sides = |p: DVec2| [p.x == self.low.x, p.x == self.high.x, p.y == self.low.y, p.y == self.high.y];
        let on_border = sides(p).contains(&true);
        let shares_border = |q: DVec2| !on_border || sides(p).iter().zip(sides(q)).any(|(a, b)| *a && b);
        if let Some(i) = (0..3).find(|i| c[*i].distance_squared(p) < NEAR * NEAR && shares_border(c[*i])) {
            return self.facets[facet as usize].corners[i];
        }
        for i in 0..3 {
            let (a, b) = (c[i], c[(i + 1) % 3]);
            let border = self.across[facet as usize][i] == NONE;
            // In a flat triangle, a place near the line of an edge may lie beyond the end of the edge.
            let share = (p - a).dot(b - a) / a.distance_squared(b);
            if turn(a, b, p).abs() < NEAR * a.distance(b) && border == on_border && share > 0.0 && share < 1.0 {
                return self.split_edge(facet, i, if border { p } else { a.lerp(b, share) }, share, line);
            }
        }
        self.split_facet(facet, p, line)
    }

    /// Triangles around a point with the number of its corner.
    fn around(&self, point: u32) -> Vec<(u32, usize)> {
        let first = self.holders[point as usize];
        let corner = |f: u32| self.facets[f as usize].corners.iter().position(|c| *c == point);
        let mut found = vec![];
        // Counterclockwise up to the first triangle or the border, and from there the other way.
        for side in [2, 0] {
            let mut here = first;
            while let Some(i) = corner(here) {
                if side == 2 || here != first {
                    found.push((here, i));
                }
                here = self.across[here as usize][(i + side) % 3];
                if here == first {
                    return found;
                }
                if here == NONE {
                    break;
                }
            }
        }
        found
    }

    /// Goes from a point toward another one along an edge or through one triangle, whose opposite edge it divides, and returns where it arrives, which is always closer to the goal.
    fn step(&mut self, from: u32, to: u32, line: &Line) -> Option<u32> {
        let (start, goal) = (self.at(from), self.at(to));
        let (whole, ahead) = (start.distance(goal), (goal - start).normalize_or_zero());
        let around = self.around(from);
        let ends = |web: &Web, (f, i): (u32, usize)| [1, 2].map(|k| web.facets[f as usize].corners[(i + k) % 3]);
        let mut passed: Option<(f64, u32)> = None;
        for point in around.iter().flat_map(|f| ends(self, *f)) {
            if point == to {
                return Some(to);
            }
            let away = self.at(point) - start;
            let way = away.dot(ahead);
            if way > 0.0 && way < whole && self.at(point).distance(goal) < whole && away.perp_dot(ahead).abs() < NEAR && passed.is_none_or(|(least, _)| way < least) {
                passed = Some((way, point));
            }
        }
        if let Some((_, point)) = passed {
            return Some(point);
        }
        for (f, i) in around {
            let [right, left] = ends(self, (f, i)).map(|p| self.at(p));
            // Distances from the line, positive to the left.
            let (a, b) = ((right - start).perp_dot(ahead), (left - start).perp_dot(ahead));
            let share = a / (a - b);
            let meeting = right.lerp(left, share);
            if a < 0.0 && b > 0.0 && meeting.distance(goal) < whole {
                let edge = (i + 1) % 3;
                return (self.across[f as usize][edge] != NONE).then(|| self.split_edge(f, edge, meeting, share, line));
            }
        }
        None
    }

    /// Adds a point that belongs to a triangle. `height` is that of the triangle there.
    fn add(&mut self, p: DVec2, height: f64, line: &Line, holder: u32) -> u32 {
        /// Height above the sea below which lines with heights of their own keep them.
        const DRY: f64 = 1.0;
        let height = if height < DRY { height.max(line.height(p)) } else { height };
        self.points.push(DVec3::new(p.x, height, p.y));
        self.holders.push(holder);
        self.points.len() as u32 - 1
    }

    /// Lets a triangle know that a neighbour has been replaced by another one.
    fn replace(&mut self, facet: u32, old: u32, new: u32) {
        if facet != NONE {
            self.across[facet as usize].iter_mut().filter(|n| **n == old).for_each(|n| *n = new);
        }
    }

    fn push(&mut self, like: u32, corners: [u32; 3], across: [u32; 3]) {
        self.facets.push(Facet { corners, ..self.facets[like as usize] });
        self.across.push(across);
    }

    /// Divides an edge at a share of it, and with it the triangles on both sides.
    fn split_edge(&mut self, facet: u32, edge: usize, p: DVec2, share: f64, line: &Line) -> u32 {
        let [a, b, c] = [0, 1, 2].map(|i| self.facets[facet as usize].corners[(edge + i) % 3]);
        let [other, bc, ca] = [0, 1, 2].map(|i| self.across[facet as usize][(edge + i) % 3]);
        let height = self.points[a as usize].y + (self.points[b as usize].y - self.points[a as usize].y) * share;
        let x = self.add(p, height, line, facet);
        let half = self.facets.len() as u32;
        let opposite = if other == NONE { NONE } else { half + 1 };
        self.facets[facet as usize].corners = [a, x, c];
        self.across[facet as usize] = [other, half, ca];
        self.push(facet, [x, b, c], [opposite, bc, facet]);
        self.replace(bc, facet, half);
        self.holders[b as usize] = half;
        if other != NONE {
            let i = self.facets[other as usize].corners.iter().position(|q| *q == b).unwrap_or(0);
            let d = self.facets[other as usize].corners[(i + 2) % 3];
            let [ad, db] = [1, 2].map(|k| self.across[other as usize][(i + k) % 3]);
            self.facets[other as usize].corners = [x, a, d];
            self.across[other as usize] = [facet, ad, opposite];
            self.push(other, [b, x, d], [half, other, db]);
            self.replace(db, other, opposite);
        }
        x
    }

    /// Divides a triangle into three around a place in it.
    fn split_facet(&mut self, facet: u32, p: DVec2, line: &Line) -> u32 {
        let ([a, b, c], [ab, bc, ca]) = (self.facets[facet as usize].corners, self.across[facet as usize]);
        let places = self.corners(facet);
        let shares = [turn(places[1], places[2], p), turn(places[2], places[0], p), turn(places[0], places[1], p)];
        let height = [a, b, c].iter().zip(shares).map(|(q, s)| self.points[*q as usize].y * s).sum::<f64>() / shares.iter().sum::<f64>();
        let x = self.add(p, height, line, facet);
        let second = self.facets.len() as u32;
        let third = second + 1;
        self.facets[facet as usize].corners = [a, b, x];
        self.across[facet as usize] = [ab, second, third];
        self.push(facet, [b, c, x], [bc, third, facet]);
        self.push(facet, [c, a, x], [ca, facet, second]);
        self.replace(bc, facet, second);
        self.replace(ca, facet, third);
        self.holders[c as usize] = second;
        x
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kazakiri_terrain::noise::Dice;
    use std::collections::HashSet;

    /// Square of 16 x 16 m with cells of 1 m, whose heights rise to the east.
    fn plain() -> Web {
        let points = (0..17 * 17).map(|n| DVec3::new((n % 17) as f64, (n % 17) as f64 * 0.5 + 10.0, (n / 17) as f64)).collect();
        let cell = |i: u32, k: u32| [[k * 17 + i, (k + 1) * 17 + i, (k + 1) * 17 + i + 1], [k * 17 + i, (k + 1) * 17 + i + 1, k * 17 + i + 1]];
        let facets = (0..256).flat_map(|n| cell(n % 16, n / 16)).enumerate().map(|(i, corners)| Facet { corners, shade: 1.0, whole: i as u32 }).collect();
        Web::new(points, facets, DVec2::ZERO, DVec2::splat(16.0))
    }

    /// Fails unless the triangles fill the square exactly once and know their neighbours.
    fn check(web: &Web) {
        let areas: Vec<f64> = (0..web.facets.len() as u32).map(|f| web.corners(f)).map(|[a, b, c]| turn(a, b, c) / 2.0).collect();
        assert!(areas.iter().all(|a| *a > 0.0), "{:?}", areas.iter().copied().fold(f64::INFINITY, f64::min));
        assert!((areas.iter().sum::<f64>() - 256.0).abs() < 1e-6);
        for (f, facet) in web.facets.iter().enumerate() {
            for i in 0..3 {
                let (a, b, other) = (facet.corners[i], facet.corners[(i + 1) % 3], web.across[f][i]);
                if other == NONE {
                    let (p, q) = (web.at(a), web.at(b));
                    assert!((0..2).any(|k| p[k] == q[k] && [0.0, 16.0].contains(&p[k])), "the border runs from {p} to {q}");
                } else {
                    let c = web.facets[other as usize].corners;
                    assert!((0..3).any(|k| c[k] == b && c[(k + 1) % 3] == a && web.across[other as usize][k] == f as u32));
                }
            }
        }
    }

    /// Whether the triangles have edges along the whole of a line.
    fn follows(web: &Web, line: &Line) -> bool {
        let Some([from, to]) = line.within(web.low, web.high) else { return true };
        let edges = web.facets.iter().flat_map(|f| [0, 1, 2].map(|i| [web.at(f.corners[i]), web.at(f.corners[(i + 1) % 3])]));
        let ahead = (to - from).normalize();
        let on_line = edges.filter(|e| e.iter().all(|p| (*p - from).perp_dot(ahead).abs() < 1.5 * NEAR));
        let mut parts: Vec<[f64; 2]> = on_line.map(|e| e.map(|p| (p - from).dot(ahead))).filter(|[a, b]| a < b).collect();
        parts.sort_by(|a, b| a[0].total_cmp(&b[0]));
        let reached = parts.iter().fold(0.0, |reached, [a, b]| if *a < reached + 2.0 * NEAR { b.max(reached) } else { reached });
        reached > from.distance(to) - 2.0 * NEAR
    }

    #[test]
    fn lines_become_edges() {
        let mut dice = Dice::new(3);
        let mut place = || DVec2::new(dice.between(-6.0, 22.0) as f64, dice.between(-6.0, 22.0) as f64);
        let mut lines: Vec<Line> = (0..60).map(|_| Line::on_ground(place(), place())).collect();
        // Along edges, through corners, twice, along the border, beside the square and without a length.
        for (a, b) in [([2.0, 3.0], [9.0, 3.0]), ([1.0, 1.0], [15.0, 15.0]), ([1.0, 1.0], [15.0, 15.0]), ([0.0, 4.0], [0.0, 9.0]), ([-3.0, 20.0], [20.0, 21.0]), ([5.0, 5.0], [5.0, 5.0]), ([3.0, 3.0005], [12.0, 3.0004]), ([-1.0, -1.0], [17.0, 17.0])] {
            lines.push(Line::on_ground(a.into(), b.into()));
        }
        let mut web = plain();
        lines.iter().for_each(|l| web.cut(l));
        check(&web);
        for (i, line) in lines.iter().enumerate() {
            assert!(follows(&web, line), "line {i}: {:?}", line.ends);
        }
        // Cutting changes neither the shape of the land nor the triangles from which the parts come.
        assert!(web.points.iter().all(|p| (p.y - p.x * 0.5 - 10.0).abs() < 1e-9));
        let original = plain();
        for (f, facet) in web.facets.iter().enumerate() {
            let [a, b, c] = web.corners(f as u32);
            let whole = original.corners(facet.whole);
            assert!((0..3).all(|i| turn(whole[i], whole[(i + 1) % 3], (a + b + c) / 3.0) > -0.01));
        }
    }

    #[test]
    fn flat_triangles_keep_their_side() {
        // Lines that meet at very small angles leave triangles that are hardly wider than the distance at which points join.
        for seed in 0..60 {
            let mut dice = Dice::new(seed);
            let mut web = plain();
            for _ in 0..24 {
                let mut place = |x: f32| DVec2::new(dice.between(x - 1.0, x + 1.0) as f64, dice.between(7.97, 8.03) as f64);
                let line = Line::on_ground(place(5.0), place(11.0));
                web.cut(&line);
            }
            check(&web);
        }
    }

    #[test]
    fn lines_between_the_same_places_never_run_in_circles() {
        // Neighbouring fields have long edges that differ by anything from less than a millimetre to a few metres.
        for seed in 0..400 {
            let mut dice = Dice::new(seed);
            let mut web = plain();
            const SIZE: f64 = 100.0;
            let shift = DVec2::new(3200.0, -19_400.0);
            web.points.iter_mut().for_each(|p| *p = DVec3::new(p.x * SIZE + shift.x, p.y, p.z * SIZE + shift.y));
            (web.low, web.high) = (shift, shift + 16.0 * SIZE);
            let places: Vec<DVec2> = (0..4).map(|_| shift + DVec2::new(dice.between(400.0, 700.0) as f64, dice.between(400.0, 700.0) as f64)).collect();
            for n in 0..40 {
                let mut place = |k: usize| places[k % 4] + DVec2::from_angle(dice.between(0.0, 6.3) as f64) * 10f64.powf(dice.between(-4.0, 1.0) as f64);
                let line = Line::on_ground(place(n), place(n + 1 + n / 20));
                let before = web.points.len();
                web.cut(&line);
                let added: Vec<[u64; 2]> = web.points[before..].iter().map(|p| [p.x.to_bits(), p.z.to_bits()]).collect();
                // Only the two halves of a line that is made from both ends may meet at the same place.
                let repeated = added.len() - added.iter().collect::<HashSet<_>>().len();
                assert!(repeated <= 1, "seed {seed}: line {n} adds {repeated} points where one is already");
            }
        }
    }

    #[test]
    fn simple_shapes_need_few_triangles() {
        // A field with strips lies across the square, and the land around it keeps its triangles.
        let field = [DVec2::new(2.3, 1.1), DVec2::new(14.2, 3.4), DVec2::new(12.6, 13.9), DVec2::new(1.2, 11.4)];
        let inside = |p: DVec2| (0..4).all(|i| turn(field[(i + 1) % 4], field[i], p) > 0.0);
        let middle = [field[0].lerp(field[1], 0.5), field[3].lerp(field[2], 0.5)];
        let look = |p: DVec2, whole: u32| if !inside(p) { whole as u64 } else { 1000 + (turn(middle[0], middle[1], p) > 0.0) as u64 };
        let lines: Vec<Line> = (0..4).map(|i| Line::on_ground(field[i], field[(i + 1) % 4])).chain([Line::on_ground(middle[0], middle[1])]).collect();
        let build = |height: &dyn Fn(DVec2) -> f64| {
            let mut web = plain();
            lines.iter().for_each(|l| web.cut(l));
            web.points.iter_mut().for_each(|p| p.y = height(flat(*p)));
            web
        };
        let rough = |p: DVec2| 0.3 * (p.x * 0.9).sin() * (p.y * 0.7).cos();
        let mut counts = vec![];
        for (height, tolerance) in [(&(|p: DVec2| p.x * 0.5) as &dyn Fn(DVec2) -> f64, 0.01), (&rough, 0.2), (&rough, 0.05), (&rough, 0.01)] {
            let (before, mut web) = (build(height), build(height));
            web.simplify(tolerance, look);
            // The triangles can be cut and simplified once more.
            web.cut(&Line::on_ground(DVec2::new(-1.0, 7.7), DVec2::new(17.0, 8.9)));
            web.simplify(tolerance / 10.0, look);
            web.facets.retain(|f| f.corners[0] != NONE);
            let in_field = web.facets.iter().map(|f| f.corners.map(|c| web.at(c))).filter(|c| inside(c.iter().sum::<DVec2>() / 3.0)).count();
            counts.push(in_field);
            // The parts still fill the square, no triangle shows two looks, and the surface has moved by the tolerance at most.
            let mut area = 0.0;
            for f in &web.facets {
                let [a, b, c] = f.corners.map(|c| web.points[c as usize]);
                area += turn(flat(a), flat(b), flat(c)) / 2.0;
                let middle = (a + b + c) / 3.0;
                for corner in [a, b, c] {
                    assert_eq!(look(flat(middle), f.whole), look(flat(corner.lerp(middle, 0.02)), f.whole));
                }
            }
            assert!((area - 256.0).abs() < 1e-6);
            for p in &before.points {
                let on = |f: &&Facet| {
                    let c = f.corners.map(|c| web.at(c));
                    (0..3).all(|i| turn(c[i], c[(i + 1) % 3], flat(*p)) > -1e-6)
                };
                let f = web.facets.iter().find(on).unwrap();
                let c = f.corners.map(|c| web.points[c as usize]);
                let normal = (c[1] - c[0]).cross(c[2] - c[0]);
                let height = c[0].y - ((p.x - c[0].x) * normal.x + (p.z - c[0].z) * normal.z) / normal.y;
                assert!((height - p.y).abs() <= tolerance * 1.1 + 0.002,"{height} instead of {}", p.y);
            }
        }
        // Only the points at the edges of the land around it remain on a plane.
        assert!(counts[0] < 110 && counts[0] <= counts[1] && counts[1] < counts[2] && counts[2] < counts[3], "{counts:?}");
    }

    #[test]
    fn a_line_across_a_square_costs_two_triangles_per_edge() {
        let mut web = plain();
        web.cut(&Line::on_ground(DVec2::new(-1.0, 5.3), DVec2::new(20.0, 5.3)));
        // It crosses 17 edges of cells and 16 diagonals. Edges at the border have one triangle only.
        assert_eq!(web.facets.len(), 512 + 2 * 31 + 2);
    }

    #[test]
    fn neighbours_get_the_same_points_on_their_border() {
        let mut dice = Dice::new(9);
        let shift = DVec2::new(16.0, 0.0);
        let (mut west, mut east) = (plain(), plain());
        east.points.iter_mut().for_each(|p| p.x += shift.x);
        (east.low, east.high) = (shift, shift + 16.0);
        for _ in 0..80 {
            let place = |dice: &mut Dice| DVec2::new(dice.between(4.0, 28.0) as f64, dice.between(0.0, 16.0) as f64);
            let line = Line::on_ground(place(&mut dice), place(&mut dice));
            west.cut(&line);
            east.cut(&line);
        }
        let border = |web: &Web| -> HashSet<u64> { web.points.iter().filter(|p| p.x == 16.0).map(|p| p.z.to_bits()).collect() };
        let (a, b) = (border(&west), border(&east));
        assert!(a.len() > 40, "{}", a.len());
        assert!(a == b, "{:?}", a.symmetric_difference(&b).map(|z| f64::from_bits(*z)).collect::<Vec<_>>());
    }

    #[test]
    fn lines_above_the_water_keep_their_height() {
        let mut web = plain();
        web.points.iter_mut().for_each(|p| p.y -= 14.0);
        web.cut(&Line::above_water(DVec3::new(1.5, 2.0, 5.5), DVec3::new(14.5, 3.0, 5.5)));
        for p in web.points.iter().skip(17 * 17) {
            let (land, road) = (p.x * 0.5 - 4.0, 2.0 + (p.x - 1.5) / 13.0);
            assert!((p.y - if land < 1.0 { road.max(land) } else { land }).abs() < 1e-9, "{p}");
        }
    }
}
