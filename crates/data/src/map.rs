//! Maps: terrain built from layers, airfields, objects and weather.

use crate::quantity::{Angle, Length, Point};
use crate::{Id, IndexMap, Text};
use schemars::JsonSchema;
use serde::Deserialize;

#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Map {
    pub name: Text,
    #[serde(default)]
    pub description: Text,
    /// Side of the square that contains all land, centered on `[0, 0]`. The sea continues beyond it.
    pub size: Length,
    /// Depth of the sea away from land.
    #[serde(default = "depth")]
    pub depth: Length,
    /// Terrain, applied in the order of the file. Later layers build on the earlier ones.
    #[serde(default)]
    pub layers: IndexMap<String, Layer>,
    #[serde(default)]
    pub ground: Ground,
    #[serde(default)]
    pub forests: IndexMap<String, Forest>,
    /// Airfields flatten the ground around them and keep their approaches clear.
    #[serde(default)]
    pub airfields: IndexMap<String, Airfield>,
    #[serde(default)]
    pub objects: IndexMap<String, Object>,
    /// Named points that missions can refer to.
    #[serde(default)]
    pub places: IndexMap<String, Point>,
    #[serde(default)]
    pub environment: Environment,
}

fn depth() -> Length {
    Length(45.0)
}

#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Layer {
    /// Island with an irregular coast and mountains.
    Island {
        at: Point,
        radius: Length,
        peak: Length,
        /// Changes the shape without moving the island.
        #[serde(default)]
        seed: u32,
        /// Irregularity of the coast from 0 to 1.
        #[serde(default = "roughness")]
        roughness: f64,
    },
    /// Grayscale PNG next to the map file; black and white stand for the two heights.
    Heightmap { file: String, at: Point, size: [Length; 2], height: [Length; 2] },
    /// Level area that blends into its surroundings.
    Plateau { at: Point, radius: Length, height: Length, blend: Length },
}

fn roughness() -> f64 {
    0.9
}

/// Colors as "#rrggbb".
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
#[schemars(transform = crate::schema::colors)]
pub struct Ground {
    pub beach: String,
    pub low: String,
    pub forest: String,
    pub high: String,
    pub cliff: String,
    /// Height at which vegetation gives way to bare ground.
    pub tree_line: Length,
    pub sea_deep: String,
    pub sea_bright: String,
}

impl Default for Ground {
    fn default() -> Self {
        Ground {
            beach: "#c4b68c".into(),
            low: "#627a42".into(),
            forest: "#3e5834".into(),
            high: "#8e887e".into(),
            cliff: "#766e64".into(),
            tree_line: Length(520.0),
            sea_deep: "#1c527a".into(),
            sea_bright: "#2c6c92".into(),
        }
    }
}

#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Forest {
    pub at: Point,
    pub radius: Length,
    /// Trees per square kilometre.
    pub density: f64,
}

#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Airfield {
    pub name: Text,
    /// Middle of the runway.
    pub at: Point,
    /// Direction of takeoff, clockwise from north.
    pub heading: Angle,
    #[serde(default = "runway_length")]
    pub length: Length,
    #[serde(default = "runway_width")]
    pub width: Length,
    pub elevation: Length,
}

fn runway_length() -> Length {
    Length(2600.0)
}

fn runway_width() -> Length {
    Length(48.0)
}

/// Unit that belongs to the map, such as a building.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Object {
    pub unit: Id,
    pub at: Point,
    #[serde(default)]
    pub heading: Angle,
    /// Airfield whose runway defines the position: `at` is then measured to its right and along it.
    #[serde(default)]
    pub airfield: Option<String>,
}

/// Light and weather. A mission may replace single values.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
#[schemars(transform = crate::schema::colors)]
pub struct Environment {
    /// Direction from which the sun shines, clockwise from north, and its height above the horizon.
    pub sun_heading: Angle,
    pub sun_elevation: Angle,
    pub sun_color: String,
    /// Distance at which haze hides everything.
    pub visibility: Length,
    pub haze: String,
    pub sky: String,
    /// Share of the sky that is covered by clouds from 0 to 1.
    pub clouds: f64,
    pub cloud_base: Length,
    pub cloud_top: Length,
}

impl Default for Environment {
    fn default() -> Self {
        Environment {
            sun_heading: Angle(228f64.to_radians()),
            sun_elevation: Angle(46f64.to_radians()),
            sun_color: "#fff9ee".into(),
            visibility: Length(42_000.0),
            haze: "#b3c9de".into(),
            sky: "#265492".into(),
            clouds: 0.3,
            cloud_base: Length(1300.0),
            cloud_top: Length(2600.0),
        }
    }
}
