use crate::Vec3;
use crate::quantity::*;
use schemars::JsonSchema;
use serde::Deserialize;

#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Aircraft {
    /// Center of mass.
    #[schemars(with = "ModelPoint")]
    pub center: Vec3,
    #[schemars(extend("least" = "5m", "most" = "100m"))]
    pub length: Length,
    pub mass: MassLimits,
    pub wing: Wing,
    pub engine: Engine,
    pub performance: Performance,
    /// Three or more, or an empty list for an aircraft that starts in the air and lands on its belly.
    pub legs: Vec<Leg>,
    /// Outermost points of the airframe, which scrape over the ground or break.
    #[schemars(with = "Vec<ModelPoint>", length(min = 1))]
    pub hull: Vec<Vec3>,
    /// End of the hook that hangs down with the landing gear before a landing on a deck, where it catches a wire.
    #[serde(default)]
    #[schemars(with = "Option<ModelPoint>")]
    pub hook: Option<Vec3>,
    /// A human flies it from afar, and gives course, height and speed while looking through its camera.
    #[serde(default)]
    pub remote: bool,
    /// A crew flies it, and a human in it only gives course, height and speed.
    #[serde(default)]
    pub commanded: bool,
    #[serde(default)]
    pub overrides: Overrides,
}

#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MassLimits {
    /// Ready to fly with stores but without fuel.
    #[schemars(extend("above" = "0kg"))]
    pub empty: Mass,
    #[schemars(extend("above" = "0kg"))]
    pub fuel: Mass,
}

#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Wing {
    #[schemars(extend("above" = "0m2"))]
    pub area: Area,
    #[schemars(extend("least" = "3m", "most" = "100m"))]
    pub span: Length,
    /// Angle of attack with the most lift.
    #[schemars(extend("above" = "0deg", "most" = "45deg"))]
    pub stall: Angle,
}

#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Engine {
    /// Static thrust at sea level.
    #[schemars(extend("above" = "0N"))]
    pub dry: Force,
    /// The same with reheat. An engine without it leaves out `reheat_flow` and the speeds with reheat as well.
    #[serde(default)]
    #[schemars(extend("above" = "0N"))]
    pub reheat: Option<Force>,
    pub dry_flow: MassFlow,
    #[serde(default)]
    pub reheat_flow: Option<MassFlow>,
    /// Time to follow a change of the lever.
    #[schemars(extend("above" = "0s"))]
    pub spool: Duration,
}

/// Goals that the solved coefficients meet, with half fuel unless noted.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Performance {
    /// Level speed near the sea without reheat.
    #[schemars(extend("above" = "0m/s"))]
    pub dry_speed: FlightSpeed,
    /// Level speed near the sea with reheat.
    #[serde(default)]
    #[schemars(extend("above" = "0m/s"))]
    pub sea_speed: Option<FlightSpeed>,
    /// Level speed with reheat at `altitude`.
    #[serde(default)]
    #[schemars(extend("above" = "0m/s"))]
    pub high_speed: Option<FlightSpeed>,
    #[serde(default)]
    #[schemars(extend("above" = "0m"))]
    pub altitude: Option<Length>,
    /// Approach speed with flaps and a quarter of the fuel, which is 1.2 times the stalling speed.
    #[schemars(extend("above" = "0m/s"))]
    pub landing_speed: FlightSpeed,
    /// Reached at the lowest speed that allows the highest load.
    #[schemars(extend("above" = "0deg/s"))]
    pub roll_rate: AngularRate,
    /// Load factors in g.
    #[schemars(extend("exclusiveMinimum" = 1))]
    pub max_load: f64,
    #[schemars(range(max = 0.0))]
    pub min_load: f64,
}

#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Leg {
    /// Lowest point of the tire while the aircraft stands still.
    #[schemars(with = "ModelPoint")]
    pub at: Vec3,
    #[serde(default)]
    pub steers: bool,
    #[serde(default)]
    pub brakes: bool,
}

/// Coefficients given by hand instead of being solved.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Overrides {
    #[serde(default)]
    #[schemars(extend("exclusiveMinimum" = 0))]
    pub lift_max: Option<f64>,
    #[serde(default)]
    #[schemars(extend("exclusiveMinimum" = 0))]
    pub drag_subsonic: Option<f64>,
    #[serde(default)]
    #[schemars(extend("exclusiveMinimum" = 0))]
    pub drag_transonic: Option<f64>,
    #[serde(default)]
    #[schemars(extend("exclusiveMinimum" = 0))]
    pub drag_supersonic: Option<f64>,
}
