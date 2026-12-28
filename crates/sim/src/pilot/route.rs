//! Flight along legs: takeoffs, routes, waiting circles, and the way over land.

use super::fight::{can_fight, has_enough};
use super::{DIVE, GENTLE, Leg, Orders, launchers, orbit_radius};
use crate::air::GRAVITY;
use crate::aircraft::Aircraft;
use crate::flight::{Controls, State};
use crate::ship::{heading, wrap};
use crate::statics::Statics;
use crate::unit::Unit;
use crate::world::World;
use glam::{DQuat, DVec3};
use kazakiri_data::quantity::Point;
use kazakiri_terrain::Terrain;
use std::f64::consts::PI;

/// Lowest speed without flaps relative to that of the approach, and time in seconds in which a climb may use up the speed above it.
const SAFE_SPEED: f64 = 1.25;
const SPEED_CHANGE: f64 = 20.0;
/// Altitude of aircraft whose route states none, and speed in m/s of those without a route, which is at most a share of the highest speed without reheat.
const CRUISE: f64 = 1000.0;
const USUAL: f64 = 200.0;
const SLOW: f64 = 0.75;
/// Distance to the ground that is kept on a route.
const ROUTE_CLEARANCE: f64 = 150.0;
/// Distance that is kept to the tops of houses, chimneys and masts.
const ROOF_CLEARANCE: f64 = 25.0;
/// Slope of a climb from which on it comes before turns.
const STEEP: f64 = 0.15;
/// Difference to the allowed slope from which on the end of a descent comes before turns.
const TOO_STEEP: f64 = 0.04;
/// Radius of the circle on which aircraft wait.
pub(super) const WAITING_RADIUS: f64 = 4000.0;

/// Slope that leads over the terrain and the things on it along a direction, or a very steep descent when nothing is in the way.
pub(super) fn slope_over(terrain: &Terrain, statics: &Statics, from: DVec3, direction: DVec3, speed: f64, clearance: f64) -> f64 {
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

/// Load in m/s2 with which a hard turn is expected, and the distance to the ground that is kept over land in it on top of the usual one.
const HARD_TURN: f64 = 50.0;
/// Acceleration in m/s2 with which descents end.
const PULL_OUT: f64 = 25.0;
const LAND_MARGIN: f64 = 80.0;

/// Slope with which the climb over a ridge is expected, and the time in seconds that passes before it begins.
const CLIMB: f64 = 0.3;
const COMMITTED: f64 = 4.0;

/// Load in g beyond that of level flight from which on an aircraft turns as hard as these values expect.
const NIMBLE: f64 = 5.0;

/// How hard an aircraft can turn and end a descent, as a share of what fighters do.
pub(super) fn agility(craft: &Aircraft) -> f64 {
    ((craft.spec.performance.max_load - 1.0) / NIMBLE).min(1.0)
}

/// Slope that leads over everything on the curve of a hard turn from one direction to another. A descent only goes on as long as a climb after it still leads over the ridges ahead, and as long as there is room to end it.
pub(super) fn slope_around(terrain: &Terrain, statics: &Statics, from: DVec3, path: DVec3, wanted: DVec3, (speed, agility): (f64, f64), clearance: f64) -> f64 {
    const STRIDE: f64 = 0.25;
    let whole = wrap(heading(wanted) - heading(path));
    let (mut p, mut slope, mut nearest) = (from, -1.0f64, f64::NEG_INFINITY);
    for i in 1..=56 {
        let time = i as f64 * STRIDE;
        let turned = (HARD_TURN * agility / speed * time).min(whole.abs()) * whole.signum();
        p += DQuat::from_rotation_y(-turned) * path * speed * STRIDE;
        let ground = terrain.surface(p.x, p.z);
        let margin = if ground > 1.0 { LAND_MARGIN } else { 0.0 };
        let rise = (ground + clearance + margin).max(statics.roof(p.x, p.z) + ROOF_CLEARANCE) - from.y;
        slope = slope.max(if time <= COMMITTED { rise / (speed * time.max(2.5)) } else { (rise - CLIMB * speed * (time - COMMITTED)) / (speed * COMMITTED) });
        if rise > 0.0 {
            slope = slope.max(rise / (speed * time));
        }
        if time < 6.0 {
            nearest = nearest.max(rise);
        }
    }
    // A descent ends on a curve whose radius follows from the speed.
    let radius = speed * speed / (PULL_OUT * agility);
    slope.max(-(2.0 * (-nearest).max(0.0) / radius).sqrt())
}

/// Largest angle by which the autopilot is led around while the path has to stay above a slope. Before steep land, and in a descent that is too steep, the lift is needed for the climb and not for the turn.
pub(super) fn most_turn(state: &State, over: f64) -> f64 {
    let slope = state.velocity.y / state.velocity.with_y(0.0).length().max(1.0);
    if over > STEEP || slope < over - TOO_STEEP { 2.0 * GENTLE } else { f64::INFINITY }
}

/// Lever that gives the thrust for an acceleration along the present path.
pub(super) fn lever(craft: &Aircraft, state: &State, acceleration: f64) -> f64 {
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

/// Speed of an aircraft for which nothing else is given.
pub(super) fn usual_speed(craft: &Aircraft) -> f64 {
    USUAL.min(SLOW * craft.spec.performance.dry_speed.at(crate::air::at(0.0).sound))
}

/// Present speed relative to the lowest one that is safe without flaps.
fn swiftness(craft: &Aircraft, state: &State) -> f64 {
    state.indicated_speed() / (SAFE_SPEED * craft.approach_speed(state.mass(craft)))
}

/// Highest thrust relative to the weight with full tanks below which an aircraft flies around hills, and share of its climb that it uses up on the way past them.
const WEAK: f64 = 0.35;
const EASY: f64 = 0.8;
/// Angle between two directions that are tried on the way around, and how many of them on each side.
const TRIED: f64 = PI / 12.0;
const TRIES: usize = 11;

/// Direction that is nearest to a wanted one and leads over the ground with a possible climb, or the one with the least climb. The side to which the aircraft already flies comes first.
fn way_around(wanted: DVec3, path: DVec3, climb: f64, over: impl Fn(DVec3) -> f64) -> DVec3 {
    let first = if wanted.cross(path).y < 0.0 { -TRIED } else { TRIED };
    let tried = (1..=TRIES).flat_map(|i| [first, -first].map(|side| DQuat::from_rotation_y(side * i as f64) * wanted));
    let mut least = (over(wanted), wanted);
    for direction in tried {
        let slope = over(direction);
        if slope <= EASY * climb {
            return direction;
        }
        if slope < least.0 {
            least = (slope, direction);
        }
    }
    least.1
}

/// Sets the autopilot for a leg while keeping clear of the ground.
pub(super) fn navigate(craft: &Aircraft, state: &State, terrain: &Terrain, statics: &Statics, leg: &Leg, controls: &mut Controls) {
    let v = state.velocity.length().max(50.0);
    let path = state.velocity.with_y(0.0).normalize_or(leg.direction);
    let over = |direction: DVec3| slope_over(terrain, statics, state.position, direction, v, leg.clearance);
    let climb = steepest_climb(craft, state).clamp(0.0, 0.7);
    let (engine, mass) = (&craft.spec.engine, &craft.spec.mass);
    let weak = *engine.reheat.unwrap_or(engine.dry) < WEAK * GRAVITY * (*mass.empty + *mass.fuel);
    let direction = if weak && over(leg.direction) > climb { way_around(leg.direction, path, climb, over) } else { leg.direction };
    // Turns sweep over the ground between the present and the wanted direction.
    let middle = (path + direction).normalize_or(path);
    let mut over = [path, middle, direction].into_iter().map(over).fold(-1.0, f64::max);
    let mut most = leg.turn;
    let agility = agility(craft);
    let dive = (leg.dive * agility).max(leg.dive.min(DIVE));
    if leg.turn > 2.0 * GENTLE || leg.dive > DIVE {
        over = over.max(slope_around(terrain, statics, state.position, path, direction, (v, agility), leg.clearance));
        most = most.min(most_turn(state, over));
    }
    // Lost altitude is regained more quickly than excess is given up.
    let rise = leg.altitude - state.position.y;
    let slope = (rise / (v * if rise > 0.0 { 1.2 } else { 3.5 })).clamp(-dive, 0.25).max(over).min(climb);
    let turn = wrap(heading(direction) - heading(path)).clamp(-most, most);
    controls.aim = Some((DQuat::from_rotation_y(-turn) * path + DVec3::Y * slope).normalize());
    pace(craft, state, leg.speed, controls);
}

/// Sets the engine and the airbrake for a speed, and folds away what a landing needs.
pub(super) fn pace(craft: &Aircraft, state: &State, speed: f64, controls: &mut Controls) {
    let v = state.velocity.length();
    controls.lever = lever(craft, state, ((speed - v) * 0.3).clamp(-4.0, 4.0));
    // The flaps of a takeoff stay out until the wing carries the aircraft without them.
    (controls.gear, controls.flaps, controls.brake) = (false, controls.flaps && swiftness(craft, state) < 0.95, v > speed + 30.0);
}

/// Direction that leads onto a circle around a point and follows it clockwise.
pub(crate) fn circle(position: DVec3, center: DVec3, radius: f64) -> DVec3 {
    let out = (position - center).with_y(0.0);
    let outward = out.normalize_or(DVec3::X);
    let tangent = DVec3::new(-outward.z, 0.0, outward.x);
    (tangent + outward * ((radius - out.length()) / radius * 2.0).clamp(-3.0, 3.0)).normalize()
}

/// Point of the map at the height of the sea.
fn ground(point: &Point) -> DVec3 {
    let (x, z) = point.xz();
    DVec3::new(x, 0.0, z)
}

/// Place of an escort relative to the unit that it protects: to its right or left and above it. Whoever cannot fight hides behind it.
const BESIDE: [f64; 2] = [1000.0, 1000.0];
const BEHIND: f64 = 1500.0;
/// Speed in metres per second below which an escort does not fall, also beside a ward that comes in to land.
const SLOWEST_ESCORT: f64 = 120.0;

/// Leg toward the place of an escort beside its ward.
fn beside(unit: &Unit, state: &State, ward: &Unit) -> Leg {
    let course = ward.velocity.with_y(0.0).normalize_or(ward.forward());
    let side = if unit.id.phase() < 0.5 { 1.0 } else { -1.0 };
    let (offset, above) = if can_fight(unit) { (course.cross(DVec3::Y) * BESIDE[0] * side, BESIDE[1]) } else { (-course * BEHIND, 0.0) };
    let error = (ward.position + offset - state.position).with_y(0.0);
    // The way leads to a point ahead of the place, so that the course settles on that of the ward.
    let direction = (error + course * ward.velocity.length() * 12.0).normalize_or(course);
    let speed = (ward.velocity.length() + 0.04 * error.dot(course)).min(1.6 * ward.velocity.length()).max(SLOWEST_ESCORT);
    Leg { direction, altitude: ward.position.y + above, speed, clearance: ROUTE_CLEARANCE, dive: DIVE, turn: 3.0 * GENTLE }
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

    /// Flies beside the unit under escort, along the route or over the zone of a hunt. A pilot who has had enough flies to the last point of the route.
    pub(super) fn follow_orders(&self, unit: &Unit, state: &State, orders: &mut Orders) -> Leg {
        let given = &orders.given;
        let spent = orders.fight.over || ((given.hunt.is_some() || given.escort.is_some()) && has_enough(unit, state, &orders.fight));
        if let Some(ward) = self.ward(orders).filter(|w| !spent && w.velocity.length() > 60.0) {
            return beside(unit, state, ward);
        }
        let mission = &self.progress.mission;
        let last = given.route.as_ref().and_then(|r| mission.routes.get(r)?.points.last());
        if let Some(home) = last.filter(|_| spent) {
            orders.waiting = Some(ground(home));
        } else if given.route.is_none()
            && let Some(zone) = given.hunt.as_ref().and_then(|h| mission.zones.get(&h.zone))
        {
            orders.waiting = Some(ground(&zone.at));
        }
        self.follow_route(unit, orders, spent)
    }

    fn follow_route(&self, unit: &Unit, orders: &mut Orders, spent: bool) -> Leg {
        let route = orders.given.route.as_ref().and_then(|r| self.progress.mission.routes.get(r));
        let usual = unit.kind.aircraft.as_ref().map_or(USUAL, usual_speed);
        let speed = route.map_or(usual, |r| *r.speed);
        let altitude = route.and_then(|r| r.altitude).map_or(CRUISE, |a| *a);
        // After an attack without weapons left, a route that ends somewhere is only the way to its last point.
        if let Some(r) = route.filter(|r| !r.repeat && !orders.given.attack.is_empty() && !launchers(unit).any(|(_, l)| l.needs_target)) {
            orders.next = orders.next.max(r.points.len() - 1);
        }
        // Points count as reached at a distance that leaves room for the turn to the next one.
        let reach = (speed * speed / 15.0).max(800.0);
        let point = if spent { None } else { self.next_point(orders, |p| p.distance(unit.position.with_y(0.0)) < reach) };
        let direction = match point {
            Some(p) => (p - unit.position).with_y(0.0).normalize_or(unit.forward()),
            None if let Some(zone) = orders.given.orbit.as_ref().filter(|_| !spent).and_then(|z| self.progress.mission.zones.get(z)) => {
                let (x, z) = zone.at.xz();
                circle(unit.position, DVec3::new(x, 0.0, z), orbit_radius(*zone.radius, speed))
            }
            None => {
                let last = route.and_then(|r| r.points.last()).map(ground);
                circle(unit.position, *orders.waiting.get_or_insert(last.unwrap_or(unit.position)), WAITING_RADIUS)
            }
        };
        Leg { direction, altitude, speed, clearance: ROUTE_CLEARANCE.min(altitude), dive: DIVE, turn: GENTLE }
    }
}
