//! Ships and submarines that hunt by order: what their crews know, and how their decisions are carried out.
//!
//! `stalker` decides for submarines and `hunter` for ships on the surface. Both read only a `Scene`, which holds what the own sonars, sensors and nets have told, the chart and the state of the own ship, so that no decision depends on where anybody really is.

use super::{depth, hunter, stalker};
use crate::event::Refusal;
use crate::picture::ContactId;
use crate::pilot::launchers;
use crate::sound::LOUD;
use crate::unit::{MotionState, Unit, UnitId};
use crate::vehicle::block::flat;
use crate::weapons::suits;
use crate::world::World;
use glam::{DVec2, DVec3};
use kazakiri_data::unit::component::Launcher;
use kazakiri_data::unit::motion::Ship;
use kazakiri_data::unit::{Class, Component, Motion};
use kazakiri_terrain::Terrain;

pub(super) const KNOT: f64 = 1852.0 / 3600.0;
/// Time in seconds between two decisions.
const THINKING: f64 = 1.0;
/// Longest way of a torpedo to its target, as a share of the range of its launcher. The rest lets it catch up with a target that runs away.
const WAY: f64 = 0.4;
/// Water that a place needs below the keel to be worth going there.
const ROOM: f64 = 10.0;

/// Ways to attack something in the water.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Arm {
    Torpedo,
    /// Fired at the water above the target, where it sinks.
    Rocket,
    /// Rolls into the water at the ship itself.
    Charge,
}

/// Launcher that serves one of these ways.
pub(super) struct Weapon<'a> {
    pub arm: Arm,
    pub launcher: &'a Launcher,
    /// Speed of a torpedo, or that with which the others sink.
    pub speed: f64,
    pub left: u32,
}

/// Something that the crew hunts, as far as it knows it.
#[derive(Clone, Debug)]
pub(super) struct Prey {
    pub id: ContactId,
    unit: UnitId,
    pub class: Class,
    /// The orders name it.
    pub ordered: bool,
    /// Expected place and velocity, and the standard deviation of the place.
    pub at: DVec3,
    pub velocity: DVec3,
    pub error: f64,
    /// The place is known well enough for a contact.
    pub fixed: bool,
    /// Depth that an echo has told.
    pub depth: Option<f64>,
    pub strength: f64,
    /// It is a ship that makes much noise, and therefore a large or a fast one.
    pub loud: bool,
    /// Time of the last sign of it.
    pub time: f64,
    /// Own torpedoes that run toward it.
    pub running: usize,
    /// No land lies in the water between both.
    pub open: bool,
}

/// Last sign of something that is lost.
#[derive(Clone, Copy, Debug)]
pub(super) struct Sign {
    /// Unit that has left it, by which its known end ends the search. The shooter of a torpedo is unknown.
    unit: Option<UnitId>,
    pub at: DVec3,
    pub velocity: DVec3,
    /// Standard deviation of the place.
    pub error: f64,
    pub time: f64,
}

impl Sign {
    pub fn of(prey: &Prey) -> Sign {
        Sign { unit: Some(prey.unit), at: prey.at, velocity: prey.velocity, error: prey.error, time: prey.time }
    }

    /// Place from which somebody shoots now.
    pub fn of_shot(at: DVec3, now: f64) -> Sign {
        Sign { unit: None, at, velocity: DVec3::ZERO, error: 0.0, time: now }
    }
}

/// Everything that a decision may depend on.
pub(super) struct Scene<'a> {
    pub now: f64,
    pub unit: &'a Unit,
    pub spec: &'a Ship,
    pub heading: f64,
    pub zone: (DVec3, f64),
    pub classes: &'a [Class],
    /// Those that the orders name come first, and then the nearest one.
    pub prey: Vec<Prey>,
    /// Way to where a hostile torpedo near the ship is expected.
    pub torpedo: Option<DVec3>,
    pub weapons: Vec<Weapon<'a>>,
    /// Range of a ping that could be sent now.
    pub ping: Option<f64>,
    /// Ships on the surface that hunt in the same zone, the own one among them, in the order in which they appeared.
    pub partners: Vec<(UnitId, DVec3)>,
    pub terrain: &'a Terrain,
}

impl Scene<'_> {
    pub fn here(&self) -> DVec3 {
        self.unit.position.with_y(0.0)
    }

    /// Loaded weapon of a kind that is made for a class.
    pub fn weapon(&self, arm: Arm, class: Class) -> Option<&Weapon<'_>> {
        self.weapons.iter().find(|w| w.arm == arm && class.attacked(&w.launcher.against))
    }

    /// Whether a torpedo that is released now gets to the prey, which goes on meanwhile.
    pub fn runs_to(&self, prey: &Prey) -> bool {
        let line = prey.at - self.here();
        self.weapon(Arm::Torpedo, prey.class).is_some_and(|w| {
            let [near, far] = [*w.launcher.range[0], *w.launcher.range[1]];
            prey.open && line.length() > near && meeting(line, prey.velocity, w.speed).is_some_and(|time| time * w.speed < WAY * far)
        })
    }

    /// Whether the crew has noticed or been told that whoever has left a sign has come to its end.
    pub fn is_settled(&self, sign: &Sign) -> bool {
        sign.unit.is_some_and(|unit| self.unit.senses.lost.contains(&unit))
    }

    pub fn is_deep(&self, at: DVec3) -> bool {
        self.terrain.ground(at.x, at.z) < -room(self.spec)
    }
}

/// Depth of the water in which a ship hunts, for a submarine at periscope depth.
pub(crate) fn room(spec: &Ship) -> f64 {
    depth(spec) + spec.dive.as_ref().map_or(0.0, |d| *d.periscope) + ROOM
}

/// What a crew does until the next decision.
#[derive(Clone, Debug, Default)]
pub(crate) struct Plan {
    /// It deals with something that it has found, which comes before a route.
    pub engaged: bool,
    pub course: f64,
    pub speed: f64,
    /// Depth to order, on submarines.
    pub depth: Option<f64>,
    pub target: Option<(ContactId, Class)>,
    pub(super) fire: Option<Arm>,
    pub ping: bool,
}

/// Progress of a hunt.
#[derive(Clone, Debug, Default)]
pub(crate) struct Chase {
    pub plan: Option<Plan>,
    next: f64,
    boat: stalker::Stalk,
    ship: hunter::Sweep,
}

/// Time after which something with a speed that starts now can meet something else, given the line to it and its velocity.
pub(super) fn meeting(line: DVec3, velocity: DVec3, speed: f64) -> Option<f64> {
    let (a, b, c) = (velocity.length_squared() - speed * speed, line.dot(velocity), line.length_squared());
    if a.abs() < 1e-6 {
        return (b < 0.0).then(|| -c / (2.0 * b));
    }
    let root = (b * b - a * c).sqrt();
    // Without a solution the root is no number, which no comparison accepts.
    [(-b - root) / a, (-b + root) / a].into_iter().filter(|t| *t >= 0.0).min_by(f64::total_cmp)
}

impl World {
    /// Decides about a ship that hunts, or gives the decision that still holds. `None` without the order.
    pub(super) fn go_hunting(&self, unit: &Unit, spec: &Ship, chase: &mut Chase) -> Option<Plan> {
        let hunt = unit.orders.given.hunt.as_ref()?;
        let zone = self.progress.mission.zones.get(&hunt.zone)?;
        let now = self.time();
        if now >= chase.next || chase.plan.is_none() {
            let (x, z) = zone.at.xz();
            let scene = self.scene(unit, spec, &hunt.classes, (DVec3::new(x, 0.0, z), *zone.radius))?;
            chase.next = now + THINKING;
            chase.plan = Some(if spec.dive.is_some() { stalker::decide(&scene, &mut chase.boat) } else { hunter::decide(&scene, &mut chase.ship) });
        }
        chase.plan.clone()
    }

    fn scene<'a>(&'a self, unit: &'a Unit, spec: &'a Ship, classes: &'a [Class], zone: (DVec3, f64)) -> Option<Scene<'a>> {
        let MotionState::Ship(state) = &unit.motion else { return None };
        let weapons = launchers(unit).filter_map(|(i, launcher)| {
            let (arm, speed) = self.arm(&unit.kind.equipment[i].spec)?;
            Some(Weapon { arm, launcher, speed, left: unit.equipment[i].count })
        });
        let hunts = |u: &&Unit| u.alive() && !u.manned && u.side == unit.side && u.orders.given.hunt.as_ref().map(|h| &h.zone) == unit.orders.given.hunt.as_ref().map(|h| &h.zone) && matches!(&u.kind.def.motion, Motion::Ship(s) if s.dive.is_none());
        Some(Scene {
            now: self.time(),
            unit,
            spec,
            heading: state.heading,
            zone,
            classes,
            prey: self.prey(unit, classes, zone),
            torpedo: self.torpedoes_near(unit.id).first().copied(),
            weapons: weapons.collect(),
            ping: self.can_ping(unit).ok().and_then(|i| if let Component::Sonar(s) = &unit.kind.equipment[i].spec { s.ping.map(|p| *p) } else { None }),
            partners: self.units.iter().filter(hunts).map(|u| (u.id, u.position.with_y(0.0))).collect(),
            terrain: &self.terrain,
        })
    }

    /// Way in which a component attacks what is in the water, with the speed of what it releases there.
    fn arm(&self, spec: &Component) -> Option<(Arm, f64)> {
        let Component::Launcher(l) = spec else { return None };
        match &self.kinds.get(&l.unit).ok()?.def.motion {
            Motion::Torpedo(t) => Some((Arm::Torpedo, *t.speed)),
            Motion::Missile(m) => Some((if l.needs_target { Arm::Rocket } else { Arm::Charge }, *m.sinks?)),
            _ => None,
        }
    }

    /// Hostile units that a unit hears or knows a place of: those that it has orders to attack, and those of some classes that may be in a zone. A look at one tells more than its sound for a while.
    fn prey(&self, unit: &Unit, classes: &[Class], (middle, radius): (DVec3, f64)) -> Vec<Prey> {
        let now = self.time();
        let named: Vec<UnitId> = self.assigned(unit).collect();
        let (sounds, known) = (self.sounds(unit.id), self.known(unit.id));
        let running = |id: ContactId| self.units.iter().filter(|u| u.alive() && u.torpedo().is_some() && u.launch.is_some_and(|l| l.by == unit.id && l.target.and_then(|t| t.contact) == Some(id))).count();
        let seen = known.iter().filter(|c| c.hostile && (named.contains(&c.unit) || classes.contains(&c.class)) && !(c.yields_to_sound(now) && sounds.iter().any(|s| s.id == c.id)));
        let seen = seen.map(|c| Prey { id: c.id, unit: c.unit, class: c.class, ordered: named.contains(&c.unit), at: c.at(now).with_y(0.0), velocity: c.velocity_at(now).with_y(0.0), error: c.estimate.error(now), fixed: true, depth: None, strength: 1.0, loud: false, time: c.seen, running: running(c.id), open: true });
        let heard = sounds.iter().filter(|s| s.hostile == Some(true) && !known.iter().any(|c| c.id == s.id && !c.yields_to_sound(now)));
        let heard = heard.filter_map(|s| {
            let ordered = named.contains(&s.unit);
            let (class, plot) = (s.class.filter(|c| ordered || classes.contains(c))?, s.plot(now));
            let wide = |v: DVec2| DVec3::new(v.x, 0.0, v.y);
            Some(Prey { id: s.id, unit: s.unit, class, ordered, at: wide(plot.at), velocity: wide(plot.velocity), error: plot.ellipse().0[0], fixed: s.is_fixed(), depth: s.depth, strength: s.strength, loud: self.loudness(s).is_some_and(|noise| noise > LOUD), time: s.time, running: running(s.id), open: true })
        });
        let here = flat(unit.position);
        let mut all: Vec<Prey> = seen.chain(heard).filter(|p| p.ordered || p.at.distance(middle) < radius + p.error).map(|p| Prey { open: self.has_water(unit, p.at), ..p }).collect();
        all.sort_by(|a, b| b.ordered.cmp(&a.ordered).then(flat(a.at).distance(here).total_cmp(&flat(b.at).distance(here))).then(a.id.cmp(&b.id)));
        all
    }

    /// Launcher that carries out the attack of a plan now, and the contact at which it releases.
    pub(super) fn strikes_with(&self, unit: &Unit, plan: &Plan) -> Option<(usize, Option<ContactId>)> {
        let (arm, (target, class)) = (plan.fire?, plan.target?);
        launchers(unit).find_map(|(i, l)| {
            let spec = &unit.kind.equipment[i].spec;
            if self.arm(spec).is_none_or(|(a, _)| a != arm) {
                return None;
            }
            let aimed = arm != Arm::Charge;
            let fits = if aimed { suits(l, class) } else { class.attacked(&l.against) };
            let target = aimed.then_some(target);
            // Doors that are still closed open at the first try.
            let ready = matches!(self.can_release(unit, i, target), Ok(()) | Err(Refusal::Folded));
            (fits && ready && target.is_none_or(|t| self.open(unit, i, t))).then_some((i, target))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_meeting_needs_enough_speed_or_the_right_side() {
        assert_eq!(meeting(DVec3::X * 100.0, DVec3::ZERO, 10.0), Some(10.0));
        assert_eq!(meeting(DVec3::X * 100.0, DVec3::NEG_X * 10.0, 10.0), Some(5.0), "both go toward each other equally fast");
        assert_eq!(meeting(DVec3::X * 100.0, DVec3::X * 10.0, 10.0), None);
        assert_eq!(meeting(DVec3::X * 100.0, DVec3::X * 20.0, 10.0), None, "it is faster and runs away");
        let across = meeting(DVec3::X * 100.0, DVec3::Z * 6.0, 10.0).unwrap();
        assert!((across - 12.5).abs() < 1e-9 && (DVec3::X * 100.0 + DVec3::Z * 6.0 * across).length() - 10.0 * across < 1e-9);
    }
}
