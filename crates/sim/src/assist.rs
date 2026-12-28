//! Fly-by-wire: turns the stick into control surfaces while staying below the stalling angle and the load limits.
//! Its autopilot steers toward a direction for flights without a pilot.

use crate::air::GRAVITY;
use crate::aircraft::Aircraft;
use crate::flight::{Controls, Flow, State, control_power, passive_torque};
use glam::{DQuat, DVec3};

/// Share of the stalling angle that the assistance uses.
const ANGLE_RESERVE: f64 = 0.90;
/// How quickly the flight path turns toward the aim, per second and radian.
const PATH_GAIN: f64 = 1.25;
/// Below this angle to an aim under the flight path an upright aircraft pushes instead of rolling upside down.
const PUSH_ANGLE: f64 = 0.45;

/// Wanted deflections from -1 to 1: nose up, roll right, nose right.
pub struct Surfaces {
    pub pitch: f64,
    pub roll: f64,
    pub yaw: f64,
}

/// Lift and roll with which the autopilot reaches the aim.
struct Course {
    /// Load factor along the lift direction.
    load: f64,
    /// Angle to roll, positive to the right.
    roll: f64,
    /// Weight of the roll command, which fades when the lift direction does not matter.
    certainty: f64,
}

/// Replaces an aim far to the side by a nearer one at the same climb angle, because the shortest way to it would lead deep down or high up.
fn around(along: DVec3, aim: DVec3) -> DVec3 {
    const WIDEST: f64 = 1.0;
    let (from, to) = (along.with_y(0.0), aim.with_y(0.0));
    if from.length() < 0.3 || to.length() < 0.3 {
        return aim;
    }
    let turn = from.cross(to).y.atan2(from.dot(to));
    if turn.abs() < WIDEST {
        return aim;
    }
    DQuat::from_rotation_y(WIDEST * turn.signum()) * from.normalize() * to.length() + DVec3::Y * aim.y
}

fn course(state: &State, flow: &Flow, aim: DVec3, craft: &Aircraft) -> Course {
    let along = if flow.speed > 20.0 { state.velocity / flow.speed } else { state.forward() };
    let aim = around(along, aim);
    let body_up = state.attitude * DVec3::Y;
    let up = (body_up - along * body_up.dot(along)).normalize_or(DVec3::Y);
    let right = along.cross(up);

    let across = aim - along * aim.dot(along);
    let angle = across.length().atan2(aim.dot(along));
    let direction = across.normalize_or(up);
    // Carrying the weight comes first, and the turn gets the rest of the lift that the wing can give.
    let holding = (DVec3::Y - along * along.y) * GRAVITY;
    let strongest = craft.lift(craft.spec.wing.stall * ANGLE_RESERVE, state.flaps) * flow.pressure * craft.spec.wing.area / state.mass(craft);
    let limit = strongest.min(craft.spec.performance.max_load * GRAVITY);
    let level = holding.dot(direction);
    let spare = level * level + (limit * limit - holding.length_squared()).max(0.0);
    let turn = (flow.speed * PATH_GAIN * angle).min(spare.sqrt() - level);
    let wanted = direction * turn + holding;

    let (lift, side) = (wanted.dot(up), wanted.dot(right));
    let size = lift.hypot(side);
    let certainty = (size / (0.35 * GRAVITY)).min(1.0);
    if lift < 0.0 && wanted.y < 0.0 && up.y > 0.0 && angle < PUSH_ANGLE {
        return Course { load: lift / GRAVITY, roll: (-side).atan2(-lift), certainty };
    }
    let roll = side.atan2(lift);
    // Pulling waits until the wings point the right way.
    let ready = roll.cos().max(0.0);
    Course { load: size / GRAVITY * ready, roll, certainty }
}

/// Deflections for the wishes of the pilot. `steepest` is the highest angle of the nose above the horizon near the ground.
pub fn surfaces(craft: &Aircraft, state: &State, flow: &Flow, controls: &Controls, steepest: Option<f64>) -> Surfaces {
    let performance = &craft.spec.performance;
    let mass = state.mass(craft);
    let down = state.attitude.inverse() * DVec3::NEG_Y;
    let course = controls.aim.map(|aim| course(state, flow, aim.normalize(), craft));

    // Load factor that keeps the flight path straight. Under a stick, the wing leaves to the engines what they carry with the nose above the path.
    let steady = -down.y;
    let carried = craft.thrust(state.power, state.reheat, flow.mach, flow.density) * flow.alpha.sin() / (mass * GRAVITY);
    let lift_up = DVec3::X.cross(flow.velocity).normalize_or(DVec3::Y);
    let by_hand = -down.dot(lift_up) - carried;
    let load = match (controls.pitch, &course) {
        (Some(stick), _) if stick >= 0.0 => by_hand + stick * (performance.max_load - by_hand),
        (Some(stick), _) => by_hand - stick * (performance.min_load - by_hand),
        (None, Some(c)) => c.load,
        (None, None) => steady,
    }
    .clamp(performance.min_load, performance.max_load);

    let area = flow.pressure * craft.spec.wing.area;
    let mut highest = craft.spec.wing.stall * ANGLE_RESERVE * if state.on_wheels { 0.55 } else { 1.0 };
    if let Some(steepest) = steepest {
        let path = state.forward().y.asin() - flow.alpha;
        highest = highest.min((steepest - path).max(0.0));
    }
    let alpha = craft.angle_for((load * mass * GRAVITY / area.max(1.0)).clamp(-4.0, 4.0), state.flaps).clamp(-highest * 0.7, highest);
    let speed = flow.speed.max(30.0);
    let lift = craft.lift(alpha, state.flaps) * area / mass;
    let path_rate = (lift + down.y * GRAVITY) / speed;
    let inertia = craft.inertia(mass);
    let power = control_power(craft, flow).max(DVec3::splat(1.0));
    // The nose never moves faster than the elevator can stop it on the way to the wanted angle.
    let error = alpha - flow.alpha;
    let stoppable = (0.8 * power.x / inertia.x * error.abs()).sqrt();
    let pitch_rate = path_rate + (3.6 * error).clamp(-stoppable, stoppable);

    let fastest = *performance.roll_rate;
    let roll_rate = match (controls.roll, &course) {
        (Some(stick), _) => stick * fastest,
        (None, Some(c)) => (c.roll * 2.6 * c.certainty).clamp(-fastest, fastest),
        (None, None) => 0.0,
    } * if state.on_wheels { 0.0 } else { 1.0 };

    // Rolling about the flight path instead of the fuselage keeps the airflow straight.
    let slip = -controls.yaw * 0.10;
    let yaw_rate = roll_rate * flow.alpha.sin() + down.x * GRAVITY / speed + 2.2 * (flow.beta - slip);
    let wanted = DVec3::new(pitch_rate, -yaw_rate, -roll_rate * flow.alpha.cos());

    // The surfaces supply whatever moment the airframe itself does not.
    let change = (wanted - state.spin) * DVec3::new(7.0, 5.0, 7.0);
    let torque = inertia * change + state.spin.cross(inertia * state.spin) - passive_torque(craft, state.spin, flow);
    let mut yaw = -torque.y / power.y;
    if state.on_wheels {
        yaw = (steering(state, controls) * 2.0).clamp(-1.0, 1.0);
    }
    Surfaces { pitch: (torque.x / power.x).clamp(-1.0, 1.0), roll: (-torque.z / power.z).clamp(-1.0, 1.0), yaw: yaw.clamp(-1.0, 1.0) }
}

/// Angle of the nose wheel, positive to the right; it narrows with speed.
pub fn steering(state: &State, controls: &Controls) -> f64 {
    let widest = 0.7 / (1.0 + (state.velocity.length() / 11.0).powi(2));
    let mut wish = controls.yaw * widest;
    if controls.yaw == 0.0
        && let Some(aim) = controls.aim
    {
        let local = state.attitude.inverse() * aim;
        let turning = -state.spin.y;
        wish = 0.9 * local.x.atan2(-local.z) - 0.35 * turning;
    }
    wish.clamp(-widest, widest)
}
