//! Automatic pilots and captains, and the orders that automatic drivers share with them: they follow routes and carry out attacks with the same controls and launches that a human has.

use crate::air::{self, GRAVITY};
use crate::aircraft::Aircraft;
use crate::evasion::Alarm;
use crate::flight::{Controls, State};
use crate::picture::{Contact, ContactId, Threat};
use crate::ship::{heading, wrap};
use crate::statics::Statics;
use crate::unit::{MotionState, Unit, UnitId};
use crate::vehicle::driver::Driver;
use crate::weapons::suits;
use crate::world::World;
use glam::{DQuat, DVec3};
use kazakiri_data::unit::component::{Launcher, RadarRole};
use kazakiri_data::unit::motion::Ship;
use kazakiri_data::unit::{Class, Component, Motion};
use kazakiri_terrain::Terrain;

/// Height above the ground at which a takeoff is over.
const TAKEOFF_HEIGHT: f64 = 120.0;
/// Altitude of aircraft whose route states none.
const CRUISE: f64 = 1000.0;
/// Altitude below the horizon of radars, for attacks and for escapes from missiles.
const LOW: f64 = 45.0;
/// Altitude for a look at a target that has dropped out of sight.
const PEEK: f64 = 300.0;
/// Distance to the ground that is kept on a route and in low flight.
const ROUTE_CLEARANCE: f64 = 150.0;
const LOW_CLEARANCE: f64 = 45.0;
/// Distance that is kept to the tops of houses, chimneys and masts.
const ROOF_CLEARANCE: f64 = 25.0;
/// Slopes of descents on a route and in a hurry.
const DIVE: f64 = 0.2;
const STEEP_DIVE: f64 = 0.6;
/// Speed of attacks and escapes relative to that of sound.
const ATTACK_MACH: f64 = 0.85;
/// Speed during launches, which is lower than that of the missiles so that they fly apart from each other.
const LAUNCH_MACH: f64 = 0.62;
/// Largest angle by which the autopilot is led around at once. Hard turns are for evasions, because they throw the aircraft up into view.
const GENTLE: f64 = 0.2;
const HARD: f64 = 3.2;
/// Time that a pilot keeps evading after the last warning.
const CALM_AFTER: f64 = 6.0;
/// Time between two releases of chaff while a missile looks for the aircraft with its own radar, and while only a fire radar does.
const CHAFF_INTERVAL: f64 = 1.5;
const CHAFF_RESERVE: f64 = 6.0;
/// Angle between the nose and the seeker of a missile: just past abeam, which hides the closing speed and opens the distance.
const BEAM: f64 = 1.75;
/// Shortest time of flight away from a target after the last launch.
const ESCAPE: f64 = 40.0;
/// Distance from the target at which an escape turns into waiting.
const SAFE_DISTANCE: f64 = 70_000.0;
/// Radius of the circle on which aircraft wait.
const WAITING_RADIUS: f64 = 4000.0;
/// Age of a measurement that is too old for a launch.
const STALE: f64 = 8.0;
/// Largest angle between the nose and the target at a launch.
const LAUNCH_ANGLE: f64 = 0.25;
/// Missiles that a ship sends at a target before the result is known.
const SHIP_SALVO: usize = 2;
/// Part of the way from the shortest to the longest range at which weapons are used.
const LAUNCH_SHARE: f64 = 0.75;
/// Speed of a ship that circles a target, as a share of the highest.
const CIRCLING: f64 = 0.7;
/// Radius of the circle on which a ship searches a lost target, in turning radii.
const SEARCH_CIRCLE: f64 = 2.5;

/// Orders of a unit that no human controls, and how far they are carried out.
#[derive(Clone, Debug, Default)]
pub struct Orders {
    pub given: kazakiri_data::mission::Orders,
    /// Index of the next point of the route.
    pub next: usize,
    phase: Phase,
    /// Place around which an aircraft without a destination waits.
    waiting: Option<DVec3>,
    /// Time from which chaff may be released again.
    chaff: f64,
    /// The unit that a ship hunts, with the place where it was last seen.
    sought: Option<(UnitId, DVec3)>,
    /// Attack on a ship by missiles.
    alarm: Alarm,
    /// Progress of the driver of a vehicle.
    pub(crate) driver: Driver,
}

#[derive(Clone, Debug, Default, PartialEq)]
enum Phase {
    #[default]
    Follow,
    /// Rolls and climbs straight ahead.
    Takeoff { heading: f64 },
    /// Flies toward a target and launches the given number of missiles.
    Attack { target: ContactId, launches: u32 },
    /// Flies away from the place of a target until the result of the attack is known.
    Escape { from: DVec3, until: f64 },
    /// Runs from a fire radar, or crosses the line of sight of a missile that is near.
    Evade { threat: DVec3, near: bool, until: f64 },
}

impl Orders {
    pub fn new(given: kazakiri_data::mission::Orders) -> Orders {
        Orders { given, ..Orders::default() }
    }
}

/// Where an aircraft shall fly.
struct Leg {
    /// Horizontal direction.
    direction: DVec3,
    altitude: f64,
    speed: f64,
    clearance: f64,
    /// Steepest slope of a descent.
    dive: f64,
    /// Largest angle between the present path and the direction given to the autopilot.
    turn: f64,
}

/// Everything that a pilot does in one moment.
struct Decision {
    controls: Controls,
    orders: Orders,
    target: Option<ContactId>,
    launches: Vec<usize>,
    /// Position of the switch of jammers.
    jam: bool,
}

/// Slope that leads over the terrain and the things on it along a direction, or a very steep descent when nothing is in the way.
fn slope_over(terrain: &Terrain, statics: &Statics, from: DVec3, direction: DVec3, speed: f64, clearance: f64) -> f64 {
    /// Short enough to notice the tops of narrow ridges.
    const STRIDE: f64 = 40.0;
    let steps = (speed * 32.0 / STRIDE) as usize;
    (1..=steps).fold(-1.0f64, |slope, i| {
        let way = i as f64 * STRIDE;
        let p = from + direction * way;
        let rise = (terrain.surface(p.x, p.z) + clearance).max(statics.roof(p.x, p.z) + ROOF_CLEARANCE) - from.y;
        // Lower ground matters only when it is near, because there is time to level off above the rest.
        if rise < 0.0 && way > speed * 4.0 { slope } else { slope.max(rise / way.max(speed * 2.5)) }
    })
}

/// Lever that gives the thrust for an acceleration along the present path.
fn lever(craft: &Aircraft, state: &State, acceleration: f64) -> f64 {
    let flow = state.flow();
    let mass = state.mass(craft);
    let drag = craft.drag(flow.alpha, flow.beta, flow.mach, state.flaps, state.gear, 0.0) * flow.pressure * craft.spec.wing.area;
    let need = drag + mass * (GRAVITY * state.velocity.y / flow.speed.max(1.0) + acceleration);
    let (dry, wet) = (craft.thrust(1.0, 0.0, flow.mach, flow.density), craft.thrust(1.0, 1.0, flow.mach, flow.density));
    if need <= dry { (need / dry).max(0.0) } else { 1.0 + 0.1 * ((need - dry) / (wet - dry).max(1.0)).min(1.0) }
}

/// Sets the autopilot for a leg while keeping clear of the ground.
fn navigate(craft: &Aircraft, state: &State, terrain: &Terrain, statics: &Statics, leg: &Leg, controls: &mut Controls) {
    let v = state.velocity.length().max(50.0);
    let path = state.velocity.with_y(0.0).normalize_or(leg.direction);
    // Turns sweep over the ground between the present and the wanted direction.
    let middle = (path + leg.direction).normalize_or(path);
    let over = [path, middle, leg.direction].iter().map(|d| slope_over(terrain, statics, state.position, *d, v, leg.clearance)).fold(-1.0, f64::max);
    // Lost altitude is regained more quickly than excess is given up.
    let rise = leg.altitude - state.position.y;
    let slope = (rise / (v * if rise > 0.0 { 1.2 } else { 3.5 })).clamp(-leg.dive, 0.25).max(over).min(0.7);
    let turn = wrap(heading(leg.direction) - heading(path)).clamp(-leg.turn, leg.turn);
    controls.aim = Some((DQuat::from_rotation_y(-turn) * path + DVec3::Y * slope).normalize());
    controls.lever = lever(craft, state, ((leg.speed - v) * 0.3).clamp(-4.0, 4.0));
    (controls.gear, controls.flaps, controls.brake) = (false, false, v > leg.speed + 30.0);
}

/// Direction that leads onto a circle around a point and follows it clockwise.
fn circle(position: DVec3, center: DVec3, radius: f64) -> DVec3 {
    let out = (position - center).with_y(0.0);
    let outward = out.normalize_or(DVec3::X);
    let tangent = DVec3::new(-outward.z, 0.0, outward.x);
    (tangent + outward * ((radius - out.length()) / radius * 2.0).clamp(-3.0, 3.0)).normalize()
}

pub(crate) fn launchers(unit: &Unit) -> impl Iterator<Item = (usize, &Launcher)> {
    unit.kind.equipment.iter().enumerate().filter(|(i, _)| unit.equipment[*i].active() && unit.equipment[*i].count > 0).filter_map(|(i, e)| if let Component::Launcher(l) = &e.spec { Some((i, l)) } else { None })
}

impl World {
    /// Decides about course, speed and attacks of every unit without a human.
    pub(crate) fn steer(&mut self) {
        let ids: Vec<UnitId> = self.units.iter().filter(|u| u.alive() && !u.manned).map(|u| u.id).collect();
        for id in ids {
            match self.get(id).unwrap().motion {
                MotionState::Aircraft(_) => {
                    let threats = self.threats(id);
                    self.fly(id, &threats);
                }
                MotionState::Ship(_) => self.sail(id),
                _ => {}
            }
        }
        self.drive_by_orders();
    }

    /// Targets of the orders to attack that have appeared and that the unit has not seen perish.
    fn assigned<'a>(&'a self, unit: &'a Unit) -> impl Iterator<Item = UnitId> + 'a {
        unit.orders.given.attack.iter().filter_map(|name| self.progress.appeared.get(name).copied()).filter(|id| !unit.senses.lost.contains(id))
    }

    /// Those of them that the unit knows a place of.
    pub(crate) fn attackable<'a>(&'a self, unit: &'a Unit) -> impl Iterator<Item = &'a Contact> {
        self.assigned(unit).filter_map(|id| self.known(unit.id).iter().find(|c| c.unit == id))
    }

    /// Moves the index of the route on at its points. Returns the point to go to, or `None` behind the last one.
    pub(crate) fn next_point(&self, unit: &Unit, orders: &mut Orders, reach: f64) -> Option<DVec3> {
        let route = self.progress.mission.routes.get(orders.given.route.as_ref()?)?;
        let place = |i: usize| {
            let (x, z) = route.points[i].xz();
            DVec3::new(x, 0.0, z)
        };
        if orders.next < route.points.len() && place(orders.next).distance(unit.position.with_y(0.0)) < reach {
            orders.next += 1;
        }
        if orders.next >= route.points.len() && route.repeat {
            orders.next = 0;
        }
        (orders.next < route.points.len()).then(|| place(orders.next))
    }

    /// Flies an aircraft for one moment.
    pub(crate) fn fly(&mut self, id: UnitId, threats: &[Threat]) {
        let decision = self.decide_flight(self.get(id).unwrap(), threats);
        let unit = self.get_mut(id).unwrap();
        let kind = unit.kind.clone();
        for (i, (state, e)) in unit.equipment.iter_mut().zip(&kind.equipment).enumerate() {
            // Without a threat a jammer returns to its state in the orders or in the definition. Those that the logic switches are left alone.
            if let Component::Jammer(j) = &e.spec
                && !kind.program.switches(i)
            {
                state.on = decision.jam || decision.orders.given.switches.get(&e.name).copied().unwrap_or(j.on);
            }
        }
        (unit.controls, unit.orders, unit.target) = (decision.controls, decision.orders, decision.target);
        for launcher in decision.launches {
            let released = self.launch(id, launcher).ok().and_then(|m| self.get(m)).is_some_and(|m| m.class() != Class::Decoy);
            if let Phase::Attack { launches, .. } = &mut self.get_mut(id).unwrap().orders.phase
                && released
            {
                *launches = launches.saturating_sub(1);
            }
        }
    }

    fn decide_flight(&self, unit: &Unit, threats: &[Threat]) -> Decision {
        let now = self.time();
        let (state, craft) = (unit.flight().unwrap(), unit.kind.aircraft.as_ref().unwrap());
        let position = state.position;
        let mut d = Decision { controls: Controls { pitch: None, roll: None, yaw: 0.0, ..unit.controls.clone() }, orders: unit.orders.clone(), target: unit.target, launches: vec![], jam: false };
        let orders = &mut d.orders;

        if state.on_wheels && !matches!(orders.phase, Phase::Takeoff { .. }) {
            if orders.given.route.is_none() && orders.given.attack.is_empty() {
                (d.controls.lever, d.controls.brake, d.controls.aim) = (0.0, true, None);
                return d;
            }
            // Aircraft at rest start along the runway, or straight ahead anywhere else.
            let strip = self.terrain.strips.iter().find(|s| s.on_runway(position.x, position.z));
            let ahead = state.forward();
            let heading = strip.map(|s| s.attitude() * DVec3::NEG_Z).map_or(heading(ahead), |r| heading(if r.dot(ahead) < 0.0 { -r } else { r }));
            orders.phase = Phase::Takeoff { heading };
        }
        if let Phase::Takeoff { heading } = orders.phase {
            let height = position.y - self.terrain.surface(position.x, position.z);
            if state.on_wheels || height < TAKEOFF_HEIGHT {
                self.take_off(craft, state, heading, height, &mut d.controls);
                return d;
            }
            orders.phase = Phase::Follow;
        }

        let threat = threats.iter().filter(|t| t.role != RadarRole::Search).max_by(|a, b| a.role.cmp(&b.role).then(a.strength.total_cmp(&b.strength)));
        let sound = air::at(position.y).sound;
        self.choose_phase(unit, orders, threat);
        d.jam = threat.is_some() || matches!(orders.phase, Phase::Evade { .. });
        if let Some(t) = threat
            && now >= orders.chaff
            && let Some((i, _)) = launchers(unit).find(|(_, l)| !l.needs_target && self.kinds.get(&l.unit).is_ok_and(|k| k.def.class == Class::Decoy))
        {
            d.launches.push(i);
            orders.chaff = now + if t.role == RadarRole::Seeker { CHAFF_INTERVAL } else { CHAFF_RESERVE };
        }

        let leg = match orders.phase.clone() {
            Phase::Evade { threat, near, .. } => {
                // The turn goes to the side to which the nose already points.
                let toward = threat.with_y(0.0).normalize_or(DVec3::NEG_Z);
                let side = if wrap(heading(state.velocity) - heading(toward)) < 0.0 { 1.0 } else { -1.0 };
                let direction = if near { DQuat::from_rotation_y(side * BEAM) * toward } else { -toward };
                Leg { direction, altitude: LOW, speed: 1.2 * sound, clearance: LOW_CLEARANCE, dive: STEEP_DIVE, turn: HARD }
            }
            Phase::Escape { from, .. } => {
                let away = (position - from).with_y(0.0);
                let direction = if away.length() > SAFE_DISTANCE { circle(position, *orders.waiting.get_or_insert(position), WAITING_RADIUS) } else { away.normalize_or(state.forward()) };
                Leg { direction, altitude: LOW, speed: ATTACK_MACH * sound, clearance: LOW_CLEARANCE, dive: STEEP_DIVE, turn: GENTLE }
            }
            Phase::Attack { target, .. } => {
                let contact = self.contact(unit, target).unwrap();
                d.target = Some(target);
                self.press_attack(unit, contact, sound, &mut d.launches)
            }
            Phase::Follow | Phase::Takeoff { .. } => self.follow_route(unit, orders),
        };
        navigate(craft, state, &self.terrain, &self.statics, &leg, &mut d.controls);
        d
    }

    /// Rolls along the runway, lifts off and climbs away from it.
    fn take_off(&self, craft: &Aircraft, state: &State, heading: f64, height: f64, controls: &mut Controls) {
        let rotation = 1.02 * craft.spec.performance.landing_speed.at(air::at(state.position.y).sound);
        let climb = if state.velocity.length() > rotation || !state.on_wheels { 0.16 } else { 0.0 };
        controls.aim = Some((crate::ship::along(heading) + DVec3::Y * climb).normalize());
        (controls.lever, controls.brake) = (1.1, false);
        let away = !state.on_wheels && height > 15.0;
        (controls.gear, controls.flaps) = (!away, !away);
    }

    /// Reacts to warnings, to targets that appear, and to the end of attacks.
    fn choose_phase(&self, unit: &Unit, orders: &mut Orders, threat: Option<&Threat>) {
        let now = self.time();
        let before = orders.phase.clone();
        match orders.phase {
            Phase::Evade { until, .. } if now >= until => orders.phase = Phase::Follow,
            Phase::Escape { until, .. } if now >= until && !self.waits_for_missiles(unit) => orders.phase = Phase::Follow,
            Phase::Attack { target, launches } => {
                let known = self.attackable(unit).find(|c| c.id == target);
                match known.zip(self.weapon_against(unit, known)) {
                    // Somebody else was faster. The own missiles are kept until the result is known.
                    Some((c, _)) if self.in_flight(unit.id, c.id) == 0 && self.taken_by_others(unit, c.id) => orders.phase = Phase::Follow,
                    // A target that is gone needs no more missiles, and an unknown one has to be found again.
                    None if known.is_none() && launches > 0 => orders.phase = Phase::Follow,
                    Some((c, (_, l))) if launches > 0 && unit.position.distance(c.at(now)) > l.range[0] * 1.2 => {}
                    _ => orders.phase = Phase::Escape { from: known.map_or(unit.position + unit.forward() * 1000.0, |c| c.at(now)), until: now + ESCAPE },
                }
            }
            _ => {}
        }
        if orders.phase == Phase::Follow {
            // Missiles that are already on their way, also those of others, may make an attack needless.
            let free: Vec<&Contact> = self.attackable(unit).filter(|c| self.in_flight(unit.id, c.id) == 0 && !self.taken_by_others(unit, c.id)).collect();
            let nearest = free.iter().filter(|c| self.weapon_against(unit, Some(c)).is_some()).min_by(|a, b| unit.position.distance(a.at(now)).total_cmp(&unit.position.distance(b.at(now))));
            if let Some(c) = nearest {
                // The missiles are shared out among all targets that are left.
                let left = self.assigned(unit).count().max(1) as u32;
                let loaded = launchers(unit).filter(|(_, l)| suits(l, c.class)).fold(0u32, |sum, (i, _)| sum.saturating_add(unit.equipment[i].count));
                orders.phase = Phase::Attack { target: c.id, launches: loaded.div_ceil(left) };
            }
        }
        if let Some(t) = threat {
            // A fire radar alone does not stop a pilot who is about to launch.
            let committed = t.role == RadarRole::Fire && matches!(orders.phase, Phase::Attack { target, .. } if self.close_to_launch(unit, target));
            if !committed {
                orders.phase = Phase::Evade { threat: t.direction, near: t.role == RadarRole::Seeker, until: now + CALM_AFTER };
            }
        }
        if orders.phase != before {
            orders.waiting = None;
        }
    }

    fn weapon_against<'a>(&self, unit: &'a Unit, contact: Option<&Contact>) -> Option<(usize, &'a Launcher)> {
        launchers(unit).find(|(_, l)| contact.is_some_and(|c| suits(l, c.class)))
    }

    fn close_to_launch(&self, unit: &Unit, target: ContactId) -> bool {
        let contact = self.contact(unit, target);
        contact.zip(self.weapon_against(unit, contact)).is_some_and(|(c, (_, l))| unit.position.distance(c.at(self.time())) < 1.3 * launch_distance(l))
    }

    /// Approaches a target below its radar horizon and launches when the distance is right.
    fn press_attack(&self, unit: &Unit, contact: &Contact, sound: f64, launches: &mut Vec<usize>) -> Leg {
        let now = self.time();
        let line = contact.at(now) - unit.position;
        let direction = line.with_y(0.0).normalize_or(DVec3::NEG_Z);
        let (mut altitude, mut speed) = (LOW, ATTACK_MACH * sound);
        if let Some((i, l)) = self.weapon_against(unit, Some(contact)) {
            // The aircraft slows down on the last kilometres before the launch.
            if line.length() < launch_distance(l) + 3000.0 {
                speed = LAUNCH_MACH * sound;
            }
            if line.length() < launch_distance(l) {
                if now - contact.seen > STALE {
                    altitude = PEEK;
                } else if unit.forward().angle_between(direction) < LAUNCH_ANGLE && now >= unit.equipment[i].ready && self.open(unit, i, contact.id) {
                    launches.push(i);
                }
            }
        }
        Leg { direction, altitude, speed, clearance: LOW_CLEARANCE, dive: DIVE, turn: GENTLE }
    }

    fn follow_route(&self, unit: &Unit, orders: &mut Orders) -> Leg {
        let route = orders.given.route.as_ref().and_then(|r| self.progress.mission.routes.get(r));
        let speed = route.map_or(200.0, |r| *r.speed);
        let altitude = route.and_then(|r| r.altitude).map_or(CRUISE, |a| *a);
        // After an attack without weapons left, a route that ends somewhere is only the way to its last point.
        if let Some(r) = route.filter(|r| !r.repeat && !orders.given.attack.is_empty() && !launchers(unit).any(|(_, l)| l.needs_target)) {
            orders.next = orders.next.max(r.points.len() - 1);
        }
        // Points count as reached at a distance that leaves room for the turn to the next one.
        let point = self.next_point(unit, orders, (speed * speed / 15.0).max(800.0));
        let direction = match point {
            Some(p) => (p - unit.position).with_y(0.0).normalize_or(unit.forward()),
            None => {
                let last = route.and_then(|r| r.points.last()).map(|p| DVec3::new(p.xz().0, 0.0, p.xz().1));
                circle(unit.position, *orders.waiting.get_or_insert(last.unwrap_or(unit.position)), WAITING_RADIUS)
            }
        };
        Leg { direction, altitude, speed, clearance: ROUTE_CLEARANCE.min(altitude), dive: DIVE, turn: GENTLE }
    }

    /// Commands a ship for one moment.
    fn sail(&mut self, id: UnitId) {
        let now = self.time();
        let unit = self.get(id).unwrap();
        let Motion::Ship(spec) = &unit.kind.def.motion else { return };
        let mut orders = unit.orders.clone();
        let route = orders.given.route.as_ref().and_then(|r| self.progress.mission.routes.get(r));
        let point = self.next_point(unit, &mut orders, (spec.turning_radius * 0.7).max(*spec.length));
        let course = route.map(|r| point.map_or((None, 0.0), |p| (Some(heading(p - unit.position)), *r.speed)));

        let controlled = |name: &str| unit.kind.equipment.iter().any(|e| matches!(&e.spec, Component::FireControl(f) if f.weapons.iter().any(|w| w == name)));
        // Fire control handles its own launchers, also for ordered targets.
        let free: Vec<usize> = launchers(unit).filter(|(i, _)| !controlled(&unit.kind.equipment[*i].name)).map(|(i, _)| i).collect();
        let cannon = |launcher: usize| self.shell(&unit.kind.equipment[launcher].spec).is_some();
        // Cannons go on firing while their shells are on the way.
        let due = |launcher: usize, c: &Contact| cannon(launcher) || self.in_flight(id, c.id) < SHIP_SALVO;
        let fresh: Vec<&Contact> = self.attackable(unit).filter(|c| now - c.seen < STALE).collect();
        let pairs: Vec<(usize, ContactId)> = fresh.iter().flat_map(|c| free.iter().filter(|i| due(**i, c) && self.reaches(unit, **i, c)).map(|i| (*i, c.id))).collect();
        let ready = pairs.iter().copied().find(|(launcher, target)| self.open(unit, *launcher, *target) && self.can_release(unit, *launcher, Some(*target)).is_ok());
        // Launchers that have to turn follow the first target that one of them can hit.
        let target = pairs.first().map(|p| p.1).or_else(|| self.attackable(unit).find(|c| self.weapon_against(unit, Some(c)).is_some()).map(|c| c.id));
        let on_route = course.is_some();
        let course = course.or_else(|| self.hunt(unit, &mut orders, spec).map(|(course, speed)| (Some(course), speed)));
        let MotionState::Ship(state) = &unit.motion else { return };
        let ordered = course.map_or((state.course, state.order), |(course, speed)| (course.unwrap_or(state.heading), speed));
        let answer = self.answer_attack(unit, spec, ordered, on_route, &mut orders.alarm);

        let unit = self.get_mut(id).unwrap();
        (unit.orders, unit.target) = (orders, target);
        if let MotionState::Ship(state) = &mut unit.motion {
            (state.course, state.order) = ordered;
            state.defensive = answer.course;
        }
        if let Some(launcher) = answer.decoy {
            self.release_from(id, launcher, None).expect("the release was found possible");
        }
        if let Some((launcher, target)) = ready {
            self.release_from(id, launcher, Some(target)).expect("the launch was found possible");
        }
    }

    /// Course and speed of a ship toward an ordered target: up to a distance at which its longest weapon hits, and then around the target. A target that has been lost is searched where it was last seen.
    fn hunt(&self, unit: &Unit, orders: &mut Orders, spec: &Ship) -> Option<(f64, f64)> {
        let known = self.attackable(unit).find_map(|c| Some((c, self.longest_reach(unit, c.class)?)));
        if let Some((c, distance)) = known {
            orders.sought = Some((c.unit, c.position));
            return Some(keep_distance(unit, spec, c.at(self.time()), c.velocity_at(self.time()), distance));
        }
        let (target, mut place) = orders.sought.filter(|(target, _)| self.assigned(unit).any(|a| a == *target))?;
        if let Some(c) = unit.side.and_then(|s| self.picture(s).contacts.iter().find(|c| c.unit == target)) {
            place = c.position;
            orders.sought = Some((target, place));
        }
        Some(keep_distance(unit, spec, place, DVec3::ZERO, SEARCH_CIRCLE * spec.turning_radius))
    }

    /// Distance from which the weapon with the longest range that suits a class is used.
    fn longest_reach(&self, unit: &Unit, class: Class) -> Option<f64> {
        let guns = unit.kind.equipment.iter().zip(&unit.equipment).filter(|(_, s)| s.active() && s.count > 0).filter_map(|(e, _)| if let Component::Gun(g) = &e.spec { Some([0.0, *g.range]) } else { None });
        let ranges = launchers(unit).filter(|(_, l)| suits(l, class)).map(|(_, l)| [*l.range[0], *l.range[1]]).chain(guns);
        ranges.max_by(|a, b| a[1].total_cmp(&b[1])).map(|[short, long]| short + LAUNCH_SHARE * (long - short))
    }
}

/// Course and speed of a ship that lead to a moving place up to a distance, and then around it on the side to which the ship already points.
fn keep_distance(unit: &Unit, spec: &Ship, place: DVec3, velocity: DVec3, distance: f64) -> (f64, f64) {
    let line = (place - unit.position).with_y(0.0);
    if line.length() > 1.05 * distance {
        return (heading(line), *spec.max_speed);
    }
    let clockwise = circle(unit.position, place, distance);
    let outward = (-line).normalize_or(DVec3::X);
    let other = outward * (2.0 * clockwise.dot(outward)) - clockwise;
    let around = if clockwise.dot(unit.forward()) < other.dot(unit.forward()) { other } else { clockwise };
    let way = around * (CIRCLING * spec.max_speed) + velocity.with_y(0.0);
    (heading(way), way.length().min(*spec.max_speed))
}

/// Distance at which a pilot launches: well inside the longest range, so that the target cannot run out of it.
fn launch_distance(launcher: &Launcher) -> f64 {
    launcher.range[0] + LAUNCH_SHARE * (*launcher.range[1] - *launcher.range[0])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kind::Kinds;
    use crate::{SideId, World};
    use kazakiri_data::Library;
    use std::path::Path;

    fn strike() -> (World, UnitId) {
        let library = Library::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packs")).unwrap();
        let world = World::new(&library, &Kinds::new(&library).unwrap(), &"std:strike".into(), 3).unwrap();
        let id = world.player();
        (world, id)
    }

    /// Puts the aircraft over the open sea with the nose to the north.
    fn cruise(world: &mut World, id: UnitId, altitude: f64) {
        let unit = world.get_mut(id).unwrap();
        let craft = unit.kind.aircraft.clone().unwrap();
        let mut state = State::airborne(&craft, DVec3::new(80_000.0, altitude, 0.0), DVec3::NEG_Z * 250.0);
        state.power = 0.8;
        (unit.position, unit.velocity, unit.attitude) = (state.position, state.velocity, state.attitude);
        unit.motion = MotionState::Aircraft(Box::new(state));
    }

    fn threat(role: RadarRole, direction: DVec3) -> Threat {
        Threat { direction, role, band: "X".into(), strength: 4.0 }
    }

    /// Runs the pilot with warnings that only the test knows.
    fn run(world: &mut World, id: UnitId, seconds: f64, threats: &[Threat], mut each: impl FnMut(&World)) {
        for i in 0..(seconds / crate::STEP).round() as u64 {
            world.events.clear();
            if i.is_multiple_of(crate::world::STEPS_PER_TICK) {
                world.fly(id, threats);
            }
            world.move_aircraft();
            world.settle();
            world.steps += 1;
            each(world);
        }
    }

    #[test]
    fn missile_warning_starts_an_evasion() {
        let (mut world, id) = strike();
        cruise(&mut world, id, 1500.0);
        let dispenser = world.get(id).unwrap().kind.equipment.iter().position(|e| matches!(&e.spec, Component::Launcher(l) if !l.needs_target)).unwrap();
        let jammer = world.get(id).unwrap().kind.equipment.iter().position(|e| matches!(e.spec, Component::Jammer(_))).unwrap();
        let loaded = world.get(id).unwrap().equipment[dispenser].count;
        let north = threat(RadarRole::Seeker, DVec3::NEG_Z);
        let mut lowest = f64::MAX;
        run(&mut world, id, 30.0, std::slice::from_ref(&north), |w| lowest = lowest.min(w.get(id).unwrap().position.y));
        let unit = world.get(id).unwrap();
        let off = unit.velocity.with_y(0.0).angle_between(DVec3::NEG_Z).to_degrees();
        assert!((90.0..115.0).contains(&off), "flies {off:.0} degrees off the threat");
        assert!(unit.position.y < 80.0 && lowest > 15.0, "at {:.0} m, lowest {lowest:.0} m", unit.position.y);
        let used = loaded - unit.equipment[dispenser].count;
        assert!((18..=21).contains(&used), "released {used} bundles in 30 s");
        assert!(unit.equipment[jammer].on);
        // Without warnings the pilot calms down, keeps the chaff and returns to the route.
        run(&mut world, id, 40.0, &[], |_| {});
        let unit = world.get(id).unwrap();
        assert!(!unit.equipment[jammer].on && loaded - unit.equipment[dispenser].count == used);
        assert_eq!(unit.orders.phase, Phase::Follow);
        assert!(unit.position.y > 100.0, "still at {:.0} m", unit.position.y);
    }

    /// Whether the jammer is on without a threat, during one and after it.
    fn jammer_states(change: impl Fn(&mut kazakiri_data::Unit), orders: Option<bool>) -> [bool; 3] {
        let mut library = Library::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packs")).unwrap();
        let entry = library.units.get_mut(&"std:interceptor".into()).unwrap();
        let mut unit = (*entry.value).clone();
        change(&mut unit);
        entry.value = unit.into();
        let mut world = World::new(&library, &Kinds::new(&library).unwrap(), &"std:strike".into(), 3).unwrap();
        let id = world.player();
        cruise(&mut world, id, 1500.0);
        world.get_mut(id).unwrap().orders.given.switches.extend(orders.map(|on| ("jammer".to_string(), on)));
        let jammer = world.get(id).unwrap().kind.component("jammer").unwrap();
        let north = threat(RadarRole::Seeker, DVec3::NEG_Z);
        [(1.0, None), (1.0, Some(&north)), (10.0, None)].map(|(seconds, threat)| {
            run(&mut world, id, seconds, threat.map_or(&[], std::slice::from_ref), |_| {});
            world.get(id).unwrap().equipment[jammer].on
        })
    }

    #[test]
    fn jammers_return_to_their_state_after_a_threat() {
        let set = |on: bool| move |u: &mut kazakiri_data::Unit| if let Component::Jammer(j) = &mut u.components["jammer"] { j.on = on };
        assert_eq!(jammer_states(set(false), None), [false, true, false]);
        assert_eq!(jammer_states(set(true), None), [true, true, true]);
        assert_eq!(jammer_states(set(true), Some(false)), [false, true, false]);
        assert_eq!(jammer_states(set(false), Some(true)), [true, true, true]);
    }

    #[test]
    fn jammers_with_logic_are_left_to_it() {
        use kazakiri_data::unit::Block;
        let logic = |u: &mut kazakiri_data::Unit| _ = u.logic.insert("jammer.on".into(), Block::Present { input: "launch.track".into() });
        // Nothing but the logic switches this jammer, which does not run here and leaves it off.
        assert_eq!(jammer_states(logic, Some(true)), [false; 3]);
    }

    #[test]
    fn search_radars_do_not_disturb_the_pilot() {
        let (mut world, id) = strike();
        cruise(&mut world, id, 1500.0);
        run(&mut world, id, 5.0, &[threat(RadarRole::Search, DVec3::NEG_Z)], |_| {});
        assert_eq!(world.get(id).unwrap().orders.phase, Phase::Follow);
    }

    #[test]
    fn turning_low_over_the_sea_is_safe() {
        for direction in [DVec3::NEG_Z, DVec3::X, DVec3::Z, DVec3::NEG_X] {
            let (mut world, id) = strike();
            cruise(&mut world, id, LOW);
            let mut lowest = f64::MAX;
            run(&mut world, id, 40.0, &[threat(RadarRole::Seeker, direction)], |w| lowest = lowest.min(w.get(id).unwrap().position.y));
            assert!(lowest > 25.0, "threat {direction}: down to {lowest:.1} m");
        }
    }

    #[test]
    fn gentle_turn_stays_low_without_sinking() {
        let (mut world, id) = strike();
        cruise(&mut world, id, LOW);
        world.get_mut(id).unwrap().orders.phase = Phase::Escape { from: DVec3::new(80_000.0, 0.0, -30_000.0), until: 1000.0 };
        let (mut lowest, mut highest) = (f64::MAX, 0.0f64);
        run(&mut world, id, 60.0, &[], |w| {
            let y = w.get(id).unwrap().position.y;
            (lowest, highest) = (lowest.min(y), highest.max(y));
        });
        assert!(world.get(id).unwrap().velocity.normalize().z > 0.95, "has not turned away");
        assert!(lowest > 30.0 && highest < 120.0, "between {lowest:.0} and {highest:.0} m");
    }

    #[test]
    fn aircraft_without_weapons_takes_the_way_home() {
        let (mut world, id) = strike();
        cruise(&mut world, id, 300.0);
        let gannet = world.get(id).unwrap().kind.component("gannet").unwrap();
        let toward = |world: &World| {
            let u = world.get(id).unwrap();
            let route = &world.progress.mission.routes[u.orders.given.route.as_ref().unwrap()];
            let error = |p: &kazakiri_data::quantity::Point| (DVec3::new(p.xz().0, 0.0, p.xz().1) - u.position).with_y(0.0).angle_between(u.velocity.with_y(0.0)).to_degrees();
            (error(&route.points[0]), error(route.points.last().unwrap()))
        };
        run(&mut world, id, 40.0, &[], |_| {});
        assert!(toward(&world).0 < 3.0, "armed: {:?}", toward(&world));
        world.get_mut(id).unwrap().equipment[gannet].count = 0;
        run(&mut world, id, 40.0, &[], |_| {});
        assert!(toward(&world).1 < 3.0, "unarmed: {:?}", toward(&world));
    }

    #[test]
    fn fire_radar_does_not_stop_a_launch_within_reach() {
        let (mut world, id) = strike();
        cruise(&mut world, id, LOW);
        let ship = world.units().iter().find(|u| u.class() == Class::Ship).unwrap().id;
        let side = world.get(id).unwrap().side.unwrap();
        for (distance, launches) in [(25_000.0, true), (60_000.0, false)] {
            let place = world.get(id).unwrap().position + world.get(id).unwrap().velocity.normalize() * distance;
            let target = world.get_mut(ship).unwrap();
            target.position = place.with_y(target.position.y);
            world.observe(SideId(side.0), ship);
            world.get_mut(id).unwrap().orders.phase = Phase::Follow;
            world.fly(id, &[threat(RadarRole::Fire, DVec3::NEG_Z)]);
            assert_eq!(matches!(world.get(id).unwrap().orders.phase, Phase::Attack { .. }), launches, "at {distance} m");
        }
    }
}
