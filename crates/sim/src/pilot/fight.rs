//! Fights with other aircraft: approach, missiles, turns, guns, and the decision to break off. Everything follows from what the unit knows.

use super::route::{most_turn, slope_around, slope_over};
use super::{Decision, GENTLE, LOW, LOW_CLEARANCE, Leg, Orders, Phase, launchers};
use crate::air;
use crate::envelope::Envelope;
use crate::flight::State;
use crate::picture::{Contact, ContactId};
use crate::ship::{heading, wrap};
use crate::unit::Unit;
use crate::weapons::suits;
use crate::world::World;
use glam::{DQuat, DVec3};
use kazakiri_data::unit::component::RadarRole;
use kazakiri_data::unit::{Class, Component};

/// Height above the target from which missiles are launched, and the highest flight in a fight.
const ABOVE: f64 = 1500.0;
const HIGHEST: f64 = 9000.0;
/// Distance below which the approach goes to the height of the target.
const LEVEL: f64 = 14_000.0;
/// Speed of the approach, of turns and of the way out, as multiples of the highest speed without reheat.
const CRUISE: f64 = 1.0;
const TURNING: f64 = 0.85;
const RUNNING: f64 = 1.25;
/// Largest angle between the nose and the target at a launch, and the age of a contact that is still good for it.
const LAUNCH_ANGLE: f64 = 0.44;
const FRESH: f64 = 2.0;
/// Missiles of the whole side that may fly at one target at the same time, and the time between two of the same pilot.
const MOST_MISSILES: usize = 2;
const NEXT_SHOT: f64 = 4.0;
/// Angle between the course and the target while a missile needs reports about it, as long as the radar still covers it.
const CRANK: f64 = 0.87;
const COVERED: f64 = 0.8;
/// Height that is given up during that time.
const SINK: f64 = 500.0;
/// Distance to the target at which a missile finds it alone.
const ALONE: f64 = 6000.0;
/// Distances at which a close fight begins and ends.
const CLOSE: [f64; 2] = [6000.0, 8000.0];
/// Time without a shot after which a close fight is broken off, which differs between units by the second value.
const PATIENCE: [f64; 2] = [15.0, 10.0];
/// Time without a shot after which a pilot gives up the approach to an enemy who runs away and on whom he gains less than this speed in metres per second.
const PURSUIT: f64 = 60.0;
const SLOW_GAIN: f64 = 40.0;
/// Time without a fight after which the next one begins anew.
const PAUSE: f64 = 30.0;
/// Way on which a pilot runs before the next approach, and runs without a result after which he goes home.
const RUN: f64 = 8000.0;
const MOST_RUNS: u32 = 2;
/// Distance and angle to the needed direction at which the gun fires.
const GUN_DISTANCE: f64 = 900.0;
const GUN_ANGLE: f64 = 0.012;
/// Distance at which the gun is aimed instead of the next missile.
const GUN_AIMED: f64 = 1300.0;
/// Average speed of a short range missile, for the place toward which the nose is turned before its launch.
const MISSILE_SPEED: f64 = 600.0;
/// Seconds between two calculations of the distances that the missiles reach.
const MEASURED: f64 = 0.5;
/// Shares of health and fuel below which a pilot goes home.
const HURT: f64 = 0.5;
const THIRSTY: f64 = 0.2;
/// Age of a report by somebody else up to which the own radar stays silent, and the distance at which it is needed, as a multiple of that of the launch.
const REPORTED: f64 = 3.0;
const REVEALED: f64 = 1.3;
/// Angle by which the autopilot is led around during an approach and in a close fight.
const EAGER: f64 = 1.0;
/// Distance to the ground that is kept in a close fight.
const CLEARANCE: f64 = 200.0;

/// Course of the fights of a pilot. It outlasts evasions and changes of the target.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Fight {
    stage: Stage,
    /// Time at which the stage began, and that of the last shot.
    since: f64,
    shot: f64,
    /// Last moment of a fight. A long pause makes the next one new.
    last: f64,
    /// Height at the last launch.
    height: f64,
    /// Runs since the last shot.
    runs: u32,
    /// Launchers that serve against the target with the distances that they reach, and the time of that calculation.
    zones: Vec<(usize, Envelope)>,
    measured: f64,
    /// The pilot has had enough and goes home.
    pub over: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Stage {
    #[default]
    Approach,
    /// Keeps the target in the radar at the side of the course while a missile needs reports.
    Crank,
    Close,
    /// Runs straight ahead, away from the place where it began.
    Extend { from: DVec3, direction: DVec3 },
}

/// Where a pilot flies in a fight.
pub(super) enum Way {
    Along(Leg),
    /// Turns toward a direction in space at a speed.
    After { aim: DVec3, speed: f64 },
}

impl Fight {
    fn enter(&mut self, stage: Stage, now: f64) {
        if std::mem::discriminant(&self.stage) != std::mem::discriminant(&stage) {
            (self.stage, self.since) = (stage, now);
        }
    }
}

/// Whether a fixed gun of a unit serves against aircraft and has rounds left.
fn guns(unit: &Unit) -> impl Iterator<Item = usize> {
    unit.kind.equipment.iter().enumerate().filter(|(i, e)| matches!(&e.spec, Component::Gun(g) if g.turret.is_none()) && unit.equipment[*i].active() && unit.equipment[*i].count > 0).map(|(i, _)| i)
}

/// Whether a unit can fight against aircraft now.
pub(super) fn can_fight(unit: &Unit) -> bool {
    launchers(unit).any(|(_, l)| suits(l, Class::Aircraft)) || guns(unit).next().is_some()
}

/// Whether a kind of unit has weapons against aircraft, loaded or not.
fn is_armed(unit: &Unit) -> bool {
    unit.kind.equipment.iter().any(|e| match &e.spec {
        Component::Launcher(l) => suits(l, Class::Aircraft),
        Component::Gun(g) => g.turret.is_none(),
        _ => false,
    })
}

/// Whether a pilot in this state should rather go home. One who never had weapons has not used them up.
pub(super) fn has_enough(unit: &Unit, state: &State, fight: &Fight) -> bool {
    let fuel = unit.kind.aircraft.as_ref().map_or(1.0, |c| state.fuel / *c.spec.mass.fuel);
    fight.over || unit.health < HURT * unit.kind.def.health || fuel < THIRSTY || (is_armed(unit) && !can_fight(unit))
}

/// Speed in metres per second below which nothing flies that is worth a fight.
const SLOWEST: f64 = 40.0;
/// Time in seconds within which a contact that flies toward a zone counts as inside of it.
const ON_THE_WAY: f64 = 60.0;
/// Distances from the unit under escort at which a hostile aircraft is attacked, and at which the pilot lets it go.
const GUARDED: [f64; 2] = [25_000.0, 40_000.0];

impl World {
    /// Unit that another one escorts, as long as it lives.
    pub(super) fn ward(&self, orders: &Orders) -> Option<&Unit> {
        let id = self.progress.appeared.get(orders.given.escort.as_ref()?)?;
        self.get(*id).filter(|u| u.alive())
    }

    /// Hostile contacts that the orders of an aircraft tell it to attack: those that they name, those in the zone of a hunt, and those near the unit under escort.
    pub(super) fn quarries<'a>(&'a self, unit: &'a Unit, orders: &Orders) -> Vec<&'a Contact> {
        let now = self.time();
        let mission = &self.progress.mission;
        let hunt = orders.given.hunt.as_ref().and_then(|h| Some((&h.classes, mission.zones.get(&h.zone)?)));
        let ward = self.ward(orders).map(|u| u.position);
        let hunted = |c: &Contact| {
            hunt.is_some_and(|(classes, zone)| {
                let (x, z) = zone.at.xz();
                let line = (DVec3::new(x, 0.0, z) - c.at(now)).with_y(0.0);
                let velocity = c.velocity_at(now).with_y(0.0);
                let time = (line.dot(velocity) / velocity.length_squared().max(1.0)).clamp(0.0, ON_THE_WAY);
                classes.contains(&c.class) && (line - velocity * time).length() < *zone.radius
            })
        };
        // A fight that has begun goes on a little farther away.
        let limit = |c: &Contact| if orders.phase == (Phase::Fight { target: c.id }) { GUARDED[1] } else { GUARDED[0] };
        let threatens = |c: &Contact| c.class == Class::Aircraft && ward.is_some_and(|w| c.at(now).distance(w) < limit(c));
        let named: Vec<_> = self.attackable(unit).map(|c| c.id).collect();
        // What hangs in the air is a decoy, even if a radar takes it for an aircraft.
        let hangs = |c: &Contact| c.class == Class::Aircraft && c.velocity.length() < SLOWEST;
        self.known(unit.id).iter().filter(|c| named.contains(&c.id) || (c.hostile && !c.under && !hangs(c) && (hunted(c) || threatens(c)))).collect()
    }

    /// Number of other units of the side that fight against a contact, or have missiles on the way to it.
    pub(super) fn rivals(&self, unit: &Unit, contact: ContactId) -> usize {
        let fights = |o: &&Unit| o.id != unit.id && o.side == unit.side && o.alive() && o.orders.phase == Phase::Fight { target: contact };
        self.units.iter().filter(fights).count().max(self.attackers(unit, contact))
    }

    /// Own missiles that fly toward a contact and still need reports about it.
    fn is_guiding(&self, unit: &Unit, contact: &Contact) -> bool {
        let needs = |m: &Unit| m.kind.equipment.iter().any(|e| matches!(e.spec, Component::Datalink(_)));
        self.units.iter().any(|m| m.launch.is_some_and(|l| l.by == unit.id) && needs(m) && self.approached_by(m, unit) == Some(contact.id) && m.position.distance(contact.at(self.time())) > ALONE)
    }

    /// Chooses the stage of a fight, launches and fires, and tells where to fly.
    pub(super) fn fight(&self, unit: &Unit, state: &State, contact: &Contact, d: &mut Decision) -> Way {
        let now = self.time();
        let fight = &mut d.orders.fight;
        let (place, sound) = (contact.at(now), air::at(state.position.y).sound);
        let line = place - state.position;
        let distance = line.length().max(1.0);
        let dry = unit.kind.aircraft.as_ref().map_or(0.85 * sound, |c| c.spec.performance.dry_speed.at(sound));
        if now - fight.last > PAUSE {
            (fight.stage, fight.since) = (Stage::Approach, now);
        }
        fight.last = now;
        if now - fight.measured > MEASURED || fight.zones.is_empty() {
            fight.measured = now;
            fight.zones = launchers(unit).filter(|(_, l)| suits(l, contact.class)).filter_map(|(i, _)| Some((i, self.envelope(unit.id, i, contact)?))).collect();
        }

        self.choose_stage(unit, state, contact, fight);
        let guiding = fight.stage == Stage::Crank;
        if !matches!(fight.stage, Stage::Extend { .. })
            && let Some((launcher, reports)) = self.shot(unit, state, contact, fight)
        {
            d.launches.push(launcher);
            (fight.shot, fight.runs, fight.height) = (now, 0, state.position.y);
            if reports {
                fight.enter(Stage::Crank, now);
            }
        }
        let reach = fight.zones.iter().map(|(_, e)| e.sure).fold(0.0, f64::max);
        d.silent = !guiding && fight.stage == Stage::Approach && contact.times.watched < now && now - contact.seen < REPORTED && distance > REVEALED * reach;

        match fight.stage {
            Stage::Approach => {
                // The way leads to the place at which both would meet.
                let time = (distance / (dry + contact.velocity.dot(-line) / distance).max(150.0)).min(90.0);
                let ahead = place + contact.velocity_at(now) * time * 0.8 - state.position;
                let height = if distance > LEVEL { (place.y + ABOVE).clamp(2000.0, HIGHEST) } else { place.y.max(300.0) };
                Way::Along(Leg { direction: ahead.with_y(0.0).normalize_or(state.forward()), altitude: height, speed: CRUISE * dry, clearance: CLEARANCE, dive: 0.4, turn: EAGER })
            }
            Stage::Crank => {
                let toward = line.with_y(0.0).normalize_or(state.forward());
                let side = if wrap(heading(state.velocity) - heading(toward)) < 0.0 { 1.0 } else { -1.0 };
                let direction = DQuat::from_rotation_y(side * self.watched_angle(unit)) * toward;
                Way::Along(Leg { direction, altitude: (fight.height - SINK).max(LOW * 4.0), speed: CRUISE * dry, clearance: CLEARANCE, dive: 0.3, turn: EAGER })
            }
            Stage::Extend { direction, .. } => Way::Along(Leg { direction, altitude: LOW * 3.0, speed: RUNNING * dry, clearance: LOW_CLEARANCE, dive: 0.4, turn: GENTLE * 3.0 }),
            Stage::Close => self.turn_in(unit, state, contact, d, dry),
        }
    }

    /// Largest angle to the side at which the search radar still sees a target.
    fn watched_angle(&self, unit: &Unit) -> f64 {
        let sector = unit.kind.equipment.iter().filter_map(|e| if let Component::Radar(r) = &e.spec { Some(r) } else { None }).find(|r| r.role != RadarRole::Seeker).map(|r| *r.azimuth);
        sector.map_or(CRANK, |a| CRANK.min(COVERED * a))
    }

    fn choose_stage(&self, unit: &Unit, state: &State, contact: &Contact, fight: &mut Fight) {
        let now = self.time();
        let line = contact.at(now) - state.position;
        let distance = line.length();
        let quiet = now - fight.since.max(fight.shot);
        // The enemy flies away, and the distance hardly shrinks.
        let runs = contact.velocity.dot(line) > 0.7 * contact.velocity.length() * distance && (contact.velocity - state.velocity).dot(line) > -SLOW_GAIN * distance;
        match fight.stage {
            Stage::Approach if distance < CLOSE[0] => fight.enter(Stage::Close, now),
            // Whoever hardly gains on an enemy who runs away goes home.
            Stage::Approach if quiet > PURSUIT && runs => fight.over = true,
            Stage::Close if quiet > PATIENCE[0] && runs => fight.over = true,
            Stage::Crank if !self.is_guiding(unit, contact) && now - fight.since > 1.0 => fight.enter(if distance < CLOSE[0] { Stage::Close } else { Stage::Approach }, now),
            Stage::Close if distance > CLOSE[1] => fight.enter(Stage::Approach, now),
            Stage::Close if quiet > PATIENCE[0] + PATIENCE[1] * unit.id.phase() => {
                // Whoever already flies away from the target goes on.
                let away = (state.position - contact.at(now)).with_y(0.0).normalize_or(state.forward());
                let ahead = state.velocity.with_y(0.0).normalize_or(away);
                let direction = (ahead + away).normalize_or(away);
                fight.enter(Stage::Extend { from: state.position, direction }, now);
            }
            Stage::Extend { from, .. } if from.distance(state.position) > RUN => {
                fight.runs += 1;
                fight.over |= fight.runs >= MOST_RUNS;
                fight.enter(Stage::Approach, now);
            }
            _ => {}
        }
    }

    /// Launcher that should release a missile now, and whether that needs reports on its way.
    fn shot(&self, unit: &Unit, state: &State, contact: &Contact, fight: &Fight) -> Option<(usize, bool)> {
        let now = self.time();
        let line = contact.at(now) - state.position;
        let distance = line.length();
        let own = self.in_flight(unit.id, contact.id);
        let crowded = own + self.attackers(unit, contact.id) >= MOST_MISSILES || (own > 0 && (now - fight.shot < NEXT_SHOT || distance > CLOSE[1]));
        if crowded || now - contact.seen > FRESH || state.forward().angle_between(line) > LAUNCH_ANGLE {
            return None;
        }
        // A target that comes closer can hardly turn around before the missile arrives.
        let closing = (contact.velocity.dot(-line) / distance.max(1.0) / contact.velocity.length().max(1.0)).max(0.0);
        let fits = |(_, e): &&(usize, Envelope)| distance > e.nearest * 1.1 && distance < e.sure + 0.25 * closing * (e.farthest - e.sure);
        let (launcher, _) = fight.zones.iter().filter(|(i, _)| now >= unit.equipment[*i].ready && unit.equipment[*i].count > 0).filter(fits).min_by(|a, b| a.1.sure.total_cmp(&b.1.sure))?;
        let Component::Launcher(l) = &unit.kind.equipment[*launcher].spec else { return None };
        let reports = self.kinds.get(&l.unit).is_ok_and(|k| k.equipment.iter().any(|e| matches!(e.spec, Component::Datalink(_))));
        Some((*launcher, reports))
    }

    /// Turns toward the target of a close fight, for a missile or for the gun, which fires when it points right.
    fn turn_in(&self, unit: &Unit, state: &State, contact: &Contact, d: &mut Decision, dry: f64) -> Way {
        let now = self.time();
        let place = contact.at(now);
        let distance = place.distance(state.position);
        let mut aim = contact.at(now + distance / MISSILE_SPEED) - state.position;
        let mut speed = TURNING * dry;
        let loaded = d.orders.fight.zones.iter().any(|(i, e)| unit.equipment[*i].count > 0 && e.nearest < distance);
        if let Some(gun) = guns(unit).next().filter(|_| distance < GUN_AIMED || !loaded)
            && let Some(lead) = self.lead(unit.id, gun, contact)
        {
            let barrel = unit.muzzle(gun).1;
            // The autopilot leads the flight path, from which the barrel differs by the angle of attack.
            aim = DQuat::from_rotation_arc(barrel, state.velocity.normalize_or(barrel)) * lead.direction;
            let fires = distance < GUN_DISTANCE && now - contact.seen < 1.0 && lead.direction.angle_between(barrel) < GUN_ANGLE + 4.0 / distance;
            if fires && !self.endangers(unit, gun, lead.at, contact.id) {
                d.fire = Some((gun, contact.id));
                (d.orders.fight.shot, d.orders.fight.runs) = (now, 0);
            }
        }
        if distance < GUN_AIMED && contact.velocity.dot(state.velocity) > 0.0 {
            // Behind the target the pilot does not fly past it.
            speed = speed.min(contact.velocity.length() + 0.1 * (distance - 300.0)).max(0.55 * dry);
        }
        Way::After { aim, speed }
    }

    /// Direction for the autopilot that turns toward a place in space, but stays clear of the ground.
    pub(super) fn chase(&self, state: &State, aim: DVec3) -> DVec3 {
        let (aim, speed) = (aim.normalize_or(state.forward()), state.velocity.length().max(50.0));
        let path = state.velocity.with_y(0.0).normalize_or(aim);
        let flat = aim.with_y(0.0);
        let ahead = flat.normalize_or(path);
        let straight = [path, ahead].iter().map(|d| slope_over(&self.terrain, &self.statics, state.position, *d, speed, CLEARANCE)).fold(-1.0, f64::max);
        let over = straight.max(slope_around(&self.terrain, &self.statics, state.position, path, ahead, speed, CLEARANCE));
        let slope = aim.y / flat.length().max(0.1);
        if slope >= over {
            return aim;
        }
        let most = most_turn(state, over);
        let turn = wrap(heading(ahead) - heading(path)).clamp(-most, most);
        (DQuat::from_rotation_y(-turn) * path + DVec3::Y * over).normalize()
    }
}

