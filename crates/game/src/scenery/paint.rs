//! What is painted on the land: pavements, fields, roads and their lines. It consists of flat tiles whose edges cut the triangles of the land, so that it follows the ground at every distance. Every level of squares has tiles of its own, because narrow things are drawn wider and paler in the distance.

use super::airfield;
use super::cuts::Line;
use super::facets::{Rgb, linear, mix, scaled};
use super::tiles::Square;
use bevy::platform::collections::HashMap;
use kazakiri_data::surface::{Profile, Rows};
use kazakiri_sim::glam::{DVec2, DVec3};
use kazakiri_terrain::noise::{Dice, noise};
use kazakiri_terrain::layout::{Crossing, Region, Road, RoadPoint};
use kazakiri_terrain::{Layout, Terrain};
use std::ops::RangeInclusive;

/// Width of a road in pixels below which it is drawn wider.
const ROAD_PIXELS: f64 = 1.5;
/// Width of a field or a yard in pixels below which it is left out.
const PATCH_PIXELS: f64 = 2.0;
/// Width of a strip in pixels below which it is joined to its neighbour.
const STRIP_PIXELS: f64 = 6.0;
/// Share of the drawn width below which something narrow is left out.
const FAINTEST: f64 = 0.15;
/// Cells per side of a square in which its tiles are looked up.
const CELLS: usize = 32;
/// Widest strips of a field in metres.
const WIDEST: f64 = 80.0;

/// Size on the map of a pixel at the greatest distance at which squares of a level are shown, for pictures of usual height.
pub fn pixel(level: i32) -> f64 {
    Square::reach(level) / 900.0
}

/// Width at which something narrow is drawn, and the share of its color that is left. Its weight in the picture falls more slowly than its true size.
pub fn widened(width: f64, least: f64) -> Option<(f64, f32)> {
    let drawn = width.max(least);
    (width / drawn > FAINTEST).then(|| (drawn, (width / drawn).sqrt() as f32))
}

fn flat(p: DVec3) -> DVec2 {
    DVec2::new(p.x, p.z)
}

/// Piece of ground with one color.
pub struct Tile {
    /// Corners in order around it.
    outline: Vec<DVec2>,
    low: DVec2,
    high: DVec2,
    color: Rgb,
    /// Share of the color from 0 to 1. The rest shows what lies below.
    strength: f32,
    /// Edges that cut the ground.
    lines: Vec<Line>,
    strips: Option<Strips>,
    /// Index of the cover that it shows, on which later covers lie.
    cover: Option<usize>,
    /// Number that it shares with the tiles that continue it, or 0 if it is alone.
    name: u64,
}

impl Tile {
    fn new(outline: Vec<DVec2>, color: Rgb, strength: f32, lines: Vec<Line>) -> Tile {
        let (low, high) = outline.iter().fold((DVec2::INFINITY, DVec2::NEG_INFINITY), |(low, high), p| (low.min(*p), high.max(*p)));
        Tile { outline, low, high, color, strength, lines, strips: None, cover: None, name: 0 }
    }

    /// Part of a road that looks like all its parts with the same number.
    fn named(self, road: usize, part: usize) -> Tile {
        Tile { name: 1 << 63 | (road as u64) << 32 | part as u64, ..self }
    }

    /// The tile with further lines, which may lie beside it.
    fn with(mut self, lines: Vec<Line>) -> Tile {
        for p in lines.iter().flat_map(|l| l.ends) {
            (self.low, self.high) = (self.low.min(p), self.high.max(p));
        }
        self.lines.extend(lines);
        self
    }

    /// Tile that cuts the ground along its whole outline.
    pub fn closed(outline: Vec<DVec2>, color: Rgb, strength: f32) -> Tile {
        let lines = (0..outline.len()).map(|i| Line::on_ground(outline[i], outline[(i + 1) % outline.len()])).collect();
        Tile::new(outline, color, strength, lines)
    }

    /// Part of a road between two shares of a piece and two distances from its middle. Its ends cut the ground where nothing continues it.
    fn on_road(road: &Road, piece: usize, along: [f64; 2], across: [f64; 2], ends: [bool; 2], color: Rgb, strength: f32) -> Tile {
        let [a, b, c, d] = road.strip(piece, across[0], across[1]);
        let [left, right] = [(a, b), (d, c)].map(|(from, to)| along.map(|share| from.lerp(to, share)));
        let mut lines = vec![Line::above_water(left[0], left[1]), Line::above_water(right[0], right[1])];
        lines.extend([0, 1].into_iter().filter(|i| ends[*i]).map(|i| Line::above_water(left[i], right[i])));
        Tile::new([left[0], left[1], right[1], right[0]].map(flat).to_vec(), color, strength, lines)
    }

    fn contains(&self, p: DVec2) -> bool {
        if p.cmplt(self.low).any() || p.cmpgt(self.high).any() {
            return false;
        }
        let edges = (0..self.outline.len()).map(|i| (self.outline[i], self.outline[(i + 1) % self.outline.len()]));
        edges.filter(|(a, b)| (a.y > p.y) != (b.y > p.y) && p.x < a.x + (b.x - a.x) * (p.y - a.y) / (b.y - a.y)).count() % 2 == 1
    }

    /// Smallest distance between two parallel lines that enclose it.
    fn narrowest(&self) -> f64 {
        let count = self.outline.len();
        let width = |i: usize| {
            let (a, ahead) = (self.outline[i], (self.outline[(i + 1) % count] - self.outline[i]).normalize_or_zero());
            self.outline.iter().map(|p| ahead.perp_dot(*p - a).abs()).fold(0.0, f64::max)
        };
        (0..count).map(width).fold(f64::INFINITY, f64::min)
    }
}

/// Strips of a field. Coarse levels show pairs, or pairs of pairs, with their mean brightness.
struct Strips {
    origin: DVec2,
    /// Direction from strip to strip.
    across: DVec2,
    width: f64,
    /// Times that strips are joined in pairs.
    joined: u32,
    contrast: f32,
    seed: i64,
}

impl Strips {
    /// Strips in a direction that begin at the side of an outline, none of which is narrower than the given width.
    fn new(rows: &Rows, outline: &[DVec2], along: DVec2, least: f64) -> Option<Strips> {
        let across = along.perp();
        let origin = *outline.iter().min_by(|a, b| a.dot(across).total_cmp(&b.dot(across)))?;
        let joined = (least.min(4.0 * WIDEST) / *rows.width).log2().ceil().max(0.0) as u32;
        let strips = Strips { origin, across, width: *rows.width, joined, contrast: rows.contrast as f32, seed: (origin.x * 8.0) as i64 ^ ((origin.y * 8.0) as i64) << 20 };
        (strips.spacing() <= WIDEST && strips.spacing() < strips.depth(outline)).then_some(strips)
    }

    fn spacing(&self) -> f64 {
        self.width * 2f64.powi(self.joined as i32)
    }

    /// Extent of an outline from strip to strip.
    fn depth(&self, outline: &[DVec2]) -> f64 {
        outline.iter().map(|p| (*p - self.origin).dot(self.across)).fold(0.0, f64::max)
    }

    /// Lines between the strips within an outline.
    fn lines(&self, outline: &[DVec2]) -> impl Iterator<Item = Line> + use<> {
        let (origin, across, spacing, outline) = (self.origin, self.across, self.spacing(), outline.to_vec());
        let count = (self.depth(&outline) / spacing).ceil() as i32;
        (1..count).flat_map(move |i| {
            let away = |p: DVec2| (p - origin).dot(across) - i as f64 * spacing;
            let edges = (0..outline.len()).map(|k| (outline[k], outline[(k + 1) % outline.len()]));
            let mut meets: Vec<DVec2> = edges.filter(|(a, b)| (away(*a) > 0.0) != (away(*b) > 0.0)).map(|(a, b)| a.lerp(b, away(a) / (away(a) - away(b)))).collect();
            meets.sort_by(|a, b| a.dot(across.perp()).total_cmp(&b.dot(across.perp())));
            meets.as_chunks::<2>().0.iter().map(|[a, b]| Line::on_ground(*a, *b)).collect::<Vec<_>>()
        })
    }

    /// Number of the visible strip at a place.
    fn number(&self, p: DVec2) -> i64 {
        ((p - self.origin).dot(self.across) / self.spacing()).floor() as i64
    }

    /// Brightness relative to that of the field.
    fn brightness(&self, p: DVec2) -> f32 {
        let number = self.number(p) << self.joined;
        let steps = (WIDEST / self.width).log2() as u32;
        let part = |step: u32| {
            let n = number >> step;
            // Neighbouring strips always differ, and wider ones by chance.
            if step == 0 { if n % 2 == 0 { 0.5 } else { -0.5 } } else { Dice::at(n, self.seed, step as u64).between(-0.3, 0.3) }
        };
        1.0 + self.contrast * (self.joined..=steps).map(part).sum::<f32>()
    }
}

/// Road as it is drawn at a level.
struct Drawn {
    /// With fewer points in the distance.
    road: Road,
    half: f64,
    /// Width of the visible shoulder.
    shoulder: f64,
    strength: f32,
    color: Rgb,
    shoulder_color: Rgb,
}

impl Drawn {
    fn new(road: &Road, profile: &Profile, level: i32) -> Option<Drawn> {
        let (width, strength) = widened(2.0 * road.half, pixel(level) * ROAD_PIXELS)?;
        let mut road = road.clone();
        if level > 0 {
            let kept = thinned(&road.points, pixel(level) / 2.0);
            road.points = kept;
        }
        let shoulder = if road.shoulder > pixel(level) / 2.0 { road.shoulder } else { 0.0 };
        let color = linear(road.color);
        Some(Drawn { half: width / 2.0, shoulder, strength, color, shoulder_color: profile.shoulder_color.map_or(color, linear), road })
    }

    /// Tiles between two distances from the middle over the whole length.
    fn strip(&self, across: [f64; 2], color: Rgb) -> impl Iterator<Item = Tile> + '_ {
        let last = self.road.points.len() - 2;
        (0..=last).map(move |i| Tile::on_road(&self.road, i, [0.0, 1.0], across, [i == 0, i == last], color, self.strength))
    }

    /// Folds along the banks beside every piece, where the road cuts or fills the ground deeply enough to be seen.
    fn banks(&self, terrain: &Terrain) -> Vec<Vec<Line>> {
        /// Shares of the width of a bank at which its slope changes most, and its end.
        const FOLDS: [f64; 3] = [0.25, 0.75, 1.0];
        const SEEN: f64 = 0.8;
        let edge = self.road.half + self.road.shoulder;
        let at = |p: &RoadPoint, offset: f64| flat(p.at) + p.right * offset;
        // Height of the bank on a side of a point.
        let change = |p: &RoadPoint, side: f64| {
            let natural = at(p, side * (edge + Road::bank(f64::INFINITY)));
            terrain.ground(natural.x, natural.y) - p.at.y
        };
        let changes: Vec<[f64; 2]> = self.road.points.iter().map(|p| [-1.0, 1.0].map(|side| change(p, side))).collect();
        let lines = |i: usize, k: usize, side: f64| {
            let (ends, [a, b]) = ([&self.road.points[i], &self.road.points[i + 1]], [changes[i][k], changes[i + 1][k]]);
            let folds = FOLDS.iter().filter(move |_| a.abs().max(b.abs()) > SEEN);
            folds.map(move |fold| Line::on_ground(at(ends[0], side * (edge + fold * Road::bank(a))), at(ends[1], side * (edge + fold * Road::bank(b)))))
        };
        (0..changes.len() - 1).map(|i| lines(i, 0, -1.0).chain(lines(i, 1, 1.0)).collect()).collect()
    }

    /// Tiles of a painted line between two ways and two distances from the middle.
    fn stripe(&self, [from, to]: [f64; 2], across: [f64; 2], color: Rgb, strength: f32) -> impl Iterator<Item = Tile> + '_ {
        let points = &self.road.points;
        let first = points.partition_point(|p| p.way <= from).clamp(1, points.len() - 1) - 1;
        points.windows(2).enumerate().skip(first).take_while(move |(_, w)| w[0].way < to).map(move |(i, w)| {
            let share = |way: f64| ((way - w[0].way) / (w[1].way - w[0].way).max(1e-9)).clamp(0.0, 1.0);
            let ends = [from >= w[0].way || i == 0, to <= w[1].way];
            Tile::on_road(&self.road, i, [share(from), share(to)], across, ends, color, strength)
        })
    }

    /// Point of the road at a way and a distance from the middle.
    fn beside(&self, way: f64, offset: f64) -> DVec2 {
        let points = &self.road.points;
        let piece = points.partition_point(|p| p.way <= way).clamp(1, points.len() - 1) - 1;
        let share = ((way - points[piece].way) / (points[piece + 1].way - points[piece].way).max(1e-9)).clamp(0.0, 1.0);
        let [a, b, ..] = self.road.strip(piece, offset, offset);
        flat(a.lerp(b, share))
    }

    fn length(&self) -> f64 {
        self.road.length()
    }
}

/// Points of a line without those that lie closer than a distance to the straight lines between the others.
fn thinned(points: &[RoadPoint], tolerance: f64) -> Vec<RoadPoint> {
    let (first, last) = (points[0], points[points.len() - 1]);
    let (from, line) = (flat(first.at), flat(last.at) - flat(first.at));
    let away = |p: &RoadPoint| {
        let to = flat(p.at) - from;
        (to - line * (to.dot(line) / line.length_squared().max(1e-9)).clamp(0.0, 1.0)).length()
    };
    let farthest = (1..points.len() - 1).max_by(|a, b| away(&points[*a]).total_cmp(&away(&points[*b])));
    match farthest.filter(|i| away(&points[*i]) > tolerance) {
        Some(i) => {
            let mut kept = thinned(&points[..=i], tolerance);
            kept.pop();
            kept.extend(thinned(&points[i..], tolerance));
            kept
        }
        None => vec![first, last],
    }
}

/// Rounded corner between two roads, as the point where their edges meet and an arc from one edge to the other.
struct Corner {
    /// Index of the road whose surface fills it.
    road: usize,
    inner: DVec2,
    arc: Vec<DVec2>,
}

impl Corner {
    fn tile(self, color: Rgb, strength: f32) -> Tile {
        let lines = self.arc.windows(2).map(|w| Line::on_ground(w[0], w[1])).collect();
        Tile::new([vec![self.inner], self.arc].concat(), color, strength, lines)
    }
}

/// Corners of a crossing between the edges at a given distance beside the edges of the roads.
fn corners(crossing: &Crossing, drawn: &[Option<Drawn>], beside: impl Fn(&Drawn) -> f64) -> Vec<Corner> {
    /// Parts of the arc.
    const PARTS: usize = 4;
    /// Range of angles in radians between two roads that have a rounded corner.
    const ANGLES: RangeInclusive<f64> = 0.45..=2.7;
    let center = flat(crossing.at);
    let mut arms: Vec<_> = crossing.arms.iter().filter_map(|a| drawn[a.road].as_ref().map(|d| (a, d))).collect();
    arms.sort_by(|a, b| a.0.away.to_angle().total_cmp(&b.0.away.to_angle()));
    let mut found = vec![];
    for i in 0..arms.len() {
        let ((a, first), (b, second)) = (arms[i], arms[(i + 1) % arms.len()]);
        let (sin, cos) = (a.away.perp_dot(b.away), a.away.dot(b.away));
        if !ANGLES.contains(&sin.atan2(cos)) {
            continue;
        }
        let (wide, narrow) = (first.half.max(second.half), first.half.min(second.half));
        let (own, other) = (first.half + beside(first), second.half + beside(second));
        let round = 1.0 + narrow + 0.25 * wide;
        // Ways from the middle of the crossing to the place where both edges meet.
        let (on_first, on_second) = ((other + own * cos) / sin, (own + other * cos) / sin);
        let edge = |arm: &kazakiri_terrain::layout::Arm, road: &Drawn, way: f64, side: f64| {
            let onward = (road.beside(arm.way + 1.0, 0.0) - road.beside(arm.way - 1.0, 0.0)).dot(arm.away).signum();
            road.beside(arm.way + way * onward, side * onward)
        };
        let (from, to) = (edge(a, first, on_first + round, own), edge(b, second, on_second + round, -other));
        let meeting = center + a.away * on_first + a.away.perp() * own;
        let arc = (0..=PARTS).map(|k| k as f64 / PARTS as f64).map(|s| from.lerp(meeting, s).lerp(meeting.lerp(to, s), s)).collect();
        // Roads bend a little, so that the inner corner lies on both of them.
        found.push(Corner { road: a.road.min(b.road), inner: meeting.lerp(center, 0.3), arc });
    }
    found
}

/// Parts of a road, as the beginning and the end of their ways, on which a line at a distance from its middle is painted. Lines end where another road joins, but those near the middle of the widest road continue.
fn painted(crossings: &[Crossing], drawn: &[Option<Drawn>], road: usize, own: &Drawn, offset: f64) -> Vec<[f64; 2]> {
    /// Way to both sides of a crossing in which other roads are searched, and the distance between two looks.
    const REACH: f64 = 40.0;
    const LOOK: f64 = 0.5;
    /// Width of the rounded corners of a road that joins.
    const MOUTH: f64 = 2.0;
    let mut covered: Vec<[f64; 2]> = vec![];
    for crossing in crossings {
        let Some(way) = crossing.arms.iter().find(|a| a.road == road).map(|a| a.way) else { continue };
        // Of equally wide roads, the one that continues beyond the crossing comes before one that ends there.
        let order = |r: usize| (drawn[r].as_ref().map_or(0.0, |d| d.half), crossing.arms.iter().filter(|a| a.road == r).count(), r);
        let taken = |p: DVec2| {
            crossing.arms.iter().filter(|a| a.road != road).any(|a| {
                let Some(other) = &drawn[a.road] else { return false };
                let (to, wider) = (p - flat(crossing.at), order(a.road) > order(road));
                (wider || offset.abs() > own.half / 2.0) && to.dot(a.away) >= 0.0 && to.perp_dot(a.away).abs() < other.half + if wider { other.shoulder } else { MOUTH }
            })
        };
        let looks = (0..=(2.0 * REACH / LOOK) as usize).map(|i| way - REACH + i as f64 * LOOK);
        for way in looks.filter(|w| (0.0..=own.length()).contains(w) && taken(own.beside(*w, offset))) {
            match covered.last_mut() {
                Some(last) if way - last[1] < 1.1 * LOOK && way >= last[0] => last[1] = way + LOOK / 2.0,
                _ => covered.push([way - LOOK / 2.0, way + LOOK / 2.0]),
            }
        }
    }
    covered.sort_by(|a, b| a[0].total_cmp(&b[0]));
    let mut free = vec![];
    let mut from = 0.0;
    for [start, end] in covered {
        if start > from {
            free.push([from, start]);
        }
        from = end.max(from);
    }
    free.push([from, own.length()]);
    free.retain(|[from, to]| to - from > 0.1);
    free
}

/// Everything that is painted at one level, from the lowest to the topmost.
#[derive(Default)]
struct Plan {
    tiles: Vec<Tile>,
    /// Tiles that touch a square.
    squares: HashMap<[i32; 2], Vec<u32>>,
}

impl Plan {
    fn new(terrain: &Terrain, level: i32) -> Plan {
        let layout = terrain.layout();
        let mut tiles: Vec<Tile> = areas(layout, level).collect();
        tiles.extend(terrain.strips.iter().flat_map(|s| airfield::tiles(s, pixel(level))));
        roads(terrain, level, &mut tiles);
        tiles.iter_mut().enumerate().filter(|(_, t)| t.name == 0).for_each(|(i, t)| t.name = i as u64 + 1);
        let mut squares: HashMap<[i32; 2], Vec<u32>> = HashMap::default();
        for (i, tile) in tiles.iter().enumerate() {
            let [low, high] = [tile.low, tile.high].map(|p| Square::at(level, p));
            for (x, z) in (low.x..=high.x).flat_map(|x| (low.z..=high.z).map(move |z| (x, z))) {
                squares.entry([x, z]).or_default().push(i as u32);
            }
        }
        Plan { tiles, squares }
    }
}

/// Covers with a sharp edge and patches.
fn areas(layout: &Layout, level: i32) -> impl Iterator<Item = Tile> + '_ {
    let round = move |center: DVec2, radius: f64| {
        let count = (radius / pixel(level)).sqrt().mul_add(3.2, 8.0) as usize;
        (0..count).map(|i| center + DVec2::from_angle(i as f64 / count as f64 * std::f64::consts::TAU) * radius).collect()
    };
    let sharp = layout.covers.iter().enumerate().filter(|(_, c)| c.fade == 0.0).map(move |(i, c)| {
        let outline: Vec<DVec2> = match &c.region {
            Region::Circle { center, radius } => round(*center, *radius),
            Region::Outline(corners) => corners.clone(),
        };
        (c.surface, c.along, Tile { cover: Some(i), ..Tile::closed(outline, linear(c.color), 1.0) })
    });
    let patches = layout.patches.iter().map(|p| (p.surface, p.along, Tile::closed(p.outline.clone(), linear(p.color), 1.0)));
    // Fields of the coarse levels are too small in the picture for strips.
    let least = if level > 0 { f64::INFINITY } else { pixel(level) * STRIP_PIXELS };
    sharp.chain(patches).filter(move |(.., t)| t.narrowest() > pixel(level) * PATCH_PIXELS).map(move |(surface, along, tile)| {
        let strips = layout.surfaces[surface].value.rows.as_ref().and_then(|r| Strips::new(r, &tile.outline, along, least));
        Tile { strips, ..tile }
    })
}

/// Adds the roads: all shoulders first, then the carriageways from the narrowest to the widest, and the lines on them.
fn roads(terrain: &Terrain, level: i32, tiles: &mut Vec<Tile>) {
    let layout = terrain.layout();
    let profile = |r: &Road| layout.surfaces[r.surface].value.road.as_ref();
    let drawn: Vec<Option<Drawn>> = layout.roads.iter().map(|r| profile(r).and_then(|p| Drawn::new(r, p, level))).collect();
    // Rounded corners are smaller than a pixel in the distance.
    let crossings: &[Crossing] = if pixel(level) < 2.0 { &layout.crossings } else { &[] };
    let rounded = |beside: fn(&Drawn) -> f64, color: fn(&Drawn) -> Rgb| {
        let mut all: Vec<Vec<Tile>> = drawn.iter().map(|_| vec![]).collect();
        for corner in crossings.iter().flat_map(|c| corners(c, &drawn, beside)) {
            if let Some(d) = &drawn[corner.road] {
                all[corner.road].push(corner.tile(color(d), d.strength));
            }
        }
        all
    };
    let (shoulders, carriageways) = (rounded(|d| d.shoulder, |d| d.shoulder_color), rounded(|_| 0.0, |d| d.color));
    for (i, (d, corners)) in drawn.iter().zip(shoulders).enumerate() {
        if let Some(d) = d.as_ref().filter(|d| d.shoulder > 0.0) {
            tiles.extend(d.strip([-d.half - d.shoulder, d.half + d.shoulder], d.shoulder_color).chain(corners).map(|t| t.named(i, 0)));
        }
    }
    for (i, (d, corners)) in drawn.iter().zip(carriageways).enumerate() {
        let Some(d) = d else { continue };
        // The coarser levels do not show the banks.
        let banks = if level <= 0 { d.banks(terrain) } else { vec![] };
        let parts = d.strip([-d.half, d.half], d.color).zip(banks.into_iter().chain(std::iter::repeat(vec![]))).map(|(tile, lines)| tile.with(lines));
        tiles.extend(parts.chain(corners).map(|t| t.named(i, 1)));
    }
    for (i, d) in drawn.iter().enumerate() {
        let Some(d) = d else { continue };
        for (n, stripe) in profile(&d.road).iter().flat_map(|p| p.marks.values()).enumerate() {
            let Some((width, strength)) = widened(*stripe.width, pixel(level)).filter(|(width, _)| *width < d.half) else { continue };
            let color = linear(stripe.color);
            // Broken lines whose parts are too short to be seen are pale instead.
            let broken = stripe.broken.map(|b| b.map(|l| *l));
            let (broken, strength) = match broken {
                Some([part, gap]) if part < 2.0 * pixel(level) => (None, strength * (part / (part + gap)) as f32),
                _ => (broken, strength),
            };
            for [from, to] in painted(&layout.crossings, &drawn, i, d, *stripe.offset) {
                let parts: Vec<[f64; 2]> = match broken {
                    Some([part, gap]) => {
                        let period = part + gap;
                        let numbers = (from / period).floor() as usize..(to / period).ceil() as usize;
                        numbers.map(|n| n as f64 * period).map(|start| [start.max(from), (start + part).min(to)]).filter(|[a, b]| b - a > 0.1).collect()
                    }
                    None => vec![[from, to]],
                };
                let across = [*stripe.offset - width / 2.0, *stripe.offset + width / 2.0];
                tiles.extend(parts.into_iter().flat_map(|part| d.stripe(part, across, color, strength * d.strength)).map(|t| t.named(i, 2 + n)));
            }
        }
    }
}

/// Everything that is painted on a map.
pub struct Paint {
    first: i32,
    /// From the finest to the coarsest level.
    plans: Vec<Plan>,
}

impl Paint {
    pub fn new(terrain: &Terrain, levels: RangeInclusive<i32>) -> Paint {
        Paint { first: *levels.start(), plans: levels.map(|level| Plan::new(terrain, level)).collect() }
    }

    /// What is painted in a square.
    pub fn on(&self, square: Square) -> Canvas<'_> {
        let plan = &self.plans[(square.level - self.first) as usize];
        let own = plan.squares.get(&[square.x, square.z]).map_or(&[][..], |t| t);
        let mut cells = vec![vec![]; if own.is_empty() { 0 } else { CELLS * CELLS }];
        let cell = |p: DVec2| ((p - square.corner()) / square.side() * CELLS as f64).floor().clamp(DVec2::ZERO, DVec2::splat(CELLS as f64 - 1.0)).as_usizevec2();
        for i in own {
            let tile = &plan.tiles[*i as usize];
            let (low, high) = (cell(tile.low), cell(tile.high));
            (low.y..=high.y).for_each(|k| (low.x..=high.x).for_each(|x| cells[k * CELLS + x].push(*i)));
        }
        Canvas { plan, square, own, cells }
    }
}

/// Tiles of a square.
pub struct Canvas<'a> {
    plan: &'a Plan,
    square: Square,
    own: &'a [u32],
    /// Tiles that touch the cells of the square, row by row.
    cells: Vec<Vec<u32>>,
}

/// What a place shows.
pub enum Look {
    /// The land as it grows.
    Wild,
    Painted(Rgb),
}

/// What grows at a place.
pub enum Plants {
    /// Nothing on roads, squares and yards.
    Nothing,
    /// Stalks in the color of a worked field.
    Crop(Rgb),
    /// What the land has.
    Wild,
}

impl Canvas<'_> {
    pub fn is_empty(&self) -> bool {
        self.own.is_empty()
    }

    /// Edges of the tiles, along which the ground is cut.
    pub fn outlines(&self) -> impl Iterator<Item = Line> + '_ {
        self.own.iter().flat_map(|i| self.plan.tiles[*i as usize].lines.iter().copied())
    }

    /// Lines between the strips of fields.
    pub fn strips(&self) -> impl Iterator<Item = Line> + '_ {
        let tiles = self.own.iter().map(|i| &self.plan.tiles[*i as usize]);
        tiles.flat_map(|t| t.strips.iter().flat_map(|s| s.lines(&t.outline)))
    }

    /// Tiles at a place from the topmost to the lowest.
    fn at(&self, p: DVec2) -> impl Iterator<Item = &Tile> {
        let cell = ((p - self.square.corner()) / self.square.side() * CELLS as f64).floor().clamp(DVec2::ZERO, DVec2::splat(CELLS as f64 - 1.0)).as_usizevec2();
        self.cells.get(cell.y * CELLS + cell.x).into_iter().flatten().rev().map(|i| &self.plan.tiles[*i as usize]).filter(move |t| t.contains(p))
    }

    /// What grows at a place.
    pub fn plants(&self, p: DVec2) -> Plants {
        match self.at(p).next() {
            None => Plants::Wild,
            Some(tile) => tile.strips.as_ref().map_or(Plants::Nothing, |s| Plants::Crop(scaled(tile.color, s.brightness(p)))),
        }
    }

    /// Number that is the same at two places if they look alike apart from their light. The land differs from triangle to triangle, whose index is given, and fields differ from strip to strip if that is wanted.
    pub fn sight(&self, p: DVec2, triangle: u32, strips: bool) -> u64 {
        let join = |all: u64, more: u64| (all ^ more).wrapping_mul(0x9E37_79B9_7F4A_7C15).rotate_left(23);
        let mut all = 0;
        for tile in self.at(p) {
            all = join(join(all, tile.name), tile.strips.as_ref().filter(|_| strips).map_or(0, |s| s.number(p) as u64));
            if tile.strength >= 1.0 {
                return all;
            }
        }
        join(join(all, u64::MAX), triangle as u64)
    }

    /// Look of the ground around a place. `below` gives the color of the ground under pale tiles, or puts the covers after the given one on a color.
    pub fn look(&self, p: DVec2, below: impl Fn(Option<(Rgb, usize)>) -> Rgb) -> Look {
        /// Size of the spots in which painted ground differs in brightness, and the greatest difference.
        const SPOTS: f64 = 35.0;
        const DIFFERENCE: f32 = 0.09;
        let mut pale: Vec<(Rgb, f32)> = vec![];
        let mut ground = None;
        let light = 1.0 + (noise(p / SPOTS) as f32 - 0.5) * DIFFERENCE;
        for tile in self.at(p) {
            let color = scaled(tile.color, light * tile.strips.as_ref().map_or(1.0, |s| s.brightness(p)));
            if tile.strength < 1.0 {
                pale.push((color, tile.strength));
                continue;
            }
            ground = Some(tile.cover.map_or(color, |i| below(Some((color, i)))));
            break;
        }
        match ground.or_else(|| (!pale.is_empty()).then(|| below(None))) {
            Some(ground) => Look::Painted(pale.iter().rev().fold(ground, |under, (color, strength)| mix(under, *color, *strength))),
            None => Look::Wild,
        }
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use kazakiri_data::{Id, Map};
    use kazakiri_testing::entry;

    fn grounds() -> Terrain {
        let library = kazakiri_testing::library();
        Terrain::new(&library.maps[&"test:grounds".into()], &library).unwrap()
    }

    /// Level land that is full of fields with strips, with two roads that have three lines each and meet a narrow one.
    pub fn farmland() -> Terrain {
        let mut library = kazakiri_testing::library();
        let lined = "name = 'Lined'\ncolors = ['#57585b']\n[road]\nwidth = '8m'\nshoulder = '1.3m'\nshoulder_color = '#8a8060'\n[road.marks]\nmiddle = { width = '0.18m', color = '#ffffff', broken = ['3.4m', '5.6m'] }\nright = { offset = '3.7m', width = '0.15m', color = '#ffffff' }\nleft = { offset = '-3.7m', width = '0.15m', color = '#ffffff' }";
        library.surfaces.insert("test:lined".into(), entry(lined));
        for (name, color) in [("wheat", "#a89970"), ("plowed", "#7f6c5b")] {
            library.surfaces.insert(Id(format!("test:{name}")), entry(&format!("name = '{name}'\ncolors = ['{color}']\nrows = {{ width = '3m' }}")));
        }
        let field = |i: i32, k: i32| {
            let (x, y, name) = (i * 90, k * 170, if (i + k) % 2 == 0 { "wheat" } else { "plowed" });
            format!("f_{}_{} = {{ surface = 'test:{name}', outline = [[{x}, {y}], [{x}, {}], [{}, {}], [{}, {y}]] }}\n", i + 20, k + 20, y + 170, x + 90, y + 170, x + 90)
        };
        let fields: String = (-12..12).flat_map(|i| (-6..6).map(move |k| (i, k))).map(|(i, k)| field(i, k)).collect();
        library.compositions.insert("test:fields".into(), entry(&format!("name = 'Fields'\n[floors]\n{fields}")));
        let map = "name = 'Farmland'\nsize = '10km'\n[layers.land]\ntype = 'plateau'\nat = [0, 0]\nradius = '3km'\nheight = '40m'\nblend = '600m'\n[groups.fields]\ncomposition = 'test:fields'\nat = [0, 0]\nheading = '20deg'\n[roads.main]\nsurface = 'test:lined'\nthrough = [[-900, 0], [900, 0]]\n[roads.branch]\nsurface = 'test:lined'\nthrough = [[0, 0], [0, 800]]\n[roads.track]\nsurface = 'test:track'\nthrough = [[300, -500], [300, 500]]";
        Terrain::new(&entry::<Map>(map), &library).unwrap()
    }

    /// Part of a road that a tile shows: 0 for the shoulder, 1 for the carriageway, and more for lines.
    fn part(tile: &Tile) -> Option<(usize, u32)> {
        (tile.name >> 63 == 1).then_some(((tile.name >> 32 & 0x7FFF_FFFF) as usize, tile.name as u32))
    }

    #[test]
    fn roads_are_painted_where_vehicles_feel_them() {
        let t = grounds();
        let l = t.layout();
        let paint = Paint::new(&t, Square::FINEST..=0);
        let mut dice = Dice::new(12);
        let (mut on, mut beside) = (0, 0);
        for n in 0..8000 {
            // Most places lie near a road.
            let r = &l.roads[n % l.roads.len()];
            let near = r.points[(dice.roll() * r.points.len() as f32) as usize % r.points.len()].at;
            let p = flat(near) + DVec2::new(dice.between(-20.0, 20.0) as f64, dice.between(-20.0, 20.0) as f64);
            if l.crossings.iter().any(|c| flat(c.at).distance(p) < c.radius + 15.0) {
                continue;
            }
            for level in Square::FINEST..=0 {
                let canvas = paint.on(Square::at(level, p));
                let top = canvas.at(p).filter_map(part).find(|(_, part)| *part < 2);
                match l.road_at(p, 0.0) {
                    Some(there) if (there.offset.abs() - l.roads[there.road].half).abs() > 0.01 => {
                        let shoulder = there.offset.abs() > l.roads[there.road].half;
                        // Narrow shoulders are left out in the distance.
                        assert!(top == Some((there.road, !shoulder as u32)) || (shoulder && level == 0), "{top:?} instead of {there:?} at level {level}");
                        on += 1;
                    }
                    None if l.road_at(p, 0.1).is_none() => {
                        assert_eq!(top, None, "{p} at level {level}");
                        beside += 1;
                    }
                    _ => {}
                }
            }
        }
        assert!(on > 3000 && beside > 10_000, "{on} {beside}");
    }

    #[test]
    fn roads_stay_visible_at_every_level() {
        let t = grounds();
        let main = t.layout().roads.iter().position(|r| r.name == "main").unwrap();
        let levels = Square::FINEST..=4;
        let paint = Paint::new(&t, levels.clone());
        for level in levels {
            for w in t.layout().roads[main].points.windows(2) {
                let (middle, right) = (flat(w[0].at.lerp(w[1].at, 0.5)), (flat(w[1].at) - flat(w[0].at)).normalize().perp());
                // Distances from the middle on both sides within which the road is seen.
                let sides = [-1.0, 1.0].map(|side| (0..200).map(|i| i as f64 * 0.25).take_while(|away| {
                    let p = middle + right * side * *away;
                    paint.on(Square::at(level, p)).at(p).any(|t| part(t) == Some((main, 1)))
                }).count() as f64 * 0.25);
                assert!(sides[0] + sides[1] > pixel(level) * 1.2 && sides[0] + sides[1] >= 7.5, "{sides:?} at level {level}");
            }
        }
    }

    #[test]
    fn levels_have_the_same_brightness_on_average() {
        let t = farmland();
        let paint = Paint::new(&t, Square::FINEST..=2);
        // Places in a grid over many fields.
        let places: Vec<DVec2> = (0..160 * 160).map(|n| DVec2::new((n % 160) as f64 * 5.1 - 400.0, (n / 160) as f64 * 4.9 - 390.0)).collect();
        let mean = |level: i32| {
            let look = |p: &DVec2| if let Look::Painted(c) = paint.on(Square::at(level, *p)).look(*p, |_| [0.0; 3]) { c } else { panic!("nothing is painted at {p}") };
            places.iter().step_by(7).map(look).fold([0.0; 3], |sum: Rgb, c| [0, 1, 2].map(|i| sum[i] + c[i]))
        };
        let finest = mean(Square::FINEST);
        for level in Square::FINEST + 1..=2 {
            let coarse = mean(level);
            assert!((0..3).all(|i| (coarse[i] / finest[i] - 1.0).abs() < 0.02), "level {level}: {coarse:?} instead of {finest:?}");
        }
    }

    #[test]
    fn strips_differ_from_their_neighbours_and_follow_their_direction() {
        let outline = [DVec2::ZERO, DVec2::new(100.0, 0.0), DVec2::new(100.0, 40.0), DVec2::new(0.0, 40.0)];
        let rows: Rows = toml::from_str("width = '4m'\ncontrast = 0.2").unwrap();
        let strips = Strips::new(&rows, &outline, DVec2::X, 0.0).unwrap();
        let light = |x: f64, z: f64| strips.brightness(DVec2::new(x, z));
        assert!((0..9).all(|i| light(3.0, i as f64 * 4.0 + 2.0) == light(97.0, i as f64 * 4.0 + 2.0)));
        assert!((0..9).all(|i| (light(3.0, i as f64 * 4.0 + 2.0) - light(3.0, i as f64 * 4.0 + 6.0)).abs() > 0.02));
        let lines: Vec<Line> = strips.lines(&outline).collect();
        assert!(lines.len() == 9 && lines.iter().all(|l| (l.ends[0].x - l.ends[1].x).abs() > 99.9 && (l.ends[0].y - l.ends[1].y).abs() < 1e-9));
        assert!((1..10).all(|i| lines.iter().any(|l| (l.ends[0].y - i as f64 * 4.0).abs() < 1e-9)));
        // Coarse levels join pairs, until a field would be a single strip.
        assert_eq!(Strips::new(&rows, &outline, DVec2::X, 7.0).unwrap().lines(&outline).count(), 4);
        assert!(Strips::new(&rows, &outline, DVec2::X, 50.0).is_none());
        // In any other direction, they cover the whole field as well.
        let across = Strips::new(&rows, &outline, DVec2::NEG_Y, 0.0).unwrap();
        assert!(across.lines(&outline).count() == 24 && outline.iter().all(|p| (0..=25).contains(&across.number(*p))));
    }

    #[test]
    fn painted_lines_end_where_roads_join() {
        let t = farmland();
        let l = t.layout();
        let drawn: Vec<Option<Drawn>> = l.roads.iter().map(|r| Drawn::new(r, l.surfaces[r.surface].value.road.as_ref().unwrap(), Square::FINEST)).collect();
        let index = |name: &str| l.roads.iter().position(|r| r.name == name).unwrap();
        let lines = |name: &str, offset: f64| painted(&l.crossings, &drawn, index(name), drawn[index(name)].as_ref().unwrap(), offset);
        // The main road leads eastward, so that the branch to the north joins on its left, and the track crosses it.
        assert_eq!(lines("main", 0.0).len(), 1);
        assert_eq!(lines("main", 3.7).len(), 2);
        let left = lines("main", -3.7);
        assert_eq!(left.len(), 3);
        for (gap, (way, half)) in left.windows(2).map(|w| [w[0][1], w[1][0]]).zip([(900.0, 4.0), (1200.0, 2.0)]) {
            assert!(gap[0] < way - half && gap[0] > way - half - 4.0 && gap[1] > way + half && gap[1] < way + half + 4.0, "{gap:?} around {way}");
        }
        // The branch has as many lines as the main road, but gives way.
        assert!((4.0..7.0).contains(&lines("branch", 0.0)[0][0]));
    }

    #[test]
    fn corners_between_roads_are_filled() {
        let t = farmland();
        let paint = Paint::new(&t, Square::FINEST..=Square::FINEST);
        // Two metres outside of the corner between the edges of the main road and the branch.
        let painted_at = |east: f64, north: f64| {
            let p = DVec2::new(east, -north);
            paint.on(Square::at(Square::FINEST, p)).at(p).find_map(part).map(|(_, part)| part)
        };
        for side in [-1.0, 1.0] {
            assert_eq!(painted_at(side * 5.0, 5.0), Some(1));
            assert_eq!(painted_at(side * 14.0, 14.0), None);
        }
        assert_eq!(painted_at(5.0, -5.0), Some(0), "no road leads to the south");
    }

    #[test]
    fn runways_lie_on_the_grass_of_an_area() {
        let mut library = kazakiri_testing::library();
        library.surfaces.insert("test:grass".into(), kazakiri_testing::entry("name = 'Grass'\ncolors = ['#8f8a5c']\nrows = { width = '24m' }"));
        let map = "name = 'Field'\nsize = '12km'\nlayers.land = { type = 'plateau', at = [0, 0], radius = '4km', height = '30m', blend = '500m' }\nairfields.home = { name = 'Home', at = [0, 0], heading = '90deg', length = '2000m', elevation = '30m' }\nareas.grass = { cover = 'test:grass', outline = [[-1300, -250], [1300, -250], [1300, 250], [-1300, 250]] }";
        let t = Terrain::new(&kazakiri_testing::entry(map), &library).unwrap();
        let paint = Paint::new(&t, Square::FINEST..=4);
        for level in Square::FINEST..=4 {
            let green = |right: f64| {
                let p = flat(t.strips[0].place(right, 0.0));
                match paint.on(Square::at(level, p)).look(p, |on| on.map_or([0.0; 3], |(color, _)| color)) {
                    Look::Painted(c) => c[1],
                    Look::Wild => 0.0,
                }
            };
            assert!((0.01..0.08).contains(&green(12.0)) && green(-200.0) > 0.2, "level {level}: {} and {}", green(12.0), green(-200.0));
        }
    }

    #[test]
    fn runways_are_painted_with_their_marks() {
        let t = grounds();
        let paint = Paint::new(&t, Square::FINEST..=4);
        let strip = &t.strips[0];
        let light = |level: i32, right: f64, back: f64| {
            let p = flat(strip.place(right, back));
            match paint.on(Square::at(level, p)).look(p, |_| [0.2, 0.5, 0.1]) {
                Look::Painted(c) => Some(c[1]),
                Look::Wild => None,
            }
        };
        for level in Square::FINEST..=4 {
            assert!(light(level, 12.0, 0.0).is_some_and(|c| c < 0.08), "asphalt at level {level}");
            assert!(light(level, strip.half_width + 60.0, 0.0).is_some_and(|c| (0.1..0.2).contains(&c)), "taxiway at level {level}");
            assert_eq!(light(level, -strip.half_width - 30.0, 0.0), None);
        }
        // Single bars nearby, and the mean of bars and gaps in the distance.
        let end = strip.half_length - 25.0;
        assert!(light(Square::FINEST, 3.0, end).unwrap() > 0.5 && light(Square::FINEST, 4.6, end).unwrap() < 0.08);
        assert!([3.0, 4.6].iter().all(|right| (0.25..0.5).contains(&light(2, *right, end).unwrap())));
    }
}
