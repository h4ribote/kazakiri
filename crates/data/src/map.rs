//! Maps: terrain built from layers, airfields, roads, towns, vegetation, objects and weather.

use crate::place::Place;
use crate::plant::Growths;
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
    #[schemars(extend("above" = "0m", "most" = "500km"))]
    pub size: Length,
    /// Depth of the sea away from land.
    #[serde(default = "depth")]
    #[schemars(extend("above" = "0m", "most" = "10km"))]
    pub depth: Length,
    /// Terrain, applied in the order of the file. Later layers build on the earlier ones.
    #[serde(default)]
    pub layers: IndexMap<String, Layer>,
    #[serde(default)]
    pub ground: Ground,
    /// Plants that grow without being planned by an area.
    #[serde(default)]
    pub wild: Wild,
    /// Airfields flatten the ground around them and keep their approaches clear.
    #[serde(default)]
    pub airfields: IndexMap<String, Airfield>,
    /// Roads cut and fill the ground below them. Where two of them meet, there is a crossing.
    #[serde(default)]
    pub roads: IndexMap<String, Road>,
    #[serde(default)]
    pub towns: IndexMap<String, Town>,
    /// Woods, farmland and other areas with a surface of their own. A later one covers the earlier ones.
    #[serde(default)]
    pub areas: IndexMap<String, Area>,
    /// Walls, fences, power lines and other rows of props.
    #[serde(default)]
    pub lines: IndexMap<String, Line>,
    #[serde(default)]
    pub groups: IndexMap<String, Group>,
    #[serde(default)]
    pub objects: IndexMap<String, Object>,
    /// Named points. Missions on the map can write the name wherever they need a position, and so can the map itself.
    #[serde(default)]
    pub places: IndexMap<String, Landmark>,
    #[serde(default)]
    pub environment: Environment,
}

impl Map {
    /// Position on the map and direction, clockwise from north, of something that may be measured from an airfield. An unknown airfield is passed over.
    pub fn placed(&self, at: Point, heading: Angle, airfield: Option<&String>) -> (Point, f64) {
        let Some(field) = airfield.and_then(|f| self.airfields.get(f)) else { return (at, *heading) };
        (at.from(field.at, *field.heading), *field.heading + *heading)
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
        #[schemars(extend("least" = "0m", "most" = "10km"))]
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
        #[schemars(extend("least" = "100m", "most" = "500km"))]
        size: [Length; 2],
        /// Heights of black and white.
        #[schemars(extend("least" = "-10km", "most" = "10km"))]
        height: [Length; 2],
        /// Width of the rim inside the image that blends into the surroundings; a tenth of the shorter side by default.
        #[serde(default)]
        #[schemars(extend("least" = "10m"))]
        blend: Option<Length>,
    },
    /// Level area that blends into its surroundings.
    Plateau {
        at: Point,
        #[schemars(extend("above" = "0m"))]
        radius: Length,
        #[schemars(extend("least" = "-10km", "most" = "10km"))]
        height: Length,
        #[schemars(extend("least" = "10m"))]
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
    /// How much brighter crests and how much darker hollows are than even ground, from 0 to 1.
    #[schemars(range(min = 0.0, max = 1.0))]
    pub relief: f64,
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
            relief: 0.0,
            sea_deep: Color::hex(0x1c527a),
            sea_bright: Color::hex(0x2c6c92),
            sea_shallow: Color::hex(0x5aa3a2),
        }
    }
}

/// Natural vegetation below the tree line.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Wild {
    /// Plants on open land.
    pub open: Growths,
    /// Plants in the irregular woods between the open land.
    pub woods: Growths,
}

#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Road {
    /// Surface with a `road` entry.
    pub surface: Id,
    /// Points on the way.
    #[schemars(with = "Vec<Place>", length(min = 2, max = 1000))]
    pub through: Vec<Point>,
    #[serde(default)]
    pub course: Course,
    /// Props or plants along the road, such as power lines and avenues.
    #[serde(default)]
    pub beside: IndexMap<String, Beside>,
}

/// How a road goes from one of its points to the next.
#[derive(Clone, Copy, Debug, Default, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Course {
    /// In a smooth curve through all points.
    #[default]
    Curve,
    Straight,
    /// On a way that the program searches: around steep slopes and water, and in bends up a mountain.
    Search,
}

#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Beside {
    /// Its front faces the road. With a `joint` or `wires`, it looks along the road instead.
    #[serde(default)]
    pub prop: Option<Id>,
    #[serde(default)]
    pub plant: Option<Id>,
    /// Distance along the road. A prop with a `joint` needs none, because its pieces are set end to end.
    #[serde(default)]
    #[schemars(extend("least" = "0.5m"))]
    pub spacing: Option<Length>,
    /// Distance from the outer edge of the shoulder.
    #[serde(default = "verge")]
    #[schemars(extend("least" = "0m", "most" = "1km"))]
    pub offset: Length,
    #[serde(default)]
    pub side: RoadSide,
}

fn verge() -> Length {
    Length(2.0)
}

/// Side of a road, seen in the direction of its points.
#[derive(Clone, Copy, Debug, Default, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RoadSide {
    Left,
    Right,
    #[default]
    Both,
}

impl RoadSide {
    /// Signs of distances from the middle of the road, which are positive to the right.
    pub fn signs(self) -> &'static [f64] {
        match self {
            RoadSide::Left => &[-1.0],
            RoadSide::Right => &[1.0],
            RoadSide::Both => &[-1.0, 1.0],
        }
    }
}

#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Town {
    pub name: Text,
    #[schemars(with = "Place")]
    pub at: Point,
    #[schemars(extend("above" = "0m", "most" = "5km"))]
    pub radius: Length,
    /// Number of houses, which stand as close to the middle as there is room.
    #[schemars(range(max = 5000))]
    pub houses: u32,
    pub style: Id,
}

/// Area with a surface. It is either a circle with `at` and `radius`, or it has an `outline`.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Area {
    /// Surface that covers it.
    pub cover: Id,
    #[serde(default)]
    #[schemars(with = "Option<Place>")]
    pub at: Option<Point>,
    #[serde(default)]
    #[schemars(extend("above" = "0m"))]
    pub radius: Option<Length>,
    /// Corners in order around the area.
    #[serde(default)]
    #[schemars(with = "Option<Vec<Place>>", length(min = 3, max = 500))]
    pub outline: Option<Vec<Point>>,
    /// Number of plants relative to that of the surface.
    #[serde(default = "one")]
    #[schemars(range(min = 0.0, max = 10.0))]
    pub density: f64,
}

fn one() -> f64 {
    1.0
}

#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Line {
    #[serde(default)]
    pub prop: Option<Id>,
    #[serde(default)]
    pub plant: Option<Id>,
    #[schemars(with = "Vec<Place>", length(min = 2, max = 1000))]
    pub points: Vec<Point>,
    /// Distance between the props or plants. A prop with a `joint` needs none, because its pieces are set end to end.
    #[serde(default)]
    #[schemars(extend("least" = "0.5m"))]
    pub spacing: Option<Length>,
}

#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Group {
    pub composition: Id,
    #[schemars(with = "Place")]
    pub at: Point,
    #[serde(default)]
    pub heading: Angle,
    /// Airfield whose runway defines the position: `at` is then measured to its right and along it.
    #[serde(default)]
    pub airfield: Option<String>,
}

/// Named point, written as `[east, north]` or with a name for the player.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum Landmark {
    Point(Point),
    Named(NamedPoint),
}

impl Landmark {
    pub fn at(&self) -> Point {
        match self {
            Landmark::Point(at) => *at,
            Landmark::Named(place) => place.at,
        }
    }
}

#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NamedPoint {
    pub at: Point,
    /// Shown on the map of the player.
    pub name: Text,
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
    #[schemars(extend("least" = "400m", "most" = "10km"))]
    pub length: Length,
    #[serde(default = "runway_width")]
    #[schemars(extend("least" = "15m", "most" = "120m"))]
    pub width: Length,
    #[schemars(extend("above" = "0m", "most" = "5km"))]
    pub elevation: Length,
}

fn runway_length() -> Length {
    Length(2600.0)
}

fn runway_width() -> Length {
    Length(48.0)
}

/// Single thing on the map: either a prop, or a unit without a side, such as a building with a radar.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Object {
    #[serde(default)]
    pub prop: Option<Id>,
    #[serde(default)]
    pub unit: Option<Id>,
    #[schemars(with = "Place")]
    pub at: Point,
    #[serde(default)]
    pub heading: Angle,
    /// Airfield whose runway defines the position: `at` is then measured to its right and along it.
    #[serde(default)]
    pub airfield: Option<String>,
    /// Height above the ground or the sea, for what stands on something else.
    #[serde(default)]
    #[schemars(extend("least" = "-1km", "most" = "1km"))]
    pub height: Length,
    /// Size of a prop relative to its model.
    #[serde(default = "one")]
    #[schemars(range(min = 0.1, max = 10.0))]
    pub scale: f64,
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
    /// Depth of the border between warm and cold water, which hides what is below from sonars above and the other way round. At 0 there is none.
    #[schemars(extend("least" = "0m", "most" = "1km"))]
    layer: Length = Length(0.0),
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
