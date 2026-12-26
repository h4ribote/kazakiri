//! Motion of ships.

use crate::air::GRAVITY;
use crate::flight::STEP;
use crate::unit::MotionState;
use crate::world::World;
use glam::{DQuat, DVec3};
use kazakiri_data::unit::Motion;
use kazakiri_data::unit::motion::Ship;
use kazakiri_terrain::Terrain;
use kazakiri_terrain::noise::smooth;
use std::f64::consts::{PI, TAU};

/// Water that must remain below the keel.
const CLEARANCE: f64 = 3.0;
/// Steps between two looks at the water ahead.
const LOOKOUT: u64 = 120;
/// Travel of the rudder from the middle to the stop per second.
const RUDDER_RATE: f64 = 0.15;
/// Share of the speed that is lost with full rudder.
const TURN_LOSS: f64 = 0.25;
/// Largest list and trim of a sinking wreck.
const WRECK_LIST: f64 = 0.7;
const WRECK_TRIM: f64 = 0.22;

#[derive(Clone, Debug, Default)]
pub struct ShipState {
    /// Speed as a share of the highest speed.
    pub throttle: f64,
    /// Rudder from -1 to 1, positive to the right.
    pub helm: f64,
    /// Ordered heading, clockwise from north, and ordered speed.
    pub course: f64,
    pub order: f64,
    pub heading: f64,
    pub speed: f64,
    /// Speed of turning to the right.
    turn: f64,
    /// Lean to the left and rise of the bow.
    heel: f64,
    trim: f64,
    /// Heading and speed that keep clear of land.
    clear: (f64, f64),
    /// Which way a wreck lists and trims, from -1 to 1 each.
    pub(crate) list: [f64; 2],
}

/// Angle between -PI and PI.
pub fn wrap(angle: f64) -> f64 {
    (angle + PI).rem_euclid(TAU) - PI
}

/// Heading of a direction, clockwise from north.
pub fn heading(direction: DVec3) -> f64 {
    direction.x.atan2(-direction.z)
}

/// Horizontal direction of a heading.
pub fn along(heading: f64) -> DVec3 {
    DVec3::new(heading.sin(), 0.0, -heading.cos())
}

/// Depth of water that a ship needs.
pub fn depth(spec: &Ship) -> f64 {
    spec.draft + CLEARANCE
}

/// Time constant with which the speed follows the engines.
fn inertia(spec: &Ship) -> f64 {
    spec.response / std::f64::consts::LN_10
}

impl ShipState {
    pub fn new(heading: f64, speed: f64, spec: &Ship) -> ShipState {
        ShipState { throttle: speed / spec.max_speed, course: heading, order: speed, heading, speed, clear: (heading, speed), ..ShipState::default() }
    }

    /// Length of the way to a course that is free of shallow water, up to a limit.
    fn free(&self, terrain: &Terrain, spec: &Ship, from: DVec3, course: f64, limit: f64) -> f64 {
        const STRIDE: f64 = 40.0;
        // Rudder and hull need some time to begin a turn.
        let radius = spec.turning_radius * 1.15;
        let bend = wrap(course - self.heading);
        let (mut p, mut way) = (from, 0.0);
        while way < limit {
            way += STRIDE;
            let turned = (way / radius).min(bend.abs()) * bend.signum();
            let ahead = along(self.heading + turned);
            p += ahead * STRIDE;
            let side = DVec3::new(-ahead.z, 0.0, ahead.x) * (spec.beam * 2.0);
            if [p, p + side, p - side].iter().any(|q| terrain.ground(q.x, q.z) > -depth(spec)) {
                return way - STRIDE;
            }
        }
        limit
    }

    /// Finds the free course nearest to the ordered one, or slows down so that the ship can stop in front of the land.
    fn look_out(&mut self, terrain: &Terrain, spec: &Ship, from: DVec3) {
        let limit = 3.0 * spec.turning_radius + 1.5 * self.speed.max(self.order) * inertia(spec) + *spec.length;
        // Staying on the side that was chosen before avoids swinging back and forth.
        let side = if wrap(self.clear.0 - self.course) < 0.0 { -1.0 } else { 1.0 };
        let mut best = (self.course, -1.0);
        for i in 0..24 {
            for sign in if i == 0 { &[1.0][..] } else { &[1.0, -1.0][..] } {
                let course = self.course + side * sign * i as f64 * PI / 24.0;
                let free = self.free(terrain, spec, from, course, limit);
                if free >= limit {
                    self.clear = (course, self.order);
                    return;
                }
                if free > best.1 {
                    best = (course, free);
                }
            }
        }
        let speed = (best.1 - spec.length * 1.5) / (1.3 * inertia(spec));
        self.clear = (best.0, if speed < 0.3 { 0.0 } else { speed.min(self.order) });
    }

    /// Follows the course and speed that keep clear of land.
    fn follow(&mut self, spec: &Ship) {
        let (course, order) = self.clear;
        let circle = spec.turning_radius / self.speed.max(0.5);
        let wish = (2.0 * wrap(course - self.heading) - 0.4 * self.turn * circle).clamp(-1.0, 1.0);
        self.helm += (wish - self.helm).clamp(-RUDDER_RATE * STEP, RUDDER_RATE * STEP);
        let lost = 1.0 - TURN_LOSS * self.helm * self.helm;
        self.accelerate(order.min(*spec.max_speed) * lost, spec);
        let lag = (spec.length / (2.0 * self.speed.max(1.0))).clamp(2.0, 15.0);
        self.turn += (self.helm * self.speed / spec.turning_radius - self.turn) * STEP / lag;
    }

    fn accelerate(&mut self, wish: f64, spec: &Ship) {
        let change = (wish - self.speed) / inertia(spec);
        self.speed += change * STEP;
        self.throttle = self.speed / spec.max_speed;
        // Ships lean out of a turn, and the bow rises with the acceleration.
        self.heel += (1.2 * self.speed * self.turn / GRAVITY - self.heel) * STEP / 3.0;
        self.trim += (0.5 * change / GRAVITY - self.trim) * STEP / 3.0;
    }
}

impl World {
    /// Moves ships by one step, including those that sink.
    pub(crate) fn move_ships(&mut self) {
        let now = self.time();
        for unit in &mut self.units {
            let (MotionState::Ship(state), Motion::Ship(spec)) = (&mut unit.motion, &unit.kind.def.motion) else { continue };
            let (mut heel, mut trim, mut sunk) = (0.0, 0.0, 0.0);
            match unit.destroyed {
                None => {
                    if (self.steps + unit.id.0 as u64 * 7).is_multiple_of(LOOKOUT) {
                        state.look_out(&self.terrain, spec, unit.position);
                    }
                    state.follow(spec);
                }
                Some(since) => {
                    state.accelerate(0.0, spec);
                    state.turn -= state.turn * STEP / 10.0;
                    let k = ((now - since) / spec.sinks_in).min(1.0);
                    heel = state.list[0] * WRECK_LIST * smooth(k * 1.4);
                    trim = state.list[1] * WRECK_TRIM * smooth(k);
                    // The end that comes up last is below the surface when the time is over.
                    sunk = (spec.length / 2.0 * WRECK_TRIM + 2.0 * spec.beam) * k * k;
                }
            }
            state.heading = wrap(state.heading + state.turn * STEP);
            let before = unit.position;
            unit.position += along(state.heading) * state.speed * STEP;
            unit.position.y = unit.kind.center.y - sunk;
            unit.velocity = (unit.position - before) / STEP;
            unit.attitude = DQuat::from_rotation_y(-state.heading) * DQuat::from_rotation_x(state.trim + trim) * DQuat::from_rotation_z(state.heel + heel);
        }
    }
}
