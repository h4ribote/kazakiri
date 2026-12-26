//! Repeatable noise for landscapes.

use glam::DVec2;

fn hash(x: i64, y: i64) -> f64 {
    let mut h = (x as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (y as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F);
    h = (h ^ (h >> 29)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    h = (h ^ (h >> 32)).wrapping_mul(0x94D0_49BB_1331_11EB);
    ((h ^ (h >> 31)) >> 11) as f64 / (1u64 << 53) as f64
}

/// Rounds down with conversions, because the library function is a slow call on processors without a rounding instruction.
fn floor(x: f64) -> i64 {
    let whole = x as i64;
    whole - (whole as f64 > x) as i64
}

/// Place in the noise where a seed reads it. Seed 0 leaves it in place.
pub fn shift(seed: u32) -> DVec2 {
    DVec2::new(hash(seed as i64, 0), hash(0, seed as i64)) * 1e7
}

/// Smooth value noise from 0 to 1 with one cell per unit.
pub fn noise(p: DVec2) -> f64 {
    let (x, y) = (floor(p.x), floor(p.y));
    let f = p - DVec2::new(x as f64, y as f64);
    let s = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
    let row = |y: i64| hash(x, y) + (hash(x + 1, y) - hash(x, y)) * s.x;
    row(y) + (row(y + 1) - row(y)) * s.y
}

/// Layered noise from 0 to 1.
pub fn layered(mut p: DVec2, octaves: usize) -> f64 {
    let (mut sum, mut weight, mut total) = (0.0, 1.0, 0.0);
    for _ in 0..octaves {
        sum += noise(p) * weight;
        total += weight;
        weight *= 0.5;
        // Rotating between layers hides the grid directions.
        p = DVec2::new(p.x * 1.6 - p.y * 1.2, p.x * 1.2 + p.y * 1.6) + 17.3;
    }
    sum / total
}

/// Slope per unit that layered noise never exceeds. Every layer is as steep as the first one, because it has half of its height on half of its length.
pub fn steepest(octaves: usize) -> f64 {
    /// Largest slope of the curve between two corners of a cell, in both directions together.
    const SINGLE: f64 = 1.875 * std::f64::consts::SQRT_2;
    let total: f64 = (0..octaves).map(|i| 0.5f64.powi(i as i32)).sum();
    SINGLE * octaves as f64 / total
}

pub fn smooth(x: f64) -> f64 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// Repeatable pseudo random numbers from 0 to 1.
pub struct Dice(u64);

impl Dice {
    pub fn new(seed: u64) -> Dice {
        Dice(seed)
    }

    /// Dice of a square on the map.
    pub fn at(x: i64, z: i64, salt: u64) -> Dice {
        Dice((x as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F) ^ (z as u64).wrapping_mul(0x1656_67B1_9E37_79F9) ^ salt.wrapping_mul(0x27D4_EB2F_1656_67C5))
    }

    pub fn roll(&mut self) -> f32 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut h = self.0;
        h = (h ^ (h >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        h = (h ^ (h >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((h ^ (h >> 31)) >> 40) as f32 / (1u64 << 24) as f32
    }

    pub fn between(&mut self, low: f32, high: f32) -> f32 {
        low + (high - low) * self.roll()
    }

    /// The same with the precision of places.
    pub fn within(&mut self, [low, high]: [f64; 2]) -> f64 {
        low + (high - low) * self.roll() as f64
    }

    /// Index of one of several choices in proportion to their weights, or nothing if all of them are 0.
    pub fn choose(&mut self, weights: impl Iterator<Item = f64> + Clone) -> Option<usize> {
        let mut left = weights.clone().sum::<f64>() * self.roll() as f64;
        let mut last = None;
        for (i, weight) in weights.enumerate().filter(|(_, w)| *w > 0.0) {
            last = Some(i);
            if left < weight {
                break;
            }
            left -= weight;
        }
        last
    }
}
