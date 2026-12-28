//! What automatic ships do under attack by missiles: they turn so that their weapons bear, and release decoys.

use crate::approach::closest;
use crate::sensors::cross_section;
use crate::ship::{along, heading, wrap};
use crate::unit::Unit;
use crate::weapons::sideways;
use crate::world::{TICK, World};
use kazakiri_data::unit::component::{Component, Launcher, RadarRole};
use kazakiri_data::unit::motion::Ship;
use kazakiri_data::unit::{Class, Motion};
use std::f64::consts::{PI, TAU};

/// Time to its arrival from which a missile counts as an attack.
const FORESIGHT: f64 = 120.0;
/// Distance from the ship within which such a missile will pass.
const PASSES: f64 = 4000.0;
/// Time to the arrival that is assumed for a seeker of which only the direction is known.
const HEARD: f64 = 20.0;
/// Time after the last sign of a missile at which an attack is over.
const CALM_AFTER: f64 = 10.0;
/// Distance within which hostile ships and aircraft are expected to launch missiles.
const SOURCE_DISTANCE: f64 = 60_000.0;
/// Turns away from a route that a ship accepts for keeping its weapons toward them, in steps.
const CAREFUL_STEP: f64 = 0.07;
const CAREFUL_TURNS: usize = 10;
/// Time between two looks for such a course.
const CARE_INTERVAL: f64 = 1.0;
/// Time between two looks for approaching missiles.
const LOOK: f64 = 0.25;
/// Time between two decisions about the course under attack, unless more missiles show up.
const DECISION_INTERVAL: f64 = 1.0;
/// Missiles that count for the decision, the most important ones.
const MOST_THREATS: usize = 16;
/// Decoys that are released at once at the beginning of an attack.
const FIRST_DECOYS: u32 = 2;
/// Time between two further decoys, in which the ship leaves the last one behind.
const DECOY_INTERVAL: f64 = 8.0;
/// Share of the decoys that is kept for the beginning of later attacks.
const DECOY_RESERVE: f64 = 0.25;
/// Value of a launcher that bears on a missile, compared to a gun.
const LAUNCHER_VALUE: f64 = 3.0;
/// Turn that costs as much as a gun that does not bear is worth.
const TURN_VALUE: f64 = 1.5;
/// Angle by which a missile must be inside the limits of a turret, because its bearing changes on the way.
const MARGIN: f64 = 0.035;
/// Angle by which the ordered course leads beyond the needed one, so that the rudder goes hard over at once.
const LEAD: f64 = 0.35;
/// How many times larger the side must look than the ends for a ship to hide it.
const SLIM: f64 = 1.5;

/// Course of an attack from the point of view of a ship.
#[derive(Clone, Debug, Default)]
pub(crate) struct Alarm {
    /// Time of the next look for missiles.
    look: f64,
    /// Time at which it is over unless another missile shows up.
    until: f64,
    /// Course and speed against the last missiles, which the ship keeps until then.
    course: Option<(f64, f64)>,
    /// Time at which that was decided, and the number of missiles then.
    decided: Option<(f64, usize)>,
    /// Decoys released so far, and time of the next one.
    released: u32,
    next: f64,
}

impl Alarm {
    /// Whether missiles come, or have come a moment ago.
    pub(crate) fn is_attack(&self) -> bool {
        self.decided.is_some()
    }
}

/// Missile that comes closer.
struct Threat {
    /// Heading toward it.
    from: f64,
    distance: Option<f64>,
    /// Importance, which rises as it comes near.
    weight: f64,
}

/// Angles to the right of the bow at which a component bears on something, with a margin at both ends.
struct Sector {
    middle: f64,
    half: f64,
}

impl Sector {
    fn new(unit: &Unit, component: usize) -> Sector {
        let Some([left, right]) = sideways(&unit.kind, component) else { return Sector { middle: 0.0, half: f64::INFINITY } };
        let rest = heading(unit.mount(component, 0).direction);
        Sector { middle: rest + (left + right) / 2.0, half: if right - left > TAU - 0.01 { f64::INFINITY } else { (right - left) / 2.0 - MARGIN } }
    }

    fn covers(&self, angle: f64) -> bool {
        wrap(angle - self.middle).abs() <= self.half
    }
}

/// Weapon against missiles, with the radars that have to light up the target for it.
struct Weapon {
    sector: Sector,
    directors: Option<Vec<Sector>>,
    /// Distance below which a missile is left to the guns.
    shortest: f64,
    value: f64,
}

impl Weapon {
    /// Value against a missile that comes from an angle to the right of the bow.
    fn bears(&self, distance: Option<f64>, angle: f64) -> f64 {
        let lit = || self.directors.as_ref().is_none_or(|d| d.iter().any(|s| s.covers(angle)));
        if distance.is_none_or(|d| d >= self.shortest) && self.sector.covers(angle) && lit() { self.value } else { 0.0 }
    }
}

/// How a ship answers an attack.
pub(crate) struct Answer {
    /// Course and speed, unless the ship may stay on its way.
    pub course: Option<(f64, f64)>,
    /// Launcher that releases a decoy.
    pub decoy: Option<usize>,
}

impl World {
    /// Decides how a ship with an ordered course and speed answers the missiles that it knows of or whose seekers its warning receiver hears. On a route, it already watches those that could launch some.
    pub(crate) fn answer_attack(&self, unit: &Unit, spec: &Ship, ordered: (f64, f64), on_route: bool, alarm: &mut Alarm) -> Answer {
        let now = self.time();
        if now < alarm.look {
            return Answer { course: alarm.course, decoy: self.next_decoy(unit, alarm) };
        }
        alarm.look = now + LOOK * if alarm.look == 0.0 { unit.id.phase() } else { 1.0 } - TICK / 2.0;
        let threats = self.approaching(unit);
        if !threats.is_empty() {
            alarm.until = now + CALM_AFTER;
            if alarm.decided.is_none_or(|(time, count)| threats.len() > count || now - time >= DECISION_INTERVAL - TICK / 2.0) {
                alarm.decided = Some((now, threats.len()));
                let mut threats = threats;
                threats.sort_by(|a, b| b.weight.total_cmp(&a.weight));
                threats.truncate(MOST_THREATS);
                alarm.course = self.defensive_course(unit, spec, ordered.0, &threats);
            }
        } else if now >= alarm.until {
            let course = if on_route { self.careful_course(unit, ordered) } else { None };
            *alarm = Alarm { until: now + CARE_INTERVAL, course, look: alarm.look, ..Alarm::default() };
        }
        Answer { course: alarm.course, decoy: self.next_decoy(unit, alarm) }
    }

    /// Course near the ordered one on which the weapons bear on the hostile ships and aircraft that could launch missiles, because a missile leaves no time for a turn after its detection.
    fn careful_course(&self, unit: &Unit, (ordered, speed): (f64, f64)) -> Option<(f64, f64)> {
        let now = self.time();
        let weapons = self.weapons_against_missiles(unit);
        let known = self.known(unit.id).iter().filter(|c| c.hostile && matches!(c.class, Class::Ship | Class::Aircraft)).map(|c| c.at(now) - unit.position);
        let sources: Vec<Threat> = known.filter(|line| line.length() < SOURCE_DISTANCE).map(|line| Threat { from: heading(line), distance: Some(line.length()), weight: 1.0 / line.length().max(1000.0) }).collect();
        if weapons.is_empty() || sources.is_empty() || speed <= 0.0 {
            return None;
        }
        let present = wrap(heading(unit.forward()) - ordered);
        let defence = |steps: f64| Self::defence(&weapons, &sources, ordered + steps * CAREFUL_STEP);
        let smallest = |side: f64| (1..=CAREFUL_TURNS).map(|i| side * i as f64).fold(0.0, |best, steps| if defence(steps) > defence(best) + 0.5 { steps } else { best });
        // The ship stays on the side to which it has turned, unless the other one is clearly better.
        let side = if present < 0.0 { -1.0 } else { 1.0 };
        let (same, other) = (smallest(side), smallest(-side));
        let better = defence(other) - defence(same);
        let steps: f64 = if better > 0.5 || (better > -0.5 && other.abs() + 3.0 < same.abs()) { other } else { same };
        (steps != 0.0).then(|| (ordered + (steps + steps.signum()) * CAREFUL_STEP, speed))
    }

    /// Hostile missiles that will pass the ship closely. Those that have just been stopped count as well, because more of them often come on the same way.
    fn approaching(&self, unit: &Unit) -> Vec<Threat> {
        let now = self.time();
        let known = self.known(unit.id).iter().chain(&unit.senses.fallen).filter(|c| c.hostile && c.class == Class::Missile).filter_map(|c| {
            let line = c.at(now) - unit.position;
            let (time, passes) = closest(line, c.velocity_at(now) - unit.velocity);
            (time > 0.0 && time < FORESIGHT && passes < PASSES).then(|| Threat { from: heading(line), distance: Some(line.length()), weight: 1.0 / (time + 5.0) })
        });
        let heard = unit.senses.threats.iter().filter(|t| t.role == RadarRole::Seeker).map(|t| Threat { from: heading(t.direction), distance: None, weight: 1.0 / (HEARD + 5.0) });
        known.chain(heard).collect()
    }

    /// Course on which most weapons bear and decoys help most, with as little turning as possible, or `None` if the ordered course is as good. A ship that has neither shows missiles its narrow side.
    fn defensive_course(&self, unit: &Unit, spec: &Ship, ordered: f64, threats: &[Threat]) -> Option<(f64, f64)> {
        let present = heading(unit.forward());
        let nearest = threats.iter().max_by(|a, b| a.weight.total_cmp(&b.weight))?;
        let weapons = self.weapons_against_missiles(unit);
        let cloud = self.decoys(unit).map(|(_, echo)| echo).fold(0.0, f64::max);
        if weapons.is_empty() && cloud == 0.0 {
            let s = &unit.kind.def.signature;
            if *s.side < SLIM * s.front.max(*s.rear) {
                return None;
            }
            let bow = wrap(nearest.from - present);
            let turn = if bow.abs() <= PI / 2.0 { bow } else { wrap(bow + PI) };
            return Some((present + turn, *spec.max_speed));
        }
        let defence = |turn: f64| Self::defence(&weapons, threats, present + turn) + hidden_by(unit, cloud, nearest.from, present + turn);
        let value = |turn: f64| defence(turn) - turn.abs() / TURN_VALUE;
        let turns = (1..=36).flat_map(|i| [1.0, -1.0].map(|side| side * i as f64 * PI / 36.0)).map(|turn| (turn, value(turn)));
        let best = turns.fold((0.0, value(0.0)), |best, next| if next.1 > best.1 + 1e-6 { next } else { best }).0;
        let lead = if best == 0.0 { 0.0 } else { LEAD * best.signum() };
        (defence(wrap(ordered - present)) < defence(best) - 1e-6).then_some((present + best + lead, *spec.max_speed))
    }

    /// Value of the weapons that bear on the threats while the ship is on a course, on average over the threats.
    fn defence(weapons: &[Weapon], threats: &[Threat], course: f64) -> f64 {
        let total: f64 = threats.iter().map(|t| t.weight).sum();
        threats.iter().map(|t| t.weight / total * weapons.iter().map(|w| w.bears(t.distance, t.from - course)).sum::<f64>()).sum()
    }

    /// Weapons of the fire controls of a unit that can shoot at missiles, with the radars that have to light up the target for them.
    fn weapons_against_missiles(&self, unit: &Unit) -> Vec<Weapon> {
        let kind = &unit.kind;
        let sector = |i: usize| Sector::new(unit, i);
        let mut all = vec![];
        for (e, _) in kind.equipment.iter().zip(&unit.equipment).filter(|(_, s)| s.active()) {
            let Component::FireControl(control) = &e.spec else { continue };
            if !control.engages.contains(&Class::Missile) {
                continue;
            }
            let directors = || control.directors.iter().filter_map(|d| kind.component(d)).filter(|d| unit.equipment[*d].working).map(sector).collect();
            for i in control.weapons.iter().filter_map(|w| kind.component(w)).filter(|i| unit.equipment[*i].active() && unit.equipment[*i].count > 0) {
                match &kind.equipment[i].spec {
                    Component::Launcher(l) if crate::weapons::suits(l, Class::Missile) => {
                        all.push(Weapon { sector: sector(i), directors: (!control.directors.is_empty()).then(directors), shortest: *l.range[0], value: LAUNCHER_VALUE })
                    }
                    Component::Gun(_) => all.push(Weapon { sector: sector(i), directors: None, shortest: 0.0, value: 1.0 }),
                    _ => {}
                }
            }
        }
        all
    }

    /// Launcher that shall release a decoy now, while a seeker looks at the ship: some at once, and then one after the other as long as enough are left.
    fn next_decoy(&self, unit: &Unit, alarm: &mut Alarm) -> Option<usize> {
        let now = self.time();
        if now < alarm.next || !unit.senses.threats.iter().any(|t| t.role == RadarRole::Seeker) {
            return None;
        }
        let first = alarm.released < FIRST_DECOYS;
        let spare = |i: usize| matches!(&unit.kind.equipment[i].spec, Component::Launcher(l) if unit.equipment[i].count as f64 > DECOY_RESERVE * l.count as f64);
        let launcher = self.decoys(unit).map(|(i, _)| i).find(|i| (first || spare(*i)) && self.can_release(unit, *i, None).is_ok())?;
        alarm.released += 1;
        alarm.next = if alarm.released < FIRST_DECOYS { now } else { now + DECOY_INTERVAL };
        Some(launcher)
    }

    /// Whether a launcher releases a decoy that makes noise in the water.
    pub(crate) fn is_noisy(&self, launcher: &Launcher) -> bool {
        self.kinds.get(&launcher.unit).is_ok_and(|k| k.def.class == Class::Decoy && k.def.noise.is_some())
    }

    /// Loaded launchers of clouds in the air that look like a target, with the radar cross section of the clouds.
    fn decoys<'a>(&'a self, unit: &'a Unit) -> impl Iterator<Item = (usize, f64)> + 'a {
        unit.kind.equipment.iter().enumerate().filter(|(i, _)| unit.equipment[*i].active() && unit.equipment[*i].count > 0).filter_map(|(i, e)| {
            let Component::Launcher(l) = &e.spec else { return None };
            let def = &self.kinds.get(&l.unit).ok()?.def;
            (!l.needs_target && !self.is_noisy(l) && def.class == Class::Decoy && matches!(def.motion, Motion::Cloud(_))).then(|| (i, *def.signature.side))
        })
    }
}

/// Value of a cloud for a ship that a missile approaches from a heading. The ship gets away from the cloud only across the line to the missile, and the cloud has to look larger than the ship does from there.
fn hidden_by(unit: &Unit, cloud: f64, from: f64, course: f64) -> f64 {
    let s = &unit.kind.def.signature;
    let echo = cross_section(&[*s.front, *s.side, *s.rear], along(course), -along(from));
    (from - course).sin().abs() * (cloud / echo.max(1.0) - 0.5).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kind::Kinds;
    use glam::DVec3;
    use kazakiri_data::Library;
    use std::path::Path;

    #[test]
    fn a_ship_expects_more_where_a_missile_has_just_been_stopped() {
        let library = Library::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packs")).unwrap();
        let mut world = World::new(&library, &Kinds::new(&library).unwrap(), &"std:strike".into(), 1).unwrap();
        let (ship, side) = world.find("destroyer").map(|u| (u.id, u.side.unwrap())).unwrap();
        let from = DVec3::new(9000.0, 15.0, 0.0);
        let at = world.get(ship).unwrap().position + from;
        let missile = world.insert(&"std:gannet".into(), world.side("blue"), at, -from.normalize() * 280.0).unwrap();
        world.observe(side, missile).unwrap();
        let counts = |world: &World| (world.known(ship).len(), world.approaching(world.get(ship).unwrap()).len());
        assert_eq!(counts(&world), (1, 1));
        world.hurt(missile, 1e6, Some(ship), None);
        assert_eq!(counts(&world), (0, 1), "it is no contact any more");
        (0..(10.0 / crate::STEP) as usize).for_each(|_| world.step(&[]));
        assert_eq!(counts(&world), (0, 0));
    }
}
