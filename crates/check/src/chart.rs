//! A map seen from above as a picture, for authors who place units and routes on it.

use crate::font;
use anyhow::{Context, Result, bail};
use kazakiri_data::problem::{Problem, hint};
use kazakiri_data::quantity::Point;
use kazakiri_data::unit::motion::{Ship, Steering, Vehicle};
use kazakiri_data::unit::{Motion, Unit};
use kazakiri_data::{Id, Library, Map};
use kazakiri_sim::glam::DVec2;
use kazakiri_sim::{Kinds, places, ship, vehicle};
use kazakiri_terrain::{GROVE, Terrain};
use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Arc;

type Color = [u8; 3];

/// Width and height of the map in the picture, in pixels.
const SIDE: usize = 1600;
/// Height of the explanations below the map.
const LEGEND: usize = 172;
/// Pixels per dot of a letter.
const DOT: usize = 2;
/// Share of the size of the map by which the picture may reach beyond it to show places.
const SURROUNDINGS: f64 = 0.5;
/// Width in metres over which a slope is measured where no vehicle tells it.
const FOOT: f64 = 6.0;

const PAPER: Color = [247, 246, 241];
const INK: Color = [28, 30, 34];
const GRID: Color = [40, 52, 66];
const PLACE: Color = [176, 24, 72];
const RUNWAY: Color = [58, 60, 66];
const OBJECT: Color = [92, 40, 120];
const ROAD: Color = [96, 84, 74];
const PROP: Color = [130, 60, 52];
const FENCE: Color = [104, 96, 86];
const PLANT: Color = [46, 84, 44];
/// Road with a mistake.
const LOST: Color = [255, 0, 200];
/// Share of the color of a surface over that of the height.
const COVER: f64 = 0.55;
const PATCH: f64 = 0.8;
/// Share of the lines over the level ground of airfields.
const HATCH: f64 = 0.45;
/// Pixels per metre from which on single plants are drawn.
const PLANTS: f64 = 0.4;
const STEEP: Color = [200, 40, 30];
/// Water that is too shallow for every ship, deep enough for some, and for all.
const SEA: [Color; 3] = [[196, 230, 226], [140, 192, 218], [82, 140, 190]];
/// Land from the coast to the highest ground.
const LAND: [Color; 5] = [[190, 206, 150], [222, 214, 160], [206, 176, 124], [168, 132, 104], [240, 238, 236]];

/// A map of a library with its terrain, as far as its mistakes allow one.
struct Site<'a> {
    library: &'a Library,
    id: Id,
    map: &'a Map,
    terrain: Arc<Terrain>,
    /// All mistakes of the map.
    problems: Vec<Problem>,
}

/// Reads the packs and finds a map in them. Mistakes in other definitions do not matter.
fn with_map<T>(packs: &Path, id: &str, use_it: impl Fn(&Site) -> Result<T>) -> Result<T> {
    let definitions = crate::read(packs);
    let (library, id) = (&*definitions.library, Id::from(id));
    let mut problems: Vec<Problem> = definitions.problems.iter().filter(|p| p.definition.as_ref().is_some_and(|d| *d == ("map", id.clone()))).cloned().collect();
    let listed = |problems: &[Problem]| problems.iter().map(Problem::to_string).collect::<Vec<_>>().join("\n");
    let Some(entry) = library.maps.get(&id) else {
        if problems.is_empty() {
            bail!("there is no map \"{id}\" in {}; {}", packs.display(), hint(&id.0, library.maps.keys().map(|k| k.0.as_str())));
        }
        bail!("the map \"{id}\" has mistakes\n{}", listed(&problems));
    };
    let (terrain, _, found) = definitions.survey(&id);
    problems.extend(found);
    Problem::tidy(&mut problems);
    let Some(terrain) = terrain else { bail!("the map \"{id}\" has mistakes\n{}", listed(&problems)) };
    use_it(&Site { library, id: id.clone(), map: &entry.value, terrain, problems })
}

/// Describes the ground at a point of a map.
pub fn height(packs: &Path, id: &str, at: Point) -> Result<String> {
    with_map(packs, id, |site| {
        let (x, z) = at.xz();
        let ground = site.terrain.ground(x, z);
        let slope = vehicle::slope(&site.terrain, FOOT, x, z).to_degrees();
        let place = format!("[{}, {}]", at.east, at.north);
        Ok(if ground < 0.0 { format!("{place}: sea, {:.1}m deep", -ground) } else { format!("{place}: land, {ground:.1}m high, with a slope of {slope:.0}deg") })
    })
}

/// Lists the beaches of a map on which a ship can set a cargo ashore, as orders of a mission name them.
pub fn beaches(packs: &Path, id: &str, ship: &str, cargo: &[&str]) -> Result<Vec<String>> {
    with_map(packs, id, |site| {
        let kinds = Kinds::prepare(site.library).0;
        let kind = |unit: &str| kinds.get(&unit.into()).map(Arc::clone);
        let (ship, cargo) = (kind(ship)?, cargo.iter().map(|unit| kind(unit)).collect::<Result<Vec<_>>>()?);
        if !matches!(&ship.def.motion, Motion::Ship(s) if s.beaching.is_some() || s.cushion.is_some()) {
            bail!("\"{}\" is no ship with a table \"beaching\" or \"cushion\" in its motion", ship.id);
        }
        let found = places::beaches(&site.terrain, &ship, &cargo.iter().map(|k| &**k).collect::<Vec<_>>());
        Ok(found.into_iter().map(|b| format!("at = [{}, {}], heading = \"{:.0}deg\"", b.at.east, b.at.north, b.heading.to_degrees())).collect())
    })
}

/// Square part of a map.
#[derive(Clone, Copy, Debug)]
pub struct View {
    pub center: Point,
    /// Half of its side in metres.
    pub half: f64,
}

/// Draws a map or a part of it into a PNG file. Returns the mistakes of the map, and names the places that lie outside of the picture of a whole map.
pub fn draw(packs: &Path, id: &str, file: &Path, view: Option<View>) -> Result<Vec<String>> {
    with_map(packs, id, |site| {
        let (picture, outside) = site.picture(view);
        picture.save(file).with_context(|| file.display().to_string())?;
        Ok(site.problems.iter().map(Problem::to_string).chain(outside).collect())
    })
}

struct Picture {
    width: usize,
    height: usize,
    pixels: Vec<Color>,
    /// Areas that labels already cover, as left, upper, right and lower edge.
    labels: Vec<[i64; 4]>,
}

impl Picture {
    fn new(width: usize, height: usize) -> Picture {
        Picture { width, height, pixels: vec![PAPER; width * height], labels: vec![] }
    }

    /// Mixes a color into a pixel. Pixels beside the picture are left out.
    fn mix(&mut self, x: i64, y: i64, color: Color, share: f64) {
        if (0..self.width as i64).contains(&x) && (0..self.height as i64).contains(&y) {
            let pixel = &mut self.pixels[y as usize * self.width + x as usize];
            *pixel = blend(*pixel, color, share);
        }
    }

    fn fill(&mut self, [left, top, right, bottom]: [i64; 4], color: Color, share: f64) {
        for y in top..bottom {
            for x in left..right {
                self.mix(x, y, color, share);
            }
        }
    }

    /// Fills a rectangle that is turned clockwise about its center.
    fn block(&mut self, center: [f64; 2], half: [f64; 2], heading: f64, color: Color) {
        self.shape(center, half, heading, |_, _| Some((color, 1.0)));
    }

    /// Covers such a rectangle with thin lines, through which the ground stays visible.
    fn hatch(&mut self, center: [f64; 2], half: [f64; 2], heading: f64, color: Color) {
        self.shape(center, half, heading, |x, y| ((x - y).rem_euclid(8) < 2).then_some((color, HATCH)));
    }

    /// Mixes colors into the pixels of such a rectangle, as a function chooses them for their columns and rows.
    fn shape(&mut self, center: [f64; 2], half: [f64; 2], heading: f64, color: impl Fn(i64, i64) -> Option<(Color, f64)>) {
        let ([cx, cy], reach) = (center, half[0].hypot(half[1]).ceil() as i64 + 1);
        let (sin, cos) = heading.sin_cos();
        // What lies beside the picture takes no time, however large the rectangle is.
        let within = |middle: f64, size: usize| (middle as i64 - reach).max(0)..(middle as i64 + reach + 1).min(size as i64);
        for y in within(cy, self.height) {
            for x in within(cx, self.width) {
                let (dx, dy) = (x as f64 + 0.5 - cx, y as f64 + 0.5 - cy);
                if (dx * cos + dy * sin).abs() <= half[0] && (dy * cos - dx * sin).abs() <= half[1] {
                    color(x, y).into_iter().for_each(|(color, share)| self.mix(x, y, color, share));
                }
            }
        }
    }

    /// Writes with the upper left corner of the first letter at a pixel.
    fn write(&mut self, x: i64, y: i64, text: &str, color: Color) {
        for (i, letter) in text.chars().enumerate() {
            let left = x + (i * (font::SIZE[0] + 1) * DOT) as i64;
            for (dx, dy) in font::dots(letter) {
                let (px, py) = (left + (dx * DOT) as i64, y + (dy * DOT) as i64);
                self.fill([px, py, px + DOT as i64, py + DOT as i64], color, 1.0);
            }
        }
    }

    /// Writes on a light ground, unless another label is there already. Returns whether it was written.
    fn label(&mut self, x: i64, y: i64, text: &str, color: Color) -> bool {
        let [width, height] = extent(text);
        let area = [x - 3, y - 2, x + width + 1, y + height + 1];
        let covers = |o: &[i64; 4]| area[0] < o[2] && o[0] < area[2] && area[1] < o[3] && o[1] < area[3];
        if area[0] < 0 || area[1] < 0 || area[2] > SIDE as i64 || area[3] > SIDE as i64 || self.labels.iter().any(covers) {
            return false;
        }
        self.labels.push(area);
        self.fill(area, PAPER, 0.8);
        self.write(x, y, text, color);
        true
    }

    /// Writes beside a point where there is room.
    fn name(&mut self, [x, y]: [f64; 2], gap: f64, text: &str, color: Color) -> bool {
        let ([width, height], gap) = (extent(text), gap.ceil() as i64 + 4);
        let (x, y) = (x as i64, y as i64);
        let around = [(x + gap, y - height / 2), (x - gap - width, y - height / 2), (x - width / 2, y - gap - height), (x - width / 2, y + gap), (x + gap, y + gap), (x - gap - width, y - gap - height)];
        around.into_iter().any(|(x, y)| self.label(x, y, text, color))
    }

    fn save(&self, file: &Path) -> Result<()> {
        let mut encoder = png::Encoder::new(std::io::BufWriter::new(std::fs::File::create(file)?), self.width as u32, self.height as u32);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.write_header()?.write_image_data(self.pixels.as_flattened())?;
        Ok(())
    }
}

/// Width and height of a text in pixels.
fn extent(text: &str) -> [i64; 2] {
    [(text.chars().count() * (font::SIZE[0] + 1) * DOT) as i64, (font::SIZE[1] * DOT) as i64]
}

fn blend(a: Color, b: Color, share: f64) -> Color {
    [0, 1, 2].map(|i| (a[i] as f64 + (b[i] as f64 - a[i] as f64) * share).round().clamp(0.0, 255.0) as u8)
}

/// Color of a definition as a pixel.
fn shown(color: kazakiri_data::Color) -> Color {
    color.0
}

/// Color of the land at a share of the height of the highest ground. Low land, of which there is the most, gets more of the colors.
fn land(share: f64) -> Color {
    let at = share.clamp(0.0, 1.0).sqrt() * (LAND.len() - 1) as f64;
    let i = (at as usize).min(LAND.len() - 2);
    blend(LAND[i], LAND[i + 1], at - i as f64)
}

/// Distance between the lines of the grid in kilometres, for about ten of them.
fn spacing(width: f64) -> f64 {
    let steps = [0.1, 0.2, 0.5, 1.0, 2.0, 5.0, 10.0, 20.0, 50.0, 100.0];
    steps.into_iter().find(|s| width / 1000.0 / s <= 12.0).unwrap_or(200.0)
}

impl Site<'_> {
    /// Definitions of units that the pack of the map can use.
    fn units(&self) -> Vec<&Unit> {
        let mut packs = BTreeSet::from([self.id.pack().to_string()]);
        let mut open: Vec<String> = packs.iter().cloned().collect();
        while let Some(pack) = open.pop() {
            for required in self.library.packs.get(&pack).into_iter().flat_map(|p| &p.requires) {
                if packs.insert(required.clone()) {
                    open.push(required.clone());
                }
            }
        }
        self.library.units.iter().filter(|(id, _)| packs.contains(id.pack())).map(|(_, u)| &*u.value).collect()
    }

    /// Colors the ground with the surfaces of woods, towns and fields.
    fn surfaces(&self, picture: &mut Picture, view: View) {
        let (layout, step) = (self.terrain.layout(), 2.0 * view.half / SIDE as f64);
        let corner = DVec2::new(view.center.east - view.half, -view.center.north - view.half);
        let at = |x: usize, y: usize| corner + (DVec2::new(x as f64, y as f64) + 0.5) * step;
        let pixels = |low: DVec2, high: DVec2| {
            let [low, high] = [low, high].map(|p| ((p - corner) / step).clamp(DVec2::ZERO, DVec2::splat(SIDE as f64)).as_uvec2());
            (low.y as usize..(high.y as usize + 1).min(SIDE)).flat_map(move |y| (low.x as usize..(high.x as usize + 1).min(SIDE)).map(move |x| (x, y)))
        };
        for cover in &layout.covers {
            let color = shown(cover.color);
            for (x, y) in pixels(cover.low, cover.high) {
                let p = at(x, y);
                let share = cover.share(p);
                if share > 0.0 && self.terrain.ground(p.x, p.y) > 0.0 {
                    picture.mix(x as i64, y as i64, color, COVER * share);
                }
            }
        }
        for patch in &layout.patches {
            for (x, y) in pixels(patch.low, patch.high).filter(|(x, y)| patch.contains(at(*x, *y))) {
                picture.mix(x as i64, y as i64, shown(patch.color), PATCH);
            }
        }
    }

    /// Draws every plant as a dot of its size.
    fn plants(&self, picture: &mut Picture, view: View, on_map: impl Fn(DVec2) -> [f64; 2]) {
        let scale = SIDE as f64 / (2.0 * view.half);
        let grove = |v: f64| (v / GROVE).floor() as i32;
        let (east, south) = (view.center.east, -view.center.north);
        for x in grove(east - view.half)..=grove(east + view.half) {
            for z in grove(south - view.half)..=grove(south + view.half) {
                for tree in self.terrain.grove([x, z], 1.0) {
                    let plant = &self.terrain.layout().plants[tree.plant].value;
                    let half = (tree.height * plant.width / 2.0 * scale).max(0.7);
                    let color = shown(plant.leaves[(tree.tone > 0.5) as usize]);
                    picture.block(on_map(DVec2::new(tree.foot.x, tree.foot.z)), [half, half], tree.heading, blend(PLANT, color, 0.6));
                }
            }
        }
    }

    /// Draws the whole map, or a part of it.
    fn picture(&self, view: Option<View>) -> (Picture, Vec<String>) {
        let units = self.units();
        let ships: Vec<&Ship> = units.iter().filter_map(|u| if let Motion::Ship(s) = &u.motion { Some(s) } else { None }).collect();
        let depths = ships.iter().map(|s| ship::depth(s));
        let needs = [depths.clone().fold(f64::INFINITY, f64::min), depths.fold(0.0, f64::max)];
        let tracked = units.iter().filter_map(|u| if let Motion::Vehicle(v) = &u.motion { Some(v) } else { None }).filter(|v| matches!(v.steering, Steering::Pivot(_)));
        let tracked: Option<&Vehicle> = tracked.min_by(|a, b| a.climb.total_cmp(&b.climb));

        let own = *self.map.size / 2.0;
        let farthest = self.map.places.values().map(|p| p.at()).map(|p| p.east.abs().max(p.north.abs())).fold(0.0, f64::max) * 1.05;
        let whole = View { center: Point { east: 0.0, north: 0.0 }, half: own.max(farthest.min(own * (1.0 + SURROUNDINGS))) };
        let is_part = view.is_some();
        let view = view.unwrap_or(whole);
        let scale = SIDE as f64 / (2.0 * view.half);
        let pixel = |p: Point| [(p.east - view.center.east + view.half) * scale, (view.half - p.north + view.center.north) * scale];
        let mut picture = Picture::new(SIDE, SIDE + LEGEND);
        let highest = self.ground(&mut picture, view, needs, tracked);
        self.surfaces(&mut picture, view);
        self.grid(&mut picture, view);

        // Large things come first, so that small ones stay visible on them.
        for strip in &self.terrain.strips {
            let ([x, y], level) = (pixel(Point { east: strip.center.x, north: -strip.center.z }), strip.level() * scale);
            picture.hatch([x, y], [level.x, level.y], strip.heading, RUNWAY);
            picture.block([x, y], [(strip.half_width * scale).max(3.0), strip.half_length * scale], strip.heading, RUNWAY);
        }
        let on_map = |p: DVec2| pixel(Point { east: p.x, north: -p.y });
        for road in &self.terrain.layout().roads {
            for piece in 0..road.points.len() - 1 {
                let [a, b] = [piece, piece + 1].map(|i| on_map(DVec2::new(road.points[i].at.x, road.points[i].at.z)));
                let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
                picture.block([(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0], [(road.half * scale).max(1.0), dx.hypot(dy) / 2.0 + 0.5], dx.atan2(-dy), ROAD);
            }
        }
        let layout = self.terrain.layout();
        for w in layout.lost.iter().flat_map(|points| points.windows(2)) {
            let [a, b] = [on_map(w[0]), on_map(w[1])];
            let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
            picture.block([(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0], [2.0, dx.hypot(dy) / 2.0], dx.atan2(-dy), LOST);
        }
        for (thing, solid) in layout.things.iter().flat_map(|t| layout.solids(t).map(move |s| (t, s))) {
            let color = if layout.prop(thing).joint.is_some() { FENCE } else { PROP };
            picture.block(on_map(solid.center), [(solid.half.x * scale).max(0.6), (solid.half.y * scale).max(0.6)], solid.ahead.x.atan2(-solid.ahead.y), color);
        }
        if scale >= PLANTS {
            self.plants(&mut picture, view, on_map);
        }
        let objects: Vec<_> = self
            .map
            .objects
            .iter()
            .map(|(name, o)| {
                let (at, heading) = self.map.placed(o.at, o.heading, o.airfield.as_ref());
                (name, pixel(at), heading, o.unit.as_ref().and_then(|u| self.library.units.get(u)).map(|u| u.value.body()))
            })
            .collect();
        for (_, at, heading, body) in &objects {
            let half = body.map_or([0.0; 2], |[low, high]| [(high.x - low.x) / 2.0 * scale, (high.z - low.z) / 2.0 * scale]);
            picture.block(*at, half.map(|h| h.max(2.0)), *heading, OBJECT);
        }
        let mut outside = vec![];
        for (name, at) in self.map.places.iter().map(|(name, place)| (name, place.at())) {
            if (at.east - view.center.east).abs().max((at.north - view.center.north).abs()) > view.half {
                // A part of a map leaves out most places.
                if !is_part {
                    outside.push(format!("the place \"{name}\" at [{}, {}] lies outside of the picture", at.east, at.north));
                }
                continue;
            }
            let [x, y] = pixel(at);
            for heading in [0.0, std::f64::consts::FRAC_PI_2] {
                picture.block([x, y], [1.5, 8.0], heading, PLACE);
            }
            picture.name([x, y], 6.0, name, PLACE);
        }
        let entries = |p: [f64; 2]| p.iter().all(|x| (0.0..SIDE as f64).contains(x));
        for (name, town) in &self.map.towns {
            picture.name(pixel(town.at), 6.0, name, PLACE);
        }
        for (name, field) in &self.map.airfields {
            picture.name(pixel(field.at), 6.0, name, RUNWAY);
        }
        for (name, group) in &self.map.groups {
            picture.name(pixel(self.map.placed(group.at, group.heading, group.airfield.as_ref()).0), 6.0, name, OBJECT);
        }
        for (name, at, _, _) in objects.iter().filter(|o| entries(o.1)) {
            picture.name(*at, 3.0, name, OBJECT);
        }
        self.legend(&mut picture, view, needs, tracked, highest);
        (picture, outside)
    }

    /// Draws land and sea, and returns the height of the highest ground.
    fn ground(&self, picture: &mut Picture, view: View, needs: [f64; 2], tracked: Option<&Vehicle>) -> f64 {
        let step = 2.0 * view.half / SIDE as f64;
        let (east, south) = (|i: usize| (i as f64 + 0.5) * step - view.half + view.center.east, |i: usize| (i as f64 + 0.5) * step - view.half - view.center.north);
        let heights: Vec<f64> = (0..SIDE * SIDE).map(|i| self.terrain.ground(east(i % SIDE), south(i / SIDE))).collect();
        let highest = heights.iter().copied().fold(1.0, f64::max);
        for (i, height) in heights.iter().enumerate() {
            let (column, row) = (i % SIDE, i / SIDE);
            let mut color = match *height {
                h if h > 0.0 => {
                    // The light comes from the northwest.
                    let (right, below) = (heights[row * SIDE + (column + 1).min(SIDE - 1)], heights[(row + 1).min(SIDE - 1) * SIDE + column]);
                    let light = ((right + below - 2.0 * h) / step).atan();
                    let shade = if light < 0.0 { blend([0; 3], land(h / highest), 1.0 + 0.45 * light) } else { blend(land(h / highest), [255; 3], 0.45 * light) };
                    if (column + row) % 6 < 2 && tracked.is_some_and(|v| vehicle::steepness(&self.terrain, v, east(column), south(row)) > *v.climb) { blend(shade, STEEP, 0.75) } else { shade }
                }
                h if needs[1] == 0.0 || h <= -needs[1] => SEA[2],
                h if h <= -needs[0] => SEA[1],
                _ => SEA[0],
            };
            // A thin line follows the coast.
            let neighbor = if column > 0 { heights[i - 1] } else { *height };
            let above = if row > 0 { heights[i - SIDE] } else { *height };
            if (*height > 0.0) != (neighbor > 0.0) || (*height > 0.0) != (above > 0.0) {
                color = blend(color, INK, 0.6);
            }
            picture.pixels[row * picture.width + column] = color;
        }
        highest
    }

    fn grid(&self, picture: &mut Picture, view: View) {
        let (side, scale, step) = (SIDE as i64, SIDE as f64 / (2.0 * view.half), spacing(2.0 * view.half));
        let lines = |middle: f64| ((middle - view.half) / 1000.0 / step).ceil() as i64..=((middle + view.half) / 1000.0 / step).floor() as i64;
        // Kilometres are rounded to the digits of the smallest step.
        let text = |i: i64| format!("{}km", (i as f64 * step * 100.0).round() / 100.0);
        let share = |i: i64| if i == 0 { 0.75 } else { 0.3 };
        for i in lines(view.center.east) {
            let across = ((i as f64 * step * 1000.0 - view.center.east + view.half) * scale) as i64;
            picture.fill([across, 0, across + 1, side], GRID, share(i));
            let [width, height] = extent(&text(i));
            picture.label((across - width / 2).clamp(3, side - width - 1), side - height - 3, &text(i), INK);
        }
        for i in lines(view.center.north) {
            let down = ((view.half + view.center.north - i as f64 * step * 1000.0) * scale) as i64;
            picture.fill([0, down, side, down + 1], GRID, share(i));
            let [_, height] = extent(&text(i));
            picture.label(4, (down - height / 2).clamp(2, side - 3 * height), &text(i), INK);
        }
    }

    /// Explains the colors and marks below the map.
    fn legend(&self, picture: &mut Picture, view: View, needs: [f64; 2], tracked: Option<&Vehicle>, highest: f64) {
        let top = SIDE as i64;
        picture.fill([0, top, SIDE as i64, top + LEGEND as i64], PAPER, 1.0);
        picture.fill([0, top, SIDE as i64, top + 2], INK, 1.0);
        let row = |i: i64| top + 16 + i * 30;
        let swatch = |picture: &mut Picture, x: i64, y: i64, color: Color, text: &str| {
            picture.fill([x, y - 3, x + 34, y + 17], INK, 1.0);
            picture.fill([x + 1, y - 2, x + 33, y + 16], color, 1.0);
            picture.write(x + 46, y, text, INK);
        };
        picture.write(20, row(0), &format!("{}: {:.1}km from west to east, grid of {}km. positions are [east, north].", self.id, 2.0 * view.half / 1000.0, spacing(2.0 * view.half)), INK);
        if needs[1] > 0.0 {
            let up = |depth: f64| format!("{:.1}m", (depth * 10.0).ceil() / 10.0);
            swatch(picture, 20, row(1), SEA[0], &format!("sea below {}: too shallow for all ships", up(needs[0])));
            swatch(picture, 20, row(2), SEA[1], &format!("sea below {}: too shallow for some ships", up(needs[1])));
            swatch(picture, 20, row(3), SEA[2], "deeper sea: all ships");
        } else {
            swatch(picture, 20, row(1), SEA[2], "sea");
        }
        let right = 820;
        for i in 0..200 {
            picture.fill([right + i, row(1) - 3, right + i + 1, row(1) + 17], land(i as f64 / 199.0), 1.0);
        }
        picture.write(right + 212, row(1), &format!("land up to {highest:.0}m, lit from the northwest"), INK);
        if let Some(vehicle) = tracked {
            swatch(picture, right, row(2), PAPER, &format!("steeper than {:.0}deg: too steep for some tracked vehicles", vehicle.climb.to_degrees()));
            for i in 0..32 * 18 {
                let (x, y) = (i % 32, i / 32);
                if (x + y) % 6 < 2 {
                    picture.mix(right + 1 + x, row(2) - 2 + y, STEEP, 0.75);
                }
            }
        }
        swatch(picture, right, row(3), PAPER, "level ground of a runway");
        picture.hatch([right as f64 + 17.0, row(3) as f64 + 7.0], [16.0, 9.0], 0.0, RUNWAY);
        swatch(picture, right + 340, row(3), ROAD, "road");
        if !self.terrain.layout().lost.is_empty() {
            swatch(picture, right + 480, row(3), LOST, "road with a mistake");
        }
        swatch(picture, 180, row(4), PROP, "prop");
        swatch(picture, 320, row(4), FENCE, "wall or fence");
        swatch(picture, right, row(4), OBJECT, "object. names without room are left out");
        for heading in [0.0, std::f64::consts::FRAC_PI_2] {
            picture.block([37.0, row(4) as f64 + 7.0], [1.5, 8.0], heading, PLACE);
        }
        picture.write(66, row(4), "place", INK);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grids_have_about_ten_lines() {
        for width in [900.0, 5000.0, 30_000.0, 44_000.0, 170_000.0] {
            assert!((4.0..=12.0).contains(&(width / 1000.0 / spacing(width))), "{width}");
        }
    }

    #[test]
    fn labels_do_not_cover_each_other() {
        let mut picture = Picture::new(SIDE, SIDE);
        let written = (0..9).filter(|_| picture.name([800.0, 800.0], 3.0, "harbor", INK)).count();
        assert!((2..9).contains(&written), "{written}");
        assert!(!picture.label(SIDE as i64 - 10, 10, "harbor", INK), "it would leave the picture");
    }
}
