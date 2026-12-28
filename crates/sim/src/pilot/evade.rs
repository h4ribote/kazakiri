//! Flight away from missiles and fire radars, and from a target after an attack.

use super::route::{WAITING_RADIUS, circle};
use super::{ATTACK_MACH, GENTLE, LOW, LOW_CLEARANCE, Leg};
use crate::flight::State;
use crate::picture::{Contact, Threat};
use crate::ship::{heading, wrap};
use glam::{DQuat, DVec3};
use kazakiri_data::unit::component::RadarRole;
use kazakiri_terrain::Terrain;

/// Slope of descents in a hurry.
const STEEP_DIVE: f64 = 0.6;
/// Largest angle by which the autopilot is led around at once during an evasion.
const HARD: f64 = 3.2;
/// Angle between the nose and the seeker of a missile: just past abeam, which hides the closing speed and opens the distance.
const BEAM: f64 = 1.75;
/// Distance from the target at which an escape turns into waiting.
const SAFE_DISTANCE: f64 = 70_000.0;
/// Lowest altitude of hard turns with an idle engine, and the distance to the ground that they keep over land.
const SAFE_HEIGHT: f64 = 500.0;
const SAFE_CLEARANCE: f64 = 200.0;
/// Speed in metres per second below which a pilot no longer flies with an idle engine to look cold.
const SLOWEST: f64 = 180.0;
/// Height in metres above the ground that an idle engine needs, and the times in seconds after which the ground on the path is looked at.
const ROOM: f64 = 400.0;
const AHEAD: [f64; 4] = [0.0, 3.0, 6.0, 10.0];

/// Fire radar or missile from which a pilot flies away.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Danger {
    pub direction: DVec3,
    /// A missile that is near, and not only a fire radar.
    pub near: bool,
    /// It is seen without a radar that would be heard, so that it probably follows the heat of the engine.
    pub silent: bool,
}

impl Danger {
    /// The greatest danger: a missile whose radar is heard, one that is seen, or else a fire radar.
    pub fn greatest(threats: &[Threat], incoming: &[&Contact], position: DVec3, now: f64) -> Option<Danger> {
        let heard = threats.iter().filter(|t| t.role != RadarRole::Search).max_by(|a, b| a.role.cmp(&b.role).then(a.strength.total_cmp(&b.strength)));
        let heard = heard.map(|t| Danger { direction: t.direction, near: t.role == RadarRole::Seeker, silent: false });
        let seen = incoming.first().map(|c| Danger { direction: (c.at(now) - position).normalize_or(DVec3::Y), near: true, silent: true });
        match heard {
            Some(danger) if danger.near => Some(danger),
            other => seen.or(other),
        }
    }
}

/// Horizontal directions across the line of sight of a missile, the first one on the side to which a course already leads.
pub(super) fn across(course: DVec3, danger: &Danger) -> [DVec3; 2] {
    let toward = danger.direction.with_y(0.0).normalize_or(DVec3::NEG_Z);
    let side = if wrap(heading(course) - heading(toward)) < 0.0 { 1.0 } else { -1.0 };
    [side, -side].map(|side| DQuat::from_rotation_y(side * BEAM) * toward)
}

/// Leg across the line of sight of a missile that is near, or straight away from a fire radar.
pub(super) fn evade(state: &State, danger: &Danger, sound: f64) -> Leg {
    let direction = if danger.near { across(state.velocity, danger)[0] } else { -danger.direction.with_y(0.0).normalize_or(DVec3::NEG_Z) };
    // Heat does not fade before the sea like an echo does, so that a silent missile is no reason to dive.
    let (altitude, clearance) = if danger.silent { (state.position.y.max(SAFE_HEIGHT), SAFE_CLEARANCE) } else { (LOW, LOW_CLEARANCE) };
    Leg { direction, altitude, speed: 1.2 * sound, clearance, dive: STEEP_DIVE, turn: HARD }
}

/// Whether the engine should idle, because a silent missile looks at it from behind. Over rising ground the pilot needs its power.
pub(super) fn hides_heat(state: &State, danger: &Danger, terrain: &Terrain) -> bool {
    let clear = AHEAD.iter().all(|time| {
        let p = state.position + state.velocity * *time;
        state.position.y - terrain.surface(p.x, p.z) > ROOM
    });
    danger.silent && clear && state.velocity.length() > SLOWEST && state.velocity.dot(danger.direction) < 0.0
}

/// Leg away from the place of a target, or on a circle once the distance is safe.
pub(super) fn escape(state: &State, from: DVec3, waiting: &mut Option<DVec3>, sound: f64) -> Leg {
    let away = (state.position - from).with_y(0.0);
    let direction = if away.length() > SAFE_DISTANCE { circle(state.position, *waiting.get_or_insert(state.position), WAITING_RADIUS) } else { away.normalize_or(state.forward()) };
    Leg { direction, altitude: LOW, speed: ATTACK_MACH * sound, clearance: LOW_CLEARANCE, dive: STEEP_DIVE, turn: GENTLE }
}
