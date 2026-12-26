//! What goes into the world and what comes out of it.

use crate::flight::Controls;
use crate::picture::ContactId;
use crate::unit::{SideId, UnitId};
use glam::DVec3;
use kazakiri_data::Text;

/// Order of a human or a program to one unit.
#[derive(Clone, Debug)]
pub struct Command {
    pub unit: UnitId,
    pub order: Order,
}

#[derive(Clone, Debug)]
pub enum Order {
    /// Replaces the controls of an aircraft and takes it from its automatic pilot.
    Fly(Controls),
    /// Hands the unit to its automatic pilot, which follows the orders of the mission.
    Release,
    /// Chooses the contact that weapons are launched at.
    Target(Option<ContactId>),
    /// Releases one unit from a launcher, named by its component.
    Launch(String),
    /// Switches a component on or off.
    Switch(String, bool),
}

/// Something that happened during a step.
#[derive(Clone, Debug)]
pub enum Event {
    Appeared(UnitId),
    Launched { by: UnitId, component: usize, unit: UnitId },
    /// A launch was ordered but is not possible.
    Refused { unit: UnitId, component: String, reason: Refusal },
    /// A burst of a gun toward a point.
    Fired { by: UnitId, component: usize, toward: DVec3 },
    Exploded { at: DVec3, radius: f64, on_water: bool },
    Damaged { unit: UnitId, by: Option<UnitId>, damage: f64 },
    ComponentLost { unit: UnitId, component: usize },
    Destroyed { unit: UnitId, by: Option<UnitId> },
    /// The unit no longer exists.
    Gone { unit: UnitId, at: DVec3 },
    /// A side sees something for the first time.
    Detected { side: SideId, contact: ContactId },
    Message { from: Option<Text>, text: Text },
    Objective { name: String, status: Status },
    /// The mission is decided. The world goes on.
    Ended { success: bool },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    Unknown,
    Empty,
    NotReady,
    Broken,
    NoTarget,
    TooClose,
    TooFar,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Hidden,
    Open,
    Complete,
    Failed,
}
