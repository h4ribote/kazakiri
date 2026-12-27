//! Turning of launchers, guns and fire radars.

use super::turret;
use crate::gunnery::{Bearing, Mark};
use crate::ship::wrap;
use crate::unit::{Unit, UnitId};
use crate::world::{TICK, World};
use kazakiri_data::unit::Component;
use std::f64::consts::{PI, TAU};

impl World {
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
    pub(super) fn turn_turrets(&mut self, id: UnitId, served: &[(usize, Bearing)]) {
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
            if state.working && state.out < 1.0 {
                // What is stowed lies in its rest position, which the limits of its use may exclude.
                let step = t.rate * TICK;
                (turn, rise) = ((-own).clamp(-step, step), (-state.elevation).clamp(-step, step));
            } else if state.working {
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
