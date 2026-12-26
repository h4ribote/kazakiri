//! Aerodynamic coefficients solved from the stated performance of an aircraft.
//!
//! Model coordinates have +X right, +Y up and +Z aft with the wheels on y = 0, like the 3D model.

use crate::air::{self, GRAVITY, SEA_DENSITY};
use anyhow::{Result, ensure};
use glam::DVec3;
use kazakiri_data::quantity::FlightSpeed;
use kazakiri_data::unit::motion::{Aircraft as Spec, Engine, Leg};
use kazakiri_terrain::noise::smooth;

/// Solved coefficients. Moments are per unit of dynamic pressure, wing area and reference length.
#[derive(Clone, Debug)]
pub struct Coefficients {
    pub lift_max: f64,
    pub flap_lift: f64,
    pub flap_drag: f64,
    pub gear_drag: f64,
    pub brake_drag: f64,
    pub induced: f64,
    /// Zero lift drag below, at and well above the speed of sound, with the Mach numbers of the last two.
    pub drag: [f64; 3],
    pub drag_mach: [f64; 2],
    pub pitch_power: f64,
    pub roll_power: f64,
    pub yaw_power: f64,
}

/// Mach number at which the drag starts to rise.
const DRAG_RISE: f64 = 0.85;
pub const ROLL_DAMPING: f64 = -0.32;

#[derive(Clone, Debug)]
pub struct Aircraft {
    pub spec: Spec,
    pub c: Coefficients,
    pub chord: f64,
    /// Stiffness, damping and static compression of every leg.
    pub springs: Vec<(f64, f64, f64)>,
}

impl Aircraft {
    pub fn solve(spec: Spec) -> Result<Aircraft> {
        let (wing, performance, engine) = (&spec.wing, &spec.performance, &spec.engine);
        ensure!(engine.reheat >= engine.dry, "reheat thrust is lower than dry thrust");
        ensure!(performance.max_load > 1.0 && performance.min_load <= 0.0, "load limits must include 0 to 1");
        ensure!(spec.legs.len() >= 3, "at least three legs are needed");
        let chord = wing.area / *wing.span;
        let half_fuel = (spec.mass.empty + spec.mass.fuel / 2.0) * GRAVITY;
        let sea = air::at(0.0);

        let flap_lift = 0.40;
        let stall_speed = performance.landing_speed.at(sea.sound) / 1.2;
        let landing_weight = (spec.mass.empty + spec.mass.fuel / 4.0) * GRAVITY;
        let lift_max = spec.overrides.lift_max.unwrap_or(landing_weight / (0.5 * SEA_DENSITY * stall_speed.powi(2) * wing.area) - flap_lift);
        ensure!(lift_max > 0.3, "the landing speed is too high for this wing: the clean wing would need a lift coefficient of only {lift_max:.2}");
        ensure!(lift_max < 2.4, "the landing speed is too low for this wing: the clean wing would need a lift coefficient of {lift_max:.2}");

        let induced = 1.0 / (std::f64::consts::PI * wing.span.powi(2) / wing.area * 0.78);
        // Thrust equals drag in level flight at each of the stated speeds.
        let level = |speed: FlightSpeed, altitude: f64, reheat: f64| -> (f64, f64) {
            let air = air::at(altitude);
            let v = speed.at(air.sound);
            let mach = v / air.sound;
            let pressure = 0.5 * air.density * v * v * wing.area;
            let lift = half_fuel / pressure;
            (mach, thrust(engine, 1.0, reheat, mach, air.density) / pressure - induced_factor(mach) * induced * lift * lift)
        };
        let (dry_mach, dry_total) = level(performance.dry_speed, 0.0, 0.0);
        let (sea_mach, transonic) = level(performance.sea_speed, 0.0, 1.0);
        let (high_mach, supersonic) = level(performance.high_speed, *performance.altitude, 1.0);
        ensure!(DRAG_RISE < sea_mach && sea_mach < high_mach && dry_mach < sea_mach, "speeds must rise from dry to sea level reheat (above Mach {DRAG_RISE}) to high altitude");
        let transonic = spec.overrides.drag_transonic.unwrap_or(transonic);
        let supersonic = spec.overrides.drag_supersonic.unwrap_or(supersonic);
        let rise = smooth((dry_mach - DRAG_RISE) / (sea_mach - DRAG_RISE));
        let subsonic = spec.overrides.drag_subsonic.unwrap_or((dry_total - rise * transonic) / (1.0 - rise));
        for (name, drag) in [("dry speed", subsonic), ("speed at sea level", transonic), ("speed at altitude", supersonic)] {
            ensure!(drag > 0.004, "the {name} cannot be reached with this thrust: the drag coefficient would have to be {drag:.4}");
        }

        let corner = (2.0 * performance.max_load * half_fuel / (SEA_DENSITY * wing.area * lift_max)).sqrt();
        let mass = spec.mass.empty + spec.mass.fuel / 2.0;
        let inertia = inertia(&spec, mass);
        let pressure = 0.5 * SEA_DENSITY * corner.powi(2) * wing.area;
        let c = Coefficients {
            lift_max,
            flap_lift,
            flap_drag: 0.055,
            gear_drag: 0.022,
            brake_drag: 0.075,
            induced,
            drag: [subsonic, transonic, supersonic],
            drag_mach: [sea_mach, high_mach],
            pitch_power: 6.0 * inertia.x / (pressure * chord),
            // Full deflection balances the roll damping at the stated rate, with a reserve for quick starts and stops.
            roll_power: 1.3 * -ROLL_DAMPING * performance.roll_rate * wing.span / (2.0 * corner),
            yaw_power: 2.0 * inertia.y / (pressure * wing.span),
        };

        let springs = springs(&spec)?;
        Ok(Aircraft { spec, c, chord, springs })
    }

    pub fn inertia(&self, mass: f64) -> DVec3 {
        inertia(&self.spec, mass)
    }

    /// Thrust at the given engine states from 0 to 1.
    pub fn thrust(&self, power: f64, reheat: f64, mach: f64, density: f64) -> f64 {
        thrust(&self.spec.engine, power, reheat, mach, density)
    }

    /// Lift coefficient over the whole circle of angles of attack.
    pub fn lift(&self, alpha: f64, flaps: f64) -> f64 {
        let x = alpha / self.spec.wing.stall;
        let limited = x.clamp(-1.0, 1.0);
        let attached = self.c.lift_max * limited * (1.25 - 0.25 * limited.powi(4)) + self.c.flap_lift * flaps;
        let lost = self.separated(alpha);
        attached * (1.0 - lost) + 0.95 * (2.0 * alpha).sin() * lost
    }

    /// Share of the flow that has left the wing, from 0 at the stalling angle to 1 well beyond it.
    pub fn separated(&self, alpha: f64) -> f64 {
        smooth((alpha.abs() - self.spec.wing.stall) / 0.28)
    }

    /// Angle of attack for a lift coefficient, limited to the attached range.
    pub fn angle_for(&self, lift: f64, flaps: f64) -> f64 {
        let (mut low, mut high) = (-*self.spec.wing.stall, *self.spec.wing.stall);
        for _ in 0..24 {
            let middle = (low + high) / 2.0;
            if self.lift(middle, flaps) < lift { low = middle } else { high = middle }
        }
        (low + high) / 2.0
    }

    pub fn drag(&self, alpha: f64, beta: f64, mach: f64, flaps: f64, gear: f64, brake: f64) -> f64 {
        let lift = self.lift(alpha, flaps);
        let lost = self.separated(alpha);
        let x = (alpha / self.spec.wing.stall).abs();
        let attached = induced_factor(mach) * self.c.induced * lift * lift + 0.25 * (x.min(1.0) - 0.7).max(0.0).powi(2);
        let shape = self.zero_lift_drag(mach) + self.c.flap_drag * flaps + self.c.gear_drag * gear + self.c.brake_drag * brake;
        shape + attached * (1.0 - lost) + 1.9 * alpha.sin().powi(2) * lost + 0.7 * beta.sin().powi(2)
    }

    pub fn zero_lift_drag(&self, mach: f64) -> f64 {
        let ([low, middle, high], [m1, m2]) = (self.c.drag, self.c.drag_mach);
        if mach < m1 { low + (middle - low) * smooth((mach - DRAG_RISE) / (m1 - DRAG_RISE)) } else { middle + (high - middle) * ((mach - m1) / (m2 - m1)).min(1.0) }
    }
}

/// Growth of the lift dependent drag above the speed of sound.
fn induced_factor(mach: f64) -> f64 {
    1.0 + 1.1 * (mach - 1.0).max(0.0)
}

fn thrust(engine: &Engine, power: f64, reheat: f64, mach: f64, density: f64) -> f64 {
    let thin = (density / SEA_DENSITY).powf(0.75);
    let dry = engine.dry * power * (1.0 - 0.28 * mach + 0.18 * mach * mach).min(1.15);
    let wet = (engine.reheat - *engine.dry) * reheat * (1.0 + 0.75 * mach * mach).min(3.6);
    (dry + wet) * thin
}

/// Moments of inertia about the body axes from typical radii of gyration of fighters.
fn inertia(spec: &Spec, mass: f64) -> DVec3 {
    let (length, span) = (*spec.length, *spec.wing.span);
    let pitch = 0.36 * length / 2.0;
    let yaw = 0.47 * (length + span) / 4.0;
    let roll = 0.24 * span / 2.0;
    mass * DVec3::new(pitch * pitch, yaw * yaw, roll * roll)
}

/// Springs that hold the aircraft level at the height at which the model stands.
fn springs(spec: &Spec) -> Result<Vec<(f64, f64, f64)>> {
    let weight = (spec.mass.empty + *spec.mass.fuel) * GRAVITY;
    let (front, rear): (Vec<&Leg>, Vec<&Leg>) = spec.legs.iter().partition(|l| l.at.z < spec.center.z);
    ensure!(!front.is_empty() && !rear.is_empty(), "the center of mass must lie between the legs");
    let mean = |legs: &[&Leg]| legs.iter().map(|l| l.at.z).sum::<f64>() / legs.len() as f64;
    let (a, b) = (spec.center.z - mean(&front), mean(&rear) - spec.center.z);
    Ok(spec
        .legs
        .iter()
        .map(|l| {
            let share = if l.at.z < spec.center.z { b / (a + b) / front.len() as f64 } else { a / (a + b) / rear.len() as f64 };
            let load = weight * share;
            let compression = if l.at.z < spec.center.z { 0.12 } else { 0.20 };
            let stiffness = load / compression;
            (stiffness, 1.1 * (stiffness * load / GRAVITY).sqrt(), compression)
        })
        .collect())
}
