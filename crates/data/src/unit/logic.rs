//! Blocks that turn signals into other signals.
//!
//! Every unit offers `self.time` (since its appearance), `self.altitude` (above the sea), `self.height` (above the surface), `self.speed` and, after a launch, `launch.track` (the target moved on from its last known course).
//! Components add their own signals under their name. A block named `steer`, or after a switch of a component such as `seeker.on`, acts on the unit.

use crate::quantity::{Angle, Duration, Length, Number};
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
    /// The first input that has a value; empty when none has one. All inputs have the same type.
    Select { first: Vec<String> },
    /// Distance to a target; empty for a mere direction.
    Range { input: String },
    /// Whether a number lies between the limits; an empty input gives false.
    Compare {
        input: String,
        #[serde(default)]
        above: Option<Number>,
        #[serde(default)]
        below: Option<Number>,
    },
    /// Whether an input has a value.
    Present { input: String },
    /// Whether every input is true; empty inputs count as false.
    All { inputs: Vec<String> },
    /// Whether at least one input is true; empty inputs count as false.
    Any { inputs: Vec<String> },
    /// The opposite of the input; an empty input gives true.
    Not { input: String },
    /// True from the first moment at which the input is true; empty inputs count as false.
    Latch { input: String },
    /// Chooses between two signals of the same type. An empty condition counts as false, and without `otherwise` a false condition gives an empty signal.
    When {
        condition: String,
        then: String,
        #[serde(default)]
        otherwise: Option<String>,
    },
    /// Repeats the last value for a time after the input has become empty. Targets move on along their last course.
    Hold {
        input: String,
        #[schemars(extend("above" = "0s"))]
        time: Duration,
    },
    /// Acceleration that leads to a target; empty without a target.
    Guide { input: String, law: Law },
    /// Replaces the vertical part of a wanted acceleration so that the unit holds a height above the surface and climbs before rising ground. An empty input leads straight on at that height.
    Skim {
        input: String,
        #[schemars(extend("least" = "0m"))]
        height: Length,
    },
    /// Adds upward acceleration where a wanted acceleration would lead below a height above the surface; an empty input stays empty.
    Clear {
        input: String,
        #[schemars(extend("least" = "0m"))]
        height: Length,
    },
    /// Swings to both sides of the course that the input asks for, or of the course held when the input became empty, so that a seeker covers a wider sector.
    Weave {
        input: String,
        /// Largest angle to that course.
        #[schemars(extend("above" = "0deg", "most" = "90deg"))]
        angle: Angle,
        /// Time for a swing to one side, to the other and back.
        #[schemars(extend("above" = "0s", "most" = "10min"))]
        period: Duration,
    },
    /// Replaces the vertical part of a wanted acceleration so that the unit holds a depth, or runs higher where the ground is near. An empty input leads straight on at that depth.
    AtDepth {
        input: String,
        #[schemars(extend("least" = "0m", "most" = "1km"))]
        depth: Length,
        /// Water that is kept below the unit.
        #[schemars(extend("least" = "0m", "most" = "1km"))]
        clear: Length,
    },
}

#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Law {
    /// Proportional navigation with its gain, which meets a moving target ahead of it. A target that is already behind gives no turn.
    ProNav(#[schemars(extend("exclusiveMinimum" = 0))] f64),
    /// Turns the flight path to the target itself, at this many radians per second for each radian of deviation. After passing the target it turns back.
    Pursuit(#[schemars(extend("exclusiveMinimum" = 0))] f64),
}
