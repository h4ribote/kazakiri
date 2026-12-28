//! What the sensors of others meet of a unit: all of it, or the part of a submarine that is above the water.

use super::reflecting;
use crate::kind::Hull;
use crate::unit::{MotionState, Unit};
use glam::DVec3;

/// Radar cross section in square metres by which the masts of a submarine stand out between the waves, and the box that they fill for the eye together with their foam: width, height and length in metres.
const MAST_ECHO: f64 = 0.05;
const MAST_BOX: [f64; 3] = [0.5, 3.0, 3.0];

pub(super) struct Emerged {
    /// Middle of the box, which is given relative to it.
    pub position: DVec3,
    pub hull: Hull,
    /// Highest point, which appears first above the horizon.
    pub top: DVec3,
    /// Radar cross section from the front, the side and the rear.
    pub echo: [f64; 3],
    /// Nothing but masts is above the water.
    pub under: bool,
}

impl Emerged {
    /// The visible part of a unit at a time, or `None` for whatever is completely under water.
    pub fn of(unit: &Unit, now: f64) -> Option<Emerged> {
        let kind = &unit.kind;
        if unit.position.y < 0.0 && matches!(unit.motion, MotionState::Torpedo(_) | MotionState::Missile(_) | MotionState::Buoy | MotionState::Cloud) {
            return None;
        }
        let s = &kind.def.signature;
        let size = reflecting(unit, now);
        let echo = [*s.front, *s.side, *s.rear].map(|area| area * size);
        let Some((dive, spec)) = unit.dive() else {
            // What is stowed does not rise above the hull.
            let mounted = kind.equipment.iter().enumerate().filter(|(i, _)| unit.equipment[*i].out > 0.0);
            let mounts = mounted.flat_map(|(i, e)| (0..e.mounts.len()).map(move |m| unit.mount(i, m)));
            let highest = mounts.map(|m| m.at.y).fold(0.0, f64::max);
            return Some(Emerged { position: unit.position, hull: kind.hull, top: unit.position + DVec3::Y * highest, echo, under: false });
        };
        let mast = unit.masts().max_by(|a, b| a.y.total_cmp(&b.y));
        let left = *spec.top - dive.sunk;
        if left > 0.0 {
            let position = unit.position.with_y(left / 2.0);
            let hull = Hull { low: kind.hull.low.with_y(-left / 2.0), high: kind.hull.high.with_y(left / 2.0) };
            let share = left / *spec.top;
            let top = mast.filter(|m| m.y > left).unwrap_or(position.with_y(left));
            return Some(Emerged { position, hull, top, echo: echo.map(|area| (area * share).max(MAST_ECHO)), under: false });
        }
        let top = mast?;
        let half = DVec3::from_array(MAST_BOX) / 2.0;
        Some(Emerged { position: top.with_y(half.y), hull: Hull { low: -half, high: half }, top, echo: [MAST_ECHO; 3], under: true })
    }
}
