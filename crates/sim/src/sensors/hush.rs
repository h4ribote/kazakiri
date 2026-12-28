//! Silence of radars: automatic crews switch theirs on only when a target is near, as long as others watch for them, and hide from missiles that may home on them.

use super::{Antenna, Scene, Senses};
use crate::approach::closest;
use crate::falling::{Flight, flight, is_undecided};
use crate::kind::Kind;
use crate::picture::ContactId;
use crate::unit::Unit;
use crate::world::{STEPS_PER_TICK, World};
use glam::DVec3;
use kazakiri_data::unit::component::{Datalink, Radar, RadarRole};
use kazakiri_data::unit::{Class, Component};
use std::sync::Arc;

/// Ticks between two decisions of a crew.
const DECIDING: u64 = 10;
/// Time in seconds after the last target within the distance for which a radar goes on, and after a missile must have passed for which it stays silent.
const LINGER: f64 = 10.0;
/// Distance in metres at which a missile passes on its present course that counts as aimed at the unit.
const AIMED: f64 = 300.0;

/// A radar whose crew decides about its silence, by the index of its component.
struct Shy {
    component: usize,
    quiet_beyond: Option<f64>,
    ducks_after: Option<f64>,
}

fn shy(kind: &Kind) -> Vec<Shy> {
    let rules = |r: &Radar| (r.quiet_beyond.map(|d| *d), r.ducks_after.map(|t| *t));
    let radars = kind.equipment.iter().enumerate().filter_map(|(i, e)| if let Component::Radar(r) = &e.spec { Some((i, rules(r))) } else { None });
    radars.filter(|(_, (beyond, after))| beyond.is_some() || after.is_some()).map(|(component, (quiet_beyond, ducks_after))| Shy { component, quiet_beyond, ducks_after }).collect()
}

/// The missile that comes toward a place the soonest, with the time in seconds until it passes. A ballistic one does not mind radars.
fn aimed(senses: &Senses, place: DVec3, now: f64) -> Option<(ContactId, f64)> {
    let missiles = senses.known.iter().filter(|c| c.hostile && c.class == Class::Missile);
    let guided = missiles.map(|c| (c.id, c.at(now), c.velocity_at(now))).filter(|(_, at, velocity)| flight(*at, *velocity, |_| 0.0) == Flight::Other && !is_undecided(*at, *velocity));
    let coming = guided.map(|(id, at, velocity)| (id, closest(at - place, velocity))).filter(|(_, (time, passes))| *time > 0.0 && *passes < AIMED);
    coming.map(|(id, (time, _))| (id, time)).min_by(|a, b| a.1.total_cmp(&b.1))
}

impl World {
    /// Lets the radars of every unit that have a rule for it work or rest. They always work for a human, who has a switch.
    pub(super) fn hush(&mut self, now: f64) {
        let turn = self.steps / STEPS_PER_TICK;
        let crews: Vec<(usize, Vec<Shy>)> = self.units.iter().enumerate().filter(|(_, u)| u.alive() && (turn + u.id.0 as u64).is_multiple_of(DECIDING)).map(|(i, u)| (i, shy(&u.kind))).filter(|(_, r)| !r.is_empty()).collect();
        if crews.is_empty() {
            return;
        }
        let kinds: Vec<Arc<Kind>> = self.units.iter().map(|u| u.kind.clone()).collect();
        let scene = Scene::new(&self.units, &kinds, self.pictures.len(), |a, b| self.hostile(Some(a), Some(b)), now);
        for (i, radars) in crews {
            let unit = &self.units[i];
            let manned = unit.manned;
            let is_near = |shy: &Shy| {
                let (Component::Radar(spec), Some(distance)) = (&unit.kind.equipment[shy.component].spec, shy.quiet_beyond) else { return false };
                unit.senses.known.iter().any(|c| c.hostile && c.class.sought(&spec.detects) && c.at(now).distance(unit.position) < distance)
            };
            let needed = if radars.iter().any(is_near) { Some(now) } else { unit.senses.needed };
            let hides = radars.iter().any(|r| r.quiet_beyond.is_some()) && needed.is_none_or(|time| now - time > LINGER);
            let rests = !manned && hides && self.is_told(&scene, i, now);
            let unit = &mut self.units[i];
            unit.senses.needed = needed;
            let menace = aimed(&unit.senses, unit.position, now);
            unit.senses.menaced = menace.map(|_| unit.senses.menaced.unwrap_or(now));
            for Shy { component, quiet_beyond, ducks_after } in radars {
                if let Some((id, time)) = menace.filter(|_| ducks_after.zip(unit.senses.menaced).is_some_and(|(after, since)| now - since >= after)) {
                    // The missile fades from the sight of a silent radar, but its arrival can be foretold.
                    unit.senses.ducks = Some((id, now + time + LINGER));
                }
                let ducked = ducks_after.is_some() && unit.senses.hides(now);
                unit.equipment[component].hushed = !manned && ((rests && quiet_beyond.is_some()) || ducked);
            }
        }
    }

    /// Whether a relay on a net of a unit hears a unit elsewhere that searches with its radar.
    fn is_told(&mut self, scene: &Scene, unit: usize, now: f64) -> bool {
        let World { airwaves, terrain, statics, units, .. } = self;
        let me = units[unit].id;
        let owner = |l: &Antenna<Datalink>| scene.bodies[l.body].id;
        let mut joins = |a: &Antenna<Datalink>, b: &Antenna<Datalink>| {
            let same = a.body != b.body && a.spec.net == b.spec.net && scene.bodies[a.body].side == scene.bodies[b.body].side;
            same && airwaves.joins(terrain, statics, scene, [a, b], now)
        };
        let searches = |body: usize| scene.radars.iter().any(|r| r.body == body && r.spec.role == RadarRole::Search);
        for own in scene.links.iter().filter(|l| owner(l) == me) {
            for inner in scene.links.iter().filter(|l| owner(l) != me) {
                let outer = || scene.links.iter().filter(|l| l.body == inner.body && l.component != inner.component && (l.spec.relays || inner.spec.relays));
                if outer().next().is_none() || !joins(inner, own) {
                    continue;
                }
                if outer().any(|out| scene.links.iter().filter(|far| owner(far) != me && searches(far.body)).any(|far| joins(far, out))) {
                    return true;
                }
            }
        }
        false
    }

    /// Seconds until a missile that comes toward a unit passes it, as far as the unit knows, if it may home on radars.
    pub fn menace(&self, unit: &Unit) -> Option<f64> {
        aimed(&unit.senses, unit.position, self.time()).map(|(_, time)| time)
    }
}

impl Senses {
    /// Whether the radars of the unit still hide from a missile. Its end, once it is known, brings them back.
    fn hides(&self, now: f64) -> bool {
        self.ducks.is_some_and(|(id, until)| now < until && !self.fallen.iter().any(|f| f.id == id))
    }
}
