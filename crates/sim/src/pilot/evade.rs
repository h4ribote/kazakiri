//! Flight away from missiles and fire radars, and from a target after an attack.

use super::route::{WAITING_RADIUS, circle};
use super::{ATTACK_MACH, GENTLE, LOW, LOW_CLEARANCE, Leg};
use crate::flight::State;
use crate::ship::{heading, wrap};
use glam::{DQuat, DVec3};

/// Slope of descents in a hurry.
const STEEP_DIVE: f64 = 0.6;
/// Largest angle by which the autopilot is led around at once during an evasion.
const HARD: f64 = 3.2;
/// Angle between the nose and the seeker of a missile: just past abeam, which hides the closing speed and opens the distance.
const BEAM: f64 = 1.75;
/// Distance from the target at which an escape turns into waiting.
const SAFE_DISTANCE: f64 = 70_000.0;

/// Leg across the line of sight of a missile that is near, or straight away from a fire radar.
pub(super) fn evade(state: &State, threat: DVec3, near: bool, sound: f64) -> Leg {
    // The turn goes to the side to which the nose already points.
    let toward = threat.with_y(0.0).normalize_or(DVec3::NEG_Z);
    let side = if wrap(heading(state.velocity) - heading(toward)) < 0.0 { 1.0 } else { -1.0 };
    let direction = if near { DQuat::from_rotation_y(side * BEAM) * toward } else { -toward };
    Leg { direction, altitude: LOW, speed: 1.2 * sound, clearance: LOW_CLEARANCE, dive: STEEP_DIVE, turn: HARD }
}

/// Leg away from the place of a target, or on a circle once the distance is safe.
pub(super) fn escape(state: &State, from: DVec3, waiting: &mut Option<DVec3>, sound: f64) -> Leg {
    let away = (state.position - from).with_y(0.0);
    let direction = if away.length() > SAFE_DISTANCE { circle(state.position, *waiting.get_or_insert(state.position), WAITING_RADIUS) } else { away.normalize_or(state.forward()) };
    Leg { direction, altitude: LOW, speed: ATTACK_MACH * sound, clearance: LOW_CLEARANCE, dive: STEEP_DIVE, turn: GENTLE }
}
