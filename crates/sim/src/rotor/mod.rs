//! Flight of helicopters: a rotor that carries and pulls, an assistance that turns the wishes of a pilot into its tilt and its thrust, and landings.
//!
//! The axes are those of `flight`. The assistance holds the height while the pilot asks for neither climb nor descent, and it never lets a descent under power end in a hard landing or in the water.

mod world;

pub(crate) use world::{recover, weaken};

use crate::air::{self, GRAVITY, SEA_DENSITY};
use crate::deck::{Floor, Lashing};
use crate::flight::{Crash, STEP};
use crate::kind::Mistakes;
use glam::{DMat3, DQuat, DVec2, DVec3};
use kazakiri_data::unit::motion::Helicopter as Spec;
use kazakiri_terrain::Terrain;
use kazakiri_terrain::noise::smooth;
use std::f64::consts::{PI, TAU};

/// Steepest tilt forward and back, with which the helicopter holds its highest speed, and steepest bank.
const TILT: f64 = 25.0 * PI / 180.0;
const BANK: f64 = 40.0 * PI / 180.0;
/// Highest speeds to the side and backward in m/s.
pub const ASIDE: f64 = 12.0;
const BACKWARD: f64 = 15.0;
/// Acceleration for each m/s between the wanted and the present speed.
const EAGERNESS: f64 = 0.8;
/// Time in which the mast comes to a wanted direction, highest rate of that, and time in which the rate itself changes.
const TILT_TIME: f64 = 0.4;
const TILT_RATE: f64 = 40.0 * PI / 180.0;
const RATE_TIME: f64 = 0.12;
/// Time in which the thrust follows the pitch of the blades.
const THRUST_TIME: f64 = 0.15;
/// Drag to the side and upward relative to that ahead.
const BLUFF: DVec2 = DVec2::new(2.5, 1.5);
/// Growth of the highest thrust with speed, which carries fresh air to the rotor, and the speed at which it is complete.
const FRESH_AIR: f64 = 0.25;
const FRESH_SPEED: f64 = 25.0;
/// Power that turns the blades through the air relative to that which carries the full helicopter in a hover, and seconds of the latter that the spinning rotor stores.
const PROFILE: f64 = 0.2;
const STORE: f64 = 3.0;
/// Power that the bearings and the gearbox take, relative to the same.
const FRICTION: f64 = 0.02;
/// Time in which engines that stop lose their power, and in which they bring a slow rotor back.
const ENGINE_TIME: f64 = 1.5;
const SPIN_UP: f64 = 5.0;
/// Speed of the tips of the blades in m/s.
const TIP_SPEED: f64 = 215.0;
/// Sink rate that the landing gear survives, the drift to the side and the speed ahead at which it may touch the ground, and the steepest ground on which it stands.
const SINK: f64 = 4.0;
const DRIFT: f64 = 3.0;
const ROLLING: f64 = 20.0;
pub const SLOPE: f64 = 12.0 * PI / 180.0;
/// Largest angle between the helicopter and the ground at a landing.
const ASKEW: f64 = 18.0 * PI / 180.0;
/// Height above ground that is too steep to land on at which a descent ends.
const REFUSAL: f64 = 1.5;
/// Height of the wheels above water at which a descent under power ends. It leaves room for waves and for the hangar of a small ship, and is low enough for a sonar on a cable.
pub const OVER_WATER: f64 = 15.0;
/// Climb that lifts a standing helicopter off, as a share of the highest rate.
const LIFT_OFF: f64 = 0.2;
/// Points on the edge of the rotor that are held against the ground.
const RIM: usize = 8;
/// Drag with the landing gear out relative to that with the gear up, where it can be retracted.
const GEAR_DRAG: f64 = 1.2;
/// Height in metres by which a helicopter without wheels stands above its lowest point.
const SKID: f64 = 0.1;

/// Helicopter whose drag and thrust are solved from its stated performance.
#[derive(Clone, Debug)]
pub struct Helicopter {
    pub spec: Spec,
    /// Drag area ahead.
    drag: f64,
    /// Highest thrust in a hover near the sea, far from the ground.
    lift: f64,
    /// Power that carries the full helicopter in a hover near the sea.
    hover: f64,
    /// Farthest contacts behind the center of mass, ahead of it and beside it.
    reach: [f64; 3],
    /// Height by which the contacts rise when the gear goes up.
    belly: f64,
}

impl Helicopter {
    pub fn solve(spec: Spec) -> Result<Helicopter, Mistakes> {
        let ensure = |holds: bool, item: &str, message: String| if holds { Ok(()) } else { Err(Mistakes::one(&["motion", item], message)) };
        let weight = (spec.mass.empty + *spec.mass.fuel) * GRAVITY;
        let lift = weight * SEA_DENSITY / air::at(*spec.ceiling).density;
        ensure(lift * TILT.cos() > 1.05 * weight, "ceiling", "the ceiling is too low: near the sea the rotor could not carry the full helicopter while it tilts forward".into())?;
        ensure(*spec.max_speed > BACKWARD, "max_speed", format!("a helicopter flies faster than {:.0}km/h", BACKWARD * 3.6))?;
        ensure(spec.rotor.at.y > spec.center.y, "rotor", "the rotor must be above the center of mass".into())?;
        ensure(footing(&spec.contacts.iter().map(|c| *c - spec.center).collect::<Vec<_>>()).is_some(), "contacts", "at least three contacts that do not lie on one line are needed".into())?;
        let around = |side: fn(DVec3) -> f64| spec.contacts.iter().any(|c| side(*c - spec.center) < 0.0) && spec.contacts.iter().any(|c| side(*c - spec.center) > 0.0);
        ensure(around(|c| c.x) && around(|c| c.z), "contacts", "the center of mass must lie between the contacts".into())?;
        let drag = 2.0 * (spec.mass.empty + spec.mass.fuel / 2.0) * GRAVITY * TILT.tan() / (SEA_DENSITY * spec.max_speed.powi(2));
        let farthest = |side: fn(DVec3) -> f64| spec.contacts.iter().map(|c| side(*c - spec.center)).fold(0.0, f64::max);
        let reach = [farthest(|c| c.z), farthest(|c| -c.z), farthest(|c| c.x.abs())];
        let belly = if spec.gear.is_some() { (spec.hull.iter().map(|p| p.y).fold(f64::MAX, f64::min) - SKID).max(0.0) } else { 0.0 };
        let mut craft = Helicopter { drag, lift, hover: 0.0, reach, belly, spec };
        craft.hover = weight * craft.inflow(weight, SEA_DENSITY, 0.0);
        Ok(craft)
    }

    pub fn mass(&self, fuel: f64) -> f64 {
        self.spec.mass.empty + fuel
    }

    /// Model position of a point on the edge of the rotor.
    pub(crate) fn rim(&self, i: usize) -> DVec3 {
        let (s, c) = (i as f64 / RIM as f64 * TAU).sin_cos();
        self.spec.rotor.at + DVec3::new(s, 0.0, c) * *self.spec.rotor.radius
    }

    /// Height of the center above the ground on which the helicopter stands.
    pub fn stature(&self, gear: f64) -> f64 {
        self.spec.center.y - (1.0 - gear) * self.belly
    }

    /// Speed of the air that the rotor draws down to give a thrust, at a speed across the rotor.
    fn inflow(&self, thrust: f64, density: f64, across: f64) -> f64 {
        let hover = thrust.max(0.0) / (2.0 * density * PI * self.spec.rotor.radius.powi(2));
        let half = across * across / 2.0;
        (half.hypot(hover) - half).sqrt()
    }

    /// Highest thrust of the rotor at full speed. The ground dams the air below the rotor when it is near, and speed brings fresh air.
    pub fn strongest(&self, density: f64, height: f64, speed: f64) -> f64 {
        let fresh = smooth(speed / FRESH_SPEED);
        let radius = *self.spec.rotor.radius;
        let disc = (height + self.spec.rotor.at.y).max(radius / 2.0);
        let dammed = 1.0 / (1.0 - (radius / (4.0 * disc)).powi(2));
        self.lift * density / SEA_DENSITY * (1.0 + FRESH_AIR * fresh) * (dammed + (1.0 - dammed) * fresh)
    }
}

/// How the pilot steers the helicopter over the ground, each part from -1 to 1, positive ahead and to the right.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Steer {
    /// Wanted speeds along and across the nose; the helicopter stops by itself.
    Speed { ahead: f64, aside: f64 },
    /// Wanted tilt of the rotor, as with a stick; the helicopter glides on while it is level.
    Tilt { ahead: f64, aside: f64 },
}

/// Everything that a pilot asks of a helicopter.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Wish {
    pub steer: Steer,
    /// Share of the highest rate of climb, or of descent below zero.
    pub climb: f64,
    /// Share of the highest rate of turn, positive to the right.
    pub turn: f64,
    /// Landing gear out.
    pub gear: bool,
    /// Engines switched on.
    pub engines: bool,
}

impl Default for Wish {
    fn default() -> Wish {
        Wish::HOVER
    }
}

impl Wish {
    /// Stops, and stays in the air where it is.
    pub const HOVER: Wish = Wish { steer: Steer::Speed { ahead: 0.0, aside: 0.0 }, climb: 0.0, turn: 0.0, gear: true, engines: true };
}

impl Steer {
    /// Wish for a velocity over the ground, or over a deck near by, with the nose along a direction.
    pub(crate) fn at(craft: &Helicopter, velocity: DVec3, nose: DVec3) -> Steer {
        let ahead = nose.with_y(0.0).normalize_or(DVec3::NEG_Z);
        let v = velocity.dot(ahead);
        Steer::Speed { ahead: v / if v < 0.0 { BACKWARD } else { *craft.spec.max_speed }, aside: velocity.dot(ahead.cross(DVec3::Y)) / ASIDE }
    }

    /// Tilt by a stick that is positive to the right and for a raised nose, like that of an aircraft. The middle of its travel is less sensitive than its ends.
    pub fn of_stick(stick: DVec2) -> Steer {
        let soft = |v: f64| v * (0.35 + 0.65 * v.abs());
        Steer::Tilt { ahead: -soft(stick.y), aside: soft(stick.x) }
    }
}

#[derive(Clone, Debug)]
pub struct State {
    pub position: DVec3,
    pub velocity: DVec3,
    pub attitude: DQuat,
    /// Angular velocity in body axes.
    pub spin: DVec3,
    pub fuel: f64,
    /// Power of the engines from 0 to 1.
    pub power: f64,
    /// Whether the engines have been destroyed.
    pub broken: bool,
    /// Speed of the rotor relative to the normal one, and the angle to which it has turned.
    pub rotor: f64,
    pub angle: f64,
    /// Force along the mast in newtons, and its share of the highest one that is possible at the moment.
    pub thrust: f64,
    pub effort: f64,
    /// Position of the landing gear from 0 to 1.
    pub gear: f64,
    pub on_ground: bool,
    pub crash: Option<Crash>,
    /// Acceleration along the mast without gravity, in g.
    pub load: f64,
    /// Place on the deck of a ship on which it stands still.
    pub lashed: Option<Lashing>,
    /// Altitude that is held.
    held: Option<f64>,
    /// Next point of the rotor and the airframe to be held against the ground.
    probe: usize,
}

/// Forces and places that one step works with.
struct Moment {
    density: f64,
    mass: f64,
    /// Directions along the nose and to the right of it on a level plane.
    ahead: DVec3,
    right: DVec3,
    /// Height of the wheels above the ground.
    height: f64,
    /// Acceleration by the drag.
    drag: DVec3,
    /// Highest thrust at the present speed of the rotor.
    limit: f64,
    /// Velocity relative to which the assistance holds a speed or stops.
    frame: DVec3,
}

impl State {
    /// Flying with running engines and the gear up.
    pub fn airborne(craft: &Helicopter, position: DVec3, velocity: DVec3, attitude: DQuat) -> State {
        State {
            position,
            velocity,
            attitude,
            spin: DVec3::ZERO,
            fuel: *craft.spec.mass.fuel,
            power: 1.0,
            broken: false,
            rotor: 1.0,
            angle: 0.0,
            thrust: craft.mass(*craft.spec.mass.fuel) * GRAVITY,
            effort: 0.0,
            gear: if craft.spec.gear.is_some() { 0.0 } else { 1.0 },
            on_ground: false,
            crash: None,
            load: 1.0,
            lashed: None,
            held: None,
            probe: 0,
        }
    }

    /// Standing on the ground with the engines off, with the nose along an attitude.
    pub fn landed(craft: &Helicopter, terrain: &Terrain, x: f64, z: f64, attitude: DQuat) -> State {
        let mut s = State { on_ground: true, gear: 1.0, thrust: 0.0, power: 0.0, rotor: 0.0, ..State::airborne(craft, DVec3::new(x, 0.0, z), DVec3::ZERO, attitude) };
        let (height, up) = s.stand(craft, &terrain.into());
        s.position.y = height;
        s.attitude = upright(up, s.ahead());
        s
    }

    /// Tied to the deck of a ship with the engines off, in a pose in the world.
    pub(crate) fn on_deck(craft: &Helicopter, lash: Lashing, (position, attitude, velocity): (DVec3, DQuat, DVec3)) -> State {
        State { on_ground: true, gear: 1.0, thrust: 0.0, power: 0.0, rotor: 0.0, lashed: Some(lash), ..State::airborne(craft, position, velocity, attitude) }
    }

    fn ahead(&self) -> DVec3 {
        (self.attitude * DVec3::NEG_Z).with_y(0.0).normalize_or(DVec3::NEG_Z)
    }

    pub fn place(&self, craft: &Helicopter, point: DVec3) -> DVec3 {
        self.position + self.attitude * (point - craft.spec.center)
    }

    /// Model position of a contact with the present position of the gear.
    fn foot(&self, craft: &Helicopter, contact: DVec3) -> DVec3 {
        contact + DVec3::Y * (1.0 - self.gear) * craft.belly
    }

    /// Speed that gives the same dynamic pressure at sea level.
    pub fn indicated_speed(&self) -> f64 {
        self.velocity.length() * (air::at(self.position.y).density / SEA_DENSITY).sqrt()
    }

    /// Tilt to the right and back as shares of the steepest ones, like the position of a stick.
    pub fn stick(&self) -> [f64; 2] {
        let mast = self.attitude * DVec3::Y;
        let (ahead, right) = (self.ahead(), self.ahead().cross(DVec3::Y));
        [mast.dot(right).atan2(mast.y) / BANK, -mast.dot(ahead).atan2(mast.y) / TILT].map(|v| v.clamp(-1.0, 1.0))
    }

    /// Whether the engines drive the rotor.
    pub fn driven(&self) -> bool {
        self.power > 0.5
    }

    /// Fuel that the engines burn at present, in kilograms per second.
    pub fn consumption(&self, craft: &Helicopter) -> f64 {
        let full = craft.mass(*craft.spec.mass.fuel) * GRAVITY;
        craft.spec.fuel_flow * self.power * (0.5 + 0.5 * self.thrust / full)
    }

    /// Advances by `STEP` over the land and the sea, or over the deck of a ship.
    pub fn step<'a>(&mut self, craft: &Helicopter, floor: impl Into<Floor<'a>>, wish: &Wish) {
        if self.crash.is_some() {
            return;
        }
        let floor = &floor.into();
        let now = self.moment(craft, floor);
        self.turn_rotor(craft, &now, wish.engines);
        if let Some(time) = craft.spec.gear {
            // The gear stays out while it carries the helicopter.
            let out = wish.gear || (self.on_ground && self.gear >= 1.0);
            self.gear = (self.gear + if out { STEP } else { -STEP } / *time).clamp(0.0, 1.0);
        }
        self.effort = self.thrust / now.limit.max(1.0);
        if self.on_ground {
            self.rest(craft, floor, wish, &now);
            return;
        }
        let climb = self.climb(craft, floor, wish, &now);
        let (push, rate) = self.steer(craft, wish, &now);
        self.tilt((push + DVec3::Y * (GRAVITY + climb).max(0.3 * GRAVITY)).normalize(), rate);

        let mast = self.attitude * DVec3::Y;
        let wanted = now.mass * (GRAVITY + climb) / mast.y.max(0.5);
        let most = now.limit.min(craft.spec.max_load * now.mass * GRAVITY);
        self.thrust += (wanted.clamp(0.0, most.max(0.0)) - self.thrust) * STEP / THRUST_TIME;
        let push = mast * self.thrust / now.mass + now.drag;
        self.load = push.dot(mast) / GRAVITY;
        self.velocity += (push + DVec3::NEG_Y * GRAVITY) * STEP;
        self.position += self.velocity * STEP;
        self.touch(craft, floor, wish);
    }

    fn moment(&self, craft: &Helicopter, floor: &Floor) -> Moment {
        let density = air::at(self.position.y).density;
        let mass = craft.mass(self.fuel);
        let ahead = self.ahead();
        let right = ahead.cross(DVec3::Y);
        let v = self.velocity;
        let height = self.position.y - craft.stature(self.gear) - floor.surface(self.position.x, self.position.z);
        let area = craft.drag * if craft.spec.gear.is_some() { 1.0 + (GEAR_DRAG - 1.0) * self.gear } else { 1.0 };
        let drag = -(ahead * ahead.dot(v) + right * right.dot(v) * BLUFF.x + DVec3::Y * v.y * BLUFF.y) * v.length() * 0.5 * density * area / mass;
        let limit = craft.strongest(density, height, v.with_y(0.0).length()) * self.rotor.powi(2);
        Moment { density, mass, ahead, right, height, drag, limit, frame: floor.frame(self.position) }
    }

    /// Engines keep the speed of the rotor. Without them it lives on its store and on the air that streams up through it in a descent.
    fn turn_rotor(&mut self, craft: &Helicopter, now: &Moment, engines: bool) {
        let runs = engines && !self.broken && self.fuel > 0.0;
        self.power = (self.power + if runs { STEP } else { -STEP } / ENGINE_TIME).clamp(0.0, 1.0);
        self.fuel = (self.fuel - self.consumption(craft) * STEP).max(0.0);
        if self.driven() {
            self.rotor = (self.rotor + STEP / SPIN_UP).min(1.0);
        } else {
            let mast = self.attitude * DVec3::Y;
            let through = self.velocity.dot(mast);
            let across = (self.velocity - mast * through).length();
            let needed = self.thrust * (craft.inflow(self.thrust, now.density, across) + through) + (PROFILE * self.rotor.powi(3) + FRICTION) * craft.hover;
            self.rotor = (self.rotor * self.rotor - needed * STEP / (STORE * craft.hover)).clamp(0.0, 1.1).sqrt();
        }
        self.angle = (self.angle + self.rotor * TIP_SPEED / *craft.spec.rotor.radius * STEP) % TAU;
    }

    /// Wanted acceleration upward.
    fn climb(&mut self, craft: &Helicopter, floor: &Floor, wish: &Wish, now: &Moment) -> f64 {
        /// Rate in m/s at which a descent ends, and the share of the height by which it is faster above.
        const TOUCH: f64 = 0.8;
        const EASE: f64 = 0.5;
        /// Share of gravity that a landing without engines needs at least before it takes from the store of the rotor.
        const LATE: f64 = 0.25;
        let (sink, height) = (-self.velocity.y, now.height.max(0.0));
        if !self.driven() {
            self.held = None;
            let stop = (sink * sink - TOUCH * TOUCH) / (2.0 * height.max(0.2));
            if sink > TOUCH && stop > LATE * GRAVITY {
                return (1.1 * stop).min(1.5 * GRAVITY);
            }
            // The descent that just keeps the rotor turning, faster while it is too slow.
            let weight = now.mass * GRAVITY;
            let steady = craft.inflow(weight, now.density, self.velocity.with_y(0.0).length()) + (PROFILE * craft.hover - now.mass * now.drag.dot(self.velocity.with_y(0.0))) / weight;
            let rate = -steady * (1.0 + 2.0 * (1.0 - self.rotor)) + 3.0 * wish.climb;
            return (1.2 * (rate - self.velocity.y)).clamp(-0.6 * GRAVITY, 0.5 * GRAVITY);
        }
        let fastest = *craft.spec.climb_rate;
        // Height that is left for a descent over water. Whoever is lower already, as beside a deck, does not have to rise.
        let left = (floor.ground(self.position.x, self.position.z) < 0.0).then(|| (now.height - OVER_WATER).max(0.0));
        let mut rate = if wish.climb.abs() > 0.02 {
            self.held = None;
            wish.climb * fastest
        } else {
            // The present climb or descent runs out without swinging back.
            let least = left.map_or(f64::NEG_INFINITY, |l| self.position.y - l);
            let held = *self.held.get_or_insert((self.position.y + 1.3 * self.velocity.y).max(least));
            ((held - self.position.y) * 0.6).clamp(-fastest, fastest)
        };
        if let Some(left) = left {
            rate = rate.max(-EASE * left);
        }
        // The rotor reaches farther up beside a steep slope than the wheels reach down.
        if rate < 0.0 && height < fastest / EASE + 3.0 * *craft.spec.rotor.radius {
            rate = rate.max(-TOUCH - EASE * height);
            if self.stand(craft, floor).1.angle_between(DVec3::Y) > SLOPE {
                rate = rate.max(EASE * (REFUSAL + self.obstacle(craft, floor) - height));
            }
        }
        (3.0 * (rate - self.velocity.y)).clamp(-0.5 * GRAVITY, 0.6 * GRAVITY)
    }

    /// Height by which the ground below the landing gear and the rotor rises above that below the center.
    fn obstacle(&self, craft: &Helicopter, floor: &Floor) -> f64 {
        let level = upright(DVec3::Y, self.ahead());
        let rise = |arm: DVec3| floor.surface(self.position.x + arm.x, self.position.z + arm.z) - floor.surface(self.position.x, self.position.z);
        let gear = craft.spec.contacts.iter().map(|c| rise(level * (*c - craft.spec.center)) - c.y);
        let rim = (0..RIM).map(|i| rise(level * (craft.rim(i) - craft.spec.center)) - craft.spec.rotor.at.y);
        gear.chain(rim).fold(0.0, f64::max)
    }

    /// Wanted acceleration over the ground by the rotor, and the rate of the turn to the right.
    fn steer(&self, craft: &Helicopter, wish: &Wish, now: &Moment) -> (DVec3, f64) {
        /// Speeds at which a turn of the path starts to lead the nose, and at which it does so completely.
        const FOLLOW: [f64; 2] = [5.0, 20.0];
        /// Speed below which a level helicopter comes to rest, and the deflection of the stick that ends this.
        const SETTLE: f64 = 12.0;
        const FIRM: f64 = 0.3;
        let over = self.velocity - now.frame;
        let (v, w) = (over.dot(now.ahead), over.dot(now.right));
        let fastest = *craft.spec.turn_rate;
        let turn = wish.turn * fastest.min(GRAVITY * BANK.tan() * 0.9 / v.abs().max(1.0));
        // Both the drag and the turn of the path are met by the rotor, so that a speed is held and a turn does not slide.
        let (against, inward) = (-now.drag.dot(now.ahead), turn * v);
        let stop = |wanted: DVec2| DVec2::new((wanted.x - v) * EAGERNESS + against, (wanted.y - w) * EAGERNESS - now.drag.dot(now.right));
        let (mut push, rate) = match wish.steer {
            Steer::Speed { ahead, aside } => (stop(DVec2::new(ahead * if ahead < 0.0 { BACKWARD } else { *craft.spec.max_speed }, aside * ASIDE)) + DVec2::Y * inward, turn),
            Steer::Tilt { ahead, aside } => {
                let settles = smooth(1.0 - v.hypot(w) / SETTLE) * (1.0 - ahead.hypot(aside) / FIRM).max(0.0);
                let push = GRAVITY * DVec2::new((ahead * TILT).tan(), (aside * BANK).tan()) + DVec2::Y * inward;
                let push = push.lerp(stop(DVec2::ZERO) + DVec2::Y * inward, settles);
                let follows = smooth((v - FOLLOW[0]) / (FOLLOW[1] - FOLLOW[0]));
                // The nose goes with the path, and the wind on the tail takes out what is left of a slide.
                let path = (push.y - inward) / v.max(FOLLOW[1]) + 1.5 * w / v.max(FOLLOW[1]);
                (push, turn + follows * path.clamp(-fastest, fastest))
            }
        };
        // Near the ground the tilt leaves room for the wheels, also after the descent of the next second.
        let room = 0.1 + 0.7 * (now.height + self.velocity.y.min(0.0)).max(0.0);
        let [behind, before, beside] = craft.reach.map(|r| (room / r).min(0.9).asin().tan());
        push = GRAVITY * DVec2::new((push.x / GRAVITY).clamp(-TILT.tan().min(behind), TILT.tan().min(before)), (push.y / GRAVITY).clamp(-BANK.tan().min(beside), BANK.tan().min(beside)));
        // Carrying the weight comes before speed.
        let spare = if self.driven() { ((0.98 * now.limit / (now.mass * GRAVITY)).powi(2) - 1.0).max(0.0).sqrt() } else { BANK.tan() };
        push = push.clamp_length_max(GRAVITY * spare);
        (now.ahead * push.x + now.right * push.y, rate)
    }

    /// Turns the mast toward a direction and the nose at a rate to the right.
    fn tilt(&mut self, mast: DVec3, rate: f64) {
        let error = self.attitude.inverse() * upright(mast, self.ahead());
        // Both signs of a quaternion mean the same attitude, but only one is the short way there.
        let error = if error.w < 0.0 { -error } else { error };
        let wanted = (error.to_scaled_axis() / TILT_TIME).clamp_length_max(TILT_RATE) + self.attitude.inverse() * (DVec3::NEG_Y * rate);
        self.spin += (wanted - self.spin) * STEP / RATE_TIME;
        self.attitude = (self.attitude * DQuat::from_scaled_axis(self.spin * STEP)).normalize();
    }

    /// Finds out whether the landing gear, the rotor or the airframe meets the ground, and how that ends. The latter two are looked at in turn, two points in every step.
    fn touch(&mut self, craft: &Helicopter, floor: &Floor, wish: &Wish) {
        let probes = RIM + craft.spec.hull.len();
        for i in [self.probe, (self.probe + 1) % probes] {
            let p = self.place(craft, if i < RIM { craft.rim(i) } else { craft.spec.hull[i - RIM] });
            if floor.hides(p) {
                self.crash = Some(if p.y < 1.0 && floor.ground(p.x, p.z) < 0.0 { Crash::Water } else { Crash::Ground });
                return;
            }
        }
        self.probe = (self.probe + 2) % probes;
        // A deck carries what touches it slowly relative to it.
        let ground = floor.deck_below(self.position).map_or(DVec3::ZERO, |d| d.velocity_at(self.position));
        let over = self.velocity - ground;
        for contact in &craft.spec.contacts {
            let contact = self.foot(craft, *contact);
            let p = self.place(craft, contact);
            if !floor.hides(p) {
                continue;
            }
            if floor.ground(p.x, p.z) < 0.0 {
                self.crash = Some(if p.y < 1.0 { Crash::Water } else { Crash::Ground });
                return;
            }
            let normal = self.stand(craft, floor).1;
            let speed = over + self.attitude * self.spin.cross(contact - craft.spec.center);
            let sink = -speed.dot(normal);
            if wish.climb > LIFT_OFF && sink < 1.0 {
                continue;
            }
            let (ahead, right) = (self.ahead(), self.ahead().cross(DVec3::Y));
            let stands = normal.angle_between(DVec3::Y) < SLOPE * 1.1 && (self.attitude * DVec3::Y).angle_between(normal) < ASKEW;
            if !stands || over.dot(right).abs() > DRIFT || over.dot(ahead).abs() > ROLLING {
                self.crash = Some(Crash::Ground);
            } else if sink > SINK {
                self.crash = Some(Crash::HardLanding);
            } else {
                self.on_ground = true;
                self.held = None;
            }
            return;
        }
    }

    /// Height of the center and direction upward with which the helicopter would stand where it is.
    fn stand(&self, craft: &Helicopter, floor: &Floor) -> (f64, DVec3) {
        let level = upright(DVec3::Y, self.ahead());
        let feet: Vec<DVec3> = craft
            .spec
            .contacts
            .iter()
            .map(|c| {
                let arm = level * (self.foot(craft, *c) - craft.spec.center);
                arm.with_y(floor.ground(self.position.x + arm.x, self.position.z + arm.z) - arm.y)
            })
            .collect();
        // The contacts were checked when the helicopter was solved.
        footing(&feet).unwrap_or((self.position.y, DVec3::Y))
    }

    /// Stands or rolls out on the ground until the rotor lifts the helicopter off. On a deck it is tied to its place as soon as it stands still there.
    fn rest(&mut self, craft: &Helicopter, floor: &Floor, wish: &Wish, now: &Moment) {
        const BRAKES: f64 = 3.0;
        const SETTLING: f64 = 6.0;
        /// Largest angle in radians between the wheels and a deck, and height above it in metres, at which a helicopter is tied to it.
        const LEVEL: f64 = 0.01;
        const SETTLED: f64 = 0.02;
        if let Some(l) = self.lashed
            && floor.deck_of(l.ship).is_none()
        {
            // The ship below has sunk.
            (self.lashed, self.on_ground) = (None, false);
            return;
        }
        let lifts = wish.climb > LIFT_OFF && self.driven();
        let weight = now.mass * GRAVITY;
        let wanted = if lifts { (1.0 + 0.3 * wish.climb) * weight } else { 0.0 };
        self.thrust += (wanted.min(now.limit) - self.thrust) * STEP / THRUST_TIME;
        self.load = 1.0;
        self.spin = DVec3::ZERO;
        self.on_ground = !(lifts && self.thrust > 1.02 * weight);
        if let Some((l, deck)) = self.lashed.and_then(|l| Some((l, floor.deck_of(l.ship)?))) {
            (self.position, self.attitude, self.velocity) = deck.pose(&l);
            self.lashed = self.lashed.filter(|_| self.on_ground);
            return;
        }
        let deck = floor.deck_below(self.position);
        let ground = deck.map_or(DVec3::ZERO, |d| d.velocity_at(self.position)).with_y(0.0);
        let level = self.velocity.with_y(0.0) - ground;
        let slowed = level - level.clamp_length_max(BRAKES * STEP);
        self.velocity = ground + slowed;
        self.position += self.velocity * STEP;
        if floor.ground(self.position.x, self.position.z) < 0.0 {
            // Over the edge of a deck it falls, and into the water it sinks.
            self.on_ground = self.position.y - craft.stature(self.gear) < 1.0;
            self.crash = self.on_ground.then_some(Crash::Water);
            return;
        }
        let (height, up) = self.stand(craft, floor);
        self.position.y += (height - self.position.y) * SETTLING * STEP;
        self.attitude = self.attitude.slerp(upright(up, self.ahead()), SETTLING * STEP);
        let settled = slowed == DVec3::ZERO && (height - self.position.y).abs() < SETTLED && (self.attitude * DVec3::Y).angle_between(up) < LEVEL;
        self.lashed = deck.filter(|_| settled && self.on_ground).map(|d| d.tie(self.position, self.attitude));
    }
}

/// Attitude with the mast along a direction and the nose above or below a level one.
fn upright(mast: DVec3, ahead: DVec3) -> DQuat {
    let back = (DVec3::Y * mast.dot(ahead) / mast.y - ahead).normalize();
    DQuat::from_mat3(&DMat3::from_cols(mast.cross(back), mast, back)).normalize()
}

/// Height at the origin and normal of the plane that fits points best, unless they lie on one line.
fn footing(points: &[DVec3]) -> Option<(f64, DVec3)> {
    let middle = points.iter().sum::<DVec3>() / points.len().max(1) as f64;
    let sum = |f: fn(DVec3) -> f64| points.iter().map(|p| f(*p - middle)).sum::<f64>();
    let (xx, zz, xz) = (sum(|p| p.x * p.x), sum(|p| p.z * p.z), sum(|p| p.x * p.z));
    let determinant = xx * zz - xz * xz;
    if determinant < 1e-3 {
        return None;
    }
    let (xy, zy) = (sum(|p| p.x * p.y), sum(|p| p.z * p.y));
    let (east, south) = ((xy * zz - zy * xz) / determinant, (zy * xx - xy * xz) / determinant);
    Some((middle.y - east * middle.x - south * middle.z, DVec3::new(-east, 1.0, -south).normalize()))
}
