//! Automatic fire control: which contacts it notices, how it shares out its channels, and when launchers of missiles release.

use super::{points_at, suits};
use crate::event::Defence;
use crate::falling::is_undecided;
use crate::gunnery::Mark;
use crate::picture::ContactId;
use crate::setup::has_doors;
use crate::unit::{Engagement, Unit, UnitId};
use crate::world::World;
use kazakiri_data::unit::component::FireControl;
use kazakiri_data::unit::{Class, Component};
use std::collections::BTreeSet;

/// Age of a measurement beyond which automatic fire control does not shoot at a contact.
const STALE: f64 = 8.0;
/// Time after a measurement has become overdue from which a target surprises the crew again when it comes back.
const MISSED: f64 = 3.0;
/// The same for fire in a high arc at targets at rest, and the measured speed up to which they count as such.
const REMEMBERED: f64 = 60.0;
const RESTING: f64 = 3.0;
/// Time between the end of a salvo and the next one at the same target.
const ASSESSMENT: f64 = 1.5;
/// Largest error of direction with which fire radars light up a target.
const DIRECTOR_ERROR: f64 = 0.1;
/// A new target replaces an engaged one that is this many times less urgent, or this many times with missiles on their way.
pub(super) const REPLACE_IDLE: f64 = 2.0;
const REPLACE_BUSY: f64 = 4.0;
/// Average speed that is assumed for launched missiles.
const MISSILE_SPEED: f64 = 600.0;
/// Distance at which weapons begin to turn toward a target, as a multiple of their range.
pub(super) const AHEAD: f64 = 1.3;
/// Shortest and longest time between two looks whether land lies on the way to a target, and the distance for every second of it.
const LOOK: [f64; 2] = [0.4, 2.0];
const LOOK_SPEED: f64 = 5000.0;

/// Contact that a fire control has noticed.
#[derive(Clone, Debug)]
pub(crate) struct Noticed {
    pub contact: ContactId,
    /// Time at which it did, and that from which its measurements have been fresh. The reaction time counts from there, so that what appears again after a while surprises the crew again.
    since: f64,
    fresh: f64,
    /// Components that need a free way to the contact and have one, with the height above its expected place at which they hit it.
    pub exposed: Vec<(usize, f64)>,
    /// Time of the next look at that.
    look: f64,
    /// The unit has orders to attack it.
    ordered: bool,
}

/// Hostile or ordered contact as seen by a fire control.
pub(super) struct Candidate {
    pub contact: ContactId,
    pub class: Class,
    /// It is under water, where only some weapons get to it.
    pub under: bool,
    /// Position expected now.
    mark: Mark,
    pub distance: f64,
    /// Time until it arrives, longer for classes of less importance. The smallest value is the most dangerous.
    pub urgency: f64,
    /// The measurement is fresh, which every weapon needs except those with a high arc.
    pub fresh: bool,
    /// A fire radar measures it now, which guided launchers need.
    lit: bool,
    /// The measurement is fresh, the reaction time is over, and the target is no missile that may still go anywhere.
    pub ready: bool,
    /// The reaction time is over, and it was at rest at a measurement that is not too old for fire in a high arc.
    pub stays: bool,
}

/// Contacts that are under attack already.
#[derive(Default)]
pub(super) struct Work {
    /// One entry for every missile of the unit itself that flies toward a contact.
    own: Vec<ContactId>,
    /// Those that other units of the side attack.
    others: BTreeSet<ContactId>,
}

impl Work {
    /// Number of missiles of the unit that still fly toward a contact.
    fn in_flight(&self, contact: ContactId) -> usize {
        self.own.iter().filter(|c| **c == contact).count()
    }
}

impl World {
    /// Units that a unit has orders to attack.
    fn targets(&self, unit: &Unit) -> Vec<UnitId> {
        unit.orders.given.attack.iter().filter_map(|a| self.progress.appeared.get(a).copied()).collect()
    }

    /// What the missiles and fire controls of a side are busy with, from the point of view of a unit.
    pub(super) fn work(&self, unit: &Unit) -> Work {
        let mut work = Work::default();
        for o in self.units.iter().filter(|o| o.side == unit.side) {
            if o.id != unit.id {
                work.others.extend(o.engagements.iter().map(|e| e.contact));
            }
            let Some(launch) = &o.launch else { continue };
            if let Some(contact) = self.approached_by(o, unit) {
                if launch.by == unit.id {
                    work.own.push(contact);
                } else {
                    work.others.insert(contact);
                }
            }
        }
        work
    }

    /// Remembers since when hostile and ordered contacts are known, and which weapons have a free way to them.
    pub(super) fn notice(&mut self, id: UnitId) {
        let now = self.time();
        let before = std::mem::take(&mut self.get_mut(id).unwrap().noticed);
        let unit = self.get(id).unwrap();
        let equipment = unit.kind.equipment.iter().enumerate().filter(|(i, e)| unit.equipment[*i].active() && unit.equipment[*i].count > 0 && self.needs_free_way(&e.spec));
        let weapons: Vec<(usize, f64)> = equipment
            .map(|(i, e)| match &e.spec {
                Component::Gun(g) => (i, *g.range),
                Component::Launcher(l) => (i, *l.range[1]),
                _ => (i, 0.0),
            })
            .collect();
        let useful = |i: usize, class: Class| if let Component::Launcher(l) = &unit.kind.equipment[i].spec { suits(l, class) } else { true };
        let targets = self.targets(unit);
        // Both lists are sorted by contact.
        let mut noticed = Vec::with_capacity(before.len() + 8);
        let mut before = before.into_iter().peekable();
        for c in self.known(id).iter().filter(|c| c.hostile || targets.contains(&c.unit)) {
            while before.next_if(|n| n.contact < c.id).is_some() {}
            let mut n = before.next_if(|n| n.contact == c.id).unwrap_or(Noticed { contact: c.id, since: now, fresh: now, exposed: vec![], look: now, ordered: false });
            n.ordered = targets.contains(&c.unit);
            if c.is_traced() || now >= c.times.steady + MISSED {
                n.fresh = now;
            }
            if now >= n.look {
                let distance = c.at(now).distance(unit.position);
                let near: Vec<usize> = weapons.iter().filter(|(i, range)| distance <= *range && useful(*i, c.class)).map(|(i, _)| *i).collect();
                n.exposed = if near.is_empty() { vec![] } else { self.exposed(unit, &near, c) };
                // Far away the land between both changes slowly. The looks at many contacts are spread over the time between two of them.
                n.look = now + (distance / LOOK_SPEED).clamp(LOOK[0], LOOK[1]) * (1.0 + 0.5 * (c.id.0 as f64 * 0.618).fract());
            }
            noticed.push(n);
        }
        self.get_mut(id).unwrap().noticed = noticed;
    }

    /// Hostile and ordered contacts that a fire control may shoot at, the most dangerous first.
    pub(super) fn candidates(&self, id: UnitId, control: &FireControl) -> Vec<Candidate> {
        let now = self.time();
        let unit = self.get(id).unwrap();
        // A human may limit the choice.
        let permitted = |contact: ContactId| match unit.defence {
            _ if !unit.manned => true,
            Defence::Free => true,
            Defence::Target => unit.target == Some(contact),
            Defence::Hold => false,
        };
        let ranges = control.weapons.iter().filter_map(|w| unit.kind.component(w)).map(|i| match &unit.kind.equipment[i].spec {
            Component::Launcher(l) => *l.range[1],
            Component::Gun(g) => *g.range,
            _ => 0.0,
        });
        let reach = AHEAD * ranges.fold(0.0, f64::max);
        let dives = control.weapons.iter().filter_map(|w| unit.kind.component(w)).any(|i| self.sinks(&unit.kind.equipment[i].spec).is_some());
        // Everything that has been noticed is known, and both lists are sorted by contact.
        let mut known = self.known(id).iter();
        let mut all: Vec<Candidate> = unit
            .noticed
            .iter()
            .filter_map(|n| Some((n, known.find(|c| c.id == n.contact)?)))
            .filter_map(|(n, c)| {
                let rank = if n.ordered { 0 } else { control.engages.iter().position(|e| *e == c.class).filter(|_| !unit.orders.given.hold_fire)? };
                let (at, velocity) = (c.at(now), c.velocity_at(now));
                let line = at - unit.position;
                let far = line.length_squared() > reach * reach && !unit.engagements.iter().any(|e| e.contact == c.id);
                if far || (c.under && !dives) || !permitted(c.id) {
                    return None;
                }
                let closing = (unit.velocity - velocity).dot(line.normalize_or_zero());
                let urgency = line.length() / closing.max(30.0) * (1 + rank) as f64;
                let mark = Mark { contact: Some(c.id), at, velocity };
                let reacts = |since: f64| now - since >= *control.reaction;
                // The weapons already turn toward a missile whose way is still open, but its fall has to begin before anything can meet it.
                let decided = c.class != Class::Missile || !is_undecided(at, velocity);
                let (fresh, stays) = (c.is_fresh(now, STALE), reacts(n.since) && now - c.seen < REMEMBERED && c.velocity.length() < RESTING);
                Some(Candidate { contact: c.id, class: c.class, under: c.under, mark, distance: line.length(), urgency, fresh, lit: c.is_lit(now), ready: fresh && decided && reacts(n.fresh), stays })
            })
            .collect();
        all.sort_by(|a, b| a.urgency.total_cmp(&b.urgency).then(a.contact.cmp(&b.contact)));
        all
    }

    /// Launcher of a fire control that can reach a candidate with a missile, now or after turning.
    fn launcher_for(&self, unit: &Unit, control: &FireControl, c: &Candidate) -> Option<usize> {
        control.weapons.iter().filter_map(|w| unit.kind.component(w)).find(|i| {
            let spec = &unit.kind.equipment[*i].spec;
            let Component::Launcher(l) = spec else { return false };
            let state = &unit.equipment[*i];
            // Where the target will be when a missile arrives decides whether it stays within reach.
            let later = c.mark.at + c.mark.velocity * (c.distance / MISSILE_SPEED);
            let farthest = c.distance.max(unit.position.distance(later));
            // A launcher that is not out leaves the target to others, unless it only has to open its doors.
            let loaded = state.active() && (state.out >= 1.0 || has_doors(spec)) && state.count > 0 && !state.is_occupied(self.time());
            c.fresh && !c.under && (c.lit || !l.guided) && loaded && self.open(unit, *i, c.contact) && suits(l, c.class) && c.distance >= *l.range[0] && farthest <= *l.range[1] && self.shell(spec).is_none() && self.can_point(unit, *i, &c.mark)
        })
    }

    /// Distributes the channels of a fire control among the candidates. Targets keep their channel until they are out of reach or far more dangerous ones appear.
    pub(super) fn assign(&mut self, id: UnitId, index: usize, control: &FireControl, candidates: &[Candidate], work: &Work) {
        let unit = self.get(id).unwrap();
        let directors: Vec<usize> = control.directors.iter().filter_map(|d| unit.kind.component(d)).filter(|d| unit.equipment[*d].working).collect();
        let channels = if control.directors.is_empty() { control.channels as usize } else { directors.len().min(control.channels as usize) };
        let busy = |e: &Engagement| work.in_flight(e.contact) > 0;
        let find = |contact: ContactId| candidates.iter().find(|c| c.contact == contact);
        let mut kept: Vec<Engagement> = unit.engagements.iter().filter(|e| e.control == index && find(e.contact).is_some_and(|c| busy(e) || self.launcher_for(unit, control, c).is_some())).cloned().collect();
        kept.sort_by(|a, b| find(a.contact).unwrap().urgency.total_cmp(&find(b.contact).unwrap().urgency));
        kept.truncate(channels);
        for c in candidates {
            let engaged = |list: &[Engagement]| list.iter().any(|e| e.contact == c.contact);
            let replaceable = |e: &&Engagement| find(e.contact).unwrap().urgency > c.urgency * if busy(e) { REPLACE_BUSY } else { REPLACE_IDLE };
            let full = kept.len() >= channels;
            let worst = if full { kept.iter().filter(replaceable).max_by(|a, b| find(a.contact).unwrap().urgency.total_cmp(&find(b.contact).unwrap().urgency)).map(|e| e.contact) } else { None };
            if full && worst.is_none() {
                // The candidates that follow are less urgent.
                break;
            }
            if engaged(&kept) || engaged(&unit.engagements) || work.others.contains(&c.contact) || self.launcher_for(unit, control, c).is_none() {
                continue;
            }
            kept.retain(|e| Some(e.contact) != worst);
            // Missiles from an earlier engagement of the same target count for the salvo.
            let shots = work.in_flight(c.contact) as u32;
            kept.push(Engagement { control: index, contact: c.contact, director: None, shots, next: 0.0 });
        }
        for i in 0..kept.len() {
            let mark = &find(kept[i].contact).unwrap().mark;
            let sees = |d: usize| directors.contains(&d) && self.can_point(unit, d, mark);
            if !kept[i].director.is_some_and(sees) {
                kept[i].director = directors.iter().copied().find(|d| sees(*d) && !kept.iter().any(|e| e.director == Some(*d)));
            }
        }
        let names: Vec<usize> = control.directors.iter().filter_map(|d| unit.kind.component(d)).collect();
        let unit = self.get_mut(id).unwrap();
        for d in names {
            let state = &mut unit.equipment[d];
            state.aim = kept.iter().find(|e| e.director == Some(d)).map(|e| e.contact);
            state.on = state.aim.is_some();
        }
        unit.engagements.retain(|e| e.control != index);
        unit.engagements.extend(kept);
    }

    /// Points launchers at the engaged targets and releases when everything is ready.
    pub(super) fn shoot(&mut self, id: UnitId, index: usize, control: &FireControl, candidates: &[Candidate], work: &mut Work) {
        let now = self.time();
        let mut claimed = vec![];
        for n in 0..self.get(id).unwrap().engagements.len() {
            let unit = self.get(id).unwrap();
            let mut e = unit.engagements[n].clone();
            let Some(c) = candidates.iter().find(|c| c.contact == e.contact).filter(|_| e.control == index) else { continue };
            if e.shots > 0 && work.in_flight(e.contact) == 0 {
                (e.shots, e.next) = (0, now + ASSESSMENT);
            }
            if e.shots < control.salvo
                && let Some(launcher) = self.launcher_for(unit, control, c)
            {
                let lights = |d: usize| self.bearing(unit, d, &c.mark).is_some_and(|b| points_at(unit, d, &b, DIRECTOR_ERROR));
                let lit = control.directors.is_empty() || e.director.is_some_and(lights);
                if !claimed.contains(&launcher) {
                    claimed.push(launcher);
                    self.get_mut(id).unwrap().equipment[launcher].aim = Some(e.contact);
                    if lit && c.ready && now >= e.next && self.release_from(id, launcher, Some(e.contact)).is_ok() {
                        e.shots += 1;
                        work.own.push(e.contact);
                    }
                }
            }
            self.get_mut(id).unwrap().engagements[n] = e;
        }
    }
}
