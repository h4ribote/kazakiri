//! Automatic drivers: they follow routes, close in on ordered targets and halt to shoot, with the same controls that a human has.

use super::block::{Block, ahead, flat, right_of};
use super::duty::{Duty, Post};
use super::errand::Errand;
use super::lane::Knot;
use super::maneuver::{Outcome, Place, Pose, Search, Stretch};
use super::way::{Answer, Gait, Site, Surroundings, WINDOW, Ways};
use super::{CRAWL, VehicleState, breaking, trunk};
use crate::event::Drive;
use crate::picture::{Contact, ContactId};
use crate::pilot::{Orders, launchers};
use crate::ship::{heading, wrap};
use crate::unit::{MotionState, Unit, UnitId};
use crate::weapons::suits;
use crate::world::World;
use glam::{DVec2, DVec3};
use kazakiri_data::unit::motion::{Steering, Vehicle};
use kazakiri_data::unit::{Class, Component, Motion};
use std::f64::consts::{FRAC_PI_2, PI};

/// Time between two looks at the way and at a target.
const LOOK: f64 = 0.5;
/// Distance from the end of a way at which it is reached, and from a point on the way, which grows with the speed.
const ARRIVAL: f64 = 10.0;
const PASSING: f64 = 20.0;
/// Distance up to which the direct way to the goal is tried first.
const DIRECT: f64 = 400.0;
/// Shortest distance to the point that a vehicle drives to before a farther one is chosen.
const AIM: f64 = 35.0;
/// Distance to the point of a road that a vehicle on it steers to, at rest and at most, and its growth per m/s.
const LOOKAHEAD: [f64; 2] = [9.0, 30.0];
const FORESIGHT: f64 = 0.9;
/// Largest distance from the line on a road at which a vehicle follows it.
const OFF_LINE: f64 = 4.0;
/// Space beside a vehicle that it does not need on a road, on which it drives along a known line.
const LANE: f64 = 0.4;
/// Largest distance from the points of a road at which a line may lead past them.
const SHORTCUT: f64 = 1.0;
/// Points of a way among which the farthest one in a free line is chosen.
const OUTLOOK: usize = 7;
/// Longest way around boxes: its share of the straight line and the additional length.
const BYPASS: [f64; 2] = [1.5, 30.0];
/// Distance within which boxes and trees are noticed.
const NOTICE: f64 = 130.0;
const TREES: f64 = 60.0;
/// Shift of a moving target that needs a new way, as a share of its distance and at least in metres.
const SHIFT: [f64; 2] = [0.1, 40.0];
/// Time after which a standing vehicle is passed: one that has no way to go, and one that waits as well. Between vehicles without a gap the driver waits for the shorter one.
const PATIENCE: [f64; 2] = [4.0, 10.0];
/// Free way behind another vehicle at rest, and its growth per m/s. Vehicles that do not go on may be approached more closely.
const GAP: f64 = 8.0;
const HEADWAY: f64 = 0.9;
const CLOSE: f64 = 2.0;
/// Deceleration that is planned for a stop.
const STOPPING: f64 = 1.5;
/// Distance from the end of a route within which vehicles stop behind others that have arrived.
const CROWD: f64 = 200.0;
/// Time without progress, besides that of half a turn, after which a vehicle tries a maneuver.
const STUCK: f64 = 4.0;
/// Maneuvers after which a passage is given up, the passages after which the vehicle goes anywhere it can, the distance from the first maneuver at which all of this is forgotten, and the distance from the goal at which the vehicle is content without another way.
const ATTEMPTS: u32 = 4;
const FAILURES: u32 = 3;
const CLEAR: f64 = 40.0;
const ENOUGH: f64 = 100.0;
/// Distance on the way ahead from which it counts as closed after that.
const BARRIER: f64 = 20.0;
/// Places on the way ahead at which a maneuver may end: the nearest and the farthest one, the distance between two of them, and the angle and the distance beside the way on a road and on open ground, where a way is only a rough direction.
const ENDS: [f64; 2] = [8.0, 45.0];
const SPACING: f64 = 2.0;
const SLACK: [f64; 2] = [0.5, 0.9];
const BESIDE: [f64; 2] = [1.5, 10.0];
/// Way that a vehicle rather drives than to end a maneuver with its back to the way ahead.
const REVERSED: f64 = 30.0;
/// Speed and deceleration in maneuvers, distance from the end of a stretch at which it is done, and that from the planned line at which another maneuver is needed.
const CAREFUL: f64 = 3.0;
const SLOWING: f64 = 1.2;
const DONE: f64 = 0.2;
const ASTRAY_BY: f64 = 1.0;
/// Angle of the steering that is set before a vehicle on wheels begins to move, as a share of the largest one.
const PRESET: f64 = 0.3;
/// Angle from the front beyond which a vehicle on wheels turns with a maneuver.
const BEHIND: f64 = 2.0;
/// Time for which a vehicle waits for the answer to a question for a way before it sets out, and the angles from the goal at which it tries the ground.
const PONDERING: f64 = 1.0;
const ASTRAY: [f64; 5] = [0.0, 0.5, -0.5, 1.0, -1.0];
/// Speed on ground that is too steep or too wet.
const CREEP: f64 = 3.0;
/// Largest angle at which a vehicle on tracks moves while it turns.
const SLEW: f64 = 2.0;
/// Distance from the straight line to a place that a turn may take in the open and between boxes.
const SWERVE: [f64; 2] = [5.0, 1.0];
/// Acceleration in planned turns.
const TURNING: f64 = 3.0;
/// Time that the front wheels take on average for the steering of a turn.
const WHEEL_LAG: f64 = 0.25;
/// Excess of speed that is left to the engine instead of the brakes.
const COASTING: f64 = 1.5;
/// Share of the range of the weapon at which a vehicle halts to shoot, its loss per second without a result, and the smallest share.
const FIRING: f64 = 0.75;
const IMPATIENCE: f64 = 0.01;
const NEAREST: f64 = 0.2;
/// Share of that distance by which a halted vehicle tolerates a target that moves away.
const TOLERANCE: f64 = 1.15;
/// Age of a measurement that is too old for a halt or a launch.
const STALE: f64 = 4.0;
/// Time for which a target that has disappeared is looked for at its last place, and the distance from it at which the search ends.
const SEARCH: f64 = 60.0;
const SEARCHED: f64 = 60.0;
/// Time for which a vehicle that is set up for a fight waits there while the target is out of reach.
const AWAY: f64 = 60.0;
/// Distance from the place before the exit of a carrier at which a vehicle halts that is to get in.
const PICKUP: f64 = 12.0;
/// Missiles that a vehicle sends at a target before the result is known.
const SALVO: usize = 1;
/// Distance within which a standing vehicle turns its front toward an enemy, and the angle that it accepts.
const ALERT: f64 = 4000.0;
const FRONT: f64 = 0.15;

/// How far an automatic driver has carried out its orders.
#[derive(Clone, Debug, Default)]
pub(crate) struct Driver {
    /// Place to which the way leads.
    goal: Option<DVec2>,
    way: Vec<Knot>,
    /// The way leads to the goal, and not to an earlier one to which the vehicle still goes on along its road.
    current: bool,
    /// The vehicle follows the road at the beginning of the way.
    on_road: bool,
    /// Points that lead out of impassable ground, which go before everything else.
    lead: Vec<DVec2>,
    /// Time from which the driver has waited for the answer to a question for a way.
    asked: Option<f64>,
    /// Points of a way around boxes, which goes before.
    detour: Vec<DVec2>,
    /// Place that the vehicle drives to in a straight line, and the way to the right to let others pass.
    aim: Option<DVec2>,
    aside: f64,
    /// The goal is reached, or as near as possible.
    arrived: bool,
    /// A fight or a human has led away from the route.
    strayed: bool,
    /// A human has set the vehicle up here, where it stays until it gets other orders.
    posted: bool,
    /// The vehicle has somewhere to go.
    going: bool,
    /// Time of the next look, and whether there has been one.
    look: f64,
    awake: bool,
    /// Last place with the time at which the vehicle has made progress.
    progress: (DVec2, f64),
    /// Time from which others have kept the vehicle from any progress.
    waiting: Option<f64>,
    maneuver: Maneuver,
    trouble: Trouble,
    fight: Option<Fight>,
    pub(super) post: Post,
    pub(super) errand: Errand,
}

/// What a vehicle has tried in vain in the surroundings of a place.
#[derive(Clone, Copy, Debug, Default)]
struct Trouble {
    place: DVec2,
    /// Maneuvers toward the present way, and ways that were given up.
    maneuvers: u32,
    failures: u32,
}

/// Moves with which a vehicle gets out of a tight place, in place of its usual driving.
#[derive(Clone, Debug, Default)]
enum Maneuver {
    #[default]
    Unnecessary,
    /// It begins as soon as the vehicle stands.
    Wanted,
    Searched,
    Found(Vec<Stretch>),
}

impl Driver {
    /// Driver of a vehicle that somebody else has driven until now, and may have left at a place of its own choice.
    pub fn anew(posted: bool) -> Driver {
        Driver { strayed: true, posted, ..Driver::default() }
    }

    /// Goal that the vehicle has reached, or to which it cannot come nearer.
    pub(super) fn has_arrived(&self) -> Option<DVec2> {
        self.goal.filter(|_| self.arrived)
    }

    pub(super) fn is_fighting(&self) -> bool {
        self.fight.is_some()
    }

    /// Notes that something leads the vehicle away from its route.
    pub(super) fn stray(&mut self) {
        self.strayed = true;
    }

    /// Whether others have kept the vehicle from any progress for so long that it no longer waits for them. Vehicles that wait for each other lose their patience one after the other.
    fn is_impatient(&self, unit: UnitId, now: f64) -> bool {
        self.waiting.is_some_and(|since| now - since > PATIENCE[1] * (1.0 + unit.phase()))
    }

    /// Whether a vehicle has reached the next corner of its detour. On wheels the turn begins before it.
    fn passes(&self, at: DVec2, speed: f64, steering: Steering) -> bool {
        let Some(corner) = self.detour.first() else { return false };
        let early = match (steering, self.detour.get(1)) {
            (Steering::Radius(radius), Some(next)) => *radius * ((*corner - at).angle_to(*next - *corner).abs().min(FRAC_PI_2) / 2.0).tan() + speed.abs() * WHEEL_LAG,
            _ => 0.0,
        };
        corner.distance(at) < early.max(CLOSE)
    }

    /// Forgets the way, so that the next look asks for one.
    fn lose_way(&mut self) {
        self.way.clear();
        self.detour.clear();
        self.on_road = false;
    }

    /// Places on the way ahead at which a maneuver may end: every few metres, or its end if it is near.
    fn ends(&self, at: DVec2) -> Vec<Place> {
        let line: Vec<(DVec2, bool)> = if !self.lead.is_empty() {
            self.lead.iter().map(|p| (*p, false)).collect()
        } else if self.way.is_empty() {
            self.aim.or(self.goal).map(|p| (p, false)).into_iter().collect()
        } else {
            self.way.iter().map(|k| (k.at, k.paved)).collect()
        };
        // The first piece may begin behind the vehicle.
        let (mut from, first) = match line[..] {
            [(a, _), (b, _), ..] => (a.lerp(b, ((at - a).dot(b - a) / (b - a).length_squared().max(1e-9)).clamp(0.0, 1.0)), 1),
            _ => (at, 0),
        };
        let (mut places, mut way) = (vec![], 0.0);
        for (to, paved) in line.iter().skip(first).copied() {
            let (length, heading) = (from.distance(to), (to.x - from.x).atan2(from.y - to.y));
            let (slack, beside) = (SLACK[usize::from(!paved)], BESIDE[usize::from(!paved)]);
            let offsets = (0..).map(|i| ENDS[0] + SPACING * i as f64).skip_while(|w| *w < way).take_while(|w| *w <= (way + length).min(ENDS[1]));
            places.extend(offsets.map(|w| Place { at: from.lerp(to, (w - way) / length.max(1e-9)), heading, slack, beside, left: w }));
            (way, from) = (way + length, to);
            if way > ENDS[1] {
                break;
            }
        }
        if way <= ENDS[1] {
            places.push(Place { at: from, heading: 0.0, slack: PI, beside: BESIDE[0], left: way });
        }
        let end = way.min(ENDS[1]);
        for p in &mut places {
            // A way with bends comes back past the vehicle, but the maneuver has to lead away from where it is.
            (p.left, p.beside) = (end - p.left, p.beside.min(p.at.distance(at) - ENDS[0] / 2.0));
        }
        if places.len() > 1 {
            places.retain(|p| p.beside > 0.0);
        }
        // Where there is no room to turn, the vehicle leaves in reverse and turns later.
        let reversed: Vec<Place> = places.iter().filter(|p| p.slack < PI).map(|p| Place { heading: wrap(p.heading + PI), left: p.left + REVERSED, ..*p }).collect();
        places.extend(reversed);
        places
    }

    /// Moves the aim on along the road that the vehicle follows. Returns the highest speed for the bends ahead.
    fn follow_road(&mut self, at: DVec2, speed: f64) -> f64 {
        let share = |a: DVec2, b: DVec2| (at - a).dot(b - a) / (b - a).length_squared().max(1e-9);
        let passed = self.way.windows(2).take_while(|w| w[1].paved && share(w[0].at, w[1].at) >= 1.0).count();
        self.way.drain(..passed);
        let paved: Vec<DVec2> = self.way.iter().take_while(|k| k.paved).map(|k| k.at).collect();
        let [first, second, ..] = paved[..] else {
            self.aim = paved.first().copied();
            return f64::INFINITY;
        };
        let start = first.lerp(second, share(first, second).clamp(0.0, 1.0));
        let look = (LOOKAHEAD[0] + FORESIGHT * speed.abs()).min(LOOKAHEAD[1]);
        let brakes = speed * speed / (2.0 * STOPPING) + look;
        let (mut way, mut from, mut most, mut aim) = (0.0, start, f64::INFINITY, None);
        for (i, to) in paved.iter().enumerate().skip(1) {
            let length = from.distance(*to);
            if aim.is_none() && way + length >= look {
                aim = Some(from.lerp(*to, (look - way) / length));
            }
            way += length;
            if let Some(next) = paved.get(i + 1) {
                // A bend is a row of points at which the road turns a little.
                let (before, after) = (*to - paved[i - 1], *next - *to);
                let radius = before.length().min(after.length()) / before.angle_to(after).abs().max(1e-6);
                most = most.min((TURNING * radius + 2.0 * STOPPING * way).sqrt());
            }
            if way > brakes {
                break;
            }
            from = *to;
        }
        self.aim = aim.or(paved.last().copied());
        most
    }
}

/// Attack on a target.
#[derive(Clone, Debug)]
struct Fight {
    contact: ContactId,
    target: UnitId,
    /// Last known place, and the time at which the search there ends.
    place: DVec3,
    until: f64,
    /// Time of the first halt.
    since: Option<f64>,
    halted: bool,
    /// Place of the target to which the vehicle has come as near as it can.
    nearest: Option<DVec2>,
    /// The weapon against it works only while the vehicle is set up.
    folds: bool,
    /// Time from which it has been out of reach of the place at which the vehicle is set up for it.
    beyond: Option<f64>,
}

/// Another vehicle as a driver takes notice of it.
struct Neighbor {
    block: Block,
    velocity: DVec2,
}

/// Where a vehicle shall go.
struct Leg {
    to: DVec2,
    speed: f64,
    /// Shift of the place that needs no new way.
    slack: f64,
    /// The vehicle stops there.
    ends: bool,
}

/// Everything that a driver does in one moment.
struct Decision {
    drive: Drive,
    target: Option<ContactId>,
    launch: Option<usize>,
    /// Another wish for the setup of the vehicle.
    set_up: Option<bool>,
}

const HALT: Drive = Drive { throttle: 0.0, turn: 0.0, brake: true };

/// Angle to the right from the front of a vehicle to a direction.
fn angle(state: &VehicleState, direction: DVec2) -> f64 {
    wrap(direction.x.atan2(-direction.y) - state.heading)
}

/// Position of the controls that turns a vehicle on tracks by an angle.
fn pivot(angle: f64, rate: f64) -> f64 {
    (2.5 * angle / rate).clamp(-1.0, 1.0)
}

/// Distance of a place from the straight line between two others.
fn aside(p: DVec2, a: DVec2, b: DVec2) -> f64 {
    let line = b - a;
    p.distance(a + line * ((p - a).dot(line) / line.length_squared().max(1e-9)).clamp(0.0, 1.0))
}

/// Movement of a target that needs a new way from a place.
fn shift(from: DVec2, target: DVec2) -> f64 {
    (SHIFT[0] * from.distance(target)).max(SHIFT[1])
}

/// Places all around a vehicle, of which those in the direction of its goal are better.
fn surrounding(at: DVec2, goal: DVec2) -> Vec<Place> {
    const DIRECTIONS: usize = 16;
    const AWAY: f64 = 25.0;
    let toward = (goal - at).normalize_or(DVec2::NEG_Y);
    let place = |i: usize| {
        let direction = DVec2::from_angle(i as f64 / DIRECTIONS as f64 * 2.0 * PI).rotate(toward);
        Place { at: at + direction * AWAY, heading: direction.x.atan2(-direction.y), slack: PI, beside: AWAY / 5.0, left: AWAY * (1.0 - direction.dot(toward)) / 2.0 }
    };
    (0..DIRECTIONS).map(place).collect()
}

/// Speed at which a turn by an angle leads away from the straight line by at most a distance.
fn swing(steering: Steering, angle: f64, aside: f64) -> f64 {
    let radius = aside / (1.0 - angle.cos()).max(1e-3);
    match steering {
        Steering::Pivot(_) if angle.abs() > SLEW => 0.0,
        Steering::Pivot(rate) => (*rate * radius).min((TURNING * radius).sqrt()),
        Steering::Radius(smallest) => (TURNING * radius.max(*smallest)).sqrt(),
    }
}

impl World {
    /// Decides about the way and the attacks of every vehicle without a human.
    pub(crate) fn drive_by_orders(&mut self) {
        let ids: Vec<UnitId> = self.units.iter().filter(|u| u.alive() && !u.manned && matches!(u.motion, MotionState::Vehicle(_))).map(|u| u.id).collect();
        if ids.is_empty() {
            return;
        }
        let mut ways = std::mem::take(&mut self.ways);
        for id in ids {
            let mut driver = std::mem::take(&mut self.get_mut(id).unwrap().orders.driver);
            let unit = self.get(id).unwrap();
            let mut orders = unit.orders.clone();
            let decision = self.decide_drive(unit, &mut orders, &mut driver, &mut ways);
            orders.driver = driver;
            let unit = self.get_mut(id).unwrap();
            (unit.orders, unit.drive, unit.target) = (orders, decision.drive, decision.target);
            if let (Some(state), Some(wanted)) = (&mut unit.setup, decision.set_up) {
                state.wanted = wanted;
            }
            if let Some(launcher) = decision.launch {
                self.release_from(id, launcher, decision.target).expect("the launch was found possible");
            }
        }
        ways.work(Site::of(&self.statics), self.time());
        self.ways = ways;
    }

    fn decide_drive(&self, unit: &Unit, orders: &mut Orders, driver: &mut Driver, ways: &mut Ways) -> Decision {
        let now = self.time();
        let (MotionState::Vehicle(state), Motion::Vehicle(spec)) = (&unit.motion, &unit.kind.def.motion) else { return Decision { drive: HALT, target: None, launch: None, set_up: None } };
        if driver.look == 0.0 {
            // The looks of units that appear together are spread over the time between two of them.
            driver.look = now + LOOK * unit.id.phase();
        }
        let looks = now >= driver.look || driver.passes(flat(unit.position), state.speed, spec.steering);
        if looks {
            driver.look = now + LOOK;
            if !std::mem::replace(&mut driver.awake, true) {
                driver.progress = (flat(unit.position), now);
            }
            if orders.given.positions.is_empty() {
                self.judge_fight(unit, driver);
            } else {
                driver.fight = None;
            }
        }
        if !driver.awake {
            return Decision { drive: Drive { brake: state.speed.abs() < 1.0, ..Drive::default() }, target: None, launch: None, set_up: None };
        }
        if now < unit.halts {
            driver.progress = (flat(unit.position), now);
            return Decision { drive: HALT, target: None, launch: None, set_up: None };
        }
        let target = driver.fight.as_ref().map(|f| f.contact);
        let launch = target.and_then(|t| self.launch_at(unit, t));

        let bound = driver.posted || orders.given.board.is_some() || self.awaits(unit);
        let errand = if bound { None } else { self.errand(unit, driver) };
        let stays = driver.posted || driver.fight.as_ref().is_some_and(|f| f.halted) || self.waits_set_up(unit, driver) || self.awaits(unit);
        let duty = match errand {
            None if stays => Some(Duty::Stay),
            None => self.duty(unit, spec, orders, driver),
            errand => errand,
        };
        let leg = match duty {
            Some(Duty::Go(to)) => Some(Leg { to, speed: *spec.max_speed, slack: 0.0, ends: true }),
            Some(Duty::Stay) => None,
            None => self.next_leg(unit, spec, state, orders, driver),
        };
        driver.going = leg.is_some();
        let Some(leg) = leg else {
            (driver.goal, driver.aim, driver.maneuver) = (None, None, Maneuver::Unnecessary);
            driver.progress = (flat(unit.position), now);
            // Nothing gets into a carrier that is not packed.
            if orders.given.board.is_some() && !unit.is_packed() {
                return Decision { drive: HALT, target, launch, set_up: Some(false) };
            }
            // A weapon that works while the vehicle is packed fights without delay.
            let sets_up = looks && errand.is_none() && unit.is_packed() && orders.given.board.is_none() && state.speed.abs() < CRAWL && driver.fight.as_ref().is_none_or(|f| f.folds || !f.halted) && self.can_set_up(unit);
            return Decision { drive: self.face(unit, state, spec), target, launch, set_up: sets_up.then_some(true) };
        };
        if !unit.is_packed() {
            driver.progress = (flat(unit.position), now);
            return Decision { drive: HALT, target, launch, set_up: Some(false) };
        }
        let new = driver.goal.is_none_or(|g| g.distance(leg.to) > leg.slack);
        if !new && !matches!(driver.maneuver, Maneuver::Unnecessary) {
            return Decision { drive: self.maneuver(unit, state, spec, driver, ways, &leg), target, launch, set_up: None };
        }
        if looks || new {
            driver.maneuver = Maneuver::Unnecessary;
            self.navigate(unit, state, spec, driver, ways, &leg);
            self.make_room(unit, spec, driver);
        }
        Decision { drive: self.follow(unit, state, spec, driver, &leg), target, launch, set_up: None }
    }

    /// Whether a vehicle that is set up for a fight waits there for a target that is out of reach, because packing and setting up again take longer than most of them stay away.
    fn waits_set_up(&self, unit: &Unit, driver: &mut Driver) -> bool {
        let (now, wanted) = (self.time(), unit.setup.is_some_and(|s| s.wanted));
        driver.fight.as_mut().filter(|f| f.folds && wanted).is_some_and(|f| now - *f.beyond.get_or_insert(now) < AWAY)
    }

    /// Plans moves out of a tight place toward the way ahead, and carries them out.
    fn maneuver(&self, unit: &Unit, state: &VehicleState, spec: &Vehicle, driver: &mut Driver, ways: &mut Ways, leg: &Leg) -> Drive {
        let (now, at, gait) = (self.time(), flat(unit.position), Gait::new(spec));
        match &driver.maneuver {
            Maneuver::Wanted if state.speed.abs() > 0.3 => return HALT,
            Maneuver::Wanted => {
                if driver.trouble.place.distance(at) > CLEAR {
                    driver.trouble = Trouble { place: at, ..Trouble::default() };
                }
                driver.trouble.maneuvers += 1;
                if driver.trouble.maneuvers > ATTEMPTS {
                    self.give_up(driver, ways, gait, at, leg.slack);
                    return HALT;
                }
                // Where no way has led on, the vehicle goes anywhere else, through light fences if need be, and starts again from there.
                let desperate = driver.trouble.failures >= FAILURES;
                let ends = if desperate { surrounding(at, leg.to) } else { driver.ends(at) };
                let around = self.surroundings(unit, spec, gait, [0.0; 2], desperate).0;
                let start = Pose { at, heading: state.heading };
                ways.plan(unit.id, Search::new(unit.kind.hull, spec.steering, gait, start, around.boxes(), ends, now));
                driver.maneuver = Maneuver::Searched;
                return HALT;
            }
            Maneuver::Searched => match ways.planned(unit.id, now) {
                Outcome::Pending => return HALT,
                Outcome::Nothing => {
                    self.give_up(driver, ways, gait, at, leg.slack);
                    return HALT;
                }
                Outcome::Found(stretches) => {
                    if driver.trouble.failures >= FAILURES {
                        // The way from the new place gets a chance of its own.
                        driver.trouble.failures = FAILURES - 1;
                        driver.lose_way();
                    }
                    driver.maneuver = Maneuver::Found(stretches);
                    driver.progress = (at, now);
                }
            },
            _ => {}
        }
        self.carry_out(unit, state, spec, driver)
    }

    /// Drives along the moves of a maneuver.
    fn carry_out(&self, unit: &Unit, state: &VehicleState, spec: &Vehicle, driver: &mut Driver) -> Drive {
        let (now, pose) = (self.time(), Pose { at: flat(unit.position), heading: state.heading });
        let Maneuver::Found(stretches) = &mut driver.maneuver else { return HALT };
        let count = stretches.len();
        let Some(stretch) = stretches.first_mut() else {
            // The way goes on from here, and the next look finds out how.
            (driver.maneuver, driver.aim, driver.look) = (Maneuver::Unnecessary, None, now);
            driver.detour.clear();
            driver.progress = (pose.at, now);
            return HALT;
        };
        let half_turn = if let Steering::Pivot(rate) = spec.steering { PI / *rate } else { 0.0 };
        if pose.at.distance(driver.progress.0) > 1.0 {
            driver.progress = (pose.at, now);
        } else if now - driver.progress.1 > STUCK + half_turn {
            driver.maneuver = Maneuver::Wanted;
            return HALT;
        }
        if let (Steering::Pivot(rate), 0.0) = (spec.steering, stretch.gear) {
            let a = stretch.moves.last().map_or(0.0, |(to, _)| wrap(to.heading - pose.heading));
            if a.abs() < 0.05 {
                stretches.remove(0);
                driver.progress = (pose.at, now);
            }
            return Drive { throttle: 0.0, turn: pivot(a, *rate), brake: false };
        }
        let radius = if let Steering::Radius(radius) = spec.steering { *radius } else { 1.0 };
        let (left, turn) = stretch.follow(pose, radius);
        let gear = stretch.gear;
        if stretch.astray(pose) > ASTRAY_BY {
            driver.maneuver = Maneuver::Wanted;
            return HALT;
        }
        if left < DONE || count == 1 && gear > 0.0 && left < 1.0 {
            if count == 1 || state.speed.abs() < 0.3 {
                stretches.remove(0);
                driver.progress = (pose.at, now);
            }
            return Drive { turn, ..HALT };
        }
        let turn = match spec.steering {
            // Without a curve the correction is an angle.
            Steering::Pivot(rate) => pivot(gear * turn, *rate),
            Steering::Radius(_) => turn.clamp(-1.0, 1.0),
        };
        let unset = matches!(spec.steering, Steering::Radius(_)) && state.speed.abs() < 0.3 && (turn - state.steer).abs() > PRESET;
        let next: Vec<Pose> = stretch.moves.iter().take(3).map(|(to, _)| *to).collect();
        if unset || self.is_occupied(unit, &next) {
            return Drive { throttle: 0.0, turn, brake: true };
        }
        let speed = CAREFUL.min((2.0 * SLOWING * left).sqrt());
        let throttle = if gear > 0.0 { speed / *spec.max_speed } else { -(speed / *spec.reverse_speed).min(1.0) };
        Drive { throttle, turn, brake: false }
    }

    /// Whether another vehicle has come to one of the places that a vehicle drives to next, or goes there.
    fn is_occupied(&self, unit: &Unit, next: &[Pose]) -> bool {
        const SOON: f64 = 1.0;
        let own = Block::new(&unit.kind.hull, unit.position, heading(unit.forward()));
        let others = self.units.iter().filter(|u| u.id != unit.id && u.alive() && matches!(u.motion, MotionState::Vehicle(_))).filter_map(|u| self.neighbor(unit, u, 15.0));
        let mut boxes = others.flat_map(|n| [n.block, Block { center: n.block.center + n.velocity * SOON, ..n.block }].map(|b| (b, own.gap(&b))));
        boxes.any(|(b, now)| next.iter().any(|to| Block::new(&unit.kind.hull, DVec3::new(to.at.x, 0.0, to.at.y), to.heading).gap(&b) < now.min(0.0) - 0.02))
    }

    /// Place to go to: the target of an attack, or else the next point of the route.
    fn next_leg(&self, unit: &Unit, spec: &Vehicle, state: &VehicleState, orders: &mut Orders, driver: &mut Driver) -> Option<Leg> {
        let at = flat(unit.position);
        let route = orders.given.route.as_ref().and_then(|r| self.progress.mission.routes.get(r));
        let speed = route.map_or(*spec.max_speed, |r| r.speed.min(*spec.max_speed));
        if let Some(fight) = driver.fight.as_mut().filter(|f| f.nearest.is_none()) {
            let to = flat(fight.place);
            let slack = shift(at, to);
            fight.nearest = driver.goal.filter(|g| driver.arrived && g.distance(to) <= slack).map(|_| to);
            if fight.nearest.is_none() {
                driver.strayed = true;
                return Some(Leg { to, speed, slack, ends: true });
            }
        }
        if orders.given.board.is_some() {
            return self.pickup(unit).filter(|to| to.distance(at) > PICKUP).map(|to| Leg { to, speed, slack: PICKUP, ends: true });
        }
        let route = route?;
        let place = |i: usize| route.points.get(i).map(|p| DVec2::from(p.xz()));
        if std::mem::take(&mut driver.strayed) {
            // Points that the vehicle has been led past are left out.
            while let (Some(point), Some(after)) = (place(orders.next), place(orders.next + 1))
                && at.distance(after) < point.distance(after)
            {
                orders.next += 1;
            }
        }
        let is_last = |next: usize| next + 1 >= route.points.len() && (!route.repeat || next == 0);
        let before = orders.next;
        let ends = is_last(before);
        let arrived = driver.arrived && driver.goal == place(before);
        let reach = if arrived || (ends && self.behind_others(unit, orders)) {
            f64::INFINITY
        } else if ends {
            ARRIVAL
        } else {
            PASSING + state.speed.abs()
        };
        let point = self.next_point(orders, |p| p.distance(unit.position.with_y(0.0)) < reach)?;
        Some(Leg { to: flat(point), speed, slack: 0.0, ends: is_last(orders.next) })
    }

    /// Whether a vehicle that has reached the end of the same route stands in front of one that is near the end.
    fn behind_others(&self, unit: &Unit, orders: &Orders) -> bool {
        let Some(end) = orders.given.route.as_ref().and_then(|r| self.progress.mission.routes.get(r)).and_then(|r| r.points.last()) else { return false };
        let left = |u: &Unit| flat(u.position).distance(DVec2::from(end.xz()));
        let own = left(unit);
        let reach = 2.0 * unit.kind.hull.reach() + GAP + CLOSE;
        let arrived = |o: &Unit| o.alive() && o.side == unit.side && o.orders.given.route == orders.given.route && !o.orders.driver.going && matches!(o.motion, MotionState::Vehicle(_));
        own < CROWD && self.units.iter().any(|o| o.id != unit.id && o.position.distance(unit.position) < reach && arrived(o) && left(o) < own && o.orders.driver.fight.is_none())
    }

    /// Finds the nearest ordered target, and decides whether to halt and shoot at it.
    fn judge_fight(&self, unit: &Unit, driver: &mut Driver) {
        let now = self.time();
        let distance = |c: &Contact| c.at(now).distance(unit.position);
        // Weapons deal with aircraft from wherever the vehicle is.
        let on_ground = |c: &&Contact| matches!(c.class, Class::Vehicle | Class::Ship | Class::Submarine | Class::Structure);
        // A target in sight goes before one that is only remembered. Where a remembered one is not found, it is no longer there.
        let old = |c: &Contact| !c.is_fresh(now, STALE);
        let prey = self.attackable(unit).filter(on_ground).filter(|c| !old(c) || distance(c) >= SEARCHED).filter_map(|c| Some((c, self.longest_weapon(unit, c.class)?)));
        let prey = prey.min_by(|a, b| old(a.0).cmp(&old(b.0)).then(distance(a.0).total_cmp(&distance(b.0))));
        let Some((contact, (weapon, range))) = prey else {
            driver.fight.take_if(|f| {
                f.halted = false;
                f.beyond.is_some_and(|t| now - t >= AWAY) || now > f.until || unit.senses.lost.contains(&f.target) || f.place.distance(unit.position) < SEARCHED || !launchers_left(unit)
            });
            return;
        };
        let place = contact.at(now);
        let (since, halted, nearest, beyond) = driver.fight.as_ref().filter(|f| f.target == contact.unit).map_or((None, false, None, None), |f| (f.since, f.halted, f.nearest, f.beyond));
        let folds = unit.unfolds(weapon);
        // A target that has moved may be within reach again.
        let nearest = nearest.filter(|p| p.distance(flat(place)) <= shift(flat(unit.position), flat(place)));
        // Setting up elsewhere takes longer than patience lasts.
        let share = if folds { FIRING } else { (FIRING - IMPATIENCE * since.map_or(0.0, |t| now - t)).max(NEAREST) };
        let near = (range[0] + share * (range[1] - range[0])) * if halted { TOLERANCE } else { 1.0 };
        // Fire in a high arc goes on for a while at a place that nobody sees.
        let lobs = matches!(&unit.kind.equipment[weapon].spec, Component::Launcher(l) if l.lob.is_some());
        let known = if lobs { now - contact.seen < SEARCH } else { !old(contact) };
        let halted = distance(contact) < near && known && self.can_hit(unit, weapon, contact.id);
        driver.fight = Some(Fight { contact: contact.id, target: contact.unit, place, until: now + SEARCH, since: since.or(halted.then_some(now)), halted, nearest, folds, beyond: beyond.filter(|_| !halted) });
    }

    /// Loaded weapon against a class that shoots the farthest, with its range. Guns need a fire control.
    fn longest_weapon(&self, unit: &Unit, class: Class) -> Option<(usize, [f64; 2])> {
        let controlled = |name: &str| unit.kind.equipment.iter().zip(&unit.equipment).any(|(e, s)| s.active() && matches!(&e.spec, Component::FireControl(f) if f.weapons.iter().any(|w| w == name)));
        let loaded = unit.kind.equipment.iter().enumerate().filter(|(i, _)| unit.equipment[*i].active() && unit.equipment[*i].count > 0);
        let ranges = loaded.filter_map(|(i, e)| match &e.spec {
            Component::Launcher(l) if suits(l, class) => Some((i, [*l.range[0], *l.range[1]])),
            Component::Gun(g) if controlled(&e.name) => Some((i, [0.0, *g.range])),
            _ => None,
        });
        ranges.max_by(|a, b| a.1[1].total_cmp(&b.1[1]).then(b.0.cmp(&a.0)))
    }

    /// Launcher without fire control that can release at a contact now.
    fn launch_at(&self, unit: &Unit, contact: ContactId) -> Option<usize> {
        let contact = self.contact(unit, contact).filter(|c| c.is_fresh(self.time(), STALE))?;
        let controlled = |i: usize| unit.kind.equipment.iter().any(|e| matches!(&e.spec, Component::FireControl(f) if f.weapons.contains(&unit.kind.equipment[i].name)));
        let mut free = launchers(unit).map(|(i, _)| i).filter(|i| !controlled(*i) && self.open(unit, *i, contact.id) && self.reaches(unit, *i, contact) && self.can_release(unit, *i, Some(contact.id)).is_ok());
        free.next().filter(|_| self.in_flight(unit.id, contact.id) < SALVO)
    }

    /// Stands still. Vehicles on tracks turn their front toward the nearest enemy on the ground.
    fn face(&self, unit: &Unit, state: &VehicleState, spec: &Vehicle) -> Drive {
        let now = self.time();
        let Steering::Pivot(rate) = spec.steering else { return HALT };
        let distance = |c: &&Contact| c.at(now).distance(unit.position);
        let dangers = self.known(unit.id).iter().filter(|c| c.hostile && matches!(c.class, Class::Vehicle | Class::Ship | Class::Submarine) && distance(c) < ALERT);
        let toward = dangers.min_by(|a, b| distance(a).total_cmp(&distance(b))).map(|c| angle(state, flat(c.at(now) - unit.position)));
        match toward {
            Some(a) if a.abs() > FRONT && state.speed.abs() < 1.0 => Drive { throttle: 0.0, turn: pivot(a, *rate), brake: false },
            _ => HALT,
        }
    }

    /// Boxes that a vehicle has to go around, and whether vehicles are among them that may drive away. Trees are only avoided on wheels.
    ///
    /// Everything within this short distance that cannot drive away is in plain view of the driver: things of the map, buildings, wrecks and parked aircraft of any side. Vehicles count after they have stood for a time, which may be longer for those that wait to go on. Things that wheels can break are left out for a ruthless driver.
    fn surroundings(&self, unit: &Unit, spec: &Vehicle, gait: Gait, patience: [f64; 2], ruthless: bool) -> (Surroundings, bool) {
        let at = flat(unit.position);
        let (mut boxes, mut crowded) = (vec![], false);
        for other in self.units.iter().filter(|u| u.id != unit.id) {
            let block = match &other.motion {
                MotionState::Vehicle(s) if other.alive() => {
                    if s.idle <= patience[usize::from(!other.manned && other.side == unit.side && other.orders.driver.going)] {
                        continue;
                    }
                    let block = self.neighbor(unit, other, NOTICE).map(|n| n.block);
                    crowded |= block.is_some();
                    block
                }
                _ if flat(other.position).distance(at) < NOTICE + other.kind.hull.reach() => Block::of(other),
                _ => None,
            };
            boxes.extend(block.map(|b| (b, f64::INFINITY)));
        }
        if matches!(spec.steering, Steering::Radius(_)) {
            let standing = self.terrain.trees_near(at.x, at.y, TREES).filter(|t| self.felled.get(t.id).is_none());
            boxes.extend(standing.map(|t| (trunk(&t), gait.width)));
        }
        let things = self.statics.near(at, NOTICE).into_iter().filter(|t| self.statics.prop(*t).is_some_and(|p| gait.avoids(p) && !(ruthless && breaking(spec.steering, CAREFUL, p).is_some())));
        boxes.extend(things.flat_map(|t| self.statics.obstacles(t)).map(|b| (*b, f64::INFINITY)));
        (Surroundings::new(boxes, at), crowded)
    }

    /// What a driver knows about another vehicle within a distance. An enemy is where the contact of the unit expects it, and none without a contact.
    fn neighbor(&self, unit: &Unit, other: &Unit, within: f64) -> Option<Neighbor> {
        let near = |place: DVec3| flat(place - unit.position).length() < within + other.kind.hull.reach();
        if !self.hostile(unit.side, other.side) {
            let block = if near(other.position) { Block::of(other)? } else { return None };
            return Some(Neighbor { block, velocity: flat(other.velocity) });
        }
        let contact = self.known(unit.id).iter().find(|c| c.unit == other.id)?;
        let (place, velocity) = (contact.at(self.time()), flat(contact.velocity_at(self.time())));
        if !near(place) {
            return None;
        }
        // The front of a contact is only known from its movement, so that one at rest takes room to all sides.
        let hull = other.kind.hull;
        let half = (hull.high - hull.low) / 2.0;
        let half = if velocity.length() > 1.0 { DVec2::new(half.x, half.z) } else { DVec2::splat(half.x.max(half.z)) };
        let block = Block { center: flat(place), ahead: velocity.normalize_or(DVec2::NEG_Y), half, height: [place.y + hull.low.y, place.y + hull.high.y] };
        Some(Neighbor { block, velocity })
    }

    /// Chooses the place to drive to in a straight line on the way to the goal.
    fn navigate(&self, unit: &Unit, state: &VehicleState, spec: &Vehicle, driver: &mut Driver, ways: &mut Ways, leg: &Leg) {
        let (now, at, gait) = (self.time(), flat(unit.position), Gait::new(spec));
        let new = driver.goal.is_none_or(|g| g.distance(leg.to) > leg.slack);
        if new {
            (driver.goal, driver.arrived, driver.trouble, driver.asked, driver.current) = (Some(leg.to), false, Trouble { place: at, ..Trouble::default() }, None, false);
            driver.lead.clear();
            if !driver.on_road {
                driver.lose_way();
            }
        }
        let goal = driver.goal.unwrap();
        let (around, crowded) = self.surroundings(unit, spec, gait, PATIENCE, false);
        let open = |p: &DVec2| around.free(at, *p, gait.room) && gait.passes(&self.terrain, at, *p);
        let far = |p: DVec2| p.distance(at) > AIM.max(2.0 * state.speed.abs());
        // The present aim has been chosen with more room than the vehicle needs, and the ground in front of it has been checked.
        let holds = |p: DVec2| around.free(at, p, gait.width);
        // The ground of a lead is known to be bad, so that only its points count.
        if let Some(i) = driver.lead.iter().rposition(|p| p.distance(at) < ARRIVAL) {
            driver.lead.drain(..=i);
        }
        if let Some(p) = driver.lead.first() {
            driver.aim = Some(*p);
            return;
        }
        if !new && !driver.on_road && driver.aim.is_some_and(|aim| (aim == goal || far(aim)) && holds(aim)) {
            return;
        }
        // Between two places on roads the way along them is better than the direct one.
        let layout = self.terrain.layout();
        let by_road = [at, goal].iter().all(|p| layout.road_at(*p, 0.0).is_some());
        if goal.distance(at) < DIRECT && !by_road && open(&goal) && !gait.crosses_water(&self.terrain, at, goal) {
            driver.detour.clear();
            (driver.aim, driver.on_road) = (Some(goal), false);
            return;
        }
        if driver.passes(at, state.speed, spec.steering) && (driver.detour[0].distance(at) < CLOSE || driver.detour.get(1).is_some_and(|p| holds(*p))) {
            driver.detour.remove(0);
        }
        if let Some(i) = driver.detour.iter().rposition(&open) {
            driver.detour.drain(..i);
        }
        if let Some(p) = driver.detour.first().filter(|p| holds(**p) && (driver.detour.len() > 1 || p.distance(at) > ARRIVAL)) {
            driver.aim = Some(*p);
            return;
        }
        driver.detour.clear();
        if driver.way.is_empty() || !driver.current {
            match ways.ask(Site::of(&self.statics), gait, unit.id, at, goal, leg.slack, now) {
                // On a road the vehicle goes on as long as it lasts.
                Answer::Pending if driver.on_road && driver.way.last().is_some_and(|k| k.at.distance(at) > ARRIVAL) => {}
                // The vehicle goes on for a moment, because most answers come soon, and then sets out toward the goal as far as the ground allows.
                Answer::Pending => {
                    driver.on_road = false;
                    let since = *driver.asked.get_or_insert(now);
                    if now - since > PONDERING && driver.aim.is_none_or(|a| a.distance(at) < AIM) {
                        let toward = (goal - at).normalize_or_zero() * AIM * 2.0;
                        driver.aim = ASTRAY.iter().map(|turn| at + DVec2::from_angle(*turn).rotate(toward)).find(|p| around.free(at, *p, gait.room) && gait.careful().passes(&self.terrain, at, *p));
                    }
                    return;
                }
                Answer::Never => {
                    (driver.arrived, driver.aim, driver.on_road) = (true, None, false);
                    return;
                }
                Answer::Trapped => {
                    (driver.aim, driver.look, driver.on_road) = (None, now + PATIENCE[1], false);
                    return;
                }
                Answer::Way { lead, way } => {
                    (driver.lead, driver.way, driver.asked, driver.current) = (lead, way, None, true);
                    if let Some(p) = driver.lead.first() {
                        (driver.aim, driver.on_road) = (Some(*p), false);
                        return;
                    }
                }
            }
        }
        let nearest = driver.way.iter().take(2 * OUTLOOK).enumerate().min_by(|a, b| a.1.at.distance(at).total_cmp(&b.1.at.distance(at))).map_or(0, |(i, _)| i);
        // On a road, the piece on which the vehicle is may begin before the nearest point.
        let between = nearest.checked_sub(1).filter(|i| driver.way[*i].paved && aside(at, driver.way[*i].at, driver.way[nearest].at) < driver.way[nearest].at.distance(at));
        driver.way.drain(..between.unwrap_or(nearest));
        let end = driver.way[driver.way.len() - 1].at;
        if driver.current && end.distance(at) < ARRIVAL {
            driver.arrived = true;
        }
        driver.on_road = self.road_is_free(driver, &around, gait, at, state.speed);
        if driver.on_road {
            driver.follow_road(at, state.speed);
            return;
        }
        // Lines do not cut the bends of a road.
        let cuts = |i: usize| driver.way[1..i].iter().any(|k| k.paved && aside(k.at, at, driver.way[i].at) > SHORTCUT);
        let next: Vec<DVec2> = (1..driver.way.len().min(OUTLOOK + 1)).take_while(|i| *i == 1 || !cuts(*i)).map(|i| driver.way[i].at).collect();
        // Shortcuts keep the reserve that the way has on slopes, as long as the vehicle is not already on worse ground.
        let easy = |p: &&DVec2| gait.careful().passes(&self.terrain, at, **p) && open(p) && !gait.crosses_water(&self.terrain, at, **p);
        if let Some(p) = next.iter().rfind(easy).or_else(|| next.iter().rfind(|p| open(p))) {
            driver.aim = Some(*p);
            return;
        }
        // Behind an obstacle, any point of the way that is near enough will do. Those of roads lie closer together.
        let count = if driver.way[0].paved { 2 * OUTLOOK } else { OUTLOOK };
        let next: Vec<DVec2> = driver.way.iter().skip(1).take(count).map(|k| k.at).collect();
        let near = |p: &&DVec2| p.distance(at) < WINDOW;
        let to = next.iter().rfind(|p| near(p) && around.holds(**p, gait.room + CLOSE)).or(next.iter().rfind(near)).copied().unwrap_or(end);
        let Some((mut way, reached)) = ways.detour(&self.terrain, gait, &around, [at, to]) else {
            // The next tick has room for it.
            driver.look = now;
            return;
        };
        // A way that does not come nearer to its end is none, and a long way back is left to the search for ways, which remembers why.
        let length: f64 = [at].iter().chain(&way).zip(&way).map(|(a, b)| a.distance(*b)).sum();
        let short = way.last().is_some_and(|p| length < BYPASS[0] * p.distance(at) + BYPASS[1]);
        if short && (reached || way.last().is_some_and(|p| p.distance(to) + ARRIVAL < at.distance(to))) {
            let first = way.iter().rposition(open).unwrap_or(0);
            way.drain(..first);
            driver.aim = way.first().copied();
            driver.detour = way;
        } else if crowded && goal.distance(at) > ENOUGH {
            // Other vehicles in the way will move on, or else the own one looks for a way past them.
            driver.waiting.get_or_insert(now);
            (driver.aim, driver.look) = (None, now + PATIENCE[0]);
            if driver.is_impatient(unit.id, now) {
                (driver.waiting, driver.maneuver) = (None, Maneuver::Wanted);
            }
        } else {
            (driver.aim, driver.maneuver) = (None, Maneuver::Wanted);
        }
    }

    /// Whether a vehicle is on the road at the beginning of its way, and nothing stands on the next part of it.
    fn road_is_free(&self, driver: &Driver, around: &Surroundings, gait: Gait, at: DVec2, speed: f64) -> bool {
        let [a, b, ..] = driver.way[..] else { return false };
        if !(a.paved && b.paved) || aside(at, a.at, b.at) > OFF_LINE {
            return false;
        }
        let reach = AIM.max(2.0 * speed.abs());
        let ahead: Vec<DVec2> = driver.way.iter().skip(1).take_while(|k| k.paved).map(|k| k.at).collect();
        let (mut from, mut way) = (at, 0.0);
        for to in ahead {
            let length = from.distance(to);
            let to = from.lerp(to, ((reach - way) / length.max(1e-9)).min(1.0));
            if !around.free(from, to, gait.width - LANE) {
                return false;
            }
            way += length;
            if way >= reach {
                break;
            }
            from = to;
        }
        true
    }

    /// Ends the attempts to get through a place: another way leads around it, but near the goal the vehicle leaves it at that.
    fn give_up(&self, driver: &mut Driver, ways: &mut Ways, gait: Gait, at: DVec2, slack: f64) {
        let goal = driver.goal.unwrap_or(at);
        if !driver.lead.is_empty() {
            // Another place may offer another way out of bad ground.
            driver.lead.clear();
        } else if goal.distance(at) < ENOUGH {
            driver.arrived = true;
        } else {
            let place = driver.ends(at).iter().map(|p| p.at).find(|p| p.distance(at) > BARRIER).unwrap_or(goal);
            ways.bar(gait, goal, slack, [at, place], self.time());
        }
        driver.lose_way();
        (driver.trouble.maneuvers, driver.trouble.failures) = (0, driver.trouble.failures + 1);
        // Who has tried everything waits before the next round.
        let pause = if driver.trouble.failures > FAILURES { PATIENCE[1] } else { 0.0 };
        (driver.aim, driver.maneuver, driver.look) = (None, Maneuver::Unnecessary, self.time() + pause);
    }

    /// Keeps to the right of a vehicle that comes the other way.
    fn make_room(&self, unit: &Unit, spec: &Vehicle, driver: &mut Driver) {
        const FAR: f64 = 80.0;
        driver.aside = 0.0;
        let Some(aim) = driver.aim else { return };
        let (at, gait) = (flat(unit.position), Gait::new(spec));
        let direction = (aim - at).normalize_or_zero();
        let right = right_of(direction);
        for other in self.units.iter().filter(|u| u.id != unit.id && u.alive() && matches!(u.motion, MotionState::Vehicle(_))) {
            let Some(neighbor) = self.neighbor(unit, other, FAR) else { continue };
            // On a road both already keep to their sides of it.
            let (offset, needed) = (neighbor.block.center - at, gait.width + other.kind.hull.high.x + if driver.on_road { 0.0 } else { CLOSE });
            let (beside, along) = (offset.dot(right), offset.dot(direction));
            if along > 0.0 && neighbor.velocity.dot(direction) < -1.0 && beside.abs() < needed {
                driver.aside = driver.aside.max(needed + beside.min(0.0));
            }
        }
        let place = at + direction * AIM + right * driver.aside;
        if driver.aside > 0.0 && !(self.surroundings(unit, spec, gait, PATIENCE, false).0.free(at, place, gait.width) && gait.passes(&self.terrain, at, place)) {
            driver.aside = 0.0;
        }
    }

    /// Highest speed that keeps the distance to the vehicles that a move in a direction would touch. An impatient driver goes up to them.
    fn headway(&self, unit: &Unit, spec: &Vehicle, direction: DVec2, impatient: bool) -> f64 {
        let at = flat(unit.position);
        let mut most = *spec.max_speed;
        let reach = most * most / (2.0 * STOPPING) + 4.0 * GAP;
        for other in self.units.iter().filter(|u| u.id != unit.id && u.alive() && matches!(u.motion, MotionState::Vehicle(_))) {
            let Some(Neighbor { block, velocity }) = self.neighbor(unit, other, reach) else { continue };
            let offset = block.center - at;
            let along = offset.dot(direction);
            if along <= 0.0 || along > reach {
                continue;
            }
            let gap = along - *spec.length / 2.0 - block.extent(direction);
            // The space at the side shrinks to nothing next to the vehicle, because one that stands beside it is not touched by a move ahead.
            let aside = 0.5 * (gap / GAP).clamp(0.0, 1.0) - 0.05;
            if offset.dot(right_of(direction)).abs() > *spec.width / 2.0 + block.extent(right_of(direction)) + aside {
                continue;
            }
            let its = velocity.dot(direction);
            // Where ways cross, the unit that appeared first goes first.
            if velocity.length() > 1.0 && its < 0.5 * velocity.length() && unit.id < other.id {
                continue;
            }
            let keeps = if impatient {
                0.0
            } else if other.side == unit.side && other.orders.driver.going && !other.manned {
                GAP
            } else {
                CLOSE
            };
            let its = its.max(0.0);
            let room = gap - keeps - HEADWAY * its;
            most = most.min(if room > 0.0 { (its * its + 2.0 * STOPPING * room).sqrt().min(its + 0.5 * room) } else { (its + 0.5 * room).max(0.0) });
        }
        most
    }

    /// Steers toward the aim, keeps the distance to others and backs off when nothing moves.
    fn follow(&self, unit: &Unit, state: &VehicleState, spec: &Vehicle, driver: &mut Driver, leg: &Leg) -> Drive {
        let (now, at) = (self.time(), flat(unit.position));
        let bends = if driver.on_road { driver.follow_road(at, state.speed) } else { f64::INFINITY };
        let Some(aim) = driver.aim else {
            driver.progress = (at, now);
            return HALT;
        };
        let line = aim - at;
        let direction = line.normalize_or_zero();
        let a = angle(state, if driver.aside > 0.0 { direction * AIM.min(line.length()) + right_of(direction) * driver.aside } else { line });
        let impatient = driver.is_impatient(unit.id, now);
        if !driver.lead.is_empty() && a.abs() > FRAC_PI_2 {
            // On ground that is too steep to turn, the vehicle rolls backward to where it came from.
            let behind = wrap(a - PI);
            let turn = match spec.steering {
                Steering::Pivot(rate) => pivot(behind, *rate),
                Steering::Radius(radius) => -(2.0 * behind.sin() / line.length().max(ARRIVAL) * *radius).clamp(-1.0, 1.0),
            };
            self.count_progress(driver, at, false, impatient, 0.0);
            return Drive { throttle: -(CREEP / *spec.reverse_speed).min(1.0), turn, brake: false };
        }

        let mut speed = leg.speed.min(bends).min(self.headway(unit, spec, direction, impatient));
        if !driver.lead.is_empty() {
            speed = speed.min(CREEP);
        }
        let waits = speed < 0.5;
        if leg.ends && Some(aim) == driver.goal {
            speed = speed.min((2.0 * STOPPING * (line.length() - ARRIVAL / 2.0).max(0.0)).sqrt() + 1.0);
        }
        speed = speed.min(if driver.detour.is_empty() { swing(spec.steering, a, SWERVE[0]) } else { swing(spec.steering, a, SWERVE[1]) });
        if let [first, second, ..] = driver.detour[..] {
            // The vehicle slows down before the next corner.
            let corner = swing(spec.steering, (first - at).angle_to(second - first), SWERVE[1]).max(1.0);
            speed = speed.min((corner * corner + 2.0 * STOPPING * (line.length() - CLOSE).max(0.0)).sqrt());
        }
        let turn = match spec.steering {
            Steering::Pivot(rate) => pivot(a, *rate),
            Steering::Radius(radius) => {
                let center = at + right_of(ahead(state.heading)) * a.signum() * *radius;
                // A place within the turning circle or behind the vehicle is not reached by steering alone.
                if (aim.distance(center) < 0.95 * *radius && a.abs() > 0.3 || a.abs() > BEHIND) && !waits {
                    driver.maneuver = Maneuver::Wanted;
                    return HALT;
                }
                let way = line.length().min((1.2 * state.speed.abs()).max(ARRIVAL));
                if a.abs() > FRAC_PI_2 { a.signum() } else { (2.0 * a.sin() / way * *radius).clamp(-1.0, 1.0) }
            }
        };

        let half_turn = if let Steering::Pivot(rate) = spec.steering { PI / *rate } else { 0.0 };
        self.count_progress(driver, at, waits, impatient, half_turn);
        let brake = state.speed > speed + COASTING || waits && a.abs() < FRONT;
        Drive { throttle: (speed / *spec.max_speed).min(1.0), turn, brake }
    }

    /// Lets a vehicle that does not move try a maneuver: soon if nothing keeps it, and after its patience if it waits for others.
    fn count_progress(&self, driver: &mut Driver, at: DVec2, waits: bool, impatient: bool, half_turn: f64) {
        let now = self.time();
        if at.distance(driver.progress.0) > 2.0 {
            (driver.progress, driver.waiting) = ((at, now), None);
        } else if waits && !impatient {
            driver.waiting.get_or_insert(now);
            driver.progress.1 = now;
        } else if now - driver.progress.1 > STUCK + half_turn {
            (driver.maneuver, driver.progress, driver.waiting) = (Maneuver::Wanted, (at, now), None);
        }
    }
}

/// Whether a unit has anything left to shoot with.
fn launchers_left(unit: &Unit) -> bool {
    unit.kind.equipment.iter().zip(&unit.equipment).any(|(e, s)| s.active() && s.count > 0 && matches!(e.spec, Component::Launcher(_) | Component::Gun(_)))
}
