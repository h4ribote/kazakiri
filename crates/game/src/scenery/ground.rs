//! Land: facets colored by height, slope and vegetation, trees, and the surf along the coast.

use super::Look;
use super::facets::{Dice, Facets, Rgb, linear, mix, scaled};
use super::tiles::Square;
use bevy::prelude::*;
use kazakiri_data::Map;
use kazakiri_sim::glam::DVec2;
use kazakiri_terrain::Terrain;
use kazakiri_terrain::noise::{layered, noise, smooth};
use std::sync::Arc;

/// Cells per side of a square.
const CELLS: usize = 32;
/// Side of the areas in which trees are placed, in metres.
const GROVE: f64 = 256.0;
/// Trees per square kilometre on open land and in natural woods.
const OPEN: f64 = 40.0;
const WOODS: f64 = 380.0;
/// Height of the wet sand above the water.
const WET: f32 = 0.6;

struct Forest {
    center: DVec2,
    radius: f64,
    density: f64,
}

/// Everything that decides how the land looks.
pub struct Land {
    terrain: Arc<Terrain>,
    beach: Rgb,
    low: Rgb,
    forest: Rgb,
    high: Rgb,
    cliff: Rgb,
    shallow: Rgb,
    tree_line: f64,
    forests: Vec<Forest>,
}

/// Corner of a polygon with its height above the upper end of the beach.
type Corner = (Vec3, f32);

/// Share of woods from 0 to 1 that grow without being planned by the map.
fn natural_woods(p: DVec2) -> f64 {
    smooth((layered(p / 640.0, 3) - 0.50) / 0.12)
}

/// Divides a convex polygon where the value of its corners passes through zero, into the part below and the part above.
fn cut(polygon: &[Corner], value: impl Fn(&Corner) -> f32) -> [Vec<Corner>; 2] {
    let mut parts = [vec![], vec![]];
    for (i, a) in polygon.iter().enumerate() {
        let b = &polygon[(i + 1) % polygon.len()];
        let (va, vb) = (value(a), value(b));
        parts[(va >= 0.0) as usize].push(*a);
        if (va >= 0.0) != (vb >= 0.0) {
            let k = va / (va - vb);
            let middle = (a.0.lerp(b.0, k), a.1 + (b.1 - a.1) * k);
            parts.iter_mut().for_each(|p| p.push(middle));
        }
    }
    parts
}

/// Steep strip that hangs from a border and is visible from the outside and from above.
fn skirt(a: Vec3, b: Vec3, outward: Vec3, step: f32) -> [[Vec3; 3]; 2] {
    let down = (outward * 0.15 - Vec3::Y * 3.0) * step;
    [[a, b + down, b], [a, a + down, b + down]]
}

impl Land {
    pub fn new(terrain: Arc<Terrain>, map: &Map, look: &Look) -> Land {
        let g = &look.ground;
        let forests = map.forests.values().map(|f| Forest { center: DVec2::from(f.at.xz()), radius: *f.radius, density: f.density }).collect();
        Land { terrain, beach: linear(g.beach), low: linear(g.low), forest: linear(g.forest), high: linear(g.high), cliff: linear(g.cliff), shallow: linear(g.sea_shallow), tree_line: *g.tree_line, forests }
    }

    fn ground(&self, p: DVec2) -> f64 {
        self.terrain.ground(p.x, p.y)
    }

    /// Uphill direction with the slope as its length, over a distance that is the same at every level of detail.
    fn slope(&self, p: DVec2) -> DVec2 {
        const REACH: f64 = 12.0;
        let (x, z) = (DVec2::X * REACH, DVec2::Y * REACH);
        DVec2::new(self.ground(p + x) - self.ground(p - x), self.ground(p + z) - self.ground(p - z)) / (2.0 * REACH)
    }

    /// Share of forest from 0 to 1, natural and planted.
    fn woods(&self, p: DVec2) -> f64 {
        self.forests.iter().map(|f| f.share(p)).fold(natural_woods(p), f64::max)
    }

    /// Height of the upper end of the beach. Steep coasts have none.
    fn beach_top(&self, p: DVec2) -> f64 {
        (1.4 + 3.2 * noise(p / 170.0)) * smooth(1.6 - self.slope(p).length() / 0.25)
    }

    /// Passes from 0 to 1 around the tree line, which is irregular.
    fn bareness(&self, p: DVec2, height: f64) -> f32 {
        let line = self.tree_line + (layered(p / 1500.0 + 70.0, 2) - 0.5) * 220.0 + (layered(p / 130.0 + 70.0, 2) - 0.5) * 120.0;
        ((height - line) / 160.0 + 0.5).clamp(0.0, 1.0) as f32
    }

    /// Color of dry land.
    fn soil(&self, p: DVec2, height: f64) -> Rgb {
        let (broad, fine) = (layered(p / 1500.0, 2) as f32, layered(p / 130.0, 2) as f32);
        let steep = self.slope(p).length() as f32;
        let meadow = mix(mix(self.low, self.beach, (0.45 - broad) * 1.1), self.forest, (broad - 0.5) * 0.9);
        let green = mix(meadow, self.forest, self.woods(p) as f32 * 0.85);
        let grown = mix(green, self.high, self.bareness(p, height));
        let rock = mix(self.cliff, self.high, (fine - 0.3) * 0.8);
        mix(grown, rock, (steep + (fine - 0.5) * 0.5 - 0.68) / 0.25)
    }

    pub fn mesh(&self, square: Square) -> Mesh {
        let corner = square.corner();
        let row = CELLS + 1;
        let points: Vec<Vec3> = (0..row * row)
            .map(|n| {
                let p = square.point(n % row, n / row, CELLS);
                Vec3::new(p.x as f32, self.ground(corner + p) as f32, p.y as f32)
            })
            .collect();
        let mut f = Facets::default();
        if points.iter().all(|p| p.y < 0.0) {
            return f.mesh();
        }
        let world = |v: Vec3| corner + DVec2::new(v.x as f64, v.z as f64);
        let dry: Vec<f32> = points.iter().map(|p| if (-60.0..12.0).contains(&p.y) { p.y - self.beach_top(world(*p)) as f32 } else { p.y }).collect();
        let at = |i: usize, k: usize| (points[k * row + i], dry[k * row + i]);
        let step = (square.side() / CELLS as f64) as f32;
        let mut dice = Dice::at(square.x as i64, square.z as i64, 1 + square.level as u64);
        for (i, k) in (0..CELLS).flat_map(|i| (0..CELLS).map(move |k| (i, k))) {
            let (a, b, c, d) = (at(i, k), at(i, k + 1), at(i + 1, k + 1), at(i + 1, k));
            // Cells are divided along the smaller difference in height, so that ridges and coasts have no teeth.
            let pair = if (a.0.y - c.0.y).abs() <= (b.0.y - d.0.y).abs() { [[a, b, c], [a, c, d]] } else { [[a, b, d], [b, c, d]] };
            for t in pair {
                self.facet(&mut f, t, corner, &mut dice);
                self.surf(&mut f, t, corner, step);
            }
        }
        // Skirts reach below the neighbours and hide the gaps between squares of different detail.
        for n in 0..CELLS {
            let borders = [(at(n + 1, 0), at(n, 0), Vec3::NEG_Z), (at(n, CELLS), at(n + 1, CELLS), Vec3::Z), (at(0, n), at(0, n + 1), Vec3::NEG_X), (at(CELLS, n + 1), at(CELLS, n), Vec3::X)];
            for ((a, _), (b, _), outward) in borders {
                if a.y.max(b.y) > 0.0 {
                    let color = self.soil(world(a), a.y as f64);
                    for t in skirt(a, b, outward, step) {
                        f.shaded(t, Vec3::Y, [color; 3]);
                    }
                }
            }
        }
        let share = match square.level {
            0 | 1 => 1.0,
            2 => 0.4,
            3 => 0.12,
            _ => 0.0,
        };
        if share > 0.0 {
            self.trees(&mut f, square, share);
        }
        f.mesh()
    }

    /// Adds a triangle of land, divided into wet sand, dry sand and soil.
    fn facet(&self, f: &mut Facets, t: [Corner; 3], corner: DVec2, dice: &mut Dice) {
        if t.iter().all(|c| c.0.y < 0.0) {
            return;
        }
        let normal = (t[1].0 - t[0].0).cross(t[2].0 - t[0].0).normalize_or(Vec3::Y);
        let shade = dice.between(0.93, 1.07);
        let mut fan = |polygon: &[Corner], color: Rgb| {
            for i in 2..polygon.len() {
                f.shaded([polygon[0].0, polygon[i - 1].0, polygon[i].0], normal, [scaled(color, shade); 3]);
            }
        };
        let [sand, soil] = cut(&t, |c| c.1);
        if soil.len() > 2 {
            let middle = (t[0].0 + t[1].0 + t[2].0) / 3.0;
            fan(&soil, self.soil(corner + DVec2::new(middle.x as f64, middle.z as f64), middle.y as f64));
        }
        if sand.len() > 2 {
            let [wet, dry] = cut(&sand, |c| c.0.y - WET);
            fan(&wet, scaled(self.beach, 0.62));
            fan(&dry, self.beach);
        }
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
            let sea = -self.slope(q).normalize_or_zero().as_vec2() * scale;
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

    /// Adds the given share of the trees. Every tree has the same place at each level of detail.
    fn trees(&self, f: &mut Facets, square: Square, share: f64) {
        let groves = (square.side() / GROVE) as i64;
        let (west, north) = (square.x as i64 * groves, square.z as i64 * groves);
        let area = (GROVE / 1000.0).powi(2);
        for (x, z) in (west..west + groves).flat_map(|x| (north..north + groves).map(move |z| (x, z))) {
            let from = DVec2::new(x as f64, z as f64) * GROVE;
            let mut plant = |salt: u64, density: f64, chance: &dyn Fn(DVec2) -> f64| {
                let mut dice = Dice::at(x, z, salt);
                // The fraction of a tree decides by chance.
                let count = (density * area + dice.roll() as f64) as usize;
                for n in 0..count {
                    let p = from + DVec2::new(dice.roll() as f64, dice.roll() as f64) * GROVE;
                    let (luck, size, tone) = (dice.roll() as f64, dice.between(5.0, 12.0), dice.roll());
                    if (n as f64) < count as f64 * share && luck < chance(p) && self.fertile(p) {
                        self.tree(f, p, square.corner(), size, tone);
                    }
                }
            };
            plant(100, WOODS, &|p| (OPEN + (WOODS - OPEN) * natural_woods(p)) / WOODS);
            for (i, forest) in self.forests.iter().enumerate() {
                if (from + GROVE / 2.0).distance(forest.center) < forest.radius * 1.2 + GROVE {
                    plant(101 + i as u64, forest.density, &|p| forest.share(p));
                }
            }
        }
    }

    /// Whether a tree can grow at a place.
    fn fertile(&self, p: DVec2) -> bool {
        let height = self.ground(p);
        height > 5.5 && self.bareness(p, height) < 0.25 && self.terrain.strips.iter().all(|s| s.outside(p.x, p.y) > 20.0) && self.slope(p).length() < 0.6
    }

    fn tree(&self, f: &mut Facets, p: DVec2, corner: DVec2, size: f32, tone: f32) {
        let local = p - corner;
        let foot = Vec3::new(local.x as f32, self.ground(p) as f32 - 0.5, local.y as f32);
        let color = scaled(self.forest, 0.6 + 0.8 * tone);
        let corners: [Vec3; 4] = std::array::from_fn(|i| {
            let turn = i as f32 * std::f32::consts::FRAC_PI_2 + tone * 1.5;
            foot + Vec3::new(turn.cos() * size * 0.36, size * 0.12, turn.sin() * size * 0.36)
        });
        for i in 0..4 {
            f.tri([foot + Vec3::Y * size, corners[(i + 1) % 4], corners[i]], color);
        }
    }
}

impl Forest {
    /// Density at a place from 0 to 1, with an irregular edge.
    fn share(&self, p: DVec2) -> f64 {
        let edge = p.distance(self.center) / self.radius + (noise(p / 260.0) - 0.5) * 0.4;
        smooth((1.0 - edge) / 0.12)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skirts_face_outward_and_up() {
        // Borders run with the square on their left, seen from above.
        for (a, b, outward) in [(Vec3::X, Vec3::ZERO, Vec3::NEG_Z), (Vec3::ZERO, Vec3::Z, Vec3::NEG_X), (Vec3::ZERO, Vec3::X, Vec3::Z), (Vec3::Z, Vec3::ZERO, Vec3::X)] {
            for t in skirt(a * 16.0, b * 16.0, outward, 16.0) {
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
}
