//! Blocks that turn signals into other signals.
//!
//! Every unit offers `self.time`, `self.altitude`, `self.speed` and, after a launch, `launch.track` (the target moved on from its last known course).
//! Components add their own signals under their name. Outputs named `steer`, or after a switch of a component such as `seeker.on`, act on the unit.

use crate::quantity::{Length, Number};
use schemars::JsonSchema;
use serde::Deserialize;

/// Kinds of values that signals carry. A signal without a value is empty, and blocks pass that on unless noted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SignalType {
    /// Position and velocity, or only a direction.
    Target,
    Number,
    Flag,
    /// Wanted acceleration.
    Vector,
}

#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(tag = "block", rename_all = "snake_case", deny_unknown_fields)]
pub enum Block {
    /// The first input that has a value.
    Select { first: Vec<String> },
    /// Distance to a target.
    Range { input: String },
    /// Whether a number lies between the limits; empty inputs give false.
    Compare {
        input: String,
        #[serde(default)]
        above: Option<Number>,
        #[serde(default)]
        below: Option<Number>,
    },
    /// Whether an input has a value.
    Present { input: String },
    All { inputs: Vec<String> },
    Any { inputs: Vec<String> },
    Not { input: String },
    /// True from the first moment at which the input is true.
    Latch { input: String },
    /// Chooses between two signals of the same type.
    When {
        condition: String,
        then: String,
        #[serde(default)]
        otherwise: Option<String>,
    },
    /// Acceleration that leads to a target.
    Guide { input: String, law: Law },
    /// Replaces the vertical part of a wanted acceleration so that the unit holds a height above the surface.
    Skim { input: String, height: Length },
}

#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Law {
    /// Proportional navigation with its gain.
    ProNav(f64),
    /// Flies straight at the target.
    Pursuit(f64),
}
