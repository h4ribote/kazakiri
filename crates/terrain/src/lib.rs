//! Heights of a map and everything that lies and stands on them. Rendering, ground contact and radar horizons read the same functions; the sea surface is at zero.
//!
//! World axes: +X east, +Y up, -Z north. `x` and `z` below are world coordinates, which a `DVec2` holds as its `x` and `y`.

mod ceiling;
mod check;
pub mod layout;
pub mod line;
pub mod noise;
mod relief;
mod strip;
mod trees;

use anyhow::{Context, Result};
use ceiling::Ceilings;
use check::{At, Missing};
pub use check::{Flaw, Flaws, check};
use glam::{DVec2, DVec3};
use kazakiri_data::Library;
use kazakiri_data::map::{Layer, Map};
use kazakiri_data::pack::Entry;
use kazakiri_data::quantity::Point;
pub use layout::{Layout, in_parallel};
use noise::{layered, shift, smooth, steepest};
use relief::Relief;
use std::collections::BTreeSet;
pub use strip::Strip;
pub use trees::{Fall, Felled, Foliage, GROVE, Tree, TreeId};

/// Way beyond the edge of the map up to which things are sorted by their place.
const BEYOND: f64 = 10_000.0;
/// Highest hills of an island without its mountains.
const HILLS: f64 = 64.0;
/// Distance between coast and center, relative to the radius, at which an island has sunk to the bed of the sea.
const SHELF: f64 = 1.12;
/// Size of the largest bays and capes of an island.
const COAST: f64 = 2600.0;

/// Smallest value of a function with a single dip between two places, found by golden sections.
fn lowest(f: impl Fn(f64) -> f64, mut low: f64, mut high: f64) -> f64 {
    const RATIO: f64 = 0.618_033_988_749_895;
    let (mut a, mut b) = (high - (high - low) * RATIO, low + (high - low) * RATIO);
    let (mut fa, mut fb) = (f(a), f(b));
    for _ in 0..12 {
        if fa < fb {
            (high, b, fb) = (b, a, fa);
            a = high - (high - low) * RATIO;
            fa = f(a);
        } else {
            (low, a, fa) = (a, b, fb);
            b = low + (high - low) * RATIO;
            fb = f(b);
        }
    }
    fa.min(fb)
}

/// Slope of ordinary mountains between a line of sight and the next obstacle on it.
const STEEP: f64 = 4.0;
/// Height of obstacles that lines of sight may overlook between two samples, unless they search for the top.
const OVERLOOKED: f64 = 48.0;

/// Rectangle on the map in which a shape or a strip changes the ground.
struct Area {
    low: DVec2,
    high: DVec2,
    /// Highest slope of the ground in it.
    slope: f64,
}

impl Area {
    fn new(center: DVec2, half: DVec2) -> Area {
        Area { low: center - half, high: center + half, slope: STEEP }
    }

    fn contains(&self, p: DVec2) -> bool {
        p.x > self.low.x && p.x < self.high.x && p.y > self.low.y && p.y < self.high.y
    }

    fn distance_squared(&self, p: DVec2) -> f64 {
        (self.low - p).max(p - self.high).max(DVec2::ZERO).length_squared()
    }
}

enum Shape {
    Island { center: DVec2, radius: f64, peak: f64, shift: DVec2, roughness: f64 },
    Relief { center: DVec2, half: DVec2, low: f64, high: f64, blend: f64, relief: Relief },
    Plateau { center: DVec2, radius: f64, height: f64, blend: f64 },
}

impl Shape {
    fn new(layer: &Layer, folder: &std::path::Path) -> Result<Shape> {
        let flat = |p: Point| DVec2::from(p.xz());
        Ok(match layer {
            Layer::Island { at, radius, peak, seed, roughness } => Shape::Island { center: flat(*at), radius: **radius, peak: **peak, shift: shift(*seed), roughness: *roughness },
            Layer::Plateau { at, radius, height, blend } => Shape::Plateau { center: flat(*at), radius: **radius, height: **height, blend: **blend },
            Layer::Heightmap { file, at, size, height, blend } => {
                let half = DVec2::new(*size[0], *size[1]) / 2.0;
                let blend = blend.map_or(half.min_element() * 0.2, |b| *b);
                if !folder.join(file).is_file() {
                    return Err(Missing(format!("the file \"{}\" does not exist", folder.join(file).display())).into());
                }
                Shape::Relief { center: flat(*at), half, low: *height[0], high: *height[1], blend, relief: Relief::load(&folder.join(file)).context("file")? }
            }
        })
    }

    /// Rectangle outside of which the layer changes nothing.
    fn area(&self) -> Area {
        match self {
            Shape::Island { center, radius, roughness, .. } => Area::new(*center, DVec2::splat(radius * (SHELF + roughness / 2.0))),
            Shape::Relief { center, half, .. } => Area::new(*center, *half),
            Shape::Plateau { center, radius, blend, .. } => Area::new(*center, DVec2::splat(radius + blend)),
        }
    }

    /// Height that the layer never exceeds.
    fn top(&self) -> f64 {
        match self {
            Shape::Island { peak, .. } => HILLS + peak,
            Shape::Relief { low, high, .. } => low.max(*high),
            Shape::Plateau { height, .. } => *height,
        }
    }

    /// About the highest slope of the layer on a map whose ground lies within the given range of heights.
    fn slope(&self, range: f64) -> f64 {
        match self {
            // The noise makes mountains steep in proportion to their height, and small islands rise quickly from the coast.
            Shape::Island { radius, peak, .. } => peak / 400.0 + 1.8 * peak / radius,
            Shape::Relief { half, low, high, blend, relief, .. } => (high - low).abs() * relief.slope(*half * 2.0) + 2.2 * range / blend,
            Shape::Plateau { blend, .. } => 1.5 * range / blend,
        }
    }

    /// Way in any direction from a place on the bed of the sea within which the layer changes nothing for certain.
    fn leaves_alone(&self, p: DVec2) -> f64 {
        match self {
            Shape::Island { center, radius, roughness, shift, .. } => {
                let coast = p.distance(*center) / radius + (layered((p + *shift) / COAST, 4) - 0.5) * roughness;
                ((coast - SHELF) / (1.0 / radius + roughness * steepest(4) / COAST)).max(0.0)
            }
            Shape::Plateau { center, radius, blend, .. } => (p.distance(*center) - radius - blend).max(0.0),
            Shape::Relief { .. } => 0.0,
        }
    }

    /// Lays the layer on top of ground of the given height, at a place in its area.
    fn apply(&self, p: DVec2, height: f64) -> f64 {
        match self {
            Shape::Island { center, radius, peak, shift, roughness } => {
                let q = p + *shift;
                let coast = p.distance(*center) / radius + (layered(q / COAST, 4) - 0.5) * roughness;
                if coast >= SHELF {
                    return height;
                }
                let land = smooth((SHELF - coast) / 0.30);
                let inland = smooth((0.95 - coast) / 0.85);
                let mut hills = 26.0 + (HILLS - 26.0) * layered(q / 700.0, 4);
                if inland > 0.0 {
                    let ridge = 1.0 - (layered(q / 2100.0 + 40.0, 6) * 2.0 - 1.0).abs();
                    hills += peak * ridge.powi(3) * inland;
                }
                height + (hills - height).max(0.0) * land
            }
            Shape::Relief { center, half, low, high, blend, relief } => {
                let rim = *half - (p - *center).abs();
                let value = low + (high - low) * relief.sample((p - *center) / (*half * 2.0) + 0.5);
                height + (value - height) * smooth(rim.x / blend) * smooth(rim.y / blend)
            }
            Shape::Plateau { center, radius, height: level, blend } => height + (level - height) * smooth(1.0 - (p.distance(*center) - radius) / blend),
        }
    }
}

pub struct Terrain {
    depth: f64,
    shapes: Vec<Shape>,
    pub strips: Vec<Strip>,
    /// Where the shapes and after them the strips rise from the bed of the sea.
    areas: Vec<Area>,
    /// Where roads and level ground may change the natural ground.
    graded: Option<Area>,
    ceilings: Ceilings,
    layout: Layout,
    /// Height at which vegetation gives way to bare ground.
    tree_line: f64,
    /// Half of the side of the square that contains all land.
    pub half_size: f64,
    /// Height that no ground exceeds.
    pub top: f64,
}

impl Terrain {
    /// Computes the ground of a map with everything on it, whose definitions come from the library. The error holds the `Flaws` of the map.
    pub fn new(map: &Entry<Map>, library: &Library) -> Result<Terrain> {
        let (terrain, flaws) = Terrain::draft(map, library);
        if flaws.0.is_empty() { Ok(terrain) } else { Err(flaws.into()) }
    }

    /// Computes as much of a map as its mistakes allow, without the entries that have them.
    pub fn draft(map: &Entry<Map>, library: &Library) -> (Terrain, Flaws) {
        let folder = &map.folder;
        let (mut map, mut flaws) = ((*map.value).clone(), Flaws::default());
        if !check::values(&mut map, &mut flaws) {
            return (Terrain::sea(), flaws);
        }
        let mut shapes = vec![];
        map.layers.retain(|name, layer| {
            let shape = flaws.take(Shape::new(layer, folder).with_context(|| At("layers", name.clone())));
            let is_usable = shape.is_some();
            shapes.extend(shape);
            is_usable
        });
        let strips: Vec<Strip> = map.airfields.iter().map(|(name, a)| Strip::new(name, a)).collect();
        let depth = *map.depth;
        let top = shapes.iter().map(|s| s.top()).chain(strips.iter().map(|s| s.center.y)).fold(-depth, f64::max);
        let areas = shapes.iter().map(|s| Area { slope: s.slope(top + depth).max(STEEP), ..s.area() }).chain(strips.iter().map(|s| Area::new(DVec2::new(s.center.x, s.center.z), DVec2::splat(s.level().length() + strip::BLEND)))).collect();
        let mut terrain = Terrain { depth, shapes, strips, areas, graded: None, ceilings: Ceilings::new(*map.size / 2.0), layout: Layout::default(), tree_line: *map.ground.tree_line, half_size: *map.size / 2.0, top };
        check::terrain(&terrain, &map, &mut flaws);
        // Roads and level ground come first, because everything else stands on them.
        let course = Layout::course(&map, library, &terrain, &mut flaws);
        terrain.grade(course.grade(&terrain, &BTreeSet::new()));
        // Towns get more streets than they need, and those without houses are given up.
        let (idle, reaches) = Layout::idle_streets(&map, library, &terrain);
        if !idle.is_empty() {
            terrain.grade(course.grade(&terrain, &idle));
        }
        terrain.layout.reaches = reaches;
        let finished = Layout::furnishing(&map, library, &terrain, &mut flaws);
        let limit = terrain.limit();
        terrain.layout.furnish(finished, limit);
        (terrain, flaws)
    }

    /// Distance from the center to every side up to which things are sorted by their place. Those of the map lie within it, and what a mistake puts elsewhere counts as standing at the rim.
    pub fn limit(&self) -> f64 {
        self.half_size + BEYOND
    }

    /// Takes a layout whose roads and level places shape the ground.
    fn grade(&mut self, layout: Layout) {
        if let Some(graded) = layout.graded() {
            self.graded = Some(Area { low: graded.low, high: graded.high, slope: graded.slope.max(STEEP) });
            self.top = self.top.max(graded.top);
        }
        self.layout = layout;
    }

    /// Open sea without any land.
    pub fn sea() -> Terrain {
        Terrain { depth: 45.0, shapes: vec![], strips: vec![], areas: vec![], graded: None, ceilings: Ceilings::new(0.0), layout: Layout::default(), tree_line: f64::INFINITY, half_size: 0.0, top: -45.0 }
    }

    /// Everything that lies and stands on the ground.
    pub fn layout(&self) -> &Layout {
        &self.layout
    }

    pub fn strip(&self, name: &str) -> Option<&Strip> {
        self.strips.iter().find(|s| s.name == name)
    }

    /// Ground height, which is negative on the sea bed.
    pub fn ground(&self, x: f64, z: f64) -> f64 {
        const RIM: f64 = 40.0;
        let (p, height) = (DVec2::new(x, z), self.natural(x, z));
        if !self.graded.as_ref().is_some_and(|area| area.contains(p)) {
            return height;
        }
        let (level, share) = self.layout.grade(p, height);
        if share == 0.0 {
            return height;
        }
        // Airfields stay level.
        let free = self.strips.iter().map(|s| smooth(s.outside(x, z) / RIM)).fold(1.0, f64::min);
        height + (level - height) * share * free
    }

    /// Height of the ground without roads and level places.
    pub(crate) fn natural(&self, x: f64, z: f64) -> f64 {
        let p = DVec2::new(x, z);
        let (land, fields) = self.areas.split_at(self.shapes.len());
        let near = || self.strips.iter().zip(fields).filter(|(_, area)| area.contains(p)).map(|(strip, _)| strip);
        if let Some(strip) = near().find(|s| s.outside(x, z) == 0.0) {
            return strip.center.y;
        }
        let mut height = -self.depth;
        for (shape, _) in self.shapes.iter().zip(land).filter(|(_, area)| area.contains(p)) {
            height = shape.apply(p, height);
        }
        for strip in &self.strips {
            if height > strip.center.y {
                height = height.min(strip.ceiling(x, z));
            }
        }
        near().fold(height, |height, strip| strip.flatten(x, z, height))
    }

    /// Height of the solid or water surface.
    pub fn surface(&self, x: f64, z: f64) -> f64 {
        self.ground(x, z).max(0.0)
    }

    pub fn normal(&self, x: f64, z: f64) -> DVec3 {
        const STEP: f64 = 1.5;
        let dx = self.surface(x + STEP, z) - self.surface(x - STEP, z);
        let dz = self.surface(x, z + STEP) - self.surface(x, z - STEP);
        DVec3::new(-dx, 2.0 * STEP, -dz).normalize()
    }

    /// Way in any direction from a place on which nothing higher than `OVERLOOKED` reaches up to a line with the given clearance.
    fn stride(&self, p: DVec2, free: f64) -> f64 {
        self.areas.iter().chain(&self.graded).map(|a| a.distance_squared(p).sqrt().max(free.max(OVERLOOKED) / a.slope)).fold(f64::INFINITY, f64::min)
    }

    /// Height that the ground does not exceed within a square.
    fn highest(&self, middle: DVec2, side: f64) -> f64 {
        /// Samples along the side of the square on the sea and on land.
        const SEA: usize = 4;
        const LAND: usize = 16;
        let samples = |count: usize| {
            let step = side / count as f64;
            (0..count * count).map(move |i| middle - side / 2.0 + DVec2::new((i % count) as f64 + 0.5, (i / count) as f64 + 0.5) * step)
        };
        // Every point of the square lies this close to a sample.
        let around = |count: usize| side / count as f64 * std::f64::consts::FRAC_1_SQRT_2;
        let nearby: Vec<(usize, &Area)> = self.areas.iter().enumerate().filter(|(_, a)| a.distance_squared(middle).sqrt() < around(1)).collect();
        let untouched = |p: DVec2, (i, area): &(usize, &Area)| area.distance_squared(p).sqrt().max(self.shapes.get(*i).map_or(0.0, |s| s.leaves_alone(p))) >= around(SEA);
        let graded = self.graded.as_ref().filter(|_| self.layout.reaches(middle - side / 2.0, middle + side / 2.0));
        if graded.is_none() && samples(SEA).all(|p| nearby.iter().all(|a| untouched(p, a))) {
            return -self.depth;
        }
        let slope = nearby.iter().map(|(_, a)| a.slope).fold(graded.map_or(0.0, |g| g.slope), f64::max);
        let highest = samples(LAND).map(|p| self.ground(p.x, p.y)).fold(f64::MIN, f64::max);
        (highest + slope * around(LAND)).min(self.top)
    }

    /// Way along a line, up to a limit, on which it stays above the ceilings of the squares below.
    fn overlooked(&self, from: DVec3, line: DVec3, limit: f64) -> f64 {
        let level = DVec2::new(line.x, line.z).length();
        if level < 1e-6 {
            return 0.0;
        }
        let rise = line.y / level;
        let above = |ceiling: f64, start: f64, stop: f64| from.y + rise * if rise < 0.0 { stop } else { start } > ceiling;
        self.ceilings.follow(DVec2::new(from.x, from.z), DVec2::new(line.x, line.z) / level, limit * level, |middle, side| self.highest(middle, side), above) / level
    }

    /// Whether the straight line between two points passes far above all land. It takes much less time than an exact search, but a negative answer means nothing.
    pub fn overlooks(&self, a: DVec3, b: DVec3) -> bool {
        let length = a.distance(b);
        length > 0.0 && self.overlooked(a, (b - a) / length, length) >= length * (1.0 - 1e-9)
    }

    /// Height that the ground around a place does not exceed. Finding it takes much less time than the height itself.
    pub fn ceiling(&self, x: f64, z: f64) -> f64 {
        self.ceilings.at(DVec2::new(x, z), |middle, side| self.highest(middle, side))
    }

    /// Whether land blocks the straight line between two points.
    pub fn blocks(&self, a: DVec3, b: DVec3) -> bool {
        let length = a.distance(b);
        // Only the part of the line below the highest ground can meet an obstacle.
        let crossing = ((self.top - a.y) / (b.y - a.y)).clamp(0.0, 1.0);
        let (mut at, end) = match (a.y > self.top, b.y > self.top) {
            (true, true) => return false,
            (true, false) => (crossing * length, length),
            (false, true) => (0.0, crossing * length),
            (false, false) => (0.0, length),
        };
        if length == 0.0 {
            return false;
        }
        let point = |at: f64| a.lerp(b, at / length);
        let clearance = |at: f64| {
            let p = point(at);
            p.y - self.ground(p.x, p.z)
        };
        let line = (b - a) / length;
        let mut before = (at, f64::INFINITY);
        let mut free = f64::NAN;
        while at < end {
            let way = self.overlooked(point(at), line, end - at);
            if way > 0.0 {
                at += way;
                (before, free) = ((at, f64::INFINITY), f64::NAN);
                if at >= end {
                    break;
                }
            }
            if free.is_nan() {
                free = clearance(at);
                before.0 = at;
            }
            let p = point(at);
            let next = (at + self.stride(DVec2::new(p.x, p.z), free)).min(end);
            let after = clearance(next);
            // The end of the line may touch the ground.
            if after < 0.0 && next < end {
                return true;
            }
            // The top of a ridge between the samples is searched where they come close to the ground.
            if free < OVERLOOKED && free <= before.1 && free <= after && lowest(clearance, before.0, next) < 0.0 {
                return true;
            }
            before = (at, free);
            (at, free) = (next, after);
        }
        false
    }
}
