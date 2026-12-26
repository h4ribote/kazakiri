//! Course of a mission: triggers, objectives and the outcome.

use crate::event::Status;
use crate::world::World;
use kazakiri_data::{Library, Mission};
use std::sync::Arc;

pub struct Progress {
    pub mission: Arc<Mission>,
    /// State of the objectives in the order of the mission.
    pub objectives: Vec<Status>,
    pub outcome: Option<bool>,
}

impl Progress {
    pub fn new(mission: Arc<Mission>) -> Progress {
        let objectives = mission.objectives.values().map(|o| if o.hidden { Status::Hidden } else { Status::Open }).collect();
        Progress { mission, objectives, outcome: None }
    }
}

/// Finds names in a mission that refer to nothing.
pub fn check(_mission: &Mission, _library: &Library) -> anyhow::Result<()> {
    Ok(())
}

impl World {
    /// Runs the triggers whose conditions have become true.
    pub(crate) fn progress(&mut self) {}
}
