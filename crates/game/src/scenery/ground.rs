//! Land: facets colored by height, slope and vegetation with everything that is painted on them, and the surf along the coast.

use super::Look;
use super::facets::{Facets, Piece, Rgb, linear, mix, normal, scaled};
use super::lost::Lost;
use super::paint::{self, Canvas, Paint, Plants};
use super::sheet::{Facet, Sheet, patch};
use super::tiles::{Builder, Square};
use super::trees::tuft;
use bevy::prelude::*;
use kazakiri_sim::glam::{DVec2, DVec3};
use kazakiri_terrain::Terrain;
use kazakiri_terrain::layout::Cover;
use kazakiri_terrain::noise::{Dice, layered, noise, smooth};
use std::cell::OnceCell;
use std::ops::RangeInclusive;
use std::sync::Arc;

/// Levels of the squares.
pub const LEVELS: RangeInclusive<i32> = Square::FINEST..=4;
/// Tufts of grass per square kilometre near the camera.
const TUFTS: f64 = 45_000.0;
/// Height of the wet sand above the water.
const WET: f32 = 0.6;
/// Distance from a road within which its banks change the slope.
const BANKED: f64 = 30.0;

/// Everything that decides how the land looks.
pub struct Land {
    terrain: Arc<Terrain>,
    paint: Paint,
    /// Two colors of every cover, which take turns in it.
    covers: Vec<[Rgb; 2]>,
    beach: Rgb,
    low: Rgb,
    forest: Rgb,
    high: Rgb,
    cliff: Rgb,
    shallow: Rgb,
    /// Difference in brightness between a crest and even ground.
    relief: f32,
}

/// Corner of a polygon with its height above the upper end of the beach.
type Corner = (Vec3, f32);

/// Divides a convex polygon where the value of its corners passes through zero, into the part below and the part above.
fn cut(polygon: &[Corner], value: impl Fn(&Corner) -> f32) -> [Vec<Corner>; 2] {
    let mut parts = [vec![], vec![]];
    for (i, a) in polygon.iter().enumerate() {
        let b = &polygon[(i + 1) % polygon.len()];
        let (va, vb) = (value(a), value(b));
        parts[(va >= 0.0) as usize].push(*a);
        if (va >= 0.0) != (vb >= 0.0) {
            // Both triangles beside an edge compute the same point, because they begin at the same end.
            let ((low, vl), (high, vh)) = if va < vb { ((a, va), (b, vb)) } else { ((b, vb), (a, va)) };
            let k = vl / (vl - vh);
            let middle = (low.0.lerp(high.0, k), low.1 + (high.1 - low.1) * k);
            parts.iter_mut().for_each(|p| p.push(middle));
        }
    }
    parts
}

/// Steep strip that hangs from a border and is visible from the outside and from above. The square lies on the left of the border as seen from above.
fn skirt(a: Vec3, b: Vec3, step: f32) -> [[Vec3; 3]; 2] {
    let outward = (b - a).cross(Vec3::Y).normalize_or_zero();
    let down = (outward * 0.15 - Vec3::Y * 3.0) * step;
    [[a, b + down, b], [a, a + down, b + down]]
}

/// Colors of the land at a place.
#[derive(Clone, Copy)]
struct Soil {
    grown: Rgb,
    /// Color where it is too steep for plants.
    rock: Rgb,
    /// Slope from which on the rock appears.
    hold: f32,
    /// Slope around the place, or nothing beside a road, where that of each triangle counts.
    slope: Option<f32>,
}

impl Soil {
    /// Color of a triangle with a normal.
    fn color(&self, normal: Vec3) -> Rgb {
        let slope = self.slope.unwrap_or_else(|| normal.xz().length() / normal.y.max(0.01));
        mix(self.grown, self.rock, (slope - self.hold) / 0.25)
    }
}

/// A square while its mesh is made.
struct Site<'a> {
    land: &'a Land,
    square: Square,
    corner: DVec2,
    canvas: Canvas<'a>,
    /// Covers with an irregular edge in the square with their index.
    covers: Vec<(usize, &'a Cover)>,
    sheet: Sheet,
    /// Colors of the land in the triangles before lines cut them, as far as anything of them is seen.
    soils: Vec<OnceCell<Soil>>,
}

impl Land {
    pub fn new(terrain: Arc<Terrain>, look: &Look) -> Land {
        let g = &look.ground;
        let layout = terrain.layout();
        let pair = |c: &Cover| {
            let all = &layout.surfaces[c.surface].value.colors;
            let own = all.iter().position(|color| *color == c.color).unwrap_or(0);
            [linear(c.color), linear(all[(own + 1) % all.len()])]
        };
        let covers = layout.covers.iter().map(pair).collect();
        let paint = Paint::new(&terrain, LEVELS);
        Land { terrain, paint, covers, beach: linear(g.beach), low: linear(g.low), forest: linear(g.forest), high: linear(g.high), cliff: linear(g.cliff), shallow: linear(g.sea_shallow), relief: g.relief as f32 }
    }

    /// Brightness of the land at a place. Crests are brighter and hollows darker, which shows the shape of hills from afar.
    fn brightness(&self, p: DVec2, height: f64) -> f32 {
        /// Distance at which the ground around the place is looked at, and the height above it at which a crest has its full brightness.
        const AROUND: f64 = 140.0;
        const CREST: f64 = 14.0;
        if self.relief == 0.0 {
            return 1.0;
        }
        let around = [DVec2::X, DVec2::NEG_X, DVec2::Y, DVec2::NEG_Y].map(|d| p + d * AROUND).iter().map(|q| self.terrain.ground(q.x, q.y).max(0.0)).sum::<f64>() / 4.0;
        1.0 + self.relief * ((height - around) / CREST).clamp(-1.0, 1.0) as f32
    }

    /// Height of the upper end of the beach. Steep coasts have none.
    fn beach_top(&self, p: DVec2) -> f64 {
        (1.4 + 3.2 * noise(p / 170.0)) * smooth(1.6 - self.terrain.slope(p).length() / 0.25)
    }

    /// Colors of dry land with the given covers on it.
    fn soil(&self, p: DVec2, height: f64, covers: &[(usize, &Cover)]) -> Soil {
        let (broad, fine) = (layered(p / 1500.0, 2) as f32, layered(p / 130.0, 2) as f32);
        let meadow = mix(mix(self.low, self.beach, (0.45 - broad) * 1.1), self.forest, (broad - 0.5) * 0.9);
        let green = mix(meadow, self.forest, self.terrain.woods(p) as f32 * 0.85);
        let bare = self.terrain.bareness(p, height) as f32;
        // Beside a road, the slope around a place tells nothing about the place itself.
        let banked = self.terrain.layout().road_at(p, BANKED).is_some();
        let brightness = self.brightness(p, height);
        Soil {
            grown: scaled(self.covered(p, mix(green, self.high, bare), covers, bare), brightness),
            rock: scaled(mix(self.cliff, self.high, (fine - 0.3) * 0.8), brightness),
            hold: 0.68 - (fine - 0.5) * 0.5,
            slope: (!banked).then(|| self.terrain.slope(p).length() as f32),
        }
    }

    /// Lays covers with an irregular edge on a color. Those with plants fade where the land is bare.
    fn covered(&self, p: DVec2, ground: Rgb, covers: &[(usize, &Cover)], bare: f32) -> Rgb {
        covers.iter().fold(ground, |ground, (i, cover)| {
            let share = cover.share(p) as f32;
            if share == 0.0 {
                return ground;
            }
            let grown = !self.terrain.layout().surfaces[cover.surface].value.growth.is_empty();
            let [own, other] = self.covers[*i];
            let color = mix(own, other, smooth((layered(p / 120.0 + 31.0, 2) - 0.42) / 0.3) as f32 * 0.7);
            mix(ground, color, share * if grown { 1.0 - bare } else { 1.0 })
        })
    }

    /// Adds two lines of foam where a triangle passes through the surface of the sea.
    fn surf(&self, f: &mut Facets, t: [Corner; 3], corner: DVec2, step: f32) {
        const FOAM: Rgb = [0.78, 0.86, 0.88];
        let sides = [(t[0].0, t[1].0), (t[1].0, t[2].0), (t[2].0, t[0].0)];
        let coast: Vec<Vec3> = sides.iter().filter(|(a, b)| (a.y >= 0.0) != (b.y >= 0.0)).map(|(a, b)| a.lerp(*b, a.y / (a.y - b.y))).collect();
        let [a, b] = coast[..] else { return };
        // Distant foam is wider, so that it stays visible.
        let scale = (step / 16.0).max(1.0).sqrt();
        // Four distances from the coast bound the two lines.
        let across = |p: Vec3| -> [Vec3; 4] {
            let q = corner + DVec2::new(p.x as f64, p.z as f64);
            let sea = -self.terrain.slope(q).normalize_or_zero().as_vec2() * scale;
            let (wide, far) = (noise(q / 45.0) as f32, 10.0 + 14.0 * noise(q / 80.0 + 9.0) as f32);
            [-1.5, 1.5 + 4.5 * wide, far, far + 3.5 * wide].map(|d| Vec3::new(p.x + sea.x * d, 0.12, p.z + sea.y * d))
        };
        let (mut a, mut b) = (across(a), across(b));
        if (b[0] - a[0]).cross(a[1] - a[0]).y < 0.0 {
            std::mem::swap(&mut a, &mut b);
        }
        for (i, color) in [(0, FOAM), (2, mix(self.shallow, FOAM, 0.55))] {
            f.shaded([a[i], b[i], b[i + 1]], Vec3::Y, [color; 3]);
            f.shaded([a[i], b[i + 1], a[i + 1]], Vec3::Y, [color; 3]);
        }
    }

    /// Everything that is needed for the ground of a square, or nothing if all of it lies below the sea.
    fn site(&self, square: Square) -> Option<Site<'_>> {
        let canvas = self.paint.on(square);
        let sheet = Sheet::new(&self.terrain, square, &canvas);
        let corner = square.corner();
        let covers = self.terrain.layout().covers_in(corner, corner + square.side()).filter(|(_, c)| c.fade > 0.0).collect();
        let soils = sheet.middles.iter().map(|_| OnceCell::new()).collect();
        sheet.points.iter().any(|p| p.y >= 0.0).then_some(Site { land: self, square, corner, canvas, covers, sheet, soils })
    }
}

impl Site<'_> {
    /// Colors of the land in a triangle, which all of its parts share.
    fn soil(&self, whole: u32) -> Soil {
        *self.soils[whole as usize].get_or_init(|| {
            let p = self.sheet.middles[whole as usize];
            self.land.soil(DVec2::new(p.x, p.z), p.y, &self.covers)
        })
    }

    /// Adds a triangle, divided into wet sand, dry sand and soil where nothing is painted, and returns its color.
    fn facet(&self, f: &mut Facets, t: [Corner; 3], whole: u32, shade: f32) -> Rgb {
        let normal = normal(t.map(|c| c.0));
        let (center, middle) = ((t[0].0 + t[1].0 + t[2].0) / 3.0, self.sheet.middles[whole as usize]);
        let (p, middle) = (self.corner + DVec2::new(center.x as f64, center.z as f64), DVec2::new(middle.x, middle.z));
        let wild = || scaled(self.soil(whole).color(normal), shade);
        let look = self.canvas.look(p, |on| on.map_or_else(wild, |(color, cover)| self.land.covered(middle, color, &self.covers[self.covers.partition_point(|(i, _)| *i <= cover)..], 0.0)));
        if let paint::Look::Painted(color) = look {
            f.shaded(t.map(|c| c.0), normal, [color; 3]);
            return color;
        }
        let wild = wild();
        let mut fan = |polygon: &[Corner], color: Rgb| {
            for i in 2..polygon.len() {
                f.shaded([polygon[0].0, polygon[i - 1].0, polygon[i].0], normal, [color; 3]);
            }
        };
        let [sand, soil] = cut(&t, |c| c.1);
        fan(&soil, wild);
        if sand.len() > 2 {
            let [wet, dry] = cut(&sand, |c| c.0.y - WET);
            fan(&wet, scaled(self.land.beach, 0.62 * shade));
            fan(&dry, scaled(self.land.beach, shade));
        }
        wild
    }

    /// Adds the ground with the surf and the skirts, which reach below the neighbours and hide the gaps between squares of different detail.
    fn ground(&self, f: &mut Facets) {
        let (land, corner, square) = (self.land, self.corner, self.square);
        let local = |p: &DVec3| (*p - DVec3::new(corner.x, 0.0, corner.y)).as_vec3();
        let dry = |p: &DVec3| if (-60.0..12.0).contains(&p.y) { p.y - land.beach_top(DVec2::new(p.x, p.z)) } else { p.y };
        let points: Vec<Corner> = self.sheet.points.iter().map(|p| (local(p), dry(p) as f32)).collect();
        let step = patch(square) as f32;
        // The parts of a divided triangle differ less from each other than whole triangles, so that squares of both kinds look alike from afar.
        let mut dice = Dice::at(square.x as i64, square.z as i64, 20);
        let vary = if square.level < 0 { 0.035 } else { 0.0 };
        let vary: Vec<f32> = self.sheet.middles.iter().map(|_| dice.between(1.0 - vary, 1.0 + vary)).collect();
        let mut colors = Vec::with_capacity(self.sheet.facets.len());
        for i in 0..self.sheet.facets.len() {
            let Facet { corners, shade, whole } = self.sheet.facets[i];
            let t = corners.map(|n| points[n as usize]);
            colors.push(if t.iter().any(|c| c.0.y >= 0.0) { self.facet(f, t, whole, shade * vary[whole as usize]) } else { land.shallow });
            land.surf(f, t, corner, step);
        }
        for ([a, b], i) in self.sheet.border() {
            let [a, b] = [a, b].map(|n| points[n as usize].0);
            if a.y.max(b.y) > 0.0 {
                let normal = normal(self.sheet.facets[i].corners.map(|n| points[n as usize].0));
                skirt(a, b, step).into_iter().for_each(|t| f.shaded(t, normal, [colors[i]; 3]));
            }
        }
    }

    /// Adds grass where plants grow, which lets a driver see the speed and the shape of the ground.
    fn grass(&self, f: &mut Facets) {
        let (land, terrain, square) = (self.land, &self.land.terrain, self.square);
        let side = square.side();
        let mut dice = Dice::at(square.x as i64, square.z as i64, 30);
        for _ in 0..(TUFTS * (side / 1000.0).powi(2)) as usize {
            let p = DVec2::new(dice.roll() as f64, dice.roll() as f64) * side;
            let (size, turn, luck) = (dice.between(0.15, 0.55), dice.between(0.0, 6.0), dice.roll() as f64);
            let q = self.corner + p;
            let height = terrain.ground(q.x, q.y);
            // Wild tufts stand together in patches, and those of a field everywhere.
            let wild = || smooth((noise(q / 23.0) - 0.2) / 0.5) * (1.0 - terrain.bareness(q, height));
            let (dense, size, crop) = match self.canvas.plants(q) {
                Plants::Nothing => continue,
                Plants::Crop(color) => (0.7, size * 0.6, Some(color)),
                Plants::Wild => (wild(), size, None),
            };
            if luck >= dense || height < land.beach_top(q) + 0.3 || terrain.strips.iter().any(|s| s.outside(q.x, q.y) == 0.0) {
                continue;
            }
            let slope = terrain.slope(q).as_vec2();
            if slope.length() < 0.6 {
                let ground = Vec3::new(-slope.x, 1.0, -slope.y).normalize();
                tuft(f, Vec3::new(p.x as f32, height as f32, p.y as f32), ground, size, turn, crop.unwrap_or_else(|| land.soil(q, height, &self.covers).color(ground)));
            }
        }
    }
}

impl Builder for Land {
    fn piece(&self, square: Square, _: &Lost) -> Piece {
        let mut f = Facets::default();
        let Some(site) = self.site(square) else { return f.mesh().into() };
        site.ground(&mut f);
        if square.level == Square::FINEST {
            site.grass(&mut f);
        }
        f.mesh().into()
    }

    fn height(&self, x: f64, z: f64) -> f64 {
        self.terrain.surface(x, z)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skirts_face_outward_and_up() {
        // Borders run with the square on their left, seen from above.
        for (a, b, outward) in [(Vec3::X, Vec3::ZERO, Vec3::NEG_Z), (Vec3::ZERO, Vec3::Z, Vec3::NEG_X), (Vec3::ZERO, Vec3::X, Vec3::Z), (Vec3::Z, Vec3::ZERO, Vec3::X)] {
            for t in skirt(a * 16.0, b * 16.0, 16.0) {
                let normal = (t[1] - t[0]).cross(t[2] - t[0]).normalize();
                assert!(normal.dot(outward) > 0.9 && normal.y > 0.0, "{normal:?} instead of {outward:?}");
            }
        }
    }

    #[test]
    fn cutting_keeps_the_area_and_separates_the_heights() {
        let area = |p: &[Corner]| (2..p.len()).map(|i| (p[i - 1].0 - p[0].0).cross(p[i].0 - p[0].0).y / 2.0).sum::<f32>();
        let t = [(Vec3::new(0.0, -2.0, 0.0), 0.0), (Vec3::new(1.0, 3.0, 9.0), 0.0), (Vec3::new(8.0, 1.0, 2.0), 0.0)];
        let [low, high] = cut(&t, |c| c.0.y);
        assert!(low.iter().all(|c| c.0.y < 1e-5) && high.iter().all(|c| c.0.y > -1e-5));
        assert!(area(&low) > 0.0 && area(&high) > 0.0 && (area(&low) + area(&high) - area(&t)).abs() < 1e-4);
        let [none, all] = cut(&t, |_| 1.0);
        assert!(none.is_empty() && all.len() == 3);
    }

    #[test]
    fn crests_are_brighter_than_hollows_where_the_map_asks_for_it() {
        let library = kazakiri_testing::library();
        // A hill and a pit in a plain.
        let text = "name = 'Hill'\nsize = '12km'\n[layers]\nplain = { type = 'plateau', at = [0, 0], radius = '4km', height = '60m', blend = '500m' }\nhill = { type = 'plateau', at = [-1000, 0], radius = '20m', height = '160m', blend = '400m' }\npit = { type = 'plateau', at = [1000, 0], radius = '20m', height = '10m', blend = '300m' }";
        let terrain = Arc::new(Terrain::new(&kazakiri_testing::entry(text), &library).unwrap());
        let brightness = |relief: f64| {
            let ground = kazakiri_data::map::Ground { relief, ..Default::default() };
            let land = Land::new(terrain.clone(), &Look { environment: Default::default(), ground });
            [-1000.0, 0.0, 1000.0].map(|x| land.brightness(DVec2::new(x, 0.0), terrain.ground(x, 0.0)))
        };
        assert_eq!(brightness(0.0), [1.0; 3]);
        assert_eq!(brightness(0.2), [1.2, 1.0, 0.8]);
    }
}
