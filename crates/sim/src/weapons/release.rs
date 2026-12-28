//! Releases of units from launchers, and the missiles that are on their way.

use super::suits;
use crate::event::{Event, Refusal};
use crate::picture::{Contact, ContactId};
use crate::setup::has_doors;
use crate::ship::heading;
use crate::unit::{Goal, Launch, Lobbed, Unit, UnitId};
use crate::world::World;
use glam::{DQuat, DVec3};
use kazakiri_data::unit::{Component, Motion};
use std::collections::BTreeSet;

/// Flight time after which a missile that does not approach its target counts as a miss.
const TURN_IN: f64 = 4.0;

impl World {
    /// Whether a launcher is made for a contact and could be pointed at it, which lies within its range.
    pub(crate) fn reaches(&self, unit: &Unit, component: usize, contact: &Contact) -> bool {
        let Some(Component::Launcher(launcher)) = unit.kind.equipment.get(component).map(|e| &e.spec) else { return false };
        let Some(mark) = self.aim(unit, component, Some(contact.id)) else { return false };
        let distance = unit.position.distance(mark.at);
        suits(launcher, contact.class) && distance >= *launcher.range[0] && distance <= *launcher.range[1] && self.can_point(unit, component, &mark)
    }

    /// Whether a launcher could release at a target now. That its doors are closed is the last reason against it.
    pub(crate) fn can_release(&self, unit: &Unit, component: usize, target: Option<ContactId>) -> Result<(), Refusal> {
        self.may_release(unit, component, target)?;
        if unit.equipment[component].out < 1.0 { Err(Refusal::Folded) } else { Ok(()) }
    }

    fn may_release(&self, unit: &Unit, component: usize, target: Option<ContactId>) -> Result<(), Refusal> {
        let Some(Component::Launcher(launcher)) = unit.kind.equipment.get(component).map(|e| &e.spec) else { return Err(Refusal::Unknown) };
        let state = &unit.equipment[component];
        if !unit.alive() || !state.active() {
            return Err(Refusal::Broken);
        }
        if state.count == 0 {
            return Err(Refusal::Empty);
        }
        if state.out < 1.0 && !has_doors(&unit.kind.equipment[component].spec) {
            return Err(Refusal::Folded);
        }
        // A human may take a weapon that is being filled.
        if self.time() < state.ready || unit.grounded() || !unit.manned && self.time() < state.filling {
            return Err(Refusal::NotReady);
        }
        match launcher.depth {
            Some(depth) if unit.dive().is_some_and(|(d, _)| d.sunk > *depth) => return Err(Refusal::TooDeep),
            None if unit.is_flooded(component) => return Err(Refusal::UnderWater),
            _ => {}
        }
        self.may_drop(unit, launcher)?;
        if launcher.needs_target && !self.gets_below(&unit.kind.equipment[component].spec) && target.and_then(|t| self.contact(unit, t)).is_some_and(|c| c.under) {
            return Err(Refusal::UnderWater);
        }
        let cannon = self.shell(&unit.kind.equipment[component].spec).is_some();
        if !launcher.needs_target && !cannon {
            return Ok(());
        }
        let Some(mark) = self.aim(unit, component, target).filter(|m| cannon || m.contact.is_some() || unit.spot_for(component).is_some()) else {
            return if launcher.needs_target { Err(Refusal::NoTarget) } else { Ok(()) };
        };
        let distance = unit.position.distance(mark.at);
        if distance < *launcher.range[0] {
            return Err(Refusal::TooClose);
        }
        if distance > *launcher.range[1] {
            return Err(Refusal::TooFar);
        }
        if launcher.guided && !target.and_then(|t| self.contact(unit, t)).is_some_and(|c| c.is_lit(self.time())) {
            return Err(Refusal::Unlit);
        }
        if launcher.at_radars && !target.and_then(|t| self.contact(unit, t)).is_some_and(|c| self.transmits(unit, c)) {
            return Err(Refusal::Silent);
        }
        if launcher.turret.is_some() {
            let bearing = self.bearing(unit, component, &mark).ok_or(Refusal::TooFar)?;
            if !self.settled(unit, component, &bearing) {
                return Err(Refusal::NotReady);
            }
        }
        if launcher.direct && !cannon && mark.contact.and_then(|c| self.contact(unit, c)).is_some_and(|c| self.exposed(unit, &[component], c).is_empty()) {
            return Err(Refusal::Blocked);
        }
        Ok(())
    }

    /// Releases one unit from a launcher at the current target of the unit.
    pub(crate) fn launch(&mut self, unit: UnitId, component: usize) -> Result<UnitId, Refusal> {
        let target = self.get(unit).ok_or(Refusal::Unknown)?.target;
        self.release_from(unit, component, target)
    }

    /// Releases one unit from a launcher at a contact, at the chosen place, or a shell at the place that the cannon is laid on.
    pub(crate) fn release_from(&mut self, by: UnitId, component: usize, target: Option<ContactId>) -> Result<UnitId, Refusal> {
        let now = self.time();
        let result = self.can_release(self.get(by).ok_or(Refusal::Unknown)?, component, target);
        if matches!(result, Ok(()) | Err(Refusal::Folded)) {
            self.open_doors(by, component);
        }
        result?;
        let unit = self.get(by).unwrap();
        let mark = self.aim(unit, component, target);
        let thrown = mark.and_then(|m| self.throw(by, component, &m));
        let unit = self.get(by).unwrap();
        let equipment = &unit.kind.equipment[component];
        let state = &unit.equipment[component];
        let (Component::Launcher(launcher), Some(mount)) = (&equipment.spec, equipment.next_mount(state.count)) else { return Err(Refusal::Empty) };
        let kind = self.kinds.get(&launcher.unit).map_err(|_| Refusal::Unknown)?.clone();
        // The model of the released unit has its origin on the mount.
        let (place, turn) = unit.pose(component, mount);
        let place = unit.place(place);
        let mut attitude: DQuat = unit.attitude * turn;
        let shell = self.shell(&equipment.spec);
        // A cannon fires at the moment at which the barrel passes the calculated direction.
        if shell.is_some()
            && let Some(b) = thrown.or_else(|| self.bearing(unit, component, &mark?))
        {
            attitude = DQuat::from_rotation_arc(attitude * DVec3::NEG_Z, b.direction) * attitude;
        }
        let charge = thrown.and_then(|b| b.charge).unwrap_or(1.0);
        let lobbed = thrown.map(|b| Lobbed { charge, component, lands: now + b.time });
        let (speed, cannon) = (shell.map_or(*launcher.speed, |s| s.leaves(charge)), shell.is_some());
        // Nobody waits for what no longer follows a target.
        let shell = cannon || self.falling(&equipment.spec).is_some();
        let (spread, from, carried, forward) = (*launcher.spread, unit.position, unit.velocity, unit.forward());
        // Only what gets under water is released at a sound without a known place.
        let aimed = target.filter(|t| self.contact(unit, *t).is_some() || self.gets_below(&equipment.spec)).and_then(|t| Some((t, self.expected(unit, t)?)));
        let spot = mark.filter(|_| lobbed.is_some() || unit.spot_for(component).is_some()).map(|m| Goal { contact: None, at: m.at, velocity: DVec3::ZERO });
        let mut known = aimed.as_ref().map(|(t, e)| Goal { contact: Some(*t), at: e.at, velocity: e.velocity }).or(spot);
        let prey = aimed.map(|(_, e)| e.unit);
        let (side, carrier, ready, class, error) = (unit.side, unit.class(), now + *launcher.interval, kind.def.class, launcher.error);
        if let Some(goal) = known.as_mut().filter(|_| error > 0.0 && !shell) {
            let off = error * from.distance(goal.at);
            goal.at += DVec3::new(self.random.normal(), 0.0, self.random.normal()) * off;
        }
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
        released.target = known.and_then(|k| k.contact);
        released.launch = Some(Launch { by, carrier, from, time: now, target: known, lobbed, shell, prey });
        let state = &mut self.get_mut(by).unwrap().equipment[component];
        state.count -= 1;
        state.ready = ready;
        if cannon {
            state.recoil[mount] = 1.0;
        }
        self.chart(id);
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
    pub(crate) fn approached_by(&self, missile: &Unit, observer: &Unit) -> Option<ContactId> {
        let Launch { time, target: Some(Goal { contact: Some(target), at: position, velocity }), .. } = missile.launch.filter(|l| missile.alive() && !l.shell)? else { return None };
        let now = self.time();
        let (position, velocity) = self.contact(observer, target).map_or((position + velocity * (now - time), velocity), |c| (c.at(now), c.velocity_at(now)));
        (now - time < TURN_IN || (position - missile.position).dot(missile.velocity - velocity) > 0.0).then_some(target)
    }

    /// Number of other units of the side that take care of a contact already, with their fire control or with missiles on their way.
    pub(crate) fn attackers(&self, unit: &Unit, contact: ContactId) -> usize {
        let others = self.units.iter().filter(|o| o.side == unit.side && o.id != unit.id);
        let attacker = |o: &Unit| match o.launch.map(|l| l.by) {
            _ if o.engagements.iter().any(|e| e.contact == contact) => Some(o.id),
            Some(by) if by != unit.id && self.approached_by(o, unit) == Some(contact) => Some(by),
            _ => None,
        };
        others.filter_map(attacker).collect::<BTreeSet<UnitId>>().len()
    }
}
