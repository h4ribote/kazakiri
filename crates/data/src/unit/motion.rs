//! Ways in which units move.

use crate::Vec3;
use crate::quantity::*;
use schemars::JsonSchema;
use serde::Deserialize;

#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Motion {
    /// Winged aircraft with full flight dynamics, solved from its stated performance.
    Aircraft(Box<Aircraft>),
    Ship(Ship),
    Missile(Missile),
    /// Floats in the air, spreads and fades, such as chaff.
    Cloud(Cloud),
    /// Stands on the ground.
    Fixed(Fixed),
}

#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Aircraft {
    /// Center of mass.
    #[schemars(with = "[f64; 3]")]
    pub center: Vec3,
    pub length: Length,
    pub mass: MassLimits,
    pub wing: Wing,
    pub engine: Engine,
    pub performance: Performance,
    pub legs: Vec<Leg>,
    /// Outermost points of the airframe, which scrape over the ground or break.
    #[schemars(with = "Vec<[f64; 3]>")]
    pub hull: Vec<Vec3>,
    #[serde(default)]
    pub overrides: Overrides,
}

#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MassLimits {
    /// Ready to fly with stores but without fuel.
    pub empty: Mass,
    pub fuel: Mass,
}

#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Wing {
    pub area: Area,
    pub span: Length,
    /// Angle of attack with the most lift.
    pub stall: Angle,
}

#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Engine {
    /// Static thrust at sea level.
    pub dry: Force,
    pub reheat: Force,
    pub dry_flow: MassFlow,
    pub reheat_flow: MassFlow,
    /// Time to follow a change of the lever.
    pub spool: Duration,
}

/// Goals that the solved coefficients meet, with half fuel unless noted.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Performance {
    /// Level speed near the sea without reheat.
    pub dry_speed: FlightSpeed,
    /// Level speed near the sea with reheat.
    pub sea_speed: FlightSpeed,
    /// Level speed with reheat at `altitude`.
    pub high_speed: FlightSpeed,
    pub altitude: Length,
    /// Approach speed with flaps and a quarter of the fuel, which is 1.2 times the stalling speed.
    pub landing_speed: FlightSpeed,
    /// Reached at the lowest speed that allows the highest load.
    pub roll_rate: AngularRate,
    /// Load factors in g.
    pub max_load: f64,
    pub min_load: f64,
}

#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Leg {
    /// Lowest point of the tire while the aircraft stands still.
    #[schemars(with = "[f64; 3]")]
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
    pub lift_max: Option<f64>,
    #[serde(default)]
    pub drag_subsonic: Option<f64>,
    #[serde(default)]
    pub drag_transonic: Option<f64>,
    #[serde(default)]
    pub drag_supersonic: Option<f64>,
}

/// Ship whose model floats with the waterline at y = 0.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Ship {
    pub length: Length,
    pub beam: Length,
    pub draft: Length,
    /// Middle of the hull, about which the ship turns and at which weapons aim.
    #[schemars(with = "[f64; 3]")]
    pub center: Vec3,
    pub max_speed: Speed,
    /// Time to reach nine tenths of the ordered speed from rest.
    pub response: Duration,
    /// Radius of the turning circle at full rudder.
    pub turning_radius: Length,
    /// Time from destruction until the ship has disappeared.
    #[serde(default = "sinking")]
    pub sinks_in: Duration,
}

fn sinking() -> Duration {
    Duration(90.0)
}

#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Missile {
    /// Point about which the model turns.
    #[serde(default)]
    #[schemars(with = "[f64; 3]")]
    pub center: Vec3,
    /// Burn one after the other from the launch. Without stages the unit falls like a bomb.
    #[serde(default)]
    pub stages: Vec<Stage>,
    /// Drag area divided by the mass, in square metres per kilogram.
    pub drag: f64,
    /// Highest sideways load in g.
    pub max_load: f64,
    /// Speed near the sea from which the fins reach `max_load`. Below it and in thin air the load shrinks with the dynamic pressure.
    #[serde(default = "corner_speed")]
    pub corner_speed: Speed,
    /// Below this speed the fins have no effect.
    #[serde(default = "stall_speed")]
    pub stall_speed: Speed,
    /// Time in which the airframe follows most of a change of the wanted acceleration.
    #[serde(default = "response")]
    pub response: Duration,
    /// Flight time after which the missile destroys itself.
    pub lifetime: Duration,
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

#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Stage {
    /// Thrust divided by the mass; zero lets the missile coast.
    pub acceleration: Acceleration,
    pub time: Duration,
    /// Speed that a throttled engine holds.
    #[serde(default)]
    pub speed: Option<FlightSpeed>,
}

/// Cloud of reflecting particles. It keeps the speed of its launcher only for a moment, so that it falls behind and hardly moves over the ground.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Cloud {
    /// Speed at which the cloud falls in the end.
    pub sink: Speed,
    /// Time in which the air takes most of the initial speed.
    #[serde(default = "slowing")]
    pub slowing: Duration,
    /// Time until the cloud has spread to its full radar cross section.
    pub bloom: Duration,
    /// Time after which nothing is left; the echo fades during the second half of it.
    pub lifetime: Duration,
}

fn slowing() -> Duration {
    Duration(0.4)
}

#[derive(Clone, Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Fixed {}
