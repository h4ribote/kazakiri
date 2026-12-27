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
    /// Drives over land on tracks or wheels.
    Vehicle(Vehicle),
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
    #[schemars(with = "ModelPoint")]
    pub center: Vec3,
    #[schemars(extend("least" = "5m", "most" = "100m"))]
    pub length: Length,
    pub mass: MassLimits,
    pub wing: Wing,
    pub engine: Engine,
    pub performance: Performance,
    #[schemars(length(min = 3))]
    pub legs: Vec<Leg>,
    /// Outermost points of the airframe, which scrape over the ground or break.
    #[schemars(with = "Vec<ModelPoint>", length(min = 1))]
    pub hull: Vec<Vec3>,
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
    #[schemars(extend("above" = "0N"))]
    pub reheat: Force,
    pub dry_flow: MassFlow,
    pub reheat_flow: MassFlow,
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
    #[schemars(extend("above" = "0m/s"))]
    pub sea_speed: FlightSpeed,
    /// Level speed with reheat at `altitude`.
    #[schemars(extend("above" = "0m/s"))]
    pub high_speed: FlightSpeed,
    #[schemars(extend("above" = "0m"))]
    pub altitude: Length,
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

/// Ship whose model floats with the waterline at y = 0.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Ship {
    #[schemars(extend("above" = "0m", "most" = "1km"))]
    pub length: Length,
    #[schemars(extend("above" = "0m", "most" = "200m"))]
    pub beam: Length,
    #[schemars(extend("above" = "0m", "most" = "100m"))]
    pub draft: Length,
    /// Middle of the hull, about which the ship turns and at which weapons aim.
    #[schemars(with = "ModelPoint")]
    pub center: Vec3,
    #[schemars(extend("above" = "0m/s", "most" = "200kt"))]
    pub max_speed: Speed,
    /// Time to reach nine tenths of the ordered speed from rest.
    #[schemars(extend("above" = "0s"))]
    pub response: Duration,
    /// Radius of the turning circle at full rudder.
    #[schemars(extend("above" = "0m", "most" = "20km"))]
    pub turning_radius: Length,
    /// Time from destruction until the ship has disappeared.
    #[serde(default = "sinking")]
    #[schemars(extend("above" = "0s"))]
    pub sinks_in: Duration,
}

fn sinking() -> Duration {
    Duration(90.0)
}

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
    #[schemars(extend("most" = "500g"))]
    pub acceleration: Acceleration,
    #[schemars(extend("above" = "0s", "most" = "60min"))]
    pub time: Duration,
    /// Speed that a throttled engine holds.
    #[serde(default)]
    #[schemars(extend("above" = "0m/s", "most" = "15mach"))]
    pub speed: Option<FlightSpeed>,
}

/// Cloud of reflecting particles. It keeps the speed of its launcher only for a moment, so that it falls behind and hardly moves over the ground.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Cloud {
    /// Speed at which the cloud falls in the end.
    #[schemars(extend("most" = "300m/s"))]
    pub sink: Speed,
    /// Time in which the air takes most of the initial speed.
    #[serde(default = "slowing")]
    pub slowing: Duration,
    /// Time until the cloud has spread to its full radar cross section.
    pub bloom: Duration,
    /// Time after which nothing is left; the echo fades during the second half of it.
    #[schemars(extend("above" = "0s", "most" = "60min"))]
    pub lifetime: Duration,
}

fn slowing() -> Duration {
    Duration(0.4)
}

#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Fixed {
    /// Height of components without a mount above the ground. Optics are at the top of the body instead.
    #[serde(default = "raised")]
    #[schemars(extend("least" = "0m", "most" = "1km"))]
    pub height: Length,
    /// Width, height and length of the body, which stands on the ground. It replaces `size`.
    #[serde(default)]
    #[schemars(extend("above" = "0m", "most" = "1km"))]
    pub body: Option<[Length; 3]>,
}

fn raised() -> Length {
    Length(5.0)
}
