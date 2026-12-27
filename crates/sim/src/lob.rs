//! High arcs: the charge with which a raised barrel drops its shell or rocket on a mark, and how fire at a place becomes more precise.

use crate::ballistics::{Flight, Path, Shell};
use crate::flight::STEP;
use crate::gunnery::{Bearing, Mark};
use crate::random::Random;
use crate::unit::{Launch, UnitId};
use crate::vehicle::block::flat;
use crate::world::World;
use glam::{DVec2, DVec3};
use kazakiri_data::unit::Component;
use kazakiri_data::unit::component::{Launcher, Lob};

/// Time in seconds of one step of a calculated flight.
const STRIDE: f64 = 0.2;
/// Angle by which the barrel is raised further when the smallest charge goes too far.
const RAISE: f64 = 5.0 * std::f64::consts::PI / 180.0;
/// Largest error of the calculated place in metres, and as a share of the way.
const EXACT: [f64; 2] = [0.5, 5e-5];
/// Largest error in seconds of the time after which a moving mark is met.
const TIMELY: f64 = 0.02;
/// Distance between two marks up to which what was learned about one also holds for the other.
const SAME_PLACE: f64 = 300.0;

/// How a cannon throws a shell on a mark.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Throw {
    /// Direction of the barrel in world axes.
    pub direction: DVec3,
    /// Share of the full speed that the charge gives, or of the time for which the engine of a rocket burns.
    pub charge: f64,
    /// Time of flight.
    pub time: f64,
}

/// What a cannon has learned about the place that it fires at.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Correction {
    /// The place, or `None` before the first shot.
    laid: Option<DVec3>,
    /// Horizontal error of all shots there.
    offset: DVec2,
    /// Share of the first error that is left.
    left: f64,
}

impl Default for Correction {
    fn default() -> Correction {
        Correction { laid: None, offset: DVec2::ZERO, left: 1.0 }
    }
}

impl Correction {
    fn knows(&self, place: DVec3) -> bool {
        self.laid.is_some_and(|laid| flat(laid - place).length() < SAME_PLACE)
    }

    /// Radius around a place within which about two thirds of the shots along each axis fall.
    pub fn radius(&self, lob: &Lob, place: DVec3, distance: f64) -> f64 {
        distance * lob.scatter.hypot(lob.error * if self.knows(place) { self.left } else { 1.0 })
    }

    /// Chooses the place at which a shot at a place goes down. A new place brings a new error.
    pub fn spread(&mut self, lob: &Lob, place: DVec3, distance: f64, random: &mut Random) -> DVec3 {
        let mut chance = |deviation: f64| DVec2::new(random.normal(), random.normal()) * deviation * distance;
        if !self.knows(place) {
            (self.offset, self.left) = (chance(lob.error), 1.0);
        }
        self.laid = Some(place);
        let miss = self.offset + chance(lob.scatter);
        place + DVec3::new(miss.x, 0.0, miss.y)
    }

    /// Halves the error after an observed impact of a shot at a place.
    fn learn(&mut self, place: DVec3) {
        if self.knows(place) {
            (self.offset, self.left) = (self.offset / 2.0, self.left / 2.0);
        }
    }
}

/// Horizontal way and time after which a shell falls through a height above its origin, or `None` if it never rises that far or destroys itself before.
fn lands(shell: &Shell, flight: &Flight, velocity: DVec2, rise: f64) -> Option<(f64, f64)> {
    let mut path = Path::new(velocity);
    while path.time < shell.lifetime {
        let before = path;
        flight.advance(&mut path, STRIDE);
        if path.velocity.y >= 0.0 || path.at.y > rise {
            continue;
        }
        if before.at.y < rise {
            return None;
        }
        let share = (before.at.y - rise) / (before.at.y - path.at.y);
        path = before;
        flight.advance(&mut path, share * STRIDE);
        // The world moves shells in steps that use the speed at the end of each.
        let at = path.at + (path.velocity - velocity) * (STEP / 2.0);
        let rest = (at.y - rise) / -path.velocity.y;
        let time = path.time + rest;
        return (time <= shell.lifetime).then_some((at.x + path.velocity.x * rest, time));
    }
    None
}

/// Finds the charge for a mark, with the barrel at the angle of the arc, or higher up to a limit for a mark that is too near. `None` if no charge brings the shell there.
pub(crate) fn lob(shell: &Shell, lob: &Lob, highest: f64, from: DVec3, carrier: DVec3, mark: &Mark) -> Option<Throw> {
    let mut elevation = *lob.elevation;
    let mut time = 0.0;
    while elevation <= highest + 1e-9 {
        match throw(shell, lob.least, elevation, from, carrier, mark, time) {
            Ok(throw) => return Some(throw),
            Err(Miss::Short) => return None,
            Err(Miss::Far(arrival)) => time = arrival,
        }
        elevation += RAISE;
    }
    None
}

/// Why no charge fits.
enum Miss {
    /// The largest one is too small.
    Short,
    /// The smallest one goes too far, after a time of flight.
    Far(f64),
}

fn throw(shell: &Shell, least: f64, elevation: f64, from: DVec3, carrier: DVec3, mark: &Mark, mut time: f64) -> Result<Throw, Miss> {
    let mut charge = f64::NAN;
    for _ in 0..12 {
        let goal = mark.at + mark.velocity * time - from;
        let way = flat(goal).length().max(1.0);
        let ahead = flat(goal) / way;
        let (along, across) = (flat(carrier).dot(ahead), flat(carrier).perp_dot(ahead));
        // The barrel points a little aside, so that the shell, which keeps the velocity of the unit, flies toward the goal.
        let start = |charge: f64| {
            let speed = shell.leaves(charge);
            let level = (speed * elevation.cos()).powi(2) - across * across;
            (level > 0.0).then(|| DVec2::new(level.sqrt() + along, speed * elevation.sin() + carrier.y))
        };
        // What does not rise to the goal falls short of it.
        let flight = |charge: f64| start(charge).and_then(|v| lands(shell, &shell.flight(from.y, charge), v, goal.y)).unwrap_or((0.0, 0.0));
        let exact = EXACT[0] + EXACT[1] * way;
        // The way grows about with the square of the charge, so that the search takes that for its measure.
        let (mut low, mut high) = (least * least, 1.0);
        let near = flight(least);
        if near.0 > way + exact {
            return Err(Miss::Far(near.1));
        }
        let (mut short, mut over) = (near.0 - way, flight(1.0).0 - way);
        if over < -exact {
            return Err(Miss::Short);
        }
        let mut guess = if charge.is_nan() { low + (high - low) * short / (short - over).min(-1e-9) } else { charge * charge };
        let mut arrival = near.1;
        let mut before = 0.0;
        for _ in 0..40 {
            guess = guess.clamp(low, high);
            let (reached, after) = flight(guess.sqrt());
            let miss = reached - way;
            (charge, arrival) = (guess.sqrt(), after);
            if miss.abs() < exact {
                break;
            }
            // An end that stays twice loses weight, so that both close in on the goal.
            let weight = if miss * before > 0.0 { 0.5 } else { 1.0 };
            if miss < 0.0 {
                (low, short, over) = (guess, miss, over * weight);
            } else {
                (high, over, short) = (guess, miss, short * weight);
            }
            before = miss;
            guess = low + (high - low) * short / (short - over).min(-1e-9);
        }
        let late = arrival - time;
        time = arrival;
        if late.abs() < TIMELY || mark.velocity.length() * late.abs() < exact {
            let v = start(charge).ok_or(Miss::Short)?;
            let total = DVec3::new(ahead.x * v.x, v.y, ahead.y * v.x);
            return Ok(Throw { direction: ((total - carrier) / shell.leaves(charge)).normalize(), charge, time });
        }
    }
    Err(Miss::Short)
}

impl World {
    /// Bearing of the next shot in a high arc at a mark, which misses it by the error and the scatter of the cannon. `None` if the cannon fires flat or does not get there.
    pub(crate) fn throw(&mut self, by: UnitId, component: usize, mark: &Mark) -> Option<Bearing> {
        let unit = self.get(by)?;
        let laid = self.bearing(unit, component, mark).filter(|b| b.charge.is_some())?;
        let Component::Launcher(Launcher { lob: Some(lob), .. }) = &unit.kind.equipment[component].spec else { return None };
        let (lob, distance, mut correction) = (lob.clone(), flat(mark.at - unit.position).length(), unit.equipment[component].correction);
        let at = correction.spread(&lob, mark.at, distance, &mut self.random);
        self.get_mut(by)?.equipment[component].correction = correction;
        // Beyond the reach of the cannon the shot goes to the mark itself.
        self.bearing(self.get(by)?, component, &Mark { at, ..*mark }).filter(|b| b.charge.is_some()).or(Some(laid))
    }

    /// Lets the cannon that has fired a shell in a high arc learn from its impact, if somebody of the side observes it.
    pub(crate) fn learn(&mut self, launch: &Launch, impact: DVec3) {
        let (Some(lobbed), Some(goal)) = (launch.lobbed, launch.target) else { return };
        if self.get(launch.by).is_some_and(|unit| unit.alive() && self.observes(unit, impact)) {
            self.get_mut(launch.by).unwrap().equipment[lobbed.component].correction.learn(goal.at);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::air::{self, GRAVITY};
    use crate::ballistics::{burning, stage_at};
    use kazakiri_data::quantity::{Acceleration, Angle, Duration};
    use kazakiri_data::unit::motion::Stage;

    /// Moves a shell like the world does until it falls through the height of a mark that moves, and returns the distance between both then.
    fn miss(shell: &Shell, thrown: &Throw, from: DVec3, carrier: DVec3, mark: &Mark) -> f64 {
        let (mut p, mut v, mut time) = (from, carrier + thrown.direction * shell.leaves(thrown.charge), 0.0);
        loop {
            let share = ((burning(shell.stages) * thrown.charge - time) / STEP).clamp(0.0, 1.0);
            v += v.normalize() * stage_at(shell.stages, time + STEP / 2.0).map_or(0.0, |(s, _)| *s.acceleration * share) * STEP;
            v -=(v * (0.5 * air::at(p.y).density * shell.drag * v.length()) + DVec3::Y * GRAVITY) * STEP;
            p += v * STEP;
            time += STEP;
            let goal = mark.at + mark.velocity * time;
            if v.y < 0.0 && p.y <= goal.y {
                assert!((time - thrown.time).abs() < 0.05 + 2e-3 * time,"{time} instead of {}", thrown.time);
                let over = (goal.y - p.y) / v.y;
                return flat(p + v * over - goal).length();
            }
        }
    }

    #[test]
    fn shells_fall_on_marks_from_moving_carriers() {
        let shell = Shell { speed: 800.0, drag: 1e-4, lifetime: 120.0, stages: &[] };
        let arc = Lob { elevation: Angle(50f64.to_radians()), least: 0.18, scatter: 0.0, error: 0.0 };
        let mark =|at: [f64; 3], velocity: [f64; 3]| Mark { contact: None, at: at.into(), velocity: velocity.into() };
        for (carrier, m) in [
            ([0.0; 3], mark([0.0, 300.0, -2000.0], [0.0; 3])),
            ([0.0; 3], mark([3000.0, 800.0, 4000.0], [0.0; 3])),
            ([12.0, 0.0, 5.0], mark([-9000.0, -200.0, 1000.0], [0.0; 3])),
            ([0.0, 0.0, -15.0], mark([0.0, 0.0, -15_000.0], [16.0, 0.0, 0.0])),
            ([0.0; 3], mark([10_000.0, 50.0, -20_000.0], [-9.0, 0.0, 9.0])),
        ] {
            let (from, carrier) = (DVec3::Y * 300.0, DVec3::from(carrier));
            let thrown = lob(&shell, &arc, 1.2, from, carrier, &m).expect("a solution");
            assert!((thrown.direction.y.asin() - 50f64.to_radians()).abs() < 1e-6 && thrown.charge < 1.0);
            let miss = miss(&shell, &thrown, from, carrier, &m);
            assert!(miss < 1.0 + 2e-4 * flat(m.at).length(), "misses {m:?} by {miss:.2} m");
        }
    }

    #[test]
    fn rockets_fall_on_marks_when_their_engine_stops_early() {
        // The second stage begins with a jump that no step may smear.
        let stage = |acceleration: f64, time: f64| Stage { acceleration: Acceleration(acceleration), time: Duration(time), speed: None };
        let engine = [stage(300.0, 1.5), stage(150.0, 2.03)];
        let rocket = Shell { speed: 50.0, drag: 1.1e-4, lifetime: 120.0, stages: &engine };
        let arc = Lob { elevation: Angle(50f64.to_radians()), least: 0.18, scatter: 0.0, error: 0.0 };
        let mut charges = vec![];
        for (way, rise) in [(4000.0, 100.0), (9000.0, -200.0), (16_000.0, 0.0), (19_000.0, 300.0)] {
            let (from, m) = (DVec3::Y * 300.0, Mark::place(DVec3::new(way, 300.0 + rise, 0.0)));
            let thrown = lob(&rocket, &arc, 1.2, from, DVec3::ZERO, &m).expect("a solution");
            let miss = miss(&rocket, &thrown, from, DVec3::ZERO, &m);
            assert!(miss < 5.0 + 1e-3 * way, "misses {way} m by {miss:.1} m");
            charges.push(thrown.charge);
        }
        assert!(charges.is_sorted() && charges[0] < 0.5 && charges[3] > 0.5, "{charges:?}");
    }

    #[test]
    fn the_barrel_rises_only_for_marks_that_are_too_near() {
        let shell = Shell { speed: 800.0, drag: 1e-4, lifetime: 120.0, stages: &[] };
        let arc = Lob { elevation: Angle(50f64.to_radians()), least: 0.18, scatter: 0.0, error: 0.0 };
        let elevation = |way: f64, highest: f64| lob(&shell, &arc, highest.to_radians(), DVec3::ZERO, DVec3::ZERO, &Mark::place(DVec3::NEG_Z * way)).map(|t| t.direction.y.asin().to_degrees().round());
        assert_eq!([elevation(3000.0, 70.0), elevation(1500.0, 70.0), elevation(1500.0, 50.0), elevation(300.0, 70.0), elevation(30_000.0, 70.0)], [Some(50.0), Some(65.0), None, None, None]);
        assert!(lob(&Shell { lifetime: 30.0, ..shell }, &arc, 1.2, DVec3::ZERO, DVec3::ZERO, &Mark::place(DVec3::NEG_Z * 10_000.0)).is_none(), "it destroys itself on the way");
    }
}
