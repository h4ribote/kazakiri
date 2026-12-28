//! Automatic fire of guns and cannons.

use super::control::{AHEAD, Candidate, REPLACE_IDLE};
use super::suits;
use crate::gunnery::Bearing;
use crate::picture::ContactId;
use crate::unit::UnitId;
use crate::world::World;
use kazakiri_data::unit::Component;
use kazakiri_data::unit::component::FireControl;

/// Gun or cannon for which a fire control has found a target.
pub(super) struct Served {
    pub component: usize,
    /// The target, or `None` for a mere place.
    pub contact: Option<ContactId>,
    pub bearing: Bearing,
    /// Nothing keeps the weapon from firing at it.
    pub fires: bool,
}

impl World {
    /// Lets every gun and cannon follow the most dangerous target in its reach, and fires the cannons. Notes those that have found one.
    pub(super) fn fire_barrels(&mut self, id: UnitId, control: &FireControl, candidates: &[Candidate], served: &mut Vec<Served>) {
        let now = self.time();
        let kind = self.get(id).unwrap().kind.clone();
        for i in control.weapons.iter().filter_map(|w| kind.component(w)) {
            let unit = self.get(id).unwrap();
            let (state, spec) = (&unit.equipment[i], &kind.equipment[i].spec);
            let (shortest, longest, launcher) = match spec {
                Component::Gun(g) => (0.0, *g.range, None),
                Component::Launcher(l) if self.shell(spec).is_some() => (*l.range[0], *l.range[1], Some(l)),
                _ => continue,
            };
            if !state.active() || state.count == 0 || state.is_occupied(now) {
                continue;
            }
            // What does not get to the target yet is no reason to look away from it.
            let aims = |c: &Candidate, hits: bool| {
                if hits && !(c.fresh || c.stays) {
                    return None;
                }
                let mark = self.aim(unit, i, Some(c.contact))?;
                let bearing = self.bearing(unit, i, &mark).or_else(|| (!hits).then(|| self.straight(unit, i, &mark)));
                // The long flight of a high arc only suits targets that stay where they are, away from the own side. A flat shot needs to know where the target is now.
                let lands = |b: &Bearing| !hits || if b.charge.is_some() { c.stays && !self.spares(unit, mark.at) } else { c.fresh };
                bearing.filter(|b| self.allows(unit, i, b) && lands(b)).map(|b| (mark, b))
            };
            let sinks = self.sinks(spec).is_some();
            let suitable = |c: &Candidate, reach: f64| (sinks || !c.under) && (shortest..=reach).contains(&c.distance) && launcher.is_none_or(|l| suits(l, c.class));
            let first = |reach: f64, wanted: &dyn Fn(&Candidate) -> bool, hits: bool| candidates.iter().filter(|c| suitable(c, reach) && wanted(c)).find_map(|c| Some((c, aims(c, hits)?)));
            let open = |c: &Candidate| self.open(unit, i, c.contact);
            let urgent = first(longest, &open, true);
            // A barrel stays with its target until a far more dangerous one appears.
            let stays = |u: &Candidate| first(longest, &|c| Some(c.contact) == state.aim && open(c), true).filter(|(c, _)| c.urgency <= u.urgency * REPLACE_IDLE);
            let target = urgent.map(|(u, aim)| if Some(u.contact) == state.aim { (u, aim) } else { stays(u).unwrap_or((u, aim)) });
            let within = target.is_some();
            // Without anything to shoot at, barrels turn toward targets behind land, or a little before they come into range, or toward the last place of one that is out of sight. An order to bombard leaves them something to shoot at.
            let bombards = launcher.is_some_and(|l| l.releases_at_places()) && unit.orders.given.bombard.is_some() && !unit.manned;
            let waits = || first(longest, &|c| c.fresh, false).or_else(|| first(longest * AHEAD, &|c| c.fresh, false)).or_else(|| first(longest, &|_| true, false)).filter(|_| !bombards);
            let Some((c, (mark, bearing))) = target.or_else(waits) else { continue };
            let place = mark.at + mark.velocity * bearing.time;
            let ready = if bearing.charge.is_some() { c.stays && unit.is_steady() } else { c.ready };
            let fires = within && ready && unit.works(i) && now >= state.ready && self.settled(unit, i, &bearing) && !self.endangers(unit, i, place, c.contact);
            served.push(Served { component: i, contact: Some(c.contact), bearing, fires });
            self.get_mut(id).unwrap().equipment[i].aim = Some(c.contact);
            if fires && launcher.is_some() {
                _ = self.release_from(id, i, Some(c.contact));
            }
        }
    }
}
