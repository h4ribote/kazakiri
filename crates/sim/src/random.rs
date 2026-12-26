//! Repeatable random numbers. Every world owns one generator, which makes runs with equal seeds identical.

#[derive(Clone, Debug)]
pub struct Random(u64);

impl Random {
    pub fn new(seed: u64) -> Random {
        Random(seed)
    }

    /// Uniform from 0 to 1.
    pub fn roll(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut h = self.0;
        h = (h ^ (h >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        h = (h ^ (h >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((h ^ (h >> 31)) >> 11) as f64 / (1u64 << 53) as f64
    }

    /// Normally distributed with a standard deviation of 1.
    pub fn normal(&mut self) -> f64 {
        let r = (-2.0 * (1.0 - self.roll()).ln()).sqrt();
        r * (std::f64::consts::TAU * self.roll()).cos()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_repeat_and_are_spread_evenly() {
        let (mut a, mut b) = (Random::new(5), Random::new(5));
        let values: Vec<f64> = (0..10_000).map(|_| a.roll()).collect();
        assert!(values.iter().all(|v| *v == b.roll() && (0.0..1.0).contains(v)));
        assert!((values.iter().sum::<f64>() / 10_000.0 - 0.5).abs() < 0.02);
        let normal: Vec<f64> = (0..10_000).map(|_| a.normal()).collect();
        assert!((normal.iter().map(|v| v * v).sum::<f64>() / 10_000.0 - 1.0).abs() < 0.06);
    }
}
