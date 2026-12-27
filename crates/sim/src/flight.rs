//! Rigid body flight with six degrees of freedom and ground contact.
//!
//! World axes: +X east, +Y up, -Z north. Body axes: +X right, +Y up, -Z forward.
//! Turning right-handed about them raises the nose (X), turns the nose left (Y) and raises the right wing (Z).

use crate::air::{self, GRAVITY};
use crate::aircraft::{Aircraft, ROLL_DAMPING};
use crate::assist;
use crate::deck::{Deck, Floor, Lashing, Tied};
use crate::pilot::Landing;
use crate::rotor::Wish;
use glam::{DQuat, DVec2, DVec3};
use kazakiri_terrain::Strip;

/// Length of one simulation step in seconds.
pub const STEP: f64 = 1.0 / 120.0;

/// Highest sink rate that the landing gear survives.
const GEAR_SINK: f64 = 7.5;
/// Highest speed into the ground at which the hull only scrapes.
pub(crate) const HULL_SINK: f64 = 3.0;

/// Wishes of the pilot, who holds the stick, or of a program, which sets the autopilot.
#[derive(Clone, Debug)]
pub struct Controls {
    /// Direction in which the autopilot flies; the stick overrides it axis by axis.
    pub aim: Option<DVec3>,
    /// Stick from -1 to 1, positive for nose up and for rolling right; `None` leaves the axis to the autopilot.
    pub pitch: Option<f64>,
    pub roll: Option<f64>,
    /// Pedals from -1 to 1, positive for nose right.
    pub yaw: f64,
    /// Power lever: up to 1 without reheat, up to 1.1 with full reheat.
    pub lever: f64,
    pub flaps: bool,
    pub gear: bool,
    pub brake: bool,
    /// Flight that a human gives to the automatic pilot, which then uses all of the above by itself.
    pub course: Option<Course>,
    /// Landing that the automatic pilot carries out by itself.
    pub landing: Option<Landing>,
    /// Everything that the pilot of a helicopter asks for, who uses none of the others.
    pub wish: Wish,
}

/// Flight of an aircraft that a human guides instead of holding the stick.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Course {
    pub way: Way,
    /// Altitude above the sea and speed, which the automatic pilot leaves where land or the wing demand it.
    pub altitude: f64,
    pub speed: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Way {
    /// Clockwise angle from north.
    Heading(f64),
    /// Circle around a place, given by its way to the east and to the south.
    Around { center: DVec2, radius: f64 },
}

impl Default for Controls {
    fn default() -> Self {
        Controls { aim: None, pitch: None, roll: None, yaw: 0.0, lever: 0.0, flaps: false, gear: true, brake: false, course: None, landing: None, wish: Wish::HOVER }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Crash {
    Water,
    Ground,
    HardLanding,
}

/// Airflow seen by the aircraft.
#[derive(Clone, Copy, Debug)]
pub struct Flow {
    /// Velocity in body axes.
    pub velocity: DVec3,
    pub speed: f64,
    /// Angle of attack, positive with the nose above the flight path.
    pub alpha: f64,
    /// Sideslip, positive when the flight path points right of the nose.
    pub beta: f64,
    /// Dynamic pressure.
    pub pressure: f64,
    pub mach: f64,
    pub density: f64,
}

#[derive(Clone, Debug)]
pub struct State {
    pub position: DVec3,
    pub velocity: DVec3,
    pub attitude: DQuat,
    /// Angular velocity in body axes.
    pub spin: DVec3,
    pub fuel: f64,
    /// Engine states from 0 to 1.
    pub power: f64,
    pub reheat: f64,
    /// Control surfaces from -1 to 1: nose up, roll right, nose right.
    pub elevator: f64,
    pub aileron: f64,
    pub rudder: f64,
    /// Positions from 0 to 1.
    pub flaps: f64,
    pub gear: f64,
    pub airbrake: f64,
    pub hook: f64,
    /// Whether the hook belongs down as soon as the gear is.
    pub(crate) hooks: bool,
    pub on_wheels: bool,
    /// Held, towed or launched by the crew of a deck.
    pub tied: Option<Tied>,
    /// Deceleration in m/s2 by a wire that has caught the hook.
    pub wire: Option<f64>,
    pub crash: Option<Crash>,
    /// Acceleration along the body axes without gravity, in g; Y is the load factor.
    pub load: DVec3,
    /// Fuel stays constant when set, which keeps performance measurements steady.
    pub endless_fuel: bool,
}

fn approach(value: f64, target: f64, step: f64) -> f64 {
    value + (target - value).clamp(-step, step)
}

impl State {
    /// Standing at the end of a runway, ready for takeoff.
    pub fn parked(craft: &Aircraft, strip: &Strip) -> State {
        State { gear: 1.0, on_wheels: true, attitude: strip.attitude(), ..State::airborne(craft, strip.start() + DVec3::Y * craft.spec.center.y, DVec3::ZERO) }
    }

    /// Tied to the deck of a ship with the engines at rest, in a pose in the world.
    pub(crate) fn on_deck(craft: &Aircraft, lash: Lashing, (position, attitude, velocity): (DVec3, DQuat, DVec3)) -> State {
        State { gear: 1.0, on_wheels: true, attitude, tied: Some(Tied::new(lash)), ..State::airborne(craft, position, velocity) }
    }

    /// Flying along `velocity` with level wings.
    pub fn airborne(craft: &Aircraft, position: DVec3, velocity: DVec3) -> State {
        let attitude = if velocity.length() > 1.0 { facing(velocity) } else { DQuat::IDENTITY };
        State {
            position,
            velocity,
            attitude,
            spin: DVec3::ZERO,
            fuel: *craft.spec.mass.fuel,
            power: 0.0,
            reheat: 0.0,
            elevator: 0.0,
            aileron: 0.0,
            rudder: 0.0,
            flaps: 0.0,
            gear: 0.0,
            airbrake: 0.0,
            hook: 0.0,
            hooks: false,
            on_wheels: false,
            tied: None,
            wire: None,
            crash: None,
            load: DVec3::Y,
            endless_fuel: false,
        }
    }

    pub fn forward(&self) -> DVec3 {
        self.attitude * DVec3::NEG_Z
    }

    pub fn mass(&self, craft: &Aircraft) -> f64 {
        craft.spec.mass.empty + self.fuel
    }

    /// World position of a point given in model coordinates.
    pub fn place(&self, craft: &Aircraft, point: DVec3) -> DVec3 {
        self.position + self.attitude * (point - craft.spec.center)
    }

    pub fn flow(&self) -> Flow {
        let velocity = self.attitude.inverse() * self.velocity;
        let speed = velocity.length();
        let air = air::at(self.position.y);
        let (alpha, beta) = if speed < 0.5 { (0.0, 0.0) } else { ((-velocity.y).atan2(-velocity.z), (velocity.x / speed).asin()) };
        Flow { velocity, speed, alpha, beta, pressure: 0.5 * air.density * speed * speed, mach: speed / air.sound, density: air.density }
    }

    /// Speed that gives the same dynamic pressure at sea level.
    pub fn indicated_speed(&self) -> f64 {
        (2.0 * self.flow().pressure / air::SEA_DENSITY).sqrt()
    }

    /// Fuel that the engines burn at their present state, in kilograms per second.
    pub fn consumption(&self, craft: &Aircraft) -> f64 {
        let engine = &craft.spec.engine;
        engine.dry_flow * (0.08 + 0.92 * self.power) + engine.reheat_flow.map_or(0.0, |r| *r - *engine.dry_flow) * self.reheat
    }

    /// Kinetic and potential energy per unit of weight, in metres.
    pub fn energy_height(&self) -> f64 {
        self.position.y + self.velocity.length_squared() / (2.0 * GRAVITY)
    }

    /// Advances by `STEP` over the land and the sea, or over the deck of a ship.
    pub fn step<'a>(&mut self, craft: &Aircraft, floor: impl Into<Floor<'a>>, controls: &Controls) {
        if self.crash.is_some() {
            return;
        }
        let floor = &floor.into();
        let dt = STEP;
        self.move_systems(craft, controls, dt);
        if self.ride(floor) {
            return;
        }
        let flow = self.flow();
        let wish = assist::surfaces(craft, self, &flow, controls, self.steepest(craft, floor));
        // Actuators need about a quarter of a second for the whole travel.
        self.elevator = approach(self.elevator, wish.pitch, 8.0 * dt);
        self.aileron = approach(self.aileron, wish.roll, 8.0 * dt);
        self.rudder = approach(self.rudder, wish.yaw, 6.0 * dt);

        let mass = self.mass(craft);
        let inertia = craft.inertia(mass);
        let (mut force, mut torque) = self.aerodynamics(craft, &flow);
        force += DVec3::NEG_Z * craft.thrust(self.power, self.reheat, flow.mach, flow.density);
        let (ground_force, ground_torque) = self.ground(craft, floor, controls);
        let (hull_force, hull_torque) = self.scrape(craft, floor);
        if self.crash.is_some() {
            return;
        }
        force += ground_force + hull_force;
        torque += ground_torque + hull_torque;

        self.load = force / (mass * GRAVITY);
        self.velocity += (self.attitude * force / mass + DVec3::NEG_Y * GRAVITY) * dt;
        let hook = craft.spec.hook.filter(|_| self.hook > 0.95);
        let before = hook.map(|h| self.place(craft, h));
        self.position += self.velocity * dt;
        self.spin += (torque - self.spin.cross(inertia * self.spin)) / inertia * dt;
        self.attitude = (self.attitude * DQuat::from_scaled_axis(self.spin * dt)).normalize();
        match (before, hook, floor.wires()) {
            (Some(before), Some(hook), Some(deck)) => self.arrest(&deck, before, self.place(craft, hook)),
            _ => self.wire = None,
        }
    }

    /// Moves with the deck to which the aircraft is tied. Returns false as soon as it is free.
    fn ride(&mut self, floor: &Floor) -> bool {
        let Some(mut tied) = self.tied else { return false };
        // A ship that has sunk holds nothing any more.
        let Some(deck) = floor.deck_of(tied.lash.ship) else {
            self.tied = None;
            return false;
        };
        let released = tied.step();
        (self.position, self.attitude, self.velocity) = deck.pose(&tied.lash);
        (self.on_wheels, self.wire, self.spin, self.load) = (true, None, DVec3::ZERO, DVec3::new(0.0, 1.0, -tied.push() / GRAVITY));
        self.tied = Some(tied);
        if let Some(velocity) = released {
            (self.tied, self.velocity) = (None, self.velocity + deck.along(velocity));
        }
        true
    }

    /// Lets a wire catch the hook, which has moved between two places, and slows the aircraft down until the crew ties it to the deck.
    fn arrest(&mut self, deck: &Deck, before: DVec3, after: DVec3) {
        /// Way in metres on which a wire stops an aircraft, and speed relative to the ship below which it holds nothing.
        const RUN: f64 = 90.0;
        const LEAST: f64 = 5.0;
        let carried = deck.velocity_at(self.position);
        let over = (self.velocity - carried).with_y(0.0);
        if self.wire.is_none() && over.length() > LEAST && deck.catches(before, after) {
            self.wire = Some(over.length_squared() / (2.0 * RUN));
        }
        let Some(brake) = self.wire else { return };
        let left = (over.length() - brake * STEP).max(0.0);
        self.velocity += over.normalize_or_zero() * left - over;
        self.load.z += brake / GRAVITY;
        if left < 0.3 && self.on_wheels {
            (self.wire, self.tied) = (None, Some(Tied::new(deck.tie(self.position, self.attitude))));
        }
    }

    /// Highest angle of the nose above the horizon that keeps the tail off the ground during takeoff and landing.
    fn steepest(&self, craft: &Aircraft, floor: &Floor) -> Option<f64> {
        let tail = craft.tail.filter(|_| self.gear > 0.5)?;
        let wheels = self.place(craft, tail.wheels);
        Some(tail.steepest(wheels.y - floor.surface(wheels.x, wheels.z)))
    }

    fn move_systems(&mut self, craft: &Aircraft, controls: &Controls, dt: f64) {
        let engine = &craft.spec.engine;
        let (power, reheat) = if self.fuel > 0.0 { (controls.lever.clamp(0.0, 1.0), ((controls.lever - 1.0) / 0.1).clamp(0.0, 1.0)) } else { (0.0, 0.0) };
        self.power = approach(self.power, power, dt / engine.spool);
        self.reheat = approach(self.reheat, if self.power > 0.97 && craft.reheats() { reheat } else { 0.0 }, dt / 0.7);
        if !self.endless_fuel {
            self.fuel = (self.fuel - self.consumption(craft) * dt).max(0.0);
        }
        self.flaps = approach(self.flaps, controls.flaps as u8 as f64, dt / 2.5);
        // The gear stays down while it carries the aircraft.
        self.gear = approach(self.gear, ((controls.gear || self.on_wheels) && craft.has_gear()) as u8 as f64, dt / 4.0);
        self.airbrake = approach(self.airbrake, (controls.brake && !self.on_wheels) as u8 as f64, dt / 1.2);
        self.hook = approach(self.hook, (self.hooks && controls.gear && self.tied.is_none() && craft.spec.hook.is_some()) as u8 as f64, dt / 2.0);
    }

    /// Force and moment of the air in body axes.
    pub fn aerodynamics(&self, craft: &Aircraft, flow: &Flow) -> (DVec3, DVec3) {
        let force = self.air_force(craft, flow);
        let power = control_power(craft, flow);
        let torque = passive_torque(craft, self.spin, flow) + DVec3::new(self.elevator * power.x, -self.rudder * power.y, -self.aileron * power.z);
        (force, torque)
    }

    fn air_force(&self, craft: &Aircraft, flow: &Flow) -> DVec3 {
        if flow.speed < 0.5 {
            return DVec3::ZERO;
        }
        let area = flow.pressure * craft.spec.wing.area;
        let along = flow.velocity / flow.speed;
        let up = DVec3::X.cross(along).normalize_or(DVec3::Y);
        let lift = craft.lift(flow.alpha, self.flaps) * flow.beta.cos();
        let drag = craft.drag(flow.alpha, flow.beta, flow.mach, self.flaps, self.gear, self.airbrake);
        let side = -0.9 * flow.beta.sin();
        area * (up * lift - along * drag + DVec3::X * side)
    }

    /// Force and moment of the wheels in body axes.
    fn ground(&mut self, craft: &Aircraft, floor: &Floor, controls: &Controls) -> (DVec3, DVec3) {
        self.on_wheels = false;
        if self.gear < 0.95 {
            return (DVec3::ZERO, DVec3::ZERO);
        }
        let (mut force, mut torque) = (DVec3::ZERO, DVec3::ZERO);
        let forward = self.forward().with_y(0.0).normalize_or(DVec3::NEG_Z);
        for (leg, (stiffness, damping, sag)) in craft.spec.legs.iter().zip(&craft.springs) {
            // The tire hangs lower than on the standing aircraft by the static compression.
            let arm = leg.at - DVec3::Y * *sag - craft.spec.center;
            let foot = self.position + self.attitude * arm;
            let level = floor.ground(foot.x, foot.z);
            if foot.y >= level.max(0.0) {
                continue;
            }
            if level < 0.0 {
                self.crash = Some(Crash::Water);
                return (DVec3::ZERO, DVec3::ZERO);
            }
            let normal = floor.normal(foot.x, foot.z);
            let speed = self.velocity - floor.velocity(foot) + self.attitude * self.spin.cross(arm);
            let sink = -speed.dot(normal);
            if sink > GEAR_SINK {
                self.crash = Some(Crash::HardLanding);
                return (DVec3::ZERO, DVec3::ZERO);
            }
            self.on_wheels = true;
            let push = (stiffness * (level - foot.y) * normal.y + damping * sink).max(0.0);
            let steer = if leg.steers { assist::steering(self, controls) } else { 0.0 };
            let ahead = DQuat::from_rotation_y(-steer) * forward;
            let ahead = (ahead - normal * ahead.dot(normal)).normalize();
            let right = ahead.cross(normal);
            let (rolling, sliding) = (speed.dot(ahead), speed.dot(right));
            // Tires grip in proportion to slow slip and slide with constant friction beyond it.
            let grip = |v: f64, friction: f64, slip: f64| -push * friction * (v / slip).clamp(-1.0, 1.0);
            let braking = if leg.brakes && controls.brake { 0.55 } else { 0.015 };
            let total = normal * push + ahead * grip(rolling, braking, 0.5) + right * grip(sliding, 0.75, 1.2);
            let total = self.attitude.inverse() * total;
            force += total;
            torque += arm.cross(total);
        }
        (force, torque)
    }

    /// Force and moment of hull points that scrape over the ground, in body axes; a harder contact is a crash.
    fn scrape(&mut self, craft: &Aircraft, floor: &Floor) -> (DVec3, DVec3) {
        let (mut force, mut torque) = (DVec3::ZERO, DVec3::ZERO);
        // High above the ground and far from ships no point can touch anything.
        if !floor.is_near_deck() && self.position.y > floor.surface(self.position.x, self.position.z) + craft.spec.length * 3.0 {
            return (force, torque);
        }
        let weight = self.mass(craft) * GRAVITY;
        for point in &craft.spec.hull {
            let arm = *point - craft.spec.center;
            let p = self.position + self.attitude * arm;
            if floor.blocks(p) {
                self.crash = Some(Crash::Ground);
                return (DVec3::ZERO, DVec3::ZERO);
            }
            let level = floor.ground(p.x, p.z);
            if p.y >= level.max(0.0) {
                continue;
            }
            let normal = floor.normal(p.x, p.z);
            let speed = self.velocity - floor.velocity(p) + self.attitude * self.spin.cross(arm);
            let sink = -speed.dot(normal);
            if level < 0.0 || sink > HULL_SINK {
                self.crash = Some(if level < 0.0 { Crash::Water } else { Crash::Ground });
                return (DVec3::ZERO, DVec3::ZERO);
            }
            let push = (weight * ((level - p.y) / 0.08 + sink * 0.8)).clamp(0.0, weight * 4.0);
            let slide = speed + normal * sink;
            let total = self.attitude.inverse() * (normal * push - slide.clamp_length_max(1.0) * push * 0.4);
            force += total;
            torque += arm.cross(total);
        }
        (force, torque)
    }
}

/// Attitude with the nose along a direction and level wings.
pub fn facing(direction: DVec3) -> DQuat {
    let d = direction.normalize();
    let heading = (-d.x).atan2(-d.z);
    DQuat::from_rotation_y(heading) * DQuat::from_rotation_x(d.y.asin())
}

/// Moment of the air on the aircraft with neutral controls, in body axes.
pub fn passive_torque(craft: &Aircraft, spin: DVec3, flow: &Flow) -> DVec3 {
    let area = flow.pressure * craft.spec.wing.area;
    let (span, chord) = (*craft.spec.wing.span, craft.chord);
    let speed = flow.speed.max(25.0);
    let lost = craft.separated(flow.alpha);
    let (pitch, right, roll) = (spin.x, -spin.y, -spin.z);
    // A slightly stable wing; separated flow pushes the nose toward the flight path.
    let nose = -0.10 * flow.alpha.sin() - 0.16 * lost * flow.alpha.signum() - 9.0 * pitch * chord / (2.0 * speed);
    let turn = 0.13 * flow.beta.sin() - 0.28 * right * span / (2.0 * speed);
    let bank = -0.05 * flow.beta.sin() * (1.0 + lost) + ROLL_DAMPING * (1.0 - 0.6 * lost) * roll * span / (2.0 * speed);
    area * DVec3::new(nose * chord, -turn * span, -bank * span)
}

/// Moments of fully deflected controls: nose up, nose right and roll right.
pub fn control_power(craft: &Aircraft, flow: &Flow) -> DVec3 {
    let area = flow.pressure * craft.spec.wing.area;
    let lost = craft.separated(flow.alpha);
    let c = &craft.c;
    area * DVec3::new(c.pitch_power * craft.chord * (1.0 - 0.3 * lost), c.yaw_power * craft.spec.wing.span * (1.0 - 0.6 * lost), c.roll_power * craft.spec.wing.span * (1.0 - 0.7 * lost))
}
