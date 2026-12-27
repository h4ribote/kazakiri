//! Flight along legs: takeoffs, routes, waiting circles, and the way over land.

use super::{DIVE, GENTLE, Leg, Orders, launchers};
use crate::air::GRAVITY;
use crate::aircraft::Aircraft;
use crate::flight::{Controls, State};
use crate::ship::{heading, wrap};
use crate::statics::Statics;
use crate::unit::Unit;
use crate::world::World;
use glam::{DQuat, DVec3};
use kazakiri_terrain::Terrain;

/// Lowest speed without flaps relative to that of the approach, and time in seconds in which a climb may use up the speed above it.
const SAFE_SPEED: f64 = 1.25;
const SPEED_CHANGE: f64 = 20.0;
/// Altitude of aircraft whose route states none.
const CRUISE: f64 = 1000.0;
/// Distance to the ground that is kept on a route.
const ROUTE_CLEARANCE: f64 = 150.0;
/// Distance that is kept to the tops of houses, chimneys and masts.
const ROOF_CLEARANCE: f64 = 25.0;
/// Radius of the circle on which aircraft wait.
pub(super) const WAITING_RADIUS: f64 = 4000.0;

/// Slope that leads over the terrain and the things on it along a direction, or a very steep descent when nothing is in the way.
fn slope_over(terrain: &Terrain, statics: &Statics, from: DVec3, direction: DVec3, speed: f64, clearance: f64) -> f64 {
    /// Short enough to notice the tops of narrow ridges.
    const STRIDE: f64 = 40.0;
    let steps = (speed * 32.0 / STRIDE) as usize;
    (1..=steps).fold(-1.0f64, |slope, i| {
        let way = i as f64 * STRIDE;
        let p = from + direction * way;
        let rise = (terrain.surface(p.x, p.z) + clearance).max(statics.roof(p.x, p.z) + ROOF_CLEARANCE) - from.y;
        // Lower ground matters only when it is near, because there is time to level off above the rest.
        if rise < 0.0 && way > speed * 4.0 { slope } else { slope.max(rise / way.max(speed * 2.5)) }
    })
}

/// Lever that gives the thrust for an acceleration along the present path.
fn lever(craft: &Aircraft, state: &State, acceleration: f64) -> f64 {
    let flow = state.flow();
    let mass = state.mass(craft);
    let drag = craft.drag(flow.alpha, flow.beta, flow.mach, state.flaps, state.gear, 0.0) * flow.pressure * craft.spec.wing.area;
    let need = drag + mass * (GRAVITY * state.velocity.y / flow.speed.max(1.0) + acceleration);
    let (dry, wet) = (craft.thrust(1.0, 0.0, flow.mach, flow.density), craft.thrust(1.0, 1.0, flow.mach, flow.density));
    let lever = if need <= dry { (need / dry).max(0.0) } else { 1.0 + 0.1 * ((need - dry) / (wet - dry).max(1.0)).min(1.0) };
    lever.min(craft.full_power())
}

/// Steepest climb with full power that brings the aircraft to its safe speed, or leaves it that speed.
fn steepest_climb(craft: &Aircraft, state: &State) -> f64 {
    let flow = state.flow();
    let v = flow.speed.max(1.0);
    let drag = craft.drag(flow.alpha, flow.beta, flow.mach, state.flaps, state.gear, 0.0) * flow.pressure * craft.spec.wing.area;
    let spare = (craft.thrust(1.0, craft.reheats() as u8 as f64, flow.mach, flow.density) - drag) / (state.mass(craft) * GRAVITY);
    let slowness = swiftness(craft, state).max(0.1).recip();
    spare + v * (1.0 - slowness * slowness) / (2.0 * GRAVITY * SPEED_CHANGE)
}

/// Present speed relative to the lowest one that is safe without flaps.
fn swiftness(craft: &Aircraft, state: &State) -> f64 {
    state.indicated_speed() / (SAFE_SPEED * craft.approach_speed(state.mass(craft)))
}

/// Sets the autopilot for a leg while keeping clear of the ground.
pub(super) fn navigate(craft: &Aircraft, state: &State, terrain: &Terrain, statics: &Statics, leg: &Leg, controls: &mut Controls) {
    let v = state.velocity.length().max(50.0);
    let path = state.velocity.with_y(0.0).normalize_or(leg.direction);
    // Turns sweep over the ground between the present and the wanted direction.
    let middle = (path + leg.direction).normalize_or(path);
    let over = [path, middle, leg.direction].iter().map(|d| slope_over(terrain, statics, state.position, *d, v, leg.clearance)).fold(-1.0, f64::max);
    // Lost altitude is regained more quickly than excess is given up.
    let rise = leg.altitude - state.position.y;
    let slope = (rise / (v * if rise > 0.0 { 1.2 } else { 3.5 })).clamp(-leg.dive, 0.25).max(over).min(steepest_climb(craft, state).clamp(0.0, 0.7));
    let turn = wrap(heading(leg.direction) - heading(path)).clamp(-leg.turn, leg.turn);
    controls.aim = Some((DQuat::from_rotation_y(-turn) * path + DVec3::Y * slope).normalize());
    controls.lever = lever(craft, state, ((leg.speed - state.velocity.length()) * 0.3).clamp(-4.0, 4.0));
    // The flaps of a takeoff stay out until the wing carries the aircraft without them.
    (controls.gear, controls.flaps, controls.brake) = (false, controls.flaps && swiftness(craft, state) < 0.95, v > leg.speed + 30.0);
}

/// Direction that leads onto a circle around a point and follows it clockwise.
pub(crate) fn circle(position: DVec3, center: DVec3, radius: f64) -> DVec3 {
    let out = (position - center).with_y(0.0);
    let outward = out.normalize_or(DVec3::X);
    let tangent = DVec3::new(-outward.z, 0.0, outward.x);
    (tangent + outward * ((radius - out.length()) / radius * 2.0).clamp(-3.0, 3.0)).normalize()
}

impl World {
    /// Rolls along the runway, lifts off and climbs away from it.
    pub(super) fn take_off(&self, craft: &Aircraft, state: &State, heading: f64, height: f64, controls: &mut Controls) {
        let rotation = 1.02 * craft.approach_speed(state.mass(craft));
        let climb = if state.indicated_speed() > rotation || !state.on_wheels { steepest_climb(craft, state).clamp(0.02, 0.16) } else { 0.0 };
        controls.aim = Some((crate::ship::along(heading) + DVec3::Y * climb).normalize());
        (controls.lever, controls.brake) = (craft.full_power(), false);
        let away = !state.on_wheels && height > 15.0;
        (controls.gear, controls.flaps) = (!away, !away || swiftness(craft, state) < 0.95);
    }

    pub(super) fn follow_route(&self, unit: &Unit, orders: &mut Orders) -> Leg {
        let route = orders.given.route.as_ref().and_then(|r| self.progress.mission.routes.get(r));
        let speed = route.map_or(200.0, |r| *r.speed);
        let altitude = route.and_then(|r| r.altitude).map_or(CRUISE, |a| *a);
        // After an attack without weapons left, a route that ends somewhere is only the way to its last point.
        if let Some(r) = route.filter(|r| !r.repeat && !orders.given.attack.is_empty() && !launchers(unit).any(|(_, l)| l.needs_target)) {
            orders.next = orders.next.max(r.points.len() - 1);
        }
        // Points count as reached at a distance that leaves room for the turn to the next one.
        let reach = (speed * speed / 15.0).max(800.0);
        let point = self.next_point(orders, |p| p.distance(unit.position.with_y(0.0)) < reach);
        let direction = match point {
            Some(p) => (p - unit.position).with_y(0.0).normalize_or(unit.forward()),
            None => {
                let last = route.and_then(|r| r.points.last()).map(|p| DVec3::new(p.xz().0, 0.0, p.xz().1));
                circle(unit.position, *orders.waiting.get_or_insert(last.unwrap_or(unit.position)), WAITING_RADIUS)
            }
        };
        Leg { direction, altitude, speed, clearance: ROUTE_CLEARANCE.min(altitude), dive: DIVE, turn: GENTLE }
    }
}
