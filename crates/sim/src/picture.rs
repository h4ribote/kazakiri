//! What each side knows. The display, automatic pilots and weapons read contacts, never the true positions.

use crate::unit::UnitId;
use glam::DVec3;
use kazakiri_data::unit::Class;

/// Track number, unique within a side and never reused.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ContactId(pub u32);

#[derive(Clone, Debug)]
pub struct Contact {
    pub id: ContactId,
    /// Last measured position and velocity.
    pub position: DVec3,
    pub velocity: DVec3,
    /// Time of the last measurement.
    pub seen: f64,
    pub class: Class,
    pub hostile: bool,
    /// The unit behind the contact, which only the bookkeeping of the simulation uses.
    pub(crate) unit: UnitId,
}

impl Contact {
    /// Position expected at a time if the course did not change.
    pub fn at(&self, time: f64) -> DVec3 {
        self.position + self.velocity * (time - self.seen)
    }
}

/// A radar that is heard by a warning receiver.
#[derive(Clone, Debug)]
pub struct Threat {
    /// Direction toward the radar in world axes.
    pub direction: DVec3,
    pub role: kazakiri_data::unit::component::RadarRole,
    pub band: String,
    /// Signal strength relative to the threshold of the receiver.
    pub strength: f64,
}

/// Knowledge of one side.
#[derive(Clone, Debug, Default)]
pub struct Picture {
    pub contacts: Vec<Contact>,
    pub(crate) next: u32,
}

impl Picture {
    pub fn get(&self, id: ContactId) -> Option<&Contact> {
        self.contacts.iter().find(|c| c.id == id)
    }
}
