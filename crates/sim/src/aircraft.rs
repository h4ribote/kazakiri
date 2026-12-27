//! Aerodynamic coefficients solved from the stated performance of an aircraft.
//!
//! Model coordinates have +X right, +Y up and +Z aft with the wheels on y = 0, like the 3D model.

use crate::air::{self, GRAVITY, SEA_DENSITY};
use crate::flight::{Flow, HULL_SINK, STEP, passive_torque};
use crate::kind::Mistakes;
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
/// Zero lift drag of an aircraft without reheat from the speed of sound on, as a multiple of that below the rise and a constant, and the Mach numbers between which it stays the same.
const SUBSONIC_RISE: [f64; 2] = [3.0, 0.03];
const SUBSONIC_MACH: [f64; 2] = [1.0, 1.5];
/// Largest length as a multiple of the span with which the rotation can be computed in steps.
const SLENDEREST: f64 = 10.0;
/// Lowest zero lift drag that an airframe can have.
const LEAST_DRAG: f64 = 0.004;
pub const ROLL_DAMPING: f64 = -0.32;

#[derive(Clone, Debug)]
pub struct Aircraft {
    pub spec: Spec,
    pub c: Coefficients,
    pub chord: f64,
    /// Stiffness, damping and static compression of every leg.
    pub springs: Vec<(f64, f64, f64)>,
    pub tail: Option<Tail>,
}

/// Point of the hull that touches the ground first when the nose rises about the rear wheels.
#[derive(Clone, Copy, Debug)]
pub struct Tail {
    /// Model position on the ground between the rear wheels.
    pub wheels: DVec3,
    /// Way of the point behind the wheels, and its height above them.
    pub behind: f64,
    pub height: f64,
}

impl Tail {
    /// Height that stays between the tail and the ground, as a share of its way behind the wheels.
    const CLEARANCE: f64 = 0.025;
    /// Rate in radians per second at which the nose rises during a takeoff. Shorter tails than this rate needs for a harmful blow only scrape.
    const ROTATION: f64 = 0.3;

    /// The point of an aircraft that can break on the ground before the wing stalls.
    fn of(spec: &Spec) -> Option<Tail> {
        let rear: Vec<DVec3> = spec.legs.iter().map(|l| l.at).filter(|at| at.z >= spec.center.z).collect();
        let wheels = (rear.iter().sum::<DVec3>() / rear.len().max(1) as f64).with_x(0.0);
        let points = spec.hull.iter().map(|p| Tail { wheels, behind: p.z - wheels.z, height: p.y - wheels.y }).filter(|t| t.behind * Tail::ROTATION > HULL_SINK);
        points.min_by(|a, b| a.steepest(0.0).total_cmp(&b.steepest(0.0))).filter(|t| !rear.is_empty() && t.steepest(0.0) < *spec.wing.stall)
    }

    /// Highest angle of the nose above the horizon while the wheels are at a height above the ground.
    pub fn steepest(&self, wheels: f64) -> f64 {
        let reach = self.behind.hypot(self.height);
        ((Tail::CLEARANCE * self.behind - wheels) / reach).clamp(-1.0, 1.0).acos() - self.behind.atan2(self.height)
    }
}

/// Speeds that an aircraft reaches with reheat.
struct Reheat {
    sea_speed: FlightSpeed,
    high_speed: FlightSpeed,
    altitude: f64,
}

impl Reheat {
    /// Collects the entries that belong to an engine with reheat, which are all there or none.
    fn of(spec: &Spec) -> Result<Option<Reheat>, Mistakes> {
        let (engine, performance) = (&spec.engine, &spec.performance);
        let entries = [
            ("engine", "reheat", engine.reheat.is_some()),
            ("engine", "reheat_flow", engine.reheat_flow.is_some()),
            ("performance", "sea_speed", performance.sea_speed.is_some()),
            ("performance", "high_speed", performance.high_speed.is_some()),
            ("performance", "altitude", performance.altitude.is_some()),
        ];
        let Some((table, name, _)) = entries.iter().find(|(.., given)| *given) else { return Ok(None) };
        let missing: Vec<String> = entries.iter().filter(|(.., given)| !given).map(|(table, name, _)| format!("\"{table}.{name}\"")).collect();
        if !missing.is_empty() {
            return Err(Mistakes::one(&["motion", table, name], format!("this belongs to an engine with reheat, which also needs {}; an aircraft without reheat has none of these entries", missing.join(", "))));
        }
        let given = performance.sea_speed.zip(performance.high_speed).zip(performance.altitude);
        Ok(given.map(|((sea_speed, high_speed), altitude)| Reheat { sea_speed, high_speed, altitude: *altitude }))
    }
}

impl Aircraft {
    pub fn solve(spec: Spec) -> Result<Aircraft, Mistakes> {
        let (wing, performance, engine) = (&spec.wing, &spec.performance, &spec.engine);
        let ensure = |holds: bool, path: &[&str], message: String| if holds { Ok(()) } else { Err(Mistakes::one(&[&["motion"], path].concat(), message)) };
        let reheat = Reheat::of(&spec)?;
        ensure(engine.reheat.is_none_or(|r| r >= engine.dry), &["engine", "reheat"], "the thrust with reheat is lower than \"dry\"".into())?;
        ensure(performance.max_load > 1.0 && performance.min_load <= 0.0, &["performance"], "load limits must include 0 to 1".into())?;
        ensure(spec.legs.is_empty() || spec.legs.len() >= 3, &["legs"], "at least three legs are needed, or none for an aircraft without a landing gear".into())?;
        ensure(*wing.span >= *spec.length / SLENDEREST, &["wing", "span"], format!("the span must be at least a tenth of the length, which is {:.1}m", *spec.length / SLENDEREST))?;
        let chord = wing.area / *wing.span;
        let half_fuel = (spec.mass.empty + spec.mass.fuel / 2.0) * GRAVITY;
        let sea = air::at(0.0);

        let flap_lift = 0.40;
        let stall_speed = performance.landing_speed.at(sea.sound) / 1.2;
        let landing_weight = (spec.mass.empty + spec.mass.fuel / 4.0) * GRAVITY;
        let lift_max = spec.overrides.lift_max.unwrap_or(landing_weight / (0.5 * SEA_DENSITY * stall_speed.powi(2) * wing.area) - flap_lift);
        let landing = ["performance", "landing_speed"];
        ensure(lift_max > 0.3, &landing, format!("the landing speed is too high for this wing: the clean wing would need a lift coefficient of only {lift_max:.2}"))?;
        ensure(lift_max < 2.4, &landing, format!("the landing speed is too low for this wing: the clean wing would need a lift coefficient of {lift_max:.2}"))?;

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
        // Highest speeds with reheat, and the drag there.
        let fast = reheat.as_ref().map(|r| (level(r.sea_speed, 0.0, 1.0), level(r.high_speed, r.altitude, 1.0), r.altitude));
        match fast {
            Some(((sea_mach, _), (high_mach, _), _)) => {
                ensure(sea_mach > DRAG_RISE, &["performance", "sea_speed"], format!("the speed near the sea with reheat must be above {DRAG_RISE}mach"))?;
                ensure(sea_mach > dry_mach, &["performance", "sea_speed"], "the speed with reheat must be above \"dry_speed\"".into())?;
                ensure(high_mach > sea_mach, &["performance", "high_speed"], "the speed at altitude must be a higher Mach number than \"sea_speed\"".into())?;
            }
            None => ensure(dry_mach < SUBSONIC_MACH[0], &["performance", "dry_speed"], "an aircraft without reheat stays below 1mach near the sea".into())?,
        }
        let drag_mach = fast.map_or(SUBSONIC_MACH, |((sea, _), (high, _), _)| [sea, high]);
        // The drag at the speed of sound is a known value, or without reheat follows from that below the rise.
        let [multiple, constant] = match (spec.overrides.drag_transonic, fast) {
            (Some(given), _) => [0.0, given],
            (None, Some(((_, transonic), ..))) => [0.0, transonic],
            (None, None) => SUBSONIC_RISE,
        };
        let rise = |dry_mach: f64| smooth((dry_mach - DRAG_RISE) / (drag_mach[0] - DRAG_RISE));
        let clean = |dry_mach: f64, total: f64| (total - rise(dry_mach) * constant) / (1.0 - rise(dry_mach) + rise(dry_mach) * multiple);
        let subsonic = spec.overrides.drag_subsonic.unwrap_or(clean(dry_mach, dry_total));
        let transonic = multiple * subsonic + constant;
        let supersonic = spec.overrides.drag_supersonic.unwrap_or(fast.map_or(transonic, |(_, (_, supersonic), _)| supersonic));
        let top = fast.map_or(0.0, |(.., altitude)| altitude);
        let at_sea = |mach: f64| level(FlightSpeed::Mach(mach), 0.0, 1.0).1;
        let up_high = |mach: f64| level(FlightSpeed::Mach(mach), top, 1.0).1;
        let dry = |mach: f64| clean(mach, level(FlightSpeed::Mach(mach), 0.0, 0.0).1);
        let speeds: [(&str, f64, f64, f64, &dyn Fn(f64) -> f64); 3] = [("sea_speed", transonic, drag_mach[0], 0.0, &at_sea), ("high_speed", supersonic, drag_mach[1], top, &up_high), ("dry_speed", subsonic, dry_mach, 0.0, &dry)];
        for (name, drag, mach, altitude, needed) in speeds.into_iter().skip(if fast.is_some() { 0 } else { 2 }) {
            if drag > LEAST_DRAG {
                continue;
            }
            let slower = (1..(mach * 100.0).ceil() as u32).rev().map(|m| m as f64 / 100.0).find(|m| needed(*m) > LEAST_DRAG);
            let most = slower.map_or(String::new(), |m| format!("; the highest possible value is about {m}mach or {:.0}m/s", (m * air::at(altitude).sound).floor()));
            return Err(Mistakes::one(&["motion", "performance", name], format!("this speed cannot be reached with the thrust of the engine{most}")));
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
            drag_mach,
            pitch_power: 6.0 * inertia.x / (pressure * chord),
            // Full deflection balances the roll damping at the stated rate, with a reserve for quick starts and stops.
            roll_power: 1.3 * -ROLL_DAMPING * performance.roll_rate * wing.span / (2.0 * corner),
            yaw_power: 2.0 * inertia.y / (pressure * wing.span),
        };

        let springs = springs(&spec)?;
        let tail = Tail::of(&spec);
        let craft = Aircraft { spec, c, chord, springs, tail };
        let area_fits = craft.damping() * STEP < 1.0;
        ensure(area_fits, &["wing"], "the wing is too large for the length and mass of the aircraft, or too narrow for its area".into())?;
        Ok(craft)
    }

    /// Strongest damping of a rotation by the air, as a rate per second. It is highest near the sea without fuel.
    fn damping(&self) -> f64 {
        let air = air::at(0.0);
        let mut speed = self.c.drag_mach[0] * air.sound;
        if !self.reheats() {
            // A dive with full power and full tanks ends where the drag carries both.
            let push = (self.spec.mass.empty + *self.spec.mass.fuel) * GRAVITY + *self.spec.engine.dry;
            speed = speed.min((2.0 * push / (air.density * self.spec.wing.area * self.c.drag[0])).sqrt());
        }
        let flow = Flow { velocity: DVec3::NEG_Z * speed, speed, alpha: 0.0, beta: 0.0, pressure: 0.5 * air.density * speed * speed, mach: speed / air.sound, density: air.density };
        (passive_torque(self, DVec3::ONE, &flow) / self.inertia(*self.spec.mass.empty)).abs().max_element()
    }

    pub fn reheats(&self) -> bool {
        self.spec.engine.reheat.is_some()
    }

    pub fn has_gear(&self) -> bool {
        !self.spec.legs.is_empty()
    }

    /// Highest position of the power lever.
    pub fn full_power(&self) -> f64 {
        if self.reheats() { 1.1 } else { 1.0 }
    }

    /// Indicated speed of an approach with flaps at a mass, at which the aircraft also takes off.
    pub fn approach_speed(&self, mass: f64) -> f64 {
        let stated = self.spec.mass.empty + self.spec.mass.fuel / 4.0;
        self.spec.performance.landing_speed.at(air::at(0.0).sound) * (mass / stated).sqrt()
    }

    /// Lowest speed at an altitude with which the wing carries the aircraft without flaps and with full tanks, with a tenth to spare.
    pub fn flying_speed(&self, altitude: f64) -> f64 {
        let weight = (self.spec.mass.empty + *self.spec.mass.fuel) * GRAVITY;
        1.1 * (2.0 * weight / (air::at(altitude).density * self.spec.wing.area * self.c.lift_max)).sqrt()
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
    let wet = engine.reheat.map_or(0.0, |r| *r - *engine.dry) * reheat * (1.0 + 0.75 * mach * mach).min(3.6);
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
fn springs(spec: &Spec) -> Result<Vec<(f64, f64, f64)>, Mistakes> {
    if spec.legs.is_empty() {
        return Ok(vec![]);
    }
    let weight = (spec.mass.empty + *spec.mass.fuel) * GRAVITY;
    let (front, rear): (Vec<&Leg>, Vec<&Leg>) = spec.legs.iter().partition(|l| l.at.z < spec.center.z);
    if front.is_empty() || rear.is_empty() {
        return Err(Mistakes::one(&["motion", "legs"], "the center of mass must lie between the legs"));
    }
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
