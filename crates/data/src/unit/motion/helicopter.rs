use super::MassLimits;
use crate::Vec3;
use crate::quantity::*;
use schemars::JsonSchema;
use serde::Deserialize;

#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Helicopter {
    /// Center of mass, which hangs below the rotor.
    #[schemars(with = "ModelPoint")]
    pub center: Vec3,
    /// Outermost points of the airframe without the rotors.
    #[schemars(with = "Vec<ModelPoint>", length(min = 1))]
    pub hull: Vec<Vec3>,
    pub rotor: Rotor,
    pub mass: MassLimits,
    /// Fuel that the engines burn while they carry the full helicopter.
    pub fuel_flow: MassFlow,
    /// Lowest points of the landing gear while the helicopter stands, at least three.
    #[schemars(with = "Vec<ModelPoint>", length(min = 3))]
    pub contacts: Vec<Vec3>,
    /// Time in which the landing gear comes out or goes in. Without it the gear is fixed.
    #[serde(default)]
    #[schemars(extend("above" = "0s", "most" = "1min"))]
    pub gear: Option<Duration>,
    /// Level speed near the sea with half fuel and the gear up.
    #[schemars(extend("above" = "0m/s", "most" = "600km/h"))]
    pub max_speed: Speed,
    /// Highest rate of climb and of descent under power.
    #[schemars(extend("above" = "0m/s", "most" = "50m/s"))]
    pub climb_rate: Speed,
    /// Altitude at which the full helicopter can just hover.
    #[schemars(extend("above" = "0m", "most" = "12km"))]
    pub ceiling: Length,
    /// Rate of a turn in a hover.
    #[schemars(extend("above" = "0deg/s", "most" = "180deg/s"))]
    pub turn_rate: AngularRate,
    /// Highest load factor in g.
    #[schemars(range(min = 1.2, max = 10.0))]
    pub max_load: f64,
}

#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Rotor {
    /// Middle of the disc.
    #[schemars(with = "ModelPoint")]
    pub at: Vec3,
    #[schemars(extend("least" = "2m", "most" = "25m"))]
    pub radius: Length,
}
