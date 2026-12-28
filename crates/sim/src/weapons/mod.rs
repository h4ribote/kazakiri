//! Launchers, guns and automatic fire control.

mod barrels;
mod control;
mod drops;
mod places;
mod release;
mod turrets;

pub(crate) use control::Noticed;
pub use drops::Drop;

use crate::event::Refusal;
use crate::gunnery::{Bearing, Mark};
use crate::kind::Kind;
use crate::picture::{Contact, ContactId, find};
use crate::ship::wrap;
use crate::unit::{Unit, UnitId};
use crate::world::World;
use glam::DVec3;
use kazakiri_data::unit::component::{Launcher, Turret};
use kazakiri_data::unit::{Class, Component, Motion};
use std::f64::consts::TAU;

/// Largest error of direction with which launchers and guns do their work.
pub(crate) const LAUNCHER_ERROR: f64 = 0.05;
pub(crate) const GUN_ERROR: f64 = 0.03;

/// Expected place and velocity of something that a unit knows of, with the unit behind it.
pub(crate) struct Expected {
    pub unit: UnitId,
    pub at: DVec3,
    pub velocity: DVec3,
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
    launcher.needs_target && class.attacked(&launcher.against)
}

/// Fire control that handles a weapon, by its index among the components. It does so also for ordered targets, and even while it is broken nobody else fires the weapon without a human.
pub(crate) fn control_of(unit: &Unit, component: usize) -> Option<usize> {
    let name = &unit.kind.equipment[component].name;
    unit.kind.equipment.iter().position(|e| matches!(&e.spec, Component::FireControl(f) if f.weapons.contains(name)))
}

/// Loaded weapons that ships, vehicles and helicopters fire without a human: those of a fire control that works, and launchers that none handles.
pub(crate) fn served(unit: &Unit) -> impl Iterator<Item = usize> {
    let loaded = |i: &usize| unit.equipment[*i].active() && unit.equipment[*i].count > 0;
    (0..unit.equipment.len()).filter(loaded).filter(|i| match &unit.kind.equipment[*i].spec {
        Component::Launcher(_) => control_of(unit, *i).is_none_or(|c| unit.equipment[c].active()),
        Component::Gun(_) => control_of(unit, *i).is_some_and(|c| unit.equipment[c].active()),
        _ => false,
    })
}

/// Those of them that are used against a class, each with its range.
pub(crate) fn usable(unit: &Unit, class: Class) -> impl Iterator<Item = (usize, [f64; 2])> {
    served(unit).filter_map(move |i| match &unit.kind.equipment[i].spec {
        Component::Launcher(l) if suits(l, class) => Some((i, [*l.range[0], *l.range[1]])),
        Component::Gun(g) => Some((i, [0.0, *g.range])),
        _ => None,
    })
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

    /// Contact that a unit may use.
    pub(crate) fn contact(&self, unit: &Unit, id: ContactId) -> Option<&Contact> {
        find(self.known(unit.id), id)
    }

    /// Whether a component releases torpedoes.
    pub fn runs(&self, spec: &Component) -> bool {
        matches!(spec, Component::Launcher(l) if self.kinds.get(&l.unit).is_ok_and(|k| matches!(k.def.motion, Motion::Torpedo(_))))
    }

    /// Speed at which the shells of a cannon sink through the water to a target below it, or `None` if they end at the surface or the component is no cannon.
    pub(crate) fn sinks(&self, spec: &Component) -> Option<f64> {
        let Component::Launcher(l) = spec else { return None };
        l.fires(&self.kinds.get(&l.unit).ok()?.def)?.sinks.map(|s| *s)
    }

    /// Whether what a component releases gets to targets under water.
    pub fn gets_below(&self, spec: &Component) -> bool {
        self.runs(spec) || self.sinks(spec).is_some()
    }

    /// Where a unit expects a contact now, or the source of a sound that it hears without knowing the place well enough for a contact.
    pub(crate) fn expected(&self, unit: &Unit, id: ContactId) -> Option<Expected> {
        let now = self.time();
        if let Some(c) = self.contact(unit, id) {
            return Some(Expected { unit: c.unit, at: c.at(now), velocity: c.velocity_at(now) });
        }
        let sound = self.sounds(unit.id).iter().find(|s| s.id == id)?;
        let plot = sound.plot(now);
        Some(Expected { unit: sound.unit, at: DVec3::new(plot.at.x, -sound.depth.unwrap_or(0.0), plot.at.y), velocity: DVec3::new(plot.velocity.x, 0.0, plot.velocity.y) })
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

    /// Whether a contact lies within the range of a weapon, and land and buildings leave a free way to it as far as the weapon needs one. The unit may still have to turn.
    pub fn within_reach(&self, unit: UnitId, component: usize, contact: &Contact) -> bool {
        let Some(unit) = self.get(unit) else { return false };
        let [nearest, farthest] = match unit.kind.equipment.get(component).map(|e| &e.spec) {
            Some(Component::Launcher(l)) => [*l.range[0], *l.range[1]],
            Some(Component::Gun(g)) => [0.0, *g.range],
            _ => return false,
        };
        (nearest..=farthest).contains(&contact.at(self.time()).distance(unit.position)) && self.open(unit, component, contact.id)
    }

    /// Whether a component can be turned toward a mark, and its shells get there.
    fn can_point(&self, unit: &Unit, component: usize, mark: &Mark) -> bool {
        self.bearing(unit, component, mark).is_some_and(|b| self.allows(unit, component, &b))
    }

    /// Engages contacts with automatic fire control, fires guns and turns turrets.
    pub(crate) fn defend(&mut self) {
        let acts = |kind: &Kind, i: usize| turret(kind, i).is_some() || matches!(kind.equipment[i].spec, Component::FireControl(_)) || self.needs_free_way(&kind.equipment[i].spec);
        let armed = |u: &&Unit| u.alive() && (0..u.kind.equipment.len()).any(|i| acts(&u.kind, i));
        let ids: Vec<UnitId> = self.units.iter().filter(armed).map(|u| u.id).collect();
        for id in ids {
            self.keep_place(id);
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
                    let works = self.get(id).unwrap().equipment[i].works() && !(manned && control.rests_when_manned);
                    let candidates = if works { self.candidates(id, control) } else { vec![] };
                    if !candidates.is_empty() && work.is_none() {
                        work = Some(self.work(self.get(id).unwrap()));
                    }
                    let work = work.get_or_insert_default();
                    self.assign(id, i, control, &candidates, work);
                    self.shoot(id, i, control, &candidates, work);
                    self.fire_barrels(id, control, &candidates, &mut served);
                    if works {
                        self.bombard(id, control, &mut served);
                    }
                }
            }
            let unit = self.get_mut(id).unwrap();
            for (i, state) in unit.equipment.iter_mut().enumerate().filter(|(i, _)| !served.iter().any(|s| s.component == *i)) {
                if cannons[i] || matches!(kind.equipment[i].spec, Component::Gun(_)) {
                    state.aim = target.filter(|_| manned || cannons[i]);
                }
            }
            self.turn_turrets(id, &served.iter().map(|s| (s.component, s.bearing)).collect::<Vec<_>>());
            // Rounds leave along the barrels, which have followed their targets now.
            for s in served.iter().filter(|s| s.fires && matches!(kind.equipment[s.component].spec, Component::Gun(_))) {
                self.open_fire(id, s.component, s.contact);
            }
            if manned {
                self.fire_by_hand(id);
            }
        }
    }
}
