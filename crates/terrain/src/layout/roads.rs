//! Roads: curves through the given points, crossings where they meet, and heights that vehicles can follow.

use super::{Arm, Crossing, Road, RoadPoint, bounds, distance_to_segment, flat};
use crate::layout::grid::Grid;
use crate::noise::smooth;
use glam::{DVec2, DVec3};
use kazakiri_data::surface::Profile;
use std::collections::HashMap;

/// Width of the bank beside a road at the height of the ground, and the greatest width.
pub(super) const BANK: [f64; 2] = [6.0, 30.0];
/// Longest piece of a road, and the largest distance of a curve from the straight pieces.
const LONGEST: f64 = 24.0;
const BEND: f64 = 0.12;
/// Distance within which the end of a road is joined to another road.
const JOIN: f64 = 12.0;
/// Distance within which meeting points are one.
const SAME: f64 = 4.0;
/// Way to both sides over which the heights of the ground are averaged.
const SETTLE: f64 = 45.0;
/// Way beyond the radius of a crossing over which a road leaves its height.
const RAMP: f64 = 40.0;
/// Lowest height of a road, which stands on a dam where the ground is lower.
const DRY: f64 = 2.0;
/// Deepest water that a dam crosses.
pub(super) const DEEPEST: f64 = 20.0;

/// Road before it has a height.
#[derive(Clone)]
pub(super) struct Line {
    pub road: Road,
    pub steepest: f64,
    /// Middle line.
    pub points: Vec<DVec2>,
}

impl Line {
    pub fn new(name: String, surface: usize, color: kazakiri_data::Color, profile: &Profile, points: Vec<DVec2>) -> Line {
        let road = Road { name, surface, color, half: *profile.width / 2.0, shoulder: *profile.shoulder, points: vec![] };
        Line { road, steepest: profile.steepest.tan(), points }
    }

    /// Distance of its outer edge from the middle.
    pub fn edge(&self) -> f64 {
        self.road.half + self.road.shoulder
    }
}

/// Points of a smooth curve through the given ones, close enough together that straight pieces between them look like it.
pub(super) fn curve(through: &[DVec2]) -> Vec<DVec2> {
    let n = through.len();
    let mut out = vec![through[0]];
    for i in 0..n - 1 {
        let (b, c) = (through[i], through[i + 1]);
        // The curve leaves its ends in the direction of the first and the last piece.
        let (a, d) = (if i > 0 { through[i - 1] } else { b * 2.0 - c }, if i + 2 < n { through[i + 2] } else { c * 2.0 - b });
        // Catmull-Rom spline with knots at the roots of the distances, which has no loops.
        let knot = |p: DVec2, q: DVec2| p.distance(q).sqrt().max(1e-6);
        let t1 = knot(a, b);
        let t2 = t1 + knot(b, c);
        let t3 = t2 + knot(c, d);
        let at = |s: f64| {
            let t = t1 + (t2 - t1) * s;
            let mix = |p: DVec2, q: DVec2, from: f64, to: f64| p + (q - p) * ((t - from) / (to - from));
            let (ab, bc, cd) = (mix(a, b, 0.0, t1), mix(b, c, t1, t2), mix(c, d, t2, t3));
            mix(mix(ab, bc, 0.0, t2), mix(bc, cd, t1, t3), t1, t2)
        };
        refine(&at, (0.0, b), (1.0, c), &mut out);
    }
    out
}

/// Adds points between two shares of a curve and then its end.
fn refine(at: &impl Fn(f64) -> DVec2, from: (f64, DVec2), to: (f64, DVec2), out: &mut Vec<DVec2>) {
    let middle = (from.0 + to.0) / 2.0;
    let p = at(middle);
    let length = from.1.distance(to.1);
    if length > LONGEST || (length > 2.0 && distance_to_segment(p, from.1, to.1).0 > BEND) {
        refine(at, from, (middle, p), out);
        refine(at, (middle, p), to, out);
    } else {
        out.push(to.1);
    }
}

/// Line with the ways from its beginning, on which places are found quickly.
pub(super) struct Track {
    points: Vec<DVec2>,
    ways: Vec<f64>,
}

impl Track {
    /// Takes two or more points.
    pub fn new(points: Vec<DVec2>) -> Track {
        Track { ways: ways(&points), points }
    }

    pub fn of(road: &Road) -> Track {
        Track::new(road.points.iter().map(|p| flat(p.at)).collect())
    }

    pub fn length(&self) -> f64 {
        self.ways[self.ways.len() - 1]
    }

    /// Place at a way. Beyond its ends the line goes on straight.
    pub fn at(&self, way: f64) -> DVec2 {
        let i = self.ways.partition_point(|w| *w < way).clamp(1, self.points.len() - 1);
        self.points[i - 1].lerp(self.points[i], (way - self.ways[i - 1]) / (self.ways[i] - self.ways[i - 1]).max(1e-9))
    }

    /// Place at a way and the direction there, measured over a width.
    pub fn pose(&self, way: f64, width: f64) -> (DVec2, DVec2) {
        let (a, b) = (self.at(way - width / 2.0), self.at(way + width / 2.0));
        (a.midpoint(b), (b - a).normalize_or(DVec2::X))
    }

    /// Least distance of its points from a place.
    pub fn distance(&self, p: DVec2) -> f64 {
        self.points.iter().map(|q| q.distance(p)).fold(f64::INFINITY, f64::min)
    }
}

/// Place at which a line bends most sharply, with the radius of the bend.
pub(super) fn sharpest(points: &[DVec2]) -> Option<(DVec2, f64)> {
    /// Way to both sides over which a bend is measured.
    const REACH: f64 = 6.0;
    let track = Track::new(points.to_vec());
    let bends = track.ways.iter().filter(|way| (REACH..track.length() - REACH).contains(*way)).map(|way| {
        let (a, b, c) = (track.at(way - REACH), track.at(*way), track.at(way + REACH));
        // Radius of the circle through three points.
        let twice = (b - a).perp_dot(c - a).abs();
        (b, a.distance(b) * b.distance(c) * c.distance(a) / (2.0 * twice).max(1e-9))
    });
    bends.min_by(|a, b| a.1.total_cmp(&b.1))
}

/// Straight pieces between the given points, none of which is too long.
pub(super) fn straight(through: &[DVec2]) -> Vec<DVec2> {
    let mut out = vec![through[0]];
    for w in through.windows(2) {
        let count = (w[0].distance(w[1]) / LONGEST).ceil().max(1.0) as usize;
        out.extend((1..=count).map(|i| w[0].lerp(w[1], i as f64 / count as f64)));
    }
    out
}

/// Middle lines of all roads while their meeting points are searched.
struct Net {
    lines: Vec<Vec<DVec2>>,
    /// Limit of the grids over them.
    limit: f64,
}

impl Net {
    /// Segments of all lines with their line and number, and a grid over them.
    fn segments(&self) -> (Vec<(usize, usize)>, Grid) {
        let all: Vec<(usize, usize)> = self.lines.iter().enumerate().flat_map(|(l, line)| (0..line.len() - 1).map(move |i| (l, i))).collect();
        let boxes: Vec<(DVec2, DVec2)> = all.iter().map(|(l, i)| bounds(&self.lines[*l][*i..i + 2])).collect();
        (all, Grid::new(64.0, self.limit, &boxes))
    }

    /// Joins the ends of roads to other roads close to them.
    fn join_ends(&mut self) {
        // While ends move, they leave the grid by at most the distance over which they are joined.
        const NEAR: f64 = 2.0 * JOIN;
        let (all, grid) = self.segments();
        for l in 0..self.lines.len() {
            for end in [0, self.lines[l].len() - 1] {
                let p = self.lines[l][end];
                let near = grid.within(p - NEAR, p + NEAR).into_iter().map(|i| all[i as usize]).filter(|(other, _)| *other != l).map(|(other, i)| {
                    let (a, b) = (self.lines[other][i], self.lines[other][i + 1]);
                    let (distance, share) = distance_to_segment(p, a, b);
                    (distance, a.lerp(b, share), [self.lines[other][0], self.lines[other][self.lines[other].len() - 1]])
                });
                let Some((_, mut place, ends)) = near.min_by(|a, b| a.0.total_cmp(&b.0)).filter(|n| n.0 <= JOIN) else { continue };
                // Two ends that nearly meet become one point.
                if let Some(end) = ends.into_iter().find(|e| e.distance(place) <= JOIN) {
                    place = end;
                }
                self.lines[l][end] = place;
            }
        }
    }

    /// Places at which two roads meet.
    fn meetings(&self) -> Vec<DVec2> {
        let (all, grid) = self.segments();
        let mut found: Vec<DVec2> = vec![];
        for (n, (l, i)) in all.iter().enumerate() {
            let (a, b) = (self.lines[*l][*i], self.lines[*l][*i + 1]);
            let (low, high) = bounds(&[a, b]);
            for m in grid.within(low, high).into_iter().filter(|m| *m as usize > n) {
                let (other, k) = all[m as usize];
                // Neighbouring pieces of a road always touch.
                if other == *l && k.abs_diff(*i) < 2 {
                    continue;
                }
                let (c, d) = (self.lines[other][k], self.lines[other][k + 1]);
                let Some(place) = meet(a, b, c, d) else { continue };
                if !found.iter().any(|p| p.distance(place) < SAME) {
                    found.push(place);
                }
            }
        }
        found
    }

    /// Gives every road that passes a meeting point a point there.
    fn pin(&mut self, meetings: &[DVec2]) {
        /// Neighbouring segments of a road that pass a meeting point: the last one, and the nearest one with its distance and the share at which it is nearest.
        struct Pass {
            line: usize,
            last: usize,
            nearest: usize,
            distance: f64,
            share: f64,
        }
        let (all, grid) = self.segments();
        let mut inserts: Vec<Vec<(usize, f64, DVec2)>> = vec![vec![]; self.lines.len()];
        for place in meetings {
            let mut passes: Vec<Pass> = vec![];
            for (line, i) in grid.within(*place - SAME, *place + SAME).into_iter().map(|i| all[i as usize]) {
                let (distance, share) = distance_to_segment(*place, self.lines[line][i], self.lines[line][i + 1]);
                if distance >= SAME {
                    continue;
                }
                match passes.last_mut().filter(|p| p.line == line && p.last + 1 == i) {
                    Some(p) if distance < p.distance => (p.last, p.nearest, p.distance, p.share) = (i, i, distance, share),
                    Some(p) => p.last = i,
                    None => passes.push(Pass { line, last: i, nearest: i, distance, share }),
                }
            }
            passes.into_iter().for_each(|p| inserts[p.line].push((p.nearest, p.share, *place)));
        }
        for (line, mut inserts) in self.lines.iter_mut().zip(inserts) {
            inserts.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
            let mut points: Vec<DVec2> = vec![];
            for (i, p) in line.iter().enumerate() {
                // Points next to a meeting point would make short pieces that point anywhere.
                points.extend(Some(*p).filter(|p| inserts.iter().all(|(.., place)| place.distance(*p) > SAME)));
                points.extend(inserts.iter().filter(|(k, ..)| *k == i).map(|(.., place)| *place));
            }
            *line = points;
        }
    }
}

/// Point that two segments share.
fn meet(a: DVec2, b: DVec2, c: DVec2, d: DVec2) -> Option<DVec2> {
    let ends = [(a, c, d), (b, c, d), (c, a, b), (d, a, b)];
    if let Some((p, ..)) = ends.into_iter().find(|(p, from, to)| distance_to_segment(*p, *from, *to).0 < 1e-3) {
        return Some(p);
    }
    let (r, s) = (b - a, d - c);
    let across = r.perp_dot(s);
    if across.abs() < 1e-9 {
        return None;
    }
    let (t, u) = ((c - a).perp_dot(s) / across, (c - a).perp_dot(r) / across);
    ((0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u)).then(|| a + r * t)
}

/// Heights along a road that follow the ground as closely as its steepest slope allows.
fn settle(ways: &[f64], ground: &[f64], steepest: f64) -> Vec<f64> {
    let mean = |i: usize| {
        let (mut sum, mut weights) = (0.0, 0.0);
        let near = (0..i).rev().take_while(|k| ways[i] - ways[*k] < SETTLE).chain((i..ways.len()).take_while(|k| ways[*k] - ways[i] < SETTLE));
        for k in near {
            let weight = 1.0 - (ways[k] - ways[i]).abs() / SETTLE;
            sum += ground[k] * weight;
            weights += weight;
        }
        sum / weights
    };
    let smooth: Vec<f64> = (0..ways.len()).map(mean).collect();
    // Halfway between the highest road below and the lowest road above the ground that are not too steep.
    let (mut above, mut below) = (smooth.clone(), smooth);
    let limit = |values: &mut [f64], sign: f64| {
        for i in 1..values.len() {
            values[i] = sign * (sign * values[i]).max(sign * values[i - 1] - steepest * (ways[i] - ways[i - 1]));
        }
        for i in (0..values.len() - 1).rev() {
            values[i] = sign * (sign * values[i]).max(sign * values[i + 1] - steepest * (ways[i + 1] - ways[i]));
        }
    };
    limit(&mut above, 1.0);
    limit(&mut below, -1.0);
    above.iter().zip(&below).map(|(a, b)| (a + b) / 2.0).collect()
}

/// Ways from the beginning of a line.
fn ways(points: &[DVec2]) -> Vec<f64> {
    let mut way = 0.0;
    std::iter::once(0.0)
        .chain(points.windows(2).map(|w| {
            way += w[0].distance(w[1]);
            way
        }))
        .collect()
}

/// Directions to the right at every point, along which the edges of the pieces meet.
fn rights(points: &[DVec2]) -> Vec<DVec2> {
    let last = points.len() - 1;
    let ahead = |i: usize| (points[i + 1] - points[i]).normalize_or(DVec2::X);
    (0..=last)
        .map(|i| {
            let (a, b) = (ahead(i.max(1) - 1), ahead(i.min(last - 1)));
            let middle = (a + b).normalize_or(a).perp();
            // Hairpins would need endless corners.
            middle / middle.dot(a.perp()).max(0.3)
        })
        .collect()
}

/// Joins the ends of roads to other roads close to them. The map ends at the limit.
pub(super) fn join(lines: &mut [Line], limit: f64) {
    let mut net = Net { lines: lines.iter_mut().map(|l| std::mem::take(&mut l.points)).collect(), limit };
    net.join_ends();
    lines.iter_mut().zip(net.lines).for_each(|(line, points)| line.points = points);
}

/// Key of a place, which only equal places share.
fn key(p: DVec2) -> [u64; 2] {
    p.to_array().map(f64::to_bits)
}

/// Computes all roads. The map ends at the limit, and `ground` gives the height of the ground without roads. Returns the roads from the narrowest to the widest with their crossings, or the name of a road and what is wrong with it.
pub(super) fn build(mut lines: Vec<Line>, limit: f64, ground: impl Fn(DVec2) -> f64) -> Result<(Vec<Road>, Vec<Crossing>), (String, String)> {
    // Roads of equal width stay in the order of the map.
    lines.sort_by(|a, b| a.road.half.total_cmp(&b.road.half));
    let mut net = Net { lines: lines.iter_mut().map(|l| std::mem::take(&mut l.points)).collect(), limit };
    let meetings = net.meetings();
    net.pin(&meetings);

    let mut heights = vec![];
    for (line, points) in lines.iter().zip(&net.lines) {
        let raw: Vec<f64> = points.iter().map(|p| ground(*p)).collect();
        let deepest = (0..raw.len()).min_by(|a, b| raw[*a].total_cmp(&raw[*b])).unwrap_or(0);
        if raw[deepest] < -DEEPEST {
            let (at, depth) = (points[deepest], -raw[deepest]);
            return Err((line.road.name.clone(), format!("the road leads through the sea at [{:.0}, {:.0}], where it is {depth:.0}m deep; dams cross water of at most {DEEPEST:.0}m", at.x, 0.0 - at.y)));
        }
        let dry: Vec<f64> = raw.iter().map(|h| h.max(DRY)).collect();
        heights.push(settle(&ways(points), &dry, line.steepest));
    }

    let mut crossings = vec![];
    // Every pass of a road through a meeting point: its index and that of its point.
    let mut passes: HashMap<[u64; 2], Vec<(usize, usize)>> = meetings.iter().map(|p| (key(*p), vec![])).collect();
    let along: Vec<Vec<f64>> = net.lines.iter().map(|points| ways(points)).collect();
    for (l, points) in net.lines.iter().enumerate() {
        for (i, p) in points.iter().enumerate() {
            passes.entry(key(*p)).and_modify(|passes| passes.push((l, i)));
        }
    }
    for place in &meetings {
        let passes = &passes[&key(*place)];
        let arms: Vec<Arm> = passes
            .iter()
            .flat_map(|(l, i)| {
                let points = &net.lines[*l];
                let way = along[*l][*i];
                let sides = [i.checked_sub(1), Some(i + 1).filter(|k| *k < points.len())];
                sides.into_iter().flatten().map(move |k| Arm { road: *l, away: (points[k] - points[*i]).normalize_or(DVec2::X), way })
            })
            .collect();
        if arms.len() < 2 || passes.len() < 2 {
            continue;
        }
        let edge = |l: usize| lines[l].edge();
        let weight: f64 = passes.iter().map(|(l, _)| edge(*l)).sum();
        let height = passes.iter().map(|(l, i)| heights[*l][*i] * edge(*l)).sum::<f64>() / weight;
        let radius = passes.iter().map(|(l, _)| edge(*l)).fold(0.0, f64::max) * 1.5;
        crossings.push(Crossing { at: DVec3::new(place.x, height, place.y), radius, arms });
    }

    let mut roads = vec![];
    let mut pinned: Vec<Vec<(f64, &Crossing)>> = vec![vec![]; lines.len()];
    for crossing in &crossings {
        for arm in &crossing.arms {
            if pinned[arm.road].last().is_none_or(|(way, _)| *way != arm.way) {
                pinned[arm.road].push((arm.way, crossing));
            }
        }
    }
    for (l, ((line, points), pins)) in lines.into_iter().zip(&net.lines).zip(pinned).enumerate() {
        let (points, heights) = with_rims(points, &heights[l], &pins);
        let along = ways(&points);
        let level = |i: usize| {
            // Whatever crossing has its full share alone decides about the height.
            let (mut sum, mut weights, mut free) = (0.0, 0.0, 1.0);
            for (way, crossing) in &pins {
                let share = smooth(1.0 - ((along[i] - way).abs() - crossing.radius) / RAMP);
                let weight = share / (1.0 - share + 1e-9);
                sum += crossing.at.y * weight;
                weights += weight;
                free *= 1.0 - share;
            }
            if weights == 0.0 { heights[i] } else { heights[i] * free + sum / weights * (1.0 - free) }
        };
        let points = points.iter().zip(rights(&points)).enumerate().map(|(i, (p, right))| RoadPoint { at: DVec3::new(p.x, level(i), p.y), way: along[i], right }).collect();
        roads.push(Road { points, ..line.road });
    }
    Ok((roads, crossings))
}

/// Adds points where the road enters and leaves the level ground of crossings, which are given with their ways on the road.
fn with_rims(points: &[DVec2], heights: &[f64], pins: &[(f64, &Crossing)]) -> (Vec<DVec2>, Vec<f64>) {
    let along = ways(points);
    let rims: Vec<f64> = pins.iter().flat_map(|(way, c)| [way - c.radius, way + c.radius]).filter(|rim| along.iter().all(|way| (way - rim).abs() > 1.0)).collect();
    let mut out = (vec![], vec![]);
    for i in 0..points.len() {
        out.0.push(points[i]);
        out.1.push(heights[i]);
        let Some(end) = along.get(i + 1) else { break };
        let mut here: Vec<f64> = rims.iter().filter(|r| along[i] < **r && **r < *end).map(|r| (r - along[i]) / (end - along[i])).collect();
        here.sort_by(f64::total_cmp);
        for share in here {
            out.0.push(points[i].lerp(points[i + 1], share));
            out.1.push(heights[i] + (heights[i + 1] - heights[i]) * share);
        }
    }
    out
}

/// Rectangles of the pieces of a road with its banks.
pub(super) fn reaches(road: &Road) -> impl Iterator<Item = (DVec2, DVec2)> + '_ {
    let reach = road.half + road.shoulder + BANK[1];
    road.points.windows(2).map(move |w| {
        let (low, high) = bounds(&[flat(w[0].at), flat(w[1].at)]);
        (low - reach, high + reach)
    })
}
