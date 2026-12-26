//! Launchers, guns and automatic fire control.

use crate::event::{Defence, Event, Refusal};
use crate::gunnery::{Bearing, Mark};
use crate::kind::Kind;
use crate::picture::{Contact, ContactId, find};
use crate::ship::{heading, wrap};
use crate::unit::{Engagement, Launch, Unit, UnitId};
use crate::world::{TICK, World};
use glam::{DQuat, DVec3};
use kazakiri_data::unit::component::{FireControl, Gun, Launcher, Turret};
use kazakiri_data::unit::{Class, Component, Motion};
use std::collections::BTreeSet;
use std::f64::consts::{PI, TAU};

/// Age of a measurement beyond which automatic fire control does not shoot at a contact.
const STALE: f64 = 8.0;
/// Time between the end of a salvo and the next one at the same target.
const ASSESSMENT: f64 = 1.5;
/// Flight time after which a missile that does not approach its target counts as a miss.
const TURN_IN: f64 = 4.0;
/// Largest error of direction with which launchers, fire radars and guns do their work.
pub(crate) const LAUNCHER_ERROR: f64 = 0.05;
const DIRECTOR_ERROR: f64 = 0.1;
pub(crate) const GUN_ERROR: f64 = 0.03;
/// A new target replaces an engaged one that is this many times less urgent, or this many times with missiles on their way.
const REPLACE_IDLE: f64 = 2.0;
const REPLACE_BUSY: f64 = 4.0;
/// Average speed that is assumed for launched missiles.
const MISSILE_SPEED: f64 = 600.0;
/// Distance at which weapons begin to turn toward a target, as a multiple of their range.
const AHEAD: f64 = 1.3;
/// Shortest and longest time between two looks whether land lies on the way to a target, and the distance for every second of it.
const LOOK: [f64; 2] = [0.4, 2.0];
const LOOK_SPEED: f64 = 5000.0;

/// Contact that a fire control has noticed.
#[derive(Clone, Debug)]
pub(crate) struct Noticed {
    pub contact: ContactId,
    /// Time at which it did, from which the reaction time counts.
    since: f64,
    /// Components that need a free way to the contact and have one, with the height above its expected place at which they hit it.
    pub exposed: Vec<(usize, f64)>,
    /// Time of the next look at that.
    look: f64,
    /// The unit has orders to attack it.
    ordered: bool,
}

/// Hostile or ordered contact as seen by a fire control.
struct Candidate {
    contact: ContactId,
    class: Class,
    /// Position expected now.
    mark: Mark,
    distance: f64,
    /// Time until it arrives, longer for classes of less importance. The smallest value is the most dangerous.
    urgency: f64,
    /// The reaction time is over and the measurement is fresh.
    ready: bool,
}

/// Contacts that are under attack already.
#[derive(Default)]
struct Work {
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

/// How a launcher, a gun or a fire radar turns.
pub(crate) fn turret(kind: &Kind, component: usize) -> Option<&Turret> {
    kind.equipment[component].turret.as_ref()
}

/// Limits to the left and right of the rest position within which a component turns together with the turret that carries it, or `None` if it does not turn.
pub(crate) fn sideways(kind: &Kind, component: usize) -> Option<[f64; 2]> {
    let t = turret(kind, component)?;
    let carried = kind.equipment[component].base.and_then(|b| turret(kind, b)).map_or([0.0; 2], |b| [*b.azimuth[0], *b.azimuth[1]]);
    Some([carried[0] + *t.azimuth[0], carried[1] + *t.azimuth[1]])
}

/// Whether automatic pilots and fire control use a launcher against a class.
pub(crate) fn suits(launcher: &Launcher, class: Class) -> bool {
    launcher.needs_target && (launcher.against.is_empty() || launcher.against.contains(&class))
}

/// Whether a component points along a bearing within an error. Launchers point as far down or up as they can.
pub(crate) fn points_at(unit: &Unit, component: usize, bearing: &Bearing, error: f64) -> bool {
    let mut elevation = bearing.elevation;
    if let Component::Launcher(Launcher { turret: Some(t), .. }) = &unit.kind.equipment[component].spec {
        elevation = elevation.clamp(*t.elevation[0], *t.elevation[1]);
    }
    let e = &unit.equipment[component];
    wrap(bearing.azimuth - e.azimuth).abs() < error && (elevation - e.elevation).abs() < error
}

impl World {
    /// Whether a launcher could release now, or a gun fire, given the current target of the unit and the line of sight of the human in it.
    pub fn can_launch(&self, unit: UnitId, component: usize) -> Result<(), Refusal> {
        let unit = self.get(unit).ok_or(Refusal::Unknown)?;
        match unit.kind.equipment.get(component).map(|e| &e.spec) {
            Some(Component::Gun(_)) => self.can_fire(unit, component),
            _ => self.can_release(unit, component, unit.target),
        }
    }

    /// Releases one unit from a launcher at the current target of the unit.
    pub(crate) fn launch(&mut self, unit: UnitId, component: usize) -> Result<UnitId, Refusal> {
        let target = self.get(unit).ok_or(Refusal::Unknown)?.target;
        self.release_from(unit, component, target)
    }

    /// Contact that a unit may use.
    pub(crate) fn contact(&self, unit: &Unit, id: ContactId) -> Option<&Contact> {
        find(self.known(unit.id), id)
    }

    /// Whether the limits of a turret, and of the one that carries it, allow a bearing. Launchers of missiles may be raised less or more than the target needs.
    pub(crate) fn allows(&self, unit: &Unit, component: usize, bearing: &Bearing) -> bool {
        let Some([left, right]) = sideways(&unit.kind, component) else { return true };
        // Both together may turn past the rear.
        [0.0, -TAU, TAU].iter().any(|turn| (left..=right).contains(&(bearing.azimuth + turn))) && self.rises(unit, component, bearing)
    }

    /// Whether a component can be raised or lowered as far as a bearing demands.
    fn rises(&self, unit: &Unit, component: usize, bearing: &Bearing) -> bool {
        let spec = &unit.kind.equipment[component].spec;
        let free = matches!(spec, Component::Launcher(_)) && self.shell(spec).is_none();
        free || turret(&unit.kind, component).is_none_or(|t| (*t.elevation[0]..=*t.elevation[1]).contains(&bearing.elevation))
    }

    /// Whether a unit can hit a contact from where it is, once it has turned the weapon and itself toward it.
    pub(crate) fn can_hit(&self, unit: &Unit, component: usize, contact: ContactId) -> bool {
        let bearing = self.aim(unit, component, Some(contact)).and_then(|m| self.bearing(unit, component, &m));
        self.open(unit, component, contact) && bearing.is_some_and(|b| self.rises(unit, component, &b))
    }

    /// Whether a component can be turned toward a mark, and its shells get there.
    fn can_point(&self, unit: &Unit, component: usize, mark: &Mark) -> bool {
        self.bearing(unit, component, mark).is_some_and(|b| self.allows(unit, component, &b))
    }

    /// Whether a launcher is made for a contact and could be pointed at it, which lies within its range.
    pub(crate) fn reaches(&self, unit: &Unit, component: usize, contact: &Contact) -> bool {
        let Some(Component::Launcher(launcher)) = unit.kind.equipment.get(component).map(|e| &e.spec) else { return false };
        let Some(mark) = self.aim(unit, component, Some(contact.id)) else { return false };
        let distance = unit.position.distance(mark.at);
        suits(launcher, contact.class) && distance >= *launcher.range[0] && distance <= *launcher.range[1] && self.can_point(unit, component, &mark)
    }

    pub(crate) fn can_release(&self, unit: &Unit, component: usize, target: Option<ContactId>) -> Result<(), Refusal> {
        let Some(Component::Launcher(launcher)) = unit.kind.equipment.get(component).map(|e| &e.spec) else { return Err(Refusal::Unknown) };
        let state = &unit.equipment[component];
        if !unit.alive() || !state.active() {
            return Err(Refusal::Broken);
        }
        if state.count == 0 {
            return Err(Refusal::Empty);
        }
        if self.time() < state.ready || unit.flight().is_some_and(|s| s.on_wheels) {
            return Err(Refusal::NotReady);
        }
        let cannon = self.shell(&unit.kind.equipment[component].spec).is_some();
        if !launcher.needs_target && !cannon {
            return Ok(());
        }
        let Some(mark) = self.aim(unit, component, target).filter(|m| cannon || m.contact.is_some()) else {
            return if launcher.needs_target { Err(Refusal::NoTarget) } else { Ok(()) };
        };
        let distance = unit.position.distance(mark.at);
        if distance < *launcher.range[0] {
            return Err(Refusal::TooClose);
        }
        if distance > *launcher.range[1] {
            return Err(Refusal::TooFar);
        }
        if launcher.turret.is_some() {
            let bearing = self.bearing(unit, component, &mark).ok_or(Refusal::TooFar)?;
            if !self.settled(unit, component, &bearing) {
                return Err(Refusal::NotReady);
            }
        }
        Ok(())
    }

    /// Releases one unit from a launcher at a contact, or a shell at the place that the cannon is laid on.
    pub(crate) fn release_from(&mut self, by: UnitId, component: usize, target: Option<ContactId>) -> Result<UnitId, Refusal> {
        let now = self.time();
        let unit = self.get(by).ok_or(Refusal::Unknown)?;
        self.can_release(unit, component, target)?;
        let equipment = &unit.kind.equipment[component];
        let state = &unit.equipment[component];
        let (Component::Launcher(launcher), Some(mount)) = (&equipment.spec, equipment.next_mount(state.count)) else { return Err(Refusal::Empty) };
        let kind = self.kinds.get(&launcher.unit).map_err(|_| Refusal::Unknown)?.clone();
        // The model of the released unit has its origin on the mount.
        let (place, turn) = unit.pose(component, mount);
        let place = unit.place(place);
        let mut attitude: DQuat = unit.attitude * turn;
        let shell = self.shell(&equipment.spec).is_some();
        // A cannon fires at the moment at which the barrel passes the calculated direction.
        if shell && let Some(b) = self.aim(unit, component, target).and_then(|m| self.bearing(unit, component, &m)) {
            attitude = DQuat::from_rotation_arc(attitude * DVec3::NEG_Z, b.direction) * attitude;
        }
        let (speed, spread, carried, forward) = (*launcher.speed, *launcher.spread, unit.velocity, unit.forward());
        let contact = target.and_then(|t| self.contact(unit, t));
        let (known, prey) = (contact.map(|c| (c.id, c.at(now), c.velocity)), contact.map(|c| c.unit));
        let (side, ready, class) = (unit.side, now + *launcher.interval, kind.def.class);
        if spread > 0.0 {
            attitude *= DQuat::from_rotation_y(spread * self.random.normal()) * DQuat::from_rotation_x(spread * self.random.normal());
        }
        let mut position = place + attitude * kind.center;
        let mut velocity = carried + attitude * DVec3::NEG_Z * speed;
        // What stands on the ground is set down below the launcher.
        if matches!(kind.def.motion, Motion::Fixed(_)) {
            attitude = DQuat::from_rotation_y(-heading(forward));
            position.y = self.terrain.surface(position.x, position.z);
            velocity = DVec3::ZERO;
        }
        let id = self.add(kind, "", side, position, velocity, attitude);
        let released = self.get_mut(id).unwrap();
        released.target = known.map(|k| k.0);
        released.launch = Some(Launch { by, time: now, target: known, shell, prey });
        let state = &mut self.get_mut(by).unwrap().equipment[component];
        state.count -= 1;
        state.ready = ready;
        self.progress.launched.insert((by, class));
        self.events.push(Event::Launched { by, component, unit: id });
        Ok(id)
    }

    /// Number of missiles of a unit that still fly toward a contact.
    pub(crate) fn in_flight(&self, by: UnitId, contact: ContactId) -> usize {
        let Some(unit) = self.get(by) else { return 0 };
        self.units.iter().filter(|m| m.launch.is_some_and(|l| l.by == by) && self.approached_by(m, unit) == Some(contact)).count()
    }

    /// Whether missiles of a unit still fly toward any target.
    pub(crate) fn waits_for_missiles(&self, unit: &Unit) -> bool {
        self.units.iter().any(|m| m.launch.is_some_and(|l| l.by == unit.id) && self.approached_by(m, unit).is_some())
    }

    /// Target of a missile that has not missed it yet, as far as a unit of the same side can tell. Shells do not count.
    fn approached_by(&self, missile: &Unit, observer: &Unit) -> Option<ContactId> {
        let Launch { time, target: Some((target, position, velocity)), .. } = missile.launch.filter(|l| missile.alive() && !l.shell)? else { return None };
        let now = self.time();
        let (position, velocity) = self.contact(observer, target).map_or((position + velocity * (now - time), velocity), |c| (c.at(now), c.velocity));
        (now - time < TURN_IN || (position - missile.position).dot(missile.velocity - velocity) > 0.0).then_some(target)
    }

    /// Whether another unit of the side takes care of a contact already.
    pub(crate) fn taken_by_others(&self, unit: &Unit, contact: ContactId) -> bool {
        let mut others = self.units.iter().filter(|o| o.side == unit.side && o.id != unit.id);
        others.any(|o| o.engagements.iter().any(|e| e.contact == contact) || (o.launch.is_some_and(|l| l.by != unit.id) && self.approached_by(o, unit) == Some(contact)))
    }

    /// Units that a unit has orders to attack.
    fn targets(&self, unit: &Unit) -> Vec<UnitId> {
        unit.orders.given.attack.iter().filter_map(|a| self.progress.appeared.get(a).copied()).collect()
    }

    /// What the missiles and fire controls of a side are busy with, from the point of view of a unit.
    fn work(&self, unit: &Unit) -> Work {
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

    /// Engages contacts with automatic fire control, fires guns and turns turrets.
    pub(crate) fn defend(&mut self) {
        let acts = |kind: &Kind, i: usize| turret(kind, i).is_some() || matches!(kind.equipment[i].spec, Component::FireControl(_)) || self.needs_free_way(&kind.equipment[i].spec);
        let armed = |u: &&Unit| u.alive() && (0..u.kind.equipment.len()).any(|i| acts(&u.kind, i));
        let ids: Vec<UnitId> = self.units.iter().filter(armed).map(|u| u.id).collect();
        for id in ids {
            self.notice(id);
            self.refocus(id);
            let unit = self.get(id).unwrap();
            let (kind, target, manned) = (unit.kind.clone(), unit.target, unit.manned);
            let cannons: Vec<bool> = kind.equipment.iter().map(|e| self.shell(&e.spec).is_some()).collect();
            // Launchers that no fire control uses below follow the target of the unit, and barrels keep theirs until the fire control has chosen.
            let unit = self.get_mut(id).unwrap();
            for (i, (state, e)) in unit.equipment.iter_mut().zip(&kind.equipment).enumerate() {
                state.aim = match &e.spec {
                    Component::Gun(_) => state.aim,
                    Component::Launcher(_) if cannons[i] => state.aim,
                    Component::Launcher(l) if l.turret.is_some() => target,
                    _ => None,
                };
            }
            let mut served = vec![];
            let mut work = None;
            for (i, e) in kind.equipment.iter().enumerate() {
                if let Component::FireControl(control) = &e.spec {
                    let works = self.get(id).unwrap().equipment[i].active() && !(manned && control.rests_when_manned);
                    let candidates = if works { self.candidates(id, control) } else { vec![] };
                    if !candidates.is_empty() && work.is_none() {
                        work = Some(self.work(self.get(id).unwrap()));
                    }
                    let work = work.get_or_insert_default();
                    self.assign(id, i, control, &candidates, work);
                    self.shoot(id, i, control, &candidates, work);
                    self.fire_barrels(id, control, &candidates, &mut served);
                }
            }
            let unit = self.get_mut(id).unwrap();
            for (i, state) in unit.equipment.iter_mut().enumerate().filter(|(i, _)| !served.iter().any(|(s, _)| s == i)) {
                if cannons[i] || matches!(kind.equipment[i].spec, Component::Gun(_)) {
                    state.aim = target.filter(|_| manned || cannons[i]);
                }
            }
            if manned {
                self.fire_by_hand(id);
            }
            self.turn_turrets(id, &served);
        }
    }

    /// Remembers since when hostile and ordered contacts are known, and which weapons have a free way to them.
    fn notice(&mut self, id: UnitId) {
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
            let mut n = before.next_if(|n| n.contact == c.id).unwrap_or(Noticed { contact: c.id, since: now, exposed: vec![], look: now, ordered: false });
            n.ordered = targets.contains(&c.unit);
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
    fn candidates(&self, id: UnitId, control: &FireControl) -> Vec<Candidate> {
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
        // Everything that has been noticed is known, and both lists are sorted by contact.
        let mut known = self.known(id).iter();
        let mut all: Vec<Candidate> = unit
            .noticed
            .iter()
            .filter_map(|n| Some((n, known.find(|c| c.id == n.contact)?)))
            .filter_map(|(n, c)| {
                let rank = if n.ordered { 0 } else { control.engages.iter().position(|e| *e == c.class).filter(|_| !unit.orders.given.hold_fire)? };
                let at = c.at(now);
                let line = at - unit.position;
                let far = line.length_squared() > reach * reach && !unit.engagements.iter().any(|e| e.contact == c.id);
                if far || !permitted(c.id) || unit.senses.lost.contains(&c.unit) {
                    return None;
                }
                let closing = (unit.velocity - c.velocity).dot(line.normalize_or_zero());
                let urgency = line.length() / closing.max(30.0) * (1 + rank) as f64;
                let mark = Mark { contact: Some(c.id), at, velocity: c.velocity };
                Some(Candidate { contact: c.id, class: c.class, mark, distance: line.length(), urgency, ready: now - n.since >= *control.reaction && now - c.seen < STALE })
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
            let loaded = state.active() && state.count > 0 && !state.held(self.time());
            loaded && self.open(unit, *i, c.contact) && suits(l, c.class) && c.distance >= *l.range[0] && farthest <= *l.range[1] && self.shell(spec).is_none() && self.can_point(unit, *i, &c.mark)
        })
    }

    /// Distributes the channels of a fire control among the candidates. Targets keep their channel until they are out of reach or far more dangerous ones appear.
    fn assign(&mut self, id: UnitId, index: usize, control: &FireControl, candidates: &[Candidate], work: &Work) {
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
    fn shoot(&mut self, id: UnitId, index: usize, control: &FireControl, candidates: &[Candidate], work: &mut Work) {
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

    /// Lets every gun and cannon follow the most dangerous target in its reach and fire at it. Notes those that have found one, with the bearing to it.
    fn fire_barrels<'a>(&mut self, id: UnitId, control: &FireControl, candidates: &'a [Candidate], served: &mut Vec<(usize, Bearing)>) {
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
            if !state.active() || state.count == 0 || state.held(now) {
                continue;
            }
            let serves = |c: &'a Candidate| {
                let mark = self.aim(unit, i, Some(c.contact))?;
                let bearing = self.bearing(unit, i, &mark).filter(|b| self.allows(unit, i, b))?;
                Some((c, mark, bearing))
            };
            let suitable = |c: &Candidate, reach: f64| (shortest..=reach).contains(&c.distance) && launcher.is_none_or(|l| suits(l, c.class));
            let first = |reach: f64, wanted: &dyn Fn(&Candidate) -> bool| candidates.iter().filter(|c| suitable(c, reach) && wanted(c)).find_map(serves);
            let open = |c: &Candidate| self.open(unit, i, c.contact);
            let urgent = first(longest, &open);
            // A barrel stays with its target until a far more dangerous one appears.
            let same = first(longest, &|c| Some(c.contact) == state.aim && open(c)).filter(|(c, ..)| urgent.as_ref().is_none_or(|(u, ..)| c.urgency <= u.urgency * REPLACE_IDLE));
            // Without anything to shoot at, barrels turn toward targets behind land, or a little before they come into range.
            let target = same.or(urgent).or_else(|| first(longest, &|_| true)).or_else(|| first(longest * AHEAD, &|_| true));
            let Some((c, mark, bearing)) = target else { continue };
            let fires = c.ready && c.distance <= longest && open(c) && now >= state.ready && self.settled(unit, i, &bearing);
            let muzzle = unit.muzzle(i).0;
            served.push((i, bearing));
            self.get_mut(id).unwrap().equipment[i].aim = Some(c.contact);
            match spec {
                Component::Gun(gun) if fires => self.burst(id, i, gun, muzzle, &mark, c.contact),
                _ if fires => _ = self.release_from(id, i, Some(c.contact)),
                _ => {}
            }
        }
    }

    /// Fires one burst at the expected place of a target. Errors of the picture move the center of the shots away from it.
    fn burst(&mut self, id: UnitId, component: usize, gun: &Gun, muzzle: DVec3, mark: &Mark, contact: ContactId) {
        let rounds = self.spend(id, component, gun, mark.at);
        let unit = self.get(id).unwrap();
        let Some(target) = self.contact(unit, contact).and_then(|c| self.get(c.unit)) else { return };
        let (target, chance) = (target.id, hit_chance(gun, muzzle, mark.at, target));
        let hits = (0..rounds).filter(|_| self.random.roll() < chance).count();
        if hits > 0 {
            self.hit(target, hits, gun, muzzle, id);
        }
    }

    /// Takes the rounds of a burst out of a gun.
    pub(crate) fn spend(&mut self, id: UnitId, component: usize, gun: &Gun, toward: DVec3) -> u32 {
        let now = self.time();
        let state = &mut self.get_mut(id).unwrap().equipment[component];
        let rounds = ((gun.rate * *gun.burst).round().max(1.0) as u32).min(state.count);
        state.count -= rounds;
        state.ready = now + *gun.burst;
        self.events.push(Event::Fired { by: id, component, toward });
        rounds
    }

    /// Azimuth and elevation that a turret wants to reach, measured from the hull, or `None` for the rest position. The bearing to its own target may be known already.
    fn wish(&self, unit: &Unit, component: usize, known: Option<Bearing>) -> Option<(f64, f64)> {
        let toward = |i: usize| {
            let weapon = !matches!(unit.kind.equipment[i].spec, Component::Radar(_));
            self.aim(unit, i, unit.equipment[i].aim).filter(|m| weapon || m.contact.is_some())
        };
        // Without a way to hit, a barrel points straight at the mark.
        let own = |mark: Mark| known.or_else(|| self.bearing(unit, component, &mark)).unwrap_or_else(|| self.straight(unit, component, &mark));
        let now = self.time();
        let mark = toward(component);
        let held = unit.equipment[component].held(now);
        if !(held && mark.is_some()) {
            // A turret serves a human before the fire control, and otherwise its own target before those of the ones that it carries.
            let useful = |i: usize| unit.equipment[i].active() && (unit.equipment[i].count > 0 || matches!(unit.kind.equipment[i].spec, Component::Radar(_)));
            let carried = || (0..unit.equipment.len()).filter(|i| unit.kind.equipment[*i].base == Some(component) && useful(*i));
            let used = carried().filter(|i| unit.equipment[*i].held(now)).find_map(toward);
            let targeted = || carried().find_map(|i| toward(i).filter(|m| m.contact.is_some()));
            if let Some(m) = used.or_else(|| targeted().filter(|_| mark.is_none_or(|m| m.contact.is_none()))) {
                return Some((self.straight(unit, component, &m).azimuth, 0.0));
            }
        }
        mark.map(own).map(|b| (b.azimuth, b.elevation))
    }

    /// Turns launchers, guns and fire radars toward their targets, or back to rest.
    fn turn_turrets(&mut self, id: UnitId, served: &[(usize, Bearing)]) {
        let unit = self.get(id).unwrap();
        let kind = &unit.kind;
        let mut angles_now: Vec<(usize, f64, f64)> = vec![];
        // Turrets that carry others turn first.
        let turrets = (0..kind.equipment.len()).filter(|i| turret(kind, *i).is_some());
        let (free, carried): (Vec<usize>, Vec<usize>) = turrets.partition(|i| kind.equipment[*i].base.is_none());
        for i in free.into_iter().chain(carried) {
            let (state, t) = (&unit.equipment[i], turret(kind, i).unwrap());
            let base = kind.equipment[i].base;
            let before = base.map_or(0.0, |b| unit.equipment[b].azimuth);
            let after = base.and_then(|b| angles_now.iter().find(|(n, ..)| *n == b)).map_or(before, |(_, azimuth, _)| *azimuth);
            let own = if base.is_some() { wrap(state.azimuth - before) } else { state.azimuth };
            let (mut turn, mut rise) = (0.0, 0.0);
            if state.working {
                let step = t.rate * TICK;
                let (azimuth, elevation) = self.wish(unit, i, served.iter().find(|(s, _)| *s == i).map(|(_, b)| *b)).unwrap_or((after, 0.0));
                let azimuth = if base.is_some() { wrap(azimuth - after) } else { azimuth };
                turn = azimuth.clamp(*t.azimuth[0], *t.azimuth[1]) - own;
                // A mount without stops takes the shorter way around.
                if t.azimuth[1] - *t.azimuth[0] > TAU - 0.01 {
                    turn = wrap(turn);
                }
                turn = turn.clamp(-step, step);
                rise = (elevation.clamp(*t.elevation[0], *t.elevation[1]) - state.elevation).clamp(-step, step);
            }
            let azimuth = after + own + turn;
            angles_now.push((i, if azimuth.abs() > PI { wrap(azimuth) } else { azimuth }, state.elevation + rise));
        }
        let unit = self.get_mut(id).unwrap();
        for (i, azimuth, elevation) in angles_now {
            (unit.equipment[i].azimuth, unit.equipment[i].elevation) = (azimuth, elevation);
        }
    }
}

/// Chance of one round that is fired at a point to hit a target.
pub(crate) fn hit_chance(gun: &Gun, muzzle: DVec3, aim: DVec3, target: &Unit) -> f64 {
    let line = aim - muzzle;
    let distance = line.length().max(1.0);
    let into = target.attitude.inverse();
    let (line, muzzle) = (into * line / distance, target.local(muzzle));
    let hull = &target.kind.hull;
    let (middle, half) = ((hull.low + hull.high) / 2.0, (hull.high - hull.low) / 2.0);
    // The box as it looks along the line: a rectangle with one side along its longest edge and the area of its shadow.
    let edges = [DVec3::X * half.x, DVec3::Y * half.y, DVec3::Z * half.z].map(|e| e - line * e.dot(line));
    let long = edges.into_iter().max_by(|a, b| a.length_squared().total_cmp(&b.length_squared())).unwrap().normalize_or(line.any_orthonormal_vector());
    let axes = [long, line.cross(long)];
    let extents = axes.map(|a| edges.iter().map(|e| e.dot(a).abs()).sum::<f64>().max(1e-9));
    let scale = (hull.shadow(line) / (4.0 * extents[0] * extents[1])).sqrt();
    let deviation = gun.spread * distance;
    axes.iter()
        .zip(extents)
        .map(|(axis, extent)| {
            let (off, extent) = ((middle - muzzle).dot(*axis), extent * scale);
            below((off + extent) / deviation) - below((off - extent) / deviation)
        })
        .product()
}

/// Chance that a value with a normal distribution lies below a number of standard deviations (Abramowitz and Stegun, 26.2.17).
fn below(deviations: f64) -> f64 {
    let t = 1.0 / (1.0 + 0.2316419 * deviations.abs());
    let sum = [1.330274429, -1.821255978, 1.781477937, -0.356563782, 0.319381530].into_iter().fold(0.0, |sum, c| (sum + c) * t);
    let above = (-deviations * deviations / 2.0).exp() / TAU.sqrt() * sum;
    if deviations < 0.0 { above } else { 1.0 - above }
}
