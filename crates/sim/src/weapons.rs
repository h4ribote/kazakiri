//! Launchers, guns and automatic fire control.

use crate::event::{Event, Refusal};
use crate::kind::Kind;
use crate::picture::{Contact, ContactId};
use crate::ship::heading;
use crate::unit::{Engagement, Launch, Unit, UnitId};
use crate::world::{TICK, World};
use glam::{DQuat, DVec3};
use kazakiri_data::unit::component::{FireControl, Gun, Launcher, Turret};
use kazakiri_data::unit::{Class, Component, Motion};
use std::f64::consts::{PI, TAU};

/// Age of a measurement beyond which automatic fire control does not shoot at a contact.
const STALE: f64 = 8.0;
/// Time between the end of a salvo and the next one at the same target.
const ASSESSMENT: f64 = 1.5;
/// Flight time after which a missile that does not approach its target counts as a miss.
const TURN_IN: f64 = 4.0;
/// Largest error of direction with which launchers, fire radars and guns do their work.
const LAUNCHER_ERROR: f64 = 0.05;
const DIRECTOR_ERROR: f64 = 0.1;
const GUN_ERROR: f64 = 0.03;
/// A new target replaces an engaged one that is this many times less urgent, or this many times with missiles on their way.
const REPLACE_IDLE: f64 = 2.0;
const REPLACE_BUSY: f64 = 4.0;
/// Average speed that is assumed for launched missiles.
const MISSILE_SPEED: f64 = 600.0;

/// Hostile or ordered contact as seen by a fire control.
struct Candidate {
    contact: ContactId,
    class: Class,
    /// Position expected now.
    at: DVec3,
    velocity: DVec3,
    distance: f64,
    /// Time until it arrives, longer for classes of less importance. The smallest value is the most dangerous.
    urgency: f64,
    /// The reaction time is over and the measurement is fresh.
    ready: bool,
}

/// How a launcher, a gun or a fire radar turns.
pub(crate) fn turret(kind: &Kind, component: usize) -> Option<&Turret> {
    let e = &kind.equipment[component];
    match &e.spec {
        Component::Launcher(l) => l.turret.as_ref(),
        Component::Gun(g) => Some(&g.turret),
        Component::Radar(_) => kind.equipment.iter().find_map(|c| match &c.spec {
            Component::FireControl(f) if f.directors.contains(&e.name) => Some(&f.director_turret),
            _ => None,
        }),
        _ => None,
    }
}

/// Whether automatic pilots and fire control use a launcher against a class.
pub(crate) fn suits(launcher: &Launcher, class: Class) -> bool {
    launcher.needs_target && (launcher.against.is_empty() || launcher.against.contains(&class))
}

/// Azimuth and elevation of a component toward a point in the world.
fn angles(unit: &Unit, component: usize, at: DVec3) -> (f64, f64) {
    unit.kind.equipment[component].mounts[0].angles(unit.local(at))
}

/// Whether a component points at a place within an error. Launchers point as far down or up as they can.
fn points_at(unit: &Unit, component: usize, at: DVec3, error: f64) -> bool {
    let (azimuth, mut elevation) = angles(unit, component, at);
    if let Component::Launcher(Launcher { turret: Some(t), .. }) = &unit.kind.equipment[component].spec {
        elevation = elevation.clamp(*t.elevation[0], *t.elevation[1]);
    }
    let e = &unit.equipment[component];
    crate::ship::wrap(azimuth - e.azimuth).abs() < error && (elevation - e.elevation).abs() < error
}

/// Whether the limits of a turret allow it to point at a place.
fn can_point(unit: &Unit, component: usize, at: DVec3) -> bool {
    let Some(t) = turret(&unit.kind, component) else { return true };
    let (azimuth, elevation) = angles(unit, component, at);
    let within = |v: f64, limits: &[kazakiri_data::quantity::Angle; 2]| v >= *limits[0] && v <= *limits[1];
    within(azimuth, &t.azimuth) && (matches!(unit.kind.equipment[component].spec, Component::Launcher(_)) || within(elevation, &t.elevation))
}

impl World {
    /// Whether a launcher could release now, given the current target of the unit.
    pub fn can_launch(&self, unit: UnitId, component: usize) -> Result<(), Refusal> {
        let unit = self.get(unit).ok_or(Refusal::Unknown)?;
        self.can_release(unit, component, unit.target)
    }

    /// Releases one unit from a launcher at the current target of the unit.
    pub(crate) fn launch(&mut self, unit: UnitId, component: usize) -> Result<UnitId, Refusal> {
        let target = self.get(unit).ok_or(Refusal::Unknown)?.target;
        self.release_from(unit, component, target)
    }

    /// Contact that a unit may use.
    pub(crate) fn contact(&self, unit: &Unit, id: ContactId) -> Option<&Contact> {
        self.known(unit.id).iter().find(|c| c.id == id)
    }

    /// Whether a launcher is made for a contact and could be pointed at it, which lies within its range.
    pub(crate) fn reaches(&self, unit: &Unit, component: usize, contact: &Contact) -> bool {
        let Some(Component::Launcher(launcher)) = unit.kind.equipment.get(component).map(|e| &e.spec) else { return false };
        let at = contact.at(self.time());
        let distance = unit.position.distance(at);
        suits(launcher, contact.class) && distance >= *launcher.range[0] && distance <= *launcher.range[1] && can_point(unit, component, at)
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
        if !launcher.needs_target {
            return Ok(());
        }
        let contact = target.and_then(|t| self.contact(unit, t)).ok_or(Refusal::NoTarget)?;
        let at = contact.at(self.time());
        let distance = unit.position.distance(at);
        if distance < *launcher.range[0] {
            return Err(Refusal::TooClose);
        }
        if distance > *launcher.range[1] {
            return Err(Refusal::TooFar);
        }
        if launcher.turret.is_some() && !(can_point(unit, component, at) && points_at(unit, component, at, LAUNCHER_ERROR)) {
            return Err(Refusal::NotReady);
        }
        Ok(())
    }

    /// Releases one unit from a launcher at a contact.
    pub(crate) fn release_from(&mut self, by: UnitId, component: usize, target: Option<ContactId>) -> Result<UnitId, Refusal> {
        let now = self.time();
        let unit = self.get(by).ok_or(Refusal::Unknown)?;
        self.can_release(unit, component, target)?;
        let equipment = &unit.kind.equipment[component];
        let state = &unit.equipment[component];
        let (Component::Launcher(launcher), Some(mount)) = (&equipment.spec, equipment.next_mount(state.count)) else { return Err(Refusal::Empty) };
        let kind = self.kinds.get(&launcher.unit).map_err(|_| Refusal::Unknown)?.clone();
        let mount = &equipment.mounts[mount];
        let turn = mount.turned(state.azimuth, state.elevation);
        // The mounts of a turret turn about their middle. The model of the released unit has its origin on the mount.
        let middle = if launcher.turret.is_some() { equipment.mounts.iter().map(|m| m.at).sum::<DVec3>() / equipment.mounts.len() as f64 } else { mount.at };
        let place = middle + turn * mount.turned(0.0, 0.0).inverse() * (mount.at - middle);
        let mut attitude: DQuat = unit.attitude * turn;
        let mut position = unit.place(place) + attitude * kind.center;
        let mut velocity = unit.velocity + attitude * DVec3::NEG_Z * *launcher.speed;
        // What stands on the ground is set down below the launcher.
        if matches!(kind.def.motion, Motion::Fixed(_)) {
            attitude = DQuat::from_rotation_y(-heading(unit.forward()));
            position.y = self.terrain.surface(position.x, position.z);
            velocity = DVec3::ZERO;
        }
        let contact = target.and_then(|t| self.contact(unit, t));
        let (known, prey) = (contact.map(|c| (c.id, c.at(now), c.velocity)), contact.map(|c| c.unit));
        let (side, ready, class) = (unit.side, now + *launcher.interval, kind.def.class);
        let id = self.add(kind, "", side, position, velocity, attitude);
        let released = self.get_mut(id).unwrap();
        released.target = known.map(|k| k.0);
        released.launch = Some(Launch { by, time: now, target: known, prey });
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

    /// Target of a missile that has not missed it yet, as far as a unit of the same side can tell.
    fn approached_by(&self, missile: &Unit, observer: &Unit) -> Option<ContactId> {
        let Launch { time, target: Some((target, position, velocity)), .. } = missile.launch.filter(|_| missile.alive())? else { return None };
        let now = self.time();
        let (position, velocity) = self.contact(observer, target).map_or((position + velocity * (now - time), velocity), |c| (c.at(now), c.velocity));
        (now - time < TURN_IN || (position - missile.position).dot(missile.velocity - velocity) > 0.0).then_some(target)
    }

    /// Whether another unit of the side takes care of a contact already.
    pub(crate) fn taken_by_others(&self, unit: &Unit, contact: ContactId) -> bool {
        let mut others = self.units.iter().filter(|o| o.side == unit.side && o.id != unit.id);
        others.any(|o| o.engagements.iter().any(|e| e.contact == contact) || (o.launch.is_some_and(|l| l.by != unit.id) && self.approached_by(o, unit) == Some(contact)))
    }

    /// Whether a unit has orders to attack the unit behind a contact.
    fn ordered(&self, unit: &Unit, contact: &Contact) -> bool {
        unit.orders.given.attack.iter().any(|a| self.progress.appeared.get(a) == Some(&contact.unit))
    }

    /// Engages contacts with automatic fire control and fires guns.
    pub(crate) fn defend(&mut self) {
        let armed = |u: &&Unit| u.alive() && (0..u.kind.equipment.len()).any(|i| turret(&u.kind, i).is_some() || matches!(u.kind.equipment[i].spec, Component::FireControl(_)));
        let ids: Vec<UnitId> = self.units.iter().filter(armed).map(|u| u.id).collect();
        for id in ids {
            self.notice(id);
            let unit = self.get(id).unwrap();
            let kind = unit.kind.clone();
            let target = unit.target;
            // Turrets that no fire control claims below follow the target of the unit.
            let unit = self.get_mut(id).unwrap();
            for (state, e) in unit.equipment.iter_mut().zip(&kind.equipment) {
                state.aim = match &e.spec {
                    Component::Launcher(l) if l.turret.is_some() => target,
                    Component::Gun(_) => state.aim,
                    _ => None,
                };
            }
            for (i, e) in kind.equipment.iter().enumerate() {
                if let Component::FireControl(control) = &e.spec {
                    let candidates = self.candidates(id, control);
                    let candidates = if self.get(id).unwrap().equipment[i].active() { candidates } else { vec![] };
                    self.assign(id, i, control, &candidates);
                    self.shoot(id, i, control, &candidates);
                    self.fire_guns(id, control, &candidates);
                }
            }
            self.turn_turrets(id);
        }
    }

    /// Remembers since when hostile and ordered contacts are known, which starts the reaction time.
    fn notice(&mut self, id: UnitId) {
        let now = self.time();
        let unit = self.get(id).unwrap();
        let noticed = self.known(id).iter().filter(|c| c.hostile || self.ordered(unit, c)).map(|c| (c.id, unit.noticed.iter().find(|n| n.0 == c.id).map_or(now, |n| n.1))).collect();
        self.get_mut(id).unwrap().noticed = noticed;
    }

    /// Hostile and ordered contacts that a fire control may shoot at, the most dangerous first.
    fn candidates(&self, id: UnitId, control: &FireControl) -> Vec<Candidate> {
        let now = self.time();
        let unit = self.get(id).unwrap();
        let mut all: Vec<Candidate> = unit
            .noticed
            .iter()
            .filter_map(|(contact, since)| {
                let c = self.contact(unit, *contact)?;
                let ordered = self.ordered(unit, c);
                let rank = if ordered { 0 } else { control.engages.iter().position(|e| *e == c.class).filter(|_| !unit.orders.given.hold_fire)? };
                if unit.senses.lost.contains(&c.unit) {
                    return None;
                }
                let at = c.at(now);
                let line = at - unit.position;
                let closing = (unit.velocity - c.velocity).dot(line.normalize_or_zero());
                let urgency = line.length() / closing.max(30.0) * (1 + rank) as f64;
                Some(Candidate { contact: c.id, class: c.class, at, velocity: c.velocity, distance: line.length(), urgency, ready: now - since >= *control.reaction && now - c.seen < STALE })
            })
            .collect();
        all.sort_by(|a, b| a.urgency.total_cmp(&b.urgency).then(a.contact.cmp(&b.contact)));
        all
    }

    /// Launcher of a fire control that can reach a candidate, now or after turning.
    fn launcher_for(&self, unit: &Unit, control: &FireControl, c: &Candidate) -> Option<usize> {
        control.weapons.iter().filter_map(|w| unit.kind.component(w)).find(|i| {
            let Component::Launcher(l) = &unit.kind.equipment[*i].spec else { return false };
            let state = &unit.equipment[*i];
            // Where the target will be when a missile arrives decides whether it stays within reach.
            let later = c.at + c.velocity * (c.distance / MISSILE_SPEED);
            let farthest = c.distance.max(unit.position.distance(later));
            state.active() && state.count > 0 && suits(l, c.class) && c.distance >= *l.range[0] && farthest <= *l.range[1] && can_point(unit, *i, c.at)
        })
    }

    /// Distributes the channels of a fire control among the candidates. Targets keep their channel until they are out of reach or far more dangerous ones appear.
    fn assign(&mut self, id: UnitId, index: usize, control: &FireControl, candidates: &[Candidate]) {
        let unit = self.get(id).unwrap();
        let directors: Vec<usize> = control.directors.iter().filter_map(|d| unit.kind.component(d)).filter(|d| unit.equipment[*d].working).collect();
        let channels = if control.directors.is_empty() { control.channels as usize } else { directors.len().min(control.channels as usize) };
        let busy = |e: &Engagement| self.in_flight(id, e.contact) > 0;
        let find = |contact: ContactId| candidates.iter().find(|c| c.contact == contact);
        let mut kept: Vec<Engagement> = unit.engagements.iter().filter(|e| e.control == index && find(e.contact).is_some_and(|c| busy(e) || self.launcher_for(unit, control, c).is_some())).cloned().collect();
        kept.sort_by(|a, b| find(a.contact).unwrap().urgency.total_cmp(&find(b.contact).unwrap().urgency));
        kept.truncate(channels);
        for c in candidates {
            let engaged = |list: &[Engagement]| list.iter().any(|e| e.contact == c.contact);
            if engaged(&kept) || engaged(&unit.engagements) || self.launcher_for(unit, control, c).is_none() || self.taken_by_others(unit, c.contact) {
                continue;
            }
            if kept.len() >= channels {
                let replaceable = |e: &&Engagement| find(e.contact).unwrap().urgency > c.urgency * if busy(e) { REPLACE_BUSY } else { REPLACE_IDLE };
                let Some(worst) = kept.iter().filter(replaceable).max_by(|a, b| find(a.contact).unwrap().urgency.total_cmp(&find(b.contact).unwrap().urgency)).map(|e| e.contact) else { continue };
                kept.retain(|e| e.contact != worst);
            }
            // Missiles from an earlier engagement of the same target count for the salvo.
            let shots = self.in_flight(id, c.contact) as u32;
            kept.push(Engagement { control: index, contact: c.contact, director: None, shots, next: 0.0 });
        }
        for i in 0..kept.len() {
            let at = find(kept[i].contact).unwrap().at;
            let sees = |d: usize| directors.contains(&d) && can_point(unit, d, at);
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
    fn shoot(&mut self, id: UnitId, index: usize, control: &FireControl, candidates: &[Candidate]) {
        let now = self.time();
        let mut claimed = vec![];
        for n in 0..self.get(id).unwrap().engagements.len() {
            let unit = self.get(id).unwrap();
            let mut e = unit.engagements[n].clone();
            let Some(c) = candidates.iter().find(|c| c.contact == e.contact).filter(|_| e.control == index) else { continue };
            if e.shots > 0 && self.in_flight(id, e.contact) == 0 {
                (e.shots, e.next) = (0, now + ASSESSMENT);
            }
            if e.shots < control.salvo
                && let Some(launcher) = self.launcher_for(unit, control, c)
            {
                let lit = control.directors.is_empty() || e.director.is_some_and(|d| points_at(unit, d, c.at, DIRECTOR_ERROR));
                if !claimed.contains(&launcher) {
                    claimed.push(launcher);
                    self.get_mut(id).unwrap().equipment[launcher].aim = Some(e.contact);
                    if lit && c.ready && now >= e.next && self.release_from(id, launcher, Some(e.contact)).is_ok() {
                        e.shots += 1;
                    }
                }
            }
            self.get_mut(id).unwrap().engagements[n] = e;
        }
    }

    /// Lets every gun follow the most dangerous target in its reach and fire bursts at it.
    fn fire_guns(&mut self, id: UnitId, control: &FireControl, candidates: &[Candidate]) {
        let now = self.time();
        for i in control.weapons.iter().filter_map(|w| self.get(id).unwrap().kind.component(w)).collect::<Vec<_>>() {
            let unit = self.get(id).unwrap();
            let kind = unit.kind.clone();
            let Component::Gun(gun) = &kind.equipment[i].spec else { continue };
            let state = &unit.equipment[i];
            let within = |reach: f64| candidates.iter().filter(move |c| state.active() && state.count > 0 && c.distance <= reach && can_point(unit, i, c.at));
            // Without anything to shoot at, guns turn toward targets a little before they come into range.
            let target = within(*gun.range).find(|c| Some(c.contact) == state.aim).or_else(|| within(*gun.range).next()).or_else(|| within(gun.range * 1.3).next());
            let fires = target.filter(|c| c.ready && c.distance <= *gun.range && now >= state.ready && points_at(unit, i, c.at, GUN_ERROR));
            let muzzle = unit.place(kind.equipment[i].mounts[0].at);
            self.get_mut(id).unwrap().equipment[i].aim = target.map(|c| c.contact);
            if let Some(c) = fires {
                self.burst(id, i, gun, muzzle, c);
            }
        }
    }

    /// Fires one burst at the expected position of a target. Errors of the picture move the center of the shots away from it.
    fn burst(&mut self, id: UnitId, component: usize, gun: &Gun, muzzle: DVec3, c: &Candidate) {
        let now = self.time();
        let state = &mut self.get_mut(id).unwrap().equipment[component];
        let rounds = ((gun.rate * *gun.burst).round().max(1.0) as u32).min(state.count);
        state.count -= rounds;
        state.ready = now + *gun.burst;
        self.events.push(Event::Fired { by: id, component, toward: c.at });
        let unit = self.get(id).unwrap();
        let Some(target) = self.contact(unit, c.contact).and_then(|c| self.get(c.unit)) else { return };
        let chance = hit_chance(gun, muzzle, c.at, target);
        let hits = (0..rounds).filter(|_| self.random.roll() < chance).count();
        let target = self.contact(self.get(id).unwrap(), c.contact).unwrap().unit;
        if hits > 0 {
            self.hurt(target, hits as f64 * gun.damage, Some(id));
        }
    }

    /// Turns launchers, guns and fire radars toward their targets, or back to rest.
    fn turn_turrets(&mut self, id: UnitId) {
        let now = self.time();
        let unit = self.get(id).unwrap();
        let mut angles_now = vec![];
        for (i, state) in unit.equipment.iter().enumerate().filter(|(_, s)| s.working) {
            let Some(t) = turret(&unit.kind, i) else { continue };
            let wish = state.aim.and_then(|a| self.contact(unit, a)).map_or((0.0, 0.0), |c| angles(unit, i, c.at(now)));
            let step = t.rate * TICK;
            let mut turn = wish.0.clamp(*t.azimuth[0], *t.azimuth[1]) - state.azimuth;
            // A mount without stops takes the shorter way around.
            if t.azimuth[1] - *t.azimuth[0] > TAU - 0.01 {
                turn = crate::ship::wrap(turn);
            }
            let rise = wish.1.clamp(*t.elevation[0], *t.elevation[1]) - state.elevation;
            angles_now.push((i, state.azimuth + turn.clamp(-step, step), state.elevation + rise.clamp(-step, step)));
        }
        let unit = self.get_mut(id).unwrap();
        for (i, azimuth, elevation) in angles_now {
            (unit.equipment[i].azimuth, unit.equipment[i].elevation) = (if azimuth.abs() > PI { crate::ship::wrap(azimuth) } else { azimuth }, elevation);
        }
    }
}

/// Chance of one round that is fired at a point to hit a target.
fn hit_chance(gun: &Gun, muzzle: DVec3, aim: DVec3, target: &Unit) -> f64 {
    let line = aim - muzzle;
    let distance = line.length().max(1.0);
    let line = line / distance;
    let off = target.position - muzzle;
    let variance = (gun.spread * distance).powi(2);
    let area = target.kind.hull.shadow(target.attitude.inverse() * line);
    // A miss of the center counts as far as it leads beyond a disc with the same area.
    let miss = ((off - line * off.dot(line)).length() - (area / PI).sqrt()).max(0.0);
    (1.0 - (-area / (TAU * variance)).exp()) * (-miss * miss / (2.0 * variance)).exp()
}
