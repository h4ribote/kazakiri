use super::yes;
use crate::quantity::*;
use crate::unit::Class;
use schemars::JsonSchema;
use serde::Deserialize;

/// Hears what makes noise in the water, and finds what is silent by its echo.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sonar {
    #[serde(default)]
    pub mount: Option<String>,
    /// Distance at which a unit at rest just hears the noise 1.
    #[schemars(extend("above" = "0m", "most" = "100km"))]
    pub range: Length,
    /// Own speed that halves the range.
    #[serde(default = "deaf_at")]
    #[schemars(extend("above" = "0m/s", "most" = "100m/s"))]
    pub deaf_at: Speed,
    /// Half of the width of the sector around the bow in which it hears. The rest lies behind the noise of the own screws.
    #[serde(default = "azimuth")]
    #[schemars(extend("above" = "0deg", "most" = "180deg"))]
    pub azimuth: Angle,
    /// Standard deviation of the direction of a sound that is just heard.
    #[serde(default = "error")]
    #[schemars(extend("above" = "0deg", "most" = "30deg"))]
    pub error: Angle,
    /// Distance at which a ping finds a side of 500 m2. Without it the sonar only listens.
    #[serde(default)]
    #[schemars(extend("above" = "0m", "most" = "100km"))]
    pub ping: Option<Length>,
    /// Time between two measurements.
    #[serde(default = "period")]
    #[schemars(extend("above" = "0s", "most" = "60s"))]
    pub period: Duration,
    /// Shortest time between two pings.
    #[serde(default = "interval")]
    #[schemars(extend("above" = "0s", "most" = "60min"))]
    pub interval: Duration,
    /// Classes that the sonar looks for; empty means ships, submarines, torpedoes, mines and decoys.
    #[serde(default)]
    pub detects: Vec<Class>,
    #[serde(default = "yes")]
    pub on: bool,
    /// Time in which the sonar comes out after it has been switched on, and goes back after it has been switched off.
    #[serde(default)]
    #[schemars(extend("above" = "0s", "most" = "60min"))]
    pub setup: Option<Duration>,
    /// Hangs on a cable behind the ship and hears in all directions.
    #[serde(default)]
    pub towed: Option<Towed>,
    /// Hangs on a cable below a helicopter and hears in all directions. It needs the time `setup`.
    #[serde(default)]
    pub dipped: Option<Dipped>,
}

/// Cable of a sonar below a helicopter. While the sonar is switched on, it goes down by itself as soon as the helicopter hovers low over water, and comes up when it does not.
#[derive(Clone, Copy, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Dipped {
    /// Depth of the sonar in the water. Where the water is shallower, it hangs above the ground.
    #[schemars(extend("above" = "0m", "most" = "1km"))]
    pub depth: Length,
    /// Greatest height of the wheels above the water at which it goes down. Helicopters descend to 15 m over water and no lower.
    #[schemars(extend("above" = "15m", "most" = "200m"))]
    pub below: Length,
    /// Highest speed over the water at which it goes down.
    #[schemars(extend("above" = "0m/s", "most" = "50m/s"))]
    pub slower: Speed,
}

/// Cable of a sonar behind a ship.
#[derive(Clone, Copy, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Towed {
    /// How much deeper than the ship the sonar hangs.
    #[serde(default)]
    #[schemars(extend("least" = "0m", "most" = "1km"))]
    pub depth: Length,
    /// Slowest and fastest speed at which it works. The cable sinks when the ship is slower, and shakes when it is faster.
    #[schemars(extend("least" = "0m/s", "most" = "100m/s", "rising" = "strictly"))]
    pub speed: [Speed; 2],
}

impl Sonar {
    /// Whether the sonar looks for a class.
    pub fn seeks(&self, class: Class) -> bool {
        if self.detects.is_empty() { matches!(class, Class::Ship | Class::Submarine | Class::Torpedo | Class::Mine | Class::Decoy) } else { self.detects.contains(&class) }
    }
}

fn deaf_at() -> Speed {
    Speed(12.0 * 1852.0 / 3600.0)
}

fn azimuth() -> Angle {
    Angle(150f64.to_radians())
}

fn error() -> Angle {
    Angle(1f64.to_radians())
}

fn period() -> Duration {
    Duration(1.0)
}

fn interval() -> Duration {
    Duration(8.0)
}
