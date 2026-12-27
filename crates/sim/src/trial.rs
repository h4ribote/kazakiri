//! Automatic test flights that measure an aircraft against its stated performance, and units placed by hand for scripted situations.

use crate::air;
use crate::aircraft::Aircraft;
use crate::flight::{Controls, STEP, State, facing};
use crate::picture::{ContactId, find};
use crate::unit::{Goal, Launch, MotionState, SideId, UnitId};
use crate::world::World;
use anyhow::Context;
use glam::{DQuat, DVec3};
use kazakiri_data::Id;
use kazakiri_data::quantity::FlightSpeed;
use kazakiri_terrain::Terrain;

impl World {
    /// Adds a unit that no mission has placed.
    pub fn insert(&mut self, kind: &Id, side: Option<SideId>, position: DVec3, velocity: DVec3) -> anyhow::Result<UnitId> {
        let kind = self.kinds.get(kind)?.clone();
        let attitude = if velocity.length() > 0.0 { facing(velocity) } else { DQuat::IDENTITY };
        Ok(self.add(kind, "", side, position, velocity, attitude))
    }

    /// Adds a unit that another one has just launched at a contact, without a launcher.
    pub fn release(&mut self, kind: &Id, by: UnitId, position: DVec3, velocity: DVec3, target: Option<ContactId>) -> anyhow::Result<UnitId> {
        let time = self.time();
        let contact = target.and_then(|t| find(self.known(by), t));
        let (known, prey) = (contact.map(|c| Goal { contact: Some(c.id), at: c.at(time), velocity: c.velocity_at(time) }), contact.map(|c| c.unit));
        let carrier = self.get(by).context("the releasing unit does not exist")?;
        let (side, from, carrier) = (carrier.side, carrier.position, carrier.class());
        let id = self.insert(kind, side, position, velocity)?;
        let unit = self.get_mut(id).unwrap();
        (unit.target, unit.launch) = (target, Some(Launch { by, carrier, from, time, target: known, lobbed: None, shell: false, prey }));
        Ok(id)
    }

    /// Moves a unit to another place and course, with the nose along the course.
    pub fn put(&mut self, unit: UnitId, position: DVec3, velocity: DVec3) {
        let Some(unit) = self.get_mut(unit) else { return };
        (unit.position, unit.velocity) = (position, velocity);
        if velocity.length() > 0.0 {
            unit.attitude = facing(velocity);
        }
        match &mut unit.motion {
            MotionState::Aircraft(s) => (s.position, s.velocity, s.attitude) = (unit.position, unit.velocity, unit.attitude),
            // Helicopters come to a new place in flight.
            MotionState::Helicopter(s) => {
                let craft = unit.kind.helicopter.as_ref().unwrap();
                let fuel = s.fuel;
                **s = crate::rotor::State::airborne(craft, unit.position, unit.velocity, unit.attitude);
                s.fuel = fuel;
            }
            _ => {}
        }
    }
}

/// One measured property with its goal.
pub struct Result {
    pub name: &'static str,
    pub unit: &'static str,
    pub goal: f64,
    pub measured: f64,
    /// Allowed difference as a share of the goal.
    pub tolerance: f64,
}

impl Result {
    pub fn passed(&self) -> bool {
        (self.measured - self.goal).abs() <= self.goal.abs() * self.tolerance
    }
}

/// Runs for a time and calls back after every step.
pub fn fly_over(terrain: &Terrain, craft: &Aircraft, state: &mut State, controls: &mut Controls, seconds: f64, mut each: impl FnMut(&State, &mut Controls)) {
    for _ in 0..(seconds / STEP).round() as usize {
        state.step(craft, terrain, controls);
        each(state, controls);
    }
}

/// Like `fly_over` above the open sea.
pub fn fly(craft: &Aircraft, state: &mut State, controls: &mut Controls, seconds: f64, each: impl FnMut(&State, &mut Controls)) {
    fly_over(&Terrain::sea(), craft, state, controls, seconds, each);
}


fn half_fuel(craft: &Aircraft, altitude: f64, speed: f64) -> State {
    let mut s = State::airborne(craft, DVec3::Y * altitude, DVec3::NEG_Z * speed);
    s.fuel = craft.spec.mass.fuel / 2.0;
    s.endless_fuel = true;
    s
}

/// Change of the Mach number in two minutes below which a level flight has settled, and the most such stretches that are flown.
const SETTLED: f64 = 0.002;
const LONGEST: usize = 10;

/// Level speed after settling, as a Mach number.
pub fn top_speed(craft: &Aircraft, altitude: f64, start: f64, lever: f64) -> f64 {
    let mut s = half_fuel(craft, altitude, start * air::at(altitude).sound);
    (s.power, s.reheat) = (1.0, ((lever - 1.0) * 10.0).clamp(0.0, 1.0));
    let mut c = Controls { lever, gear: false, ..Default::default() };
    let mut before = 0.0;
    // Heavy aircraft with little thrust to spare need longer than others.
    for _ in 0..LONGEST {
        fly(craft, &mut s, &mut c, 120.0, |s, c| {
            // Steering slightly toward the starting altitude keeps the measurement at one density.
            c.aim = Some(DVec3::new(0.0, ((altitude - s.position.y) / 3000.0).clamp(-0.1, 0.1), -1.0));
        });
        let mach = s.flow().mach;
        if (mach - before).abs() < SETTLED {
            break;
        }
        before = mach;
    }
    s.flow().mach
}

/// Lowest speed at which the aircraft still carries its weight near the sea with flaps down.
pub fn stall_speed(craft: &Aircraft) -> f64 {
    let fuel = craft.spec.mass.fuel / 4.0;
    let mut s = half_fuel(craft, 60.0, 1.35 * craft.approach_speed(craft.spec.mass.empty + fuel));
    s.fuel = fuel;
    (s.flaps, s.gear) = (1.0, 1.0);
    let mut c = Controls { flaps: true, ..Default::default() };
    let mut slowest = f64::MAX;
    fly(craft, &mut s, &mut c, 40.0, |s, c| {
        c.aim = Some(DVec3::new(0.0, ((60.0 - s.position.y) / 100.0).clamp(-0.2, 0.2), -1.0));
        if (s.attitude * s.load).y > 0.99 {
            slowest = slowest.min(s.velocity.length());
        }
    });
    slowest
}

/// Highest roll rate at the speed where the load limit is just reached.
pub fn roll_rate(craft: &Aircraft) -> f64 {
    let speed = corner_speed(craft);
    let mut s = half_fuel(craft, 100.0, speed);
    let mut c = Controls { roll: Some(1.0), lever: 0.9, gear: false, ..Default::default() };
    let mut fastest = 0.0f64;
    fly(craft, &mut s, &mut c, 1.5, |s, _| fastest = fastest.max(-s.spin.z));
    fastest
}

pub fn corner_speed(craft: &Aircraft) -> f64 {
    let weight = (craft.spec.mass.empty + craft.spec.mass.fuel / 2.0) * air::GRAVITY;
    (2.0 * craft.spec.performance.max_load * weight / (air::SEA_DENSITY * craft.spec.wing.area * craft.c.lift_max)).sqrt()
}

/// Highest load factor in a full pull well above the corner speed.
pub fn peak_load(craft: &Aircraft) -> f64 {
    let mut s = half_fuel(craft, 500.0, corner_speed(craft) * 1.15);
    let mut c = Controls { pitch: Some(1.0), lever: craft.full_power(), gear: false, ..Default::default() };
    let mut peak = 0.0f64;
    fly(craft, &mut s, &mut c, 3.0, |s, _| peak = peak.max(s.load.y));
    peak
}

pub fn measure(craft: &Aircraft) -> Vec<Result> {
    let p = &craft.spec.performance;
    let mach = |speed: FlightSpeed, altitude: f64| speed.at(air::at(altitude).sound) / air::at(altitude).sound;
    // Every flight starts a little below the stated speed. The name, the goal, the altitude, the start and the lever follow each other.
    let dry = mach(p.dry_speed, 0.0);
    let mut speeds = vec![("sea level speed, dry", dry, 50.0, 0.91 * dry, 1.0)];
    speeds.extend(p.sea_speed.map(|v| mach(v, 0.0)).map(|m| ("sea level speed, reheat", m, 50.0, 0.91 * m, 1.1)));
    speeds.extend(p.high_speed.zip(p.altitude).map(|(v, h)| (mach(v, *h), *h)).map(|(m, h)| ("speed at altitude, reheat", m, h, m - 0.12, 1.1)));
    let degrees = 180.0 / std::f64::consts::PI;
    std::thread::scope(|s| {
        let flights: Vec<_> = speeds.iter().map(|(.., altitude, start, lever)| s.spawn(|| top_speed(craft, *altitude, *start, *lever))).collect();
        let stall = s.spawn(|| stall_speed(craft));
        let mut all: Vec<Result> = speeds.iter().zip(flights).map(|((name, goal, ..), flight)| Result { name, unit: "Mach", goal: *goal, measured: flight.join().unwrap(), tolerance: 0.03 }).collect();
        all.extend([
            Result { name: "stalling speed, flaps", unit: "m/s", goal: p.landing_speed.at(air::at(0.0).sound) / 1.2, measured: stall.join().unwrap(), tolerance: 0.07 },
            Result { name: "roll rate", unit: "deg/s", goal: p.roll_rate * degrees, measured: roll_rate(craft) * degrees, tolerance: 0.08 },
            Result { name: "highest load", unit: "g", goal: p.max_load, measured: peak_load(craft), tolerance: 0.06 },
        ]);
        all
    })
}
