//! Maps: terrain built from layers, airfields, objects and weather.

use crate::quantity::{Angle, Length, Point};
use crate::{Color, Id, IndexMap, Text};
use anyhow::{Result, ensure};
use schemars::JsonSchema;
use serde::Deserialize;

#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Map {
    pub name: Text,
    #[serde(default)]
    pub description: Text,
    /// Side of the square that contains all land, centered on `[0, 0]`. The sea continues beyond it.
    #[schemars(extend("above" = "0m"))]
    pub size: Length,
    /// Depth of the sea away from land.
    #[serde(default = "depth")]
    #[schemars(extend("above" = "0m"))]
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
    /// Named points. Missions on the map can write the name wherever they need a position.
    #[serde(default)]
    pub places: IndexMap<String, Point>,
    #[serde(default)]
    pub environment: Environment,
}

impl Map {
    /// Position of an object in the coordinates of the map. An unknown airfield is passed over.
    pub fn place(&self, object: &Object) -> Point {
        let Some(field) = object.airfield.as_ref().and_then(|f| self.airfields.get(f)) else { return object.at };
        let (sin, cos) = field.heading.sin_cos();
        let (right, along) = (object.at.east, object.at.north);
        Point { east: field.at.east + right * cos + along * sin, north: field.at.north - right * sin + along * cos }
    }

    /// Direction of an object, clockwise from north.
    pub fn heading(&self, object: &Object) -> f64 {
        let field = object.airfield.as_ref().and_then(|f| self.airfields.get(f));
        field.map_or(0.0, |f| *f.heading) + *object.heading
    }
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
        #[schemars(extend("above" = "0m"))]
        radius: Length,
        #[schemars(extend("least" = "0m"))]
        peak: Length,
        /// Changes the shape without moving the island.
        #[serde(default)]
        seed: u32,
        /// Irregularity of the coast from 0 to 1.
        #[serde(default = "roughness")]
        #[schemars(range(min = 0.0, max = 1.0))]
        roughness: f64,
    },
    /// Heights from an image, which replace the terrain of the earlier layers in its area.
    Heightmap {
        /// Grayscale PNG with 8 or 16 bits next to the map file. Its upper edge is in the north.
        file: String,
        /// Middle of the image.
        at: Point,
        /// Extent from west to east and from north to south.
        #[schemars(extend("above" = "0m"))]
        size: [Length; 2],
        /// Heights of black and white.
        height: [Length; 2],
        /// Width of the rim inside the image that blends into the surroundings; a tenth of the shorter side by default.
        #[serde(default)]
        #[schemars(extend("above" = "0m"))]
        blend: Option<Length>,
    },
    /// Level area that blends into its surroundings.
    Plateau {
        at: Point,
        #[schemars(extend("above" = "0m"))]
        radius: Length,
        height: Length,
        #[schemars(extend("above" = "0m"))]
        blend: Length,
    },
}

fn roughness() -> f64 {
    0.9
}

/// Colors of land and sea.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Ground {
    pub beach: Color,
    pub low: Color,
    pub forest: Color,
    pub high: Color,
    pub cliff: Color,
    /// Height at which vegetation gives way to bare ground.
    pub tree_line: Length,
    pub sea_deep: Color,
    pub sea_bright: Color,
    /// Water through which the bottom shines near the coast.
    pub sea_shallow: Color,
}

impl Default for Ground {
    fn default() -> Self {
        Ground {
            beach: Color::hex(0xc4b68c),
            low: Color::hex(0x627a42),
            forest: Color::hex(0x3e5834),
            high: Color::hex(0x8e887e),
            cliff: Color::hex(0x766e64),
            tree_line: Length(520.0),
            sea_deep: Color::hex(0x1c527a),
            sea_bright: Color::hex(0x2c6c92),
            sea_shallow: Color::hex(0x5aa3a2),
        }
    }
}

#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Forest {
    pub at: Point,
    #[schemars(extend("above" = "0m"))]
    pub radius: Length,
    /// Trees per square kilometre, at most 3000.
    #[schemars(range(min = 0.0, max = 3000.0))]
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
    #[schemars(extend("least" = "400m"))]
    pub length: Length,
    #[serde(default = "runway_width")]
    #[schemars(extend("least" = "15m", "most" = "120m"))]
    pub width: Length,
    #[schemars(extend("above" = "0m"))]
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
    /// Height above the ground or the sea, for what stands on something else.
    #[serde(default)]
    pub height: Length,
}

macro_rules! environment {
    ($($(#[$doc:meta])* $name:ident: $type:ty = $default:expr,)*) => {
        /// Light and weather. A mission may replace single values.
        #[derive(Clone, Debug, PartialEq, Deserialize, JsonSchema)]
        #[serde(default, deny_unknown_fields)]
        pub struct Environment {
            $($(#[$doc])* pub $name: $type,)*
        }

        impl Default for Environment {
            fn default() -> Self {
                Environment { $($name: $default,)* }
            }
        }

        /// Values of the environment of a map that a mission replaces.
        #[derive(Clone, Debug, Default, Deserialize, JsonSchema)]
        #[serde(default, deny_unknown_fields)]
        pub struct EnvironmentChange {
            $($(#[$doc])* pub $name: Option<$type>,)*
        }

        impl Environment {
            /// This environment with the given values in place of its own.
            pub fn changed(&self, change: &EnvironmentChange) -> Environment {
                Environment { $($name: change.$name.unwrap_or(self.$name),)* }
            }
        }
    };
}

environment! {
    /// Direction from which the sun shines, clockwise from north.
    sun_heading: Angle = Angle(228f64.to_radians()),
    /// Height of the sun above the horizon. Below the horizon only the dim light of the sky remains.
    #[schemars(extend("least" = "-90deg", "most" = "90deg"))]
    sun_elevation: Angle = Angle(46f64.to_radians()),
    sun_color: Color = Color::hex(0xfff9ee),
    /// Distance at which haze hides everything, from 100 m to 100 km.
    #[schemars(extend("least" = "100m", "most" = "100km"))]
    visibility: Length = Length(42_000.0),
    /// Color of distant things and of the sky at the horizon.
    haze: Color = Color::hex(0xb3c9de),
    /// Color of the sky overhead.
    sky: Color = Color::hex(0x265492),
    /// Share of the sky that is covered by clouds from 0 to 1.
    #[schemars(range(min = 0.0, max = 1.0))]
    clouds: f64 = 0.12,
    #[schemars(extend("above" = "0m"))]
    cloud_base: Length = Length(1300.0),
    cloud_top: Length = Length(2600.0),
}

impl Environment {
    /// Finds values that do not fit together. The range of each single value is part of its schema.
    pub fn check(&self) -> Result<()> {
        ensure!(self.cloud_top > self.cloud_base, "cloud_top must be above cloud_base, which is {:.0}m", *self.cloud_base);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missions_replace_single_values() {
        let map = Environment { visibility: Length(9000.0), ..Default::default() };
        let change: EnvironmentChange = toml::from_str("sun_elevation = \"4deg\"\nclouds = 0.8").unwrap();
        let both = map.changed(&change);
        assert_eq!((both.sun_elevation.to_degrees().round(), both.clouds), (4.0, 0.8));
        assert_eq!(Environment { sun_elevation: map.sun_elevation, clouds: map.clouds, ..both }, map);
    }

    #[test]
    fn mistakes_name_the_value() {
        let read = |text: &str| toml::from_str::<EnvironmentChange>(text).map_err(|e| e.to_string()).and_then(|c| Environment::default().changed(&c).check().map_err(|e| e.to_string()));
        assert_eq!(read(""), Ok(()));
        for (text, name) in [("cloud_top = \"900m\"", "cloud_top"), ("haze = \"blue\"", "\"blue\""), ("fog = 1", "fog")] {
            assert!(read(text).unwrap_err().contains(name), "{text}: {:?}", read(text));
        }
    }
}
