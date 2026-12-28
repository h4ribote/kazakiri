//! Silence of radars: automatic crews switch theirs on only when a target is near, as long as others watch for them.

use super::{Antenna, Scene};
use crate::kind::Kind;
use crate::unit::Unit;
use crate::world::{STEPS_PER_TICK, World};
use kazakiri_data::unit::Component;
use kazakiri_data::unit::component::{Datalink, Radar, RadarRole};
use std::sync::Arc;

/// Ticks between two decisions of a crew.
const DECIDING: u64 = 10;
/// Time in seconds after the last target within the distance for which a radar goes on.
const LINGER: f64 = 10.0;

fn quiet(radar: &Radar) -> Option<f64> {
    radar.quiet_beyond.map(|d| *d)
}

impl World {
    /// Lets the quiet radars of every unit work or rest. They always work for a human, who has a switch.
    pub(super) fn hush(&mut self, now: f64) {
        let turn = self.steps / STEPS_PER_TICK;
        let radars = |u: &Unit| u.kind.equipment.iter().enumerate().filter_map(|(i, e)| if let Component::Radar(r) = &e.spec { Some((i, quiet(r)?)) } else { None }).collect::<Vec<_>>();
        let crews: Vec<(usize, Vec<(usize, f64)>)> = self.units.iter().enumerate().filter(|(_, u)| u.alive() && (turn + u.id.0 as u64).is_multiple_of(DECIDING)).map(|(i, u)| (i, radars(u))).filter(|(_, r)| !r.is_empty()).collect();
        if crews.is_empty() {
            return;
        }
        let kinds: Vec<Arc<Kind>> = self.units.iter().map(|u| u.kind.clone()).collect();
        let scene = Scene::new(&self.units, &kinds, self.pictures.len(), |a, b| self.hostile(Some(a), Some(b)), now);
        for (i, radars) in crews {
            let unit = &self.units[i];
            let manned = unit.manned;
            let is_near = |(component, distance): &(usize, f64)| {
                let Component::Radar(spec) = &unit.kind.equipment[*component].spec else { return false };
                unit.senses.known.iter().any(|c| c.hostile && c.class.sought(&spec.detects) && c.at(now).distance(unit.position) < *distance)
            };
            let needed = if radars.iter().any(is_near) { Some(now) } else { unit.senses.needed };
            let rests = !manned && needed.is_none_or(|time| now - time > LINGER) && self.is_told(&scene, i, now);
            let unit = &mut self.units[i];
            unit.senses.needed = needed;
            for (component, _) in radars {
                unit.equipment[component].hushed = rests;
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
}
