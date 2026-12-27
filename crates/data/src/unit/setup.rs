//! Setting up of whole vehicles.

use crate::IndexMap;
use crate::quantity::*;
use schemars::{JsonSchema, Schema, SchemaGenerator};
use serde::Deserialize;
use std::borrow::Cow;

/// Unfolding of a vehicle that stands still, which some of its components need before they work.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Setup {
    /// Moving parts by name with the time that each of them takes, in the order in which they move. Packing runs through them backward. Models follow the input `setup.<stage>`.
    #[schemars(with = "IndexMap<String, StageTime>")]
    pub stages: IndexMap<String, Duration>,
    /// Components that work only while everything is unfolded.
    pub needs: Vec<String>,
    /// Time for packing as a share of that for setting up.
    #[serde(default = "quicker")]
    #[schemars(range(max = 10.0), extend("exclusiveMinimum" = 0))]
    pub packing: f64,
    /// Steepest ground on which the vehicle sets up.
    #[serde(default = "gentle")]
    #[schemars(extend("above" = "0deg", "most" = "45deg"))]
    pub steepest: Angle,
    /// Mounts of components that are raised, with the mounts at whose places they are while everything is unfolded.
    #[serde(default)]
    pub mounts: IndexMap<String, String>,
}

impl Setup {
    /// Time in seconds for setting up.
    pub fn time(&self) -> f64 {
        self.stages.values().map(|t| **t).sum()
    }

    /// How far a stage has come, from 0 to 1, after a time of setting up.
    pub fn stage(&self, name: &str, done: f64) -> Option<f64> {
        let (index, _, time) = self.stages.get_full(name)?;
        let start: f64 = self.stages.values().take(index).map(|t| **t).sum();
        Some(((done - start) / **time).clamp(0.0, 1.0))
    }
}

fn quicker() -> f64 {
    0.7
}

fn gentle() -> Angle {
    Angle(8f64.to_radians())
}

/// Schema of the time of a stage.
struct StageTime;

impl JsonSchema for StageTime {
    fn schema_name() -> Cow<'static, str> {
        "StageTime".into()
    }
    fn inline_schema() -> bool {
        true
    }
    fn json_schema(generator: &mut SchemaGenerator) -> Schema {
        let mut schema = Duration::json_schema(generator);
        schema.insert("above".into(), "0s".into());
        schema.insert("most".into(), "10min".into());
        schema
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stages_follow_each_other() {
        let setup: Setup = toml::from_str("stages = { legs = '10s', mast = '30s' }\nneeds = []").unwrap();
        let at = |done: f64| ["legs", "mast"].map(|name| setup.stage(name, done).unwrap());
        assert_eq!([0.0, 5.0, 10.0, 25.0, 40.0].map(at), [[0.0, 0.0], [0.5, 0.0], [1.0, 0.0], [1.0, 0.5], [1.0, 1.0]]);
        assert_eq!((setup.time(), setup.stage("hook", 5.0)), (40.0, None));
    }
}
