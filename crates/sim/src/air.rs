//! Standard atmosphere up to the lower stratosphere.

pub const GRAVITY: f64 = 9.80665;
pub const SEA_DENSITY: f64 = 1.225;

const TROPOPAUSE: f64 = 11_000.0;
const LAPSE: f64 = 0.0065;
const SEA_TEMPERATURE: f64 = 288.15;
const GAS: f64 = 287.053;

#[derive(Clone, Copy, Debug)]
pub struct Air {
    pub density: f64,
    pub sound: f64,
}

pub fn at(altitude: f64) -> Air {
    let low = altitude.clamp(-1000.0, TROPOPAUSE);
    let temperature = SEA_TEMPERATURE - LAPSE * low;
    let power = GRAVITY / (GAS * LAPSE);
    let mut density = SEA_DENSITY * (temperature / SEA_TEMPERATURE).powf(power - 1.0);
    if altitude > TROPOPAUSE {
        density *= (-GRAVITY * (altitude - TROPOPAUSE) / (GAS * temperature)).exp();
    }
    Air { density, sound: (1.4 * GAS * temperature).sqrt() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_the_standard_atmosphere() {
        for (altitude, density, sound) in [(0.0, 1.225, 340.29), (5000.0, 0.7364, 320.55), (11_000.0, 0.3639, 295.07), (20_000.0, 0.0880, 295.07)] {
            let air = at(altitude);
            assert!((air.density / density - 1.0).abs() < 0.003, "{altitude}: {}", air.density);
            assert!((air.sound - sound).abs() < 0.2, "{altitude}: {}", air.sound);
        }
    }
}
