use crate::Vec3;
use crate::quantity::*;
use schemars::JsonSchema;
use serde::Deserialize;

#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Missile {
    /// Point about which the model turns.
    #[serde(default)]
    #[schemars(with = "ModelPoint")]
    pub center: Vec3,
    /// Burn one after the other from the launch. Without stages the unit falls like a bomb.
    #[serde(default)]
    pub stages: Vec<Stage>,
    /// Drag area divided by the mass, in square metres per kilogram.
    #[schemars(range(min = 0.0, max = 0.05))]
    pub drag: f64,
    /// Opens during the flight and slows a bomb down, so that an aircraft gets away from it even at a low height.
    #[serde(default)]
    pub brake: Option<Brake>,
    /// Highest sideways load in g.
    #[schemars(range(min = 0.0, max = 500.0))]
    pub max_load: f64,
    /// Speed near the sea from which the fins reach `max_load`. Below it and in thin air the load shrinks with the dynamic pressure.
    #[serde(default = "corner_speed")]
    #[schemars(extend("above" = "0m/s"))]
    pub corner_speed: Speed,
    /// Below this speed the fins have no effect.
    #[serde(default = "stall_speed")]
    pub stall_speed: Speed,
    /// Time in which the airframe follows most of a change of the wanted acceleration.
    #[serde(default = "response")]
    pub response: Duration,
    /// Flight time after which the missile destroys itself.
    #[schemars(extend("above" = "0s", "most" = "60min"))]
    pub lifetime: Duration,
    /// Speed at which it goes straight down after it has met the sea, until its fuse, the ground or its lifetime ends it. Without it, the surface of the sea ends the flight.
    #[serde(default)]
    #[schemars(extend("above" = "0m/s", "most" = "100m/s"))]
    pub sinks: Option<Speed>,
}

fn corner_speed() -> Speed {
    Speed(300.0)
}

fn stall_speed() -> Speed {
    Speed(80.0)
}

fn response() -> Duration {
    Duration(0.2)
}

/// Fins or a parachute that open after a release.
#[derive(Clone, Copy, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Brake {
    /// Time from the release until it opens.
    #[schemars(extend("above" = "0s", "most" = "60min"))]
    pub after: Duration,
    /// Drag area divided by the mass from then on, in square metres per kilogram.
    #[schemars(range(min = 0.0, max = 0.05))]
    pub drag: f64,
}

impl Missile {
    /// Drag area divided by the mass at an age.
    pub fn drag_at(&self, age: f64) -> f64 {
        self.brake.filter(|b| age >= *b.after).map_or(self.drag, |b| b.drag)
    }
}

#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Stage {
    /// Thrust divided by the mass; zero lets the missile coast.
    #[schemars(extend("most" = "500g"))]
    pub acceleration: Acceleration,
    #[schemars(extend("above" = "0s", "most" = "60min"))]
    pub time: Duration,
    /// Speed that a throttled engine holds.
    #[serde(default)]
    #[schemars(extend("above" = "0m/s", "most" = "15mach"))]
    pub speed: Option<FlightSpeed>,
}
