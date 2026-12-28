//! Last safeguard of every maneuver of an aircraft: as soon as levelling the wings and pulling up would only just clear the ground, the pilot does that and nothing else.

use super::route::lever;
use crate::air::GRAVITY;
use crate::aircraft::Aircraft;
use crate::flight::{Controls, State};
use crate::statics::Statics;
use glam::{DQuat, DVec3};
use kazakiri_terrain::Terrain;

/// Time in seconds in which the present turn ends and the pull begins, for aircraft that roll at least this fast in radians per second. Others need longer.
const LEVELLING: f64 = 0.9;
const QUICK: f64 = 3.0;
/// Time in seconds for which the climb is followed, and the length of its steps.
const FOLLOWED: f64 = 9.0;
const STRIDE: f64 = 0.15;
/// Share of the possible load with which the pull is expected, and the slope of the climb as an angle.
const PULLED: f64 = 0.7;
const CLIMB: f64 = 0.7;
/// Heights in metres that are left above land with the things on it, and above the sea, over which attacks are flown lower.
const LEFT: [f64; 2] = [35.0, 18.0];
/// Changes of the course that are tried for the climb, and how fast one happens in radians per second.
const ASIDE: [f64; 5] = [0.0, 0.5, -0.5, 1.0, -1.0];
const VEERING: f64 = 0.12;

/// Least height above the ground during a climb that begins now and leads aside by an angle, beyond what has to be left.
fn room(craft: &Aircraft, state: &State, terrain: &Terrain, statics: &Statics, aside: f64) -> f64 {
    let speed = state.velocity.length().max(50.0);
    let flow = state.flow();
    let weight = state.mass(craft) * GRAVITY;
    let load = (craft.lift(craft.spec.wing.stall.0, 0.0) * flow.pressure * craft.spec.wing.area / weight).min(craft.spec.performance.max_load) * PULLED;
    let pull = ((load - 1.0) * GRAVITY).max(1.0);
    let levelling = LEVELLING * (QUICK / *craft.spec.performance.roll_rate).max(1.0);
    // The lift of the present turn, whose parts fade while the wings become level.
    let lift = state.attitude * DVec3::Y * state.load.y * GRAVITY - DVec3::Y * GRAVITY;
    let path = state.velocity.with_y(0.0).normalize_or(state.forward());
    let turn = lift.dot(path.cross(DVec3::Y)) / speed;
    let (mut p, mut slope, mut course) = (state.position, (state.velocity.y / speed).clamp(-1.0, 1.0).asin(), 0.0f64);
    let (mut veered, mut least) = (0.0f64, f64::INFINITY);
    for i in 0..(FOLLOWED / STRIDE) as usize {
        let time = i as f64 * STRIDE;
        if time < levelling {
            let left = 1.0 - time / levelling;
            course += turn * left * STRIDE;
            slope += lift.y * left / speed * STRIDE;
        } else {
            slope = (slope + pull / speed * STRIDE).min(CLIMB);
            let step = (aside - veered).clamp(-VEERING * STRIDE, VEERING * STRIDE);
            (course, veered) = (course + step, veered + step);
        }
        p += (DQuat::from_rotation_y(-course) * path * slope.cos() + DVec3::Y * slope.sin()) * speed * STRIDE;
        let ground = terrain.surface(p.x, p.z).max(statics.roof(p.x, p.z));
        least = least.min(p.y - ground - if ground > 0.0 { LEFT[0] } else { LEFT[1] });
        // Once the climb is steady and high, nothing on the way reaches it any more.
        if p.y > terrain.top + 200.0 {
            break;
        }
    }
    least
}

/// Replaces the controls of a maneuver by a climb with level wings and full power when it is just high time for that.
pub(super) fn rescue(craft: &Aircraft, state: &State, terrain: &Terrain, statics: &Statics, controls: &mut Controls) {
    if state.position.y > terrain.top + 1500.0 || room(craft, state, terrain, statics, 0.0) > 0.0 {
        return;
    }
    // The way straight ahead is the quickest one, so that another has to be much better.
    let (_, aside) = ASIDE.map(|a| (room(craft, state, terrain, statics, a) - 40.0 * a.abs(), a)).into_iter().fold((f64::NEG_INFINITY, 0.0), |best, next| if next.0 > best.0 { next } else { best });
    let path = state.velocity.with_y(0.0).normalize_or(state.forward());
    controls.aim = Some((DQuat::from_rotation_y(-aside.clamp(-0.3, 0.3)) * path * CLIMB.cos() + DVec3::Y * CLIMB.sin()).normalize());
    (controls.lever, controls.brake) = (lever(craft, state, 50.0), false);
}
