//! Content packs. Every unit, model, map and mission is a TOML file, and the standard content is a pack like any other.
//!
//! Conventions of all definitions: entries that a pack may want to change have names instead of positions in a list, quantities carry their unit, and positions on a map are `[east, north]`.

mod check;
pub mod color;
mod compare;
pub mod fit;
mod glb;
pub mod map;
pub mod mission;
pub mod model;
pub mod pack;
mod place;
pub mod problem;
pub mod quantity;
pub mod schema;
mod sense;
mod shape;
pub mod text;
mod tree;
pub mod unit;

pub use color::Color;
pub use indexmap::IndexMap;
pub use map::Map;
pub use mission::Mission;
pub use model::Model;
pub use pack::{Id, Library};
pub use problem::Problem;
pub use text::Text;
pub use unit::Unit;

/// Point or direction in model coordinates: +X right, +Y up, +Z aft, in metres. Written as `[x, y, z]`.
pub type Vec3 = glam::DVec3;
