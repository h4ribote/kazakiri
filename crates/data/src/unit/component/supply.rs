use crate::quantity::*;
use schemars::JsonSchema;
use serde::Deserialize;

/// Restores units of the same side that stand near.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Supply {
    #[serde(default)]
    pub mount: Option<String>,
    pub gives: Vec<Goods>,
    /// Largest space between the hulls of both units.
    #[serde(default = "beside")]
    #[schemars(extend("least" = "0m", "most" = "500m"))]
    pub range: Length,
    /// Full loads of a launcher or gun, or full tanks, that the unit can hand over. Without it there is no end, and other suppliers beside the unit fill their own stock from it.
    #[serde(default)]
    #[schemars(range(min = 1, max = 1000))]
    pub stock: Option<u32>,
}

/// What a supplier gives.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Goods {
    /// Fills launchers and guns that have a `refill` time, one after the other.
    Ammunition,
    /// Fills the tanks of aircraft and helicopters. Vehicles and ships need no fuel.
    Fuel,
    /// Restores the health, and after that broken components. It takes nothing from the stock.
    Repair,
}

impl Goods {
    pub const ALL: [Goods; 3] = [Goods::Ammunition, Goods::Fuel, Goods::Repair];
}

fn beside() -> Length {
    Length(40.0)
}
