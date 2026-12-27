use crate::Vec3;
use crate::quantity::*;
use schemars::JsonSchema;
use serde::Deserialize;

/// Vehicle whose model stands on the ground at y = 0.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Vehicle {
    #[schemars(extend("above" = "0m", "most" = "100m"))]
    pub length: Length,
    #[schemars(extend("above" = "0m", "most" = "100m"))]
    pub width: Length,
    /// Height of the body with its turret, but without antennas.
    #[schemars(extend("above" = "0m", "most" = "100m"))]
    pub height: Length,
    /// Middle of the body, about which the vehicle turns and at which weapons aim.
    #[schemars(with = "ModelPoint")]
    pub center: Vec3,
    /// Lowest points of the outer wheels or of the ends of the tracks, which stand on the ground.
    #[schemars(with = "Vec<ModelPoint>", length(min = 3, max = 100))]
    pub contacts: Vec<Vec3>,
    /// Highest speed on firm level ground, such as that of an airfield.
    #[schemars(extend("above" = "0m/s", "most" = "500km/h"))]
    pub max_speed: Speed,
    /// Highest speed backward.
    #[schemars(extend("above" = "0m/s", "most" = "500km/h"))]
    pub reverse_speed: Speed,
    /// Time to reach nine tenths of the highest speed from rest on firm level ground.
    #[schemars(extend("above" = "0s"))]
    pub response: Duration,
    pub steering: Steering,
    /// Steepest slope that the vehicle climbs.
    #[schemars(extend("above" = "0deg", "most" = "45deg"))]
    pub climb: Angle,
    /// Deepest water that the vehicle can wade through.
    #[serde(default = "ford")]
    #[schemars(extend("least" = "0m"))]
    pub ford: Length,
    /// Time for which the burning wreck stays.
    #[serde(default = "wreck")]
    pub wreck_stays: Duration,
}

/// How a vehicle turns.
#[derive(Clone, Copy, Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Steering {
    /// On tracks, also on the spot, up to a rate.
    Pivot(#[schemars(extend("above" = "0deg/s"))] AngularRate),
    /// On wheels, along a circle whose smallest radius is given.
    Radius(#[schemars(extend("above" = "0m"))] Length),
}

fn ford() -> Length {
    Length(1.0)
}

fn wreck() -> Duration {
    Duration(300.0)
}
