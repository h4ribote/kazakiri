//! What each side knows. The display, automatic pilots and weapons read contacts, never the true positions.

use crate::unit::UnitId;
use glam::DVec3;
use kazakiri_data::unit::Class;
use std::collections::BTreeMap;

/// Track number, unique within a side and never reused.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ContactId(pub u32);

#[derive(Clone, Debug)]
pub struct Contact {
    pub id: ContactId,
    /// Position and velocity as estimated from the measurements so far, at the time `seen`.
    pub position: DVec3,
    pub velocity: DVec3,
    /// Time of the last measurement.
    pub seen: f64,
    /// Standard deviation of the position at that time.
    pub error: f64,
    pub class: Class,
    pub hostile: bool,
    /// The last measurement has found only what a submarine raises above the water, so that nothing is known about its depth.
    pub under: bool,
    /// The unit behind the contact, which only the bookkeeping of the simulation uses.
    pub(crate) unit: UnitId,
    pub(crate) estimate: Estimate,
    pub(crate) times: Times,
}

/// How long the last measurements of a contact count. Later ones never shorten these times.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Times {
    /// Time up to which the next measurement may be on its way. Without one, the expected movement then comes to rest.
    pub steady: f64,
    /// Time at which the contact is given up without another measurement.
    pub fades: f64,
    /// Times up to which any sensor of the unit itself keeps an eye on the contact, and up to which an optic does, so that it notices the end of the unit behind it.
    pub watched: f64,
    pub viewed: f64,
    /// Time up to which it counts as measured by a fire radar that the unit hears without a relay between.
    pub lit: f64,
}

impl Times {
    fn extend(&mut self, other: &Times) {
        for (own, new) in [(&mut self.steady, other.steady), (&mut self.fades, other.fades), (&mut self.watched, other.watched), (&mut self.viewed, other.viewed), (&mut self.lit, other.lit)] {
            *own = own.max(new);
        }
    }

    /// The same for a member of a net that hears of it after a delay. It does not watch the contact itself.
    pub fn reported(&self, delay: f64) -> Times {
        Times { steady: self.steady + delay, fades: self.fades + delay, watched: f64::NEG_INFINITY, viewed: f64::NEG_INFINITY, lit: self.lit + delay }
    }
}

/// Time constant in seconds with which the expected movement of a contact on the surface dies away that is no longer measured.
const SETTLING: f64 = 1.0;

/// Shortest time in seconds after which a contact without a measurement is given up. What moves slowly is remembered for longer, because it is still near the place, and a submarine for longest of all that moves, because the place where it dived is where a search begins.
pub(crate) fn memory(class: Class) -> f64 {
    match class {
        Class::Aircraft | Class::Missile | Class::Torpedo | Class::Shell | Class::Decoy => 6.0,
        Class::Ship => 30.0,
        Class::Vehicle => 60.0,
        Class::Submarine => 120.0,
        Class::Structure => 600.0,
        Class::Mine => f64::INFINITY,
    }
}

/// Whether units of a class are in the air as long as they exist.
pub(crate) fn flies(class: Class) -> bool {
    matches!(class, Class::Aircraft | Class::Missile | Class::Shell | Class::Decoy)
}

impl Contact {
    /// Position expected at a time if the course did not change. A ship or a vehicle that is no longer measured comes to rest, because it may have stopped, while torpedoes and everything in the air go on.
    pub fn at(&self, time: f64) -> DVec3 {
        let trusted = self.trusted();
        let going = if time <= trusted { time - self.seen } else { trusted - self.seen + SETTLING * (1.0 - self.trust(time)) };
        self.position + self.velocity * going
    }

    /// Velocity expected at a time, with which `at` moves.
    pub fn velocity_at(&self, time: f64) -> DVec3 {
        self.velocity * self.trust(time)
    }

    /// Time up to which the measured velocity counts in full.
    fn trusted(&self) -> f64 {
        if flies(self.class) || self.class == Class::Torpedo { f64::INFINITY } else { self.times.steady.max(self.seen) }
    }

    /// Share of the measured velocity that still counts at a time.
    fn trust(&self, time: f64) -> f64 {
        ((self.trusted() - time) / SETTLING).min(0.0).exp()
    }

    pub(crate) fn update(&mut self, estimate: Estimate, times: &Times) {
        (self.position, self.velocity, self.seen, self.error) = (estimate.position, estimate.velocity, estimate.time, estimate.error(estimate.time));
        self.estimate = estimate;
        self.times.extend(times);
    }

    /// Whether only the shots of the unit have betrayed its place, so that it is roughly known.
    pub fn is_traced(&self) -> bool {
        self.estimate.is_traced()
    }

    /// Whether a fire radar of the unit that knows the contact, or of another one on its nets, measures it now.
    pub fn is_lit(&self, now: f64) -> bool {
        now <= self.times.lit
    }

    /// Whether the unit itself was measured within the last seconds.
    pub(crate) fn is_fresh(&self, now: f64, seconds: f64) -> bool {
        now - self.seen < seconds && !self.is_traced()
    }

    /// Takes over a report about the same contact as far as it is more precise. Between a look at a unit and what its shots tell, the later one counts.
    fn improve(&mut self, report: &Contact, now: f64) {
        if report.seen >= self.seen && !report.is_traced() {
            self.under = report.under;
        }
        let better = if self.is_traced() == report.is_traced() { report.estimate.spread_at(now)[0] <= self.estimate.spread_at(now)[0] } else { report.seen > self.seen };
        if better {
            self.update(report.estimate, &report.times);
        } else {
            self.times.extend(&report.times);
        }
    }
}

/// One look at a target.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Measurement {
    pub time: f64,
    pub position: DVec3,
    /// Direction from the radar to the target.
    pub sight: DVec3,
    /// Speed along that direction, which the frequency shift of the echo tells directly.
    pub receding: f64,
    /// Standard deviation of the position.
    pub error: f64,
}

/// Position and velocity that improve with every measurement (a Kalman filter with equal uncertainty in all directions).
#[derive(Clone, Copy, Debug)]
pub(crate) struct Estimate {
    pub position: DVec3,
    pub velocity: DVec3,
    pub time: f64,
    /// Variance of the position, covariance of both, and variance of the velocity.
    spread: [f64; 3],
    /// Growth of the variance of the velocity per second by maneuvers.
    agility: f64,
}

/// Time in seconds after a look at a shooter for which its shots tell nothing new, and the measured speed up to which it may have stayed.
const WATCHED: f64 = 4.0;
const RESTING: f64 = 3.0;

/// Standard deviation of the velocity across the line of sight before the second look.
const UNKNOWN_SPEED: f64 = 250.0;

/// Growth of the variance of the velocity per second by maneuvers of a class.
pub(crate) fn agility(class: Class) -> f64 {
    match class {
        Class::Aircraft | Class::Missile | Class::Shell | Class::Decoy => 900.0,
        Class::Torpedo => 30.0,
        Class::Vehicle => 10.0,
        Class::Ship | Class::Submarine => 0.3,
        Class::Structure | Class::Mine => 0.001,
    }
}

impl Estimate {
    pub fn new(m: &Measurement, class: Class) -> Estimate {
        let speed = if flies(class) { UNKNOWN_SPEED } else { UNKNOWN_SPEED / 10.0 };
        Estimate { position: m.position, velocity: m.sight * m.receding, time: m.time, spread: [m.error * m.error, 0.0, speed * speed], agility: agility(class) }
    }

    /// Place of a shooter that only its shots betray, which counts as at rest there.
    pub fn at_rest(m: &Measurement) -> Estimate {
        Estimate { position: m.position, velocity: DVec3::ZERO, time: m.time, spread: [m.error * m.error, 0.0, 0.0], agility: 0.0 }
    }

    pub fn is_traced(&self) -> bool {
        self.agility == 0.0
    }

    /// The same after another shot, whose origin makes a place near it more precise and replaces any other. `None` while the shooter itself is seen.
    pub fn traced(&self, m: &Measurement) -> Option<Estimate> {
        if !self.is_traced() && m.time - self.time < WATCHED {
            return None;
        }
        let mut same = Estimate { velocity: DVec3::ZERO, spread: [self.spread[0], 0.0, 0.0], agility: 0.0, ..*self };
        if self.velocity.length() > RESTING || (m.position - self.position).with_y(0.0).length() > 3.0 * self.spread[0].sqrt().hypot(m.error) {
            return Some(Estimate::at_rest(m));
        }
        same.measure(m);
        Some(same)
    }

    pub fn at(&self, time: f64) -> DVec3 {
        self.position + self.velocity * (time - self.time)
    }

    fn spread_at(&self, time: f64) -> [f64; 3] {
        let dt = time - self.time;
        let ([p, c, v], q) = (self.spread, self.agility);
        [p + 2.0 * dt * c + dt * dt * v + q * dt.powi(3) / 3.0, c + dt * v + q * dt * dt / 2.0, v + q * dt]
    }

    /// Standard deviation of the position expected at a time.
    pub fn error(&self, time: f64) -> f64 {
        self.spread_at(time)[0].sqrt()
    }

    pub fn measure(&mut self, m: &Measurement) {
        let [p, c, v] = self.spread_at(m.time);
        let total = p + m.error * m.error;
        let (near, change) = (p / total, c / total);
        let expected = self.at(m.time);
        let miss = m.position - expected;
        self.position = expected + miss * near;
        self.velocity += miss * change;
        self.velocity += m.sight * (m.receding - self.velocity.dot(m.sight));
        self.spread = [p * (1.0 - near), c * (1.0 - near), v - change * c];
        self.time = m.time;
    }
}

/// A radar that is heard by a warning receiver.
#[derive(Clone, Debug)]
pub struct Threat {
    /// Direction toward the radar in world axes.
    pub direction: DVec3,
    pub role: kazakiri_data::unit::component::RadarRole,
    pub band: String,
    /// Signal strength relative to the threshold of the receiver.
    pub strength: f64,
}

/// Knowledge of one side: everything that any of its units has reported. A single unit may know less.
#[derive(Clone, Debug, Default)]
pub struct Picture {
    /// Sorted by id.
    pub contacts: Vec<Contact>,
    /// Contacts by the units behind them.
    numbers: BTreeMap<UnitId, ContactId>,
    pub(crate) next: u32,
}

impl Picture {
    pub fn get(&self, id: ContactId) -> Option<&Contact> {
        find(&self.contacts, id)
    }

    /// Number of the contact that stands for a unit, and whether it is a new one.
    pub(crate) fn number(&mut self, unit: UnitId) -> (ContactId, bool) {
        if let Some(id) = self.numbers.get(&unit) {
            return (*id, false);
        }
        self.next += 1;
        self.numbers.insert(unit, ContactId(self.next));
        (ContactId(self.next), true)
    }

    /// Gives up the contacts whose time is over.
    pub(crate) fn fade(&mut self, now: f64) {
        let numbers = &mut self.numbers;
        self.contacts.retain(|c| {
            let stays = c.times.fades > now;
            if !stays {
                numbers.remove(&c.unit);
            }
            stays
        });
    }

    /// Strikes out the contact of a unit that has come to its end.
    pub(crate) fn strike_out(&mut self, unit: UnitId) {
        self.numbers.remove(&unit);
        self.contacts.retain(|c| c.unit != unit);
    }
}

pub(crate) fn find(contacts: &[Contact], id: ContactId) -> Option<&Contact> {
    contacts.binary_search_by_key(&id, |c| c.id).ok().map(|i| &contacts[i])
}

/// Adds a report to a sorted list, or improves the entry of the same contact if the report is more precise.
pub(crate) fn merge(contacts: &mut Vec<Contact>, report: &Contact, now: f64) {
    match contacts.binary_search_by_key(&report.id, |c| c.id) {
        Ok(i) => contacts[i].improve(report, now),
        Err(i) => contacts.insert(i, report.clone()),
    }
}

/// Adds many reports that are sorted by id as well.
pub(crate) fn merge_all(contacts: &mut Vec<Contact>, reports: &[Contact], now: f64) {
    let mut i = 0;
    for report in reports {
        while i < contacts.len() && contacts[i].id < report.id {
            i += 1;
        }
        match contacts.get_mut(i) {
            Some(own) if own.id == report.id => own.improve(report, now),
            _ => contacts.insert(i, report.clone()),
        }
    }
}
