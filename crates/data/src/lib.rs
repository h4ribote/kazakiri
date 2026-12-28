//! Content packs. Every unit, model, map, mission and part of a landscape is a TOML file, and the standard content is a pack like any other.
//!
//! Conventions of all definitions: entries that a pack may want to change have names instead of positions in a list, quantities carry their unit, and positions on a map are `[east, north]`.

mod check;
pub mod color;
mod compare;
pub mod composition;
mod course;
pub mod fit;
pub mod glb;
pub mod instrument;
pub mod map;
pub mod mission;
pub mod model;
pub mod pack;
pub mod panel;
mod place;
pub mod plant;
pub mod problem;
pub mod prop;
pub mod quantity;
pub mod schema;
mod sense;
mod shape;
pub mod style;
pub mod surface;
pub mod text;
mod tint;
mod tree;
pub mod unit;

pub use color::Color;
pub use composition::Composition;
pub use indexmap::IndexMap;
pub use instrument::Instrument;
pub use map::Map;
pub use mission::Mission;
pub use model::Model;
pub use pack::{Id, Library};
pub use plant::Plant;
pub use problem::Problem;
pub use prop::Prop;
pub use style::Style;
pub use surface::Surface;
pub use text::Text;
pub use unit::Unit;

/// Point or direction in model coordinates: +X right, +Y up, +Z aft, in metres. Written as `[x, y, z]`.
pub type Vec3 = glam::DVec3;
