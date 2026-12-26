//! Lines of sight between points near the ground.
//!
//! Many eyes look over the same land again and again. The heights on a grid are remembered, and only where a line comes close to them the exact height decides.

use glam::DVec3;
use kazakiri_terrain::Terrain;
use std::collections::HashMap;

/// Distance between two points of the grid.
const GRID: f64 = 8.0;
/// Points along the side of a tile.
const SIDE: usize = 32;
/// Largest difference between the ground and the plane between the points of the grid.
const ROUGHNESS: f64 = 1.0;
/// Shortest way between two looks at the ground, and the steepest ground that longer ones do not miss, as rise per metre.
const STRIDE: f64 = 4.0;
const STEEP: f64 = 2.0;

/// Heights of a square with the points on all four edges. Points without a known height hold no number.
type Tile = Box<[f32; (SIDE + 1) * (SIDE + 1)]>;

/// Heights that lines of sight have met.
#[derive(Default)]
pub(crate) struct Relief {
    tiles: Vec<Tile>,
    /// Index of the tile for every known square.
    index: HashMap<(i32, i32), usize>,
    /// The square that was used last, because lines stay in it for a while.
    last: Option<((i32, i32), usize)>,
}

impl Relief {
    fn tile(&mut self, square: (i32, i32)) -> &mut Tile {
        let i = match self.last {
            Some((last, i)) if last == square => i,
            _ => *self.index.entry(square).or_insert_with(|| {
                self.tiles.push(Box::new([f32::NAN; (SIDE + 1) * (SIDE + 1)]));
                self.tiles.len() - 1
            }),
        };
        self.last = Some((square, i));
        &mut self.tiles[i]
    }

    /// Height of the ground, about.
    fn height(&mut self, terrain: &Terrain, x: f64, z: f64) -> f64 {
        let side = SIDE as i32;
        let (u, w) = (x / GRID, z / GRID);
        let (i, k) = (u.floor(), w.floor());
        let (s, t) = (u - i, w - k);
        let (i, k) = (i as i32, k as i32);
        let tile = self.tile((i.div_euclid(side), k.div_euclid(side)));
        let corner = k.rem_euclid(side) as usize * (SIDE + 1) + i.rem_euclid(side) as usize;
        let mut point = |east: usize, south: usize| {
            let height = &mut tile[corner + south * (SIDE + 1) + east];
            if height.is_nan() {
                *height = terrain.ground((i + east as i32) as f64 * GRID, (k + south as i32) as f64 * GRID) as f32;
            }
            *height as f64
        };
        let mut row = |south: usize| point(0, south) * (1.0 - s) + point(1, south) * s;
        row(0) * (1.0 - t) + row(1) * t
    }

    /// Depth below the ground at which the line between two points passes the first land that hides one from the other. The ground at both ends does not count.
    pub fn hides(&mut self, terrain: &Terrain, from: DVec3, to: DVec3) -> Option<f64> {
        if terrain.overlooks(from, to) {
            return None;
        }
        let length = from.distance(to);
        let mut way = STRIDE.min(length / 2.0);
        while way < length {
            let p = from.lerp(to, way / length);
            let mut free = p.y - self.height(terrain, p.x, p.z);
            if free < ROUGHNESS {
                free = p.y - terrain.ground(p.x, p.z);
                if free < 0.0 {
                    return Some(self.depth(terrain, from, to, way / length, -free));
                }
            }
            way += (free / STEEP).max(STRIDE);
        }
        None
    }

    /// Follows a line under the ground from a share of its length until it comes nearer to the surface again.
    fn depth(&mut self, terrain: &Terrain, from: DVec3, to: DVec3, start: f64, mut depth: f64) -> f64 {
        let step = GRID / from.distance(to);
        let mut way = start + step;
        while way < 1.0 {
            let p = from.lerp(to, way);
            let here = self.height(terrain, p.x, p.z) - p.y;
            if here <= depth {
                break;
            }
            depth = here;
            way += step;
        }
        depth
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::random::Random;
    use kazakiri_data::Library;
    use std::path::Path;

    #[test]
    fn lines_near_the_ground_are_exact() {
        let library = Library::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packs")).unwrap();
        let terrain = Terrain::new(&library.maps[&"std:archipelago".into()]).unwrap();
        let (mut relief, mut random) = (Relief::default(), Random::new(1));
        let (mut open, mut wrong, mut count) = (0, 0, 0);
        while count < 3000 {
            // Two points at the height of a vehicle on the main island, up to 2 km apart.
            let mut place = |x: f64, z: f64, reach: f64| {
                let (x, z) = (x + (random.roll() - 0.5) * reach, z + (random.roll() - 0.5) * reach);
                DVec3::new(x, terrain.ground(x, z) + 2.0, z)
            };
            let a = place(7000.0, -600.0, 13_000.0);
            let b = place(a.x, a.z, 2800.0);
            if a.y < 2.0 || b.y < 2.0 {
                continue;
            }
            count += 1;
            let steps = a.distance(b).ceil() as usize;
            let clear = (1..steps).all(|i| {
                let p = a.lerp(b, i as f64 / steps as f64);
                p.y >= terrain.ground(p.x, p.z)
            });
            open += clear as usize;
            wrong += (clear == relief.hides(&terrain, a, b).is_some()) as usize;
        }
        println!("{open} of {count} lines are open, {wrong} wrong answers");
        assert!(open > 300 && open < 2700 && wrong < 10);
    }
}
