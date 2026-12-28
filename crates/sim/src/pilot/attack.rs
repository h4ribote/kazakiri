//! Attacks of aircraft with missiles, and the choice between attack, escape and route.

use super::evade::Danger;
use super::fight::{can_fight, has_enough};
use super::{ATTACK_MACH, DIVE, GENTLE, LOW, LOW_CLEARANCE, Leg, Orders, Phase, launchers};
use crate::flight::State;
use crate::picture::{Contact, ContactId};
use crate::unit::Unit;
use crate::weapons::suits;
use crate::world::World;
use glam::DVec3;
use kazakiri_data::unit::Class;
use kazakiri_data::unit::component::Launcher;

/// Altitude for a look at a target that has dropped out of sight.
const PEEK: f64 = 300.0;
/// Altitude of an attack with missiles that home on radars.
const AFAR: f64 = 6000.0;
/// Speed during launches, which is lower than that of the missiles so that they fly apart from each other.
const LAUNCH_MACH: f64 = 0.62;
/// Time that a pilot keeps evading after the last warning.
pub(super) const CALM_AFTER: f64 = 6.0;
/// Shortest time of flight away from a target after the last launch.
const ESCAPE: f64 = 40.0;
/// Age of a measurement that is too old for a launch.
pub(crate) const STALE: f64 = 8.0;
/// Largest angle between the nose and the target at a launch.
const LAUNCH_ANGLE: f64 = 0.25;
/// Part of the way from the shortest to the longest range at which weapons are used.
pub(crate) const LAUNCH_SHARE: f64 = 0.75;

impl World {
    /// Reacts to warnings, to targets that appear, and to the end of attacks.
    pub(super) fn choose_phase(&self, unit: &Unit, state: &State, orders: &mut Orders, danger: Option<&Danger>) {
        let now = self.time();
        let before = orders.phase.clone();
        let quarries = self.quarries(unit, orders);
        let spent = orders.homeward || has_enough(unit, state, &orders.fight);
        match orders.phase {
            // Without weapons the attack ends in an escape like any other.
            Phase::Attack { launches, .. } if orders.homeward && launches > 0 && launchers(unit).any(|(_, l)| l.needs_target) => orders.phase = Phase::Follow,
            Phase::Evade { until, .. } if now >= until => orders.phase = Phase::Follow,
            Phase::Fight { target } => match quarries.iter().find(|c| c.id == target) {
                // Whoever has had enough first gets away from the last enemy.
                Some(c) if spent => {
                    orders.fight.over = true;
                    orders.phase = Phase::Escape { from: c.at(now), until: now + ESCAPE };
                }
                Some(_) => {}
                None => orders.phase = Phase::Follow,
            },
            Phase::Escape { until, .. } if now >= until && !self.waits_for_missiles(unit) => orders.phase = Phase::Follow,
            Phase::Attack { target, launches } => {
                let known = quarries.iter().copied().find(|c| c.id == target);
                match known.zip(self.weapon_against(unit, known)) {
                    // Somebody else was faster. The own missiles are kept until the result is known.
                    Some((c, _)) if self.in_flight(unit.id, c.id) == 0 && self.attackers(unit, c.id) > 0 => orders.phase = Phase::Follow,
                    // A target that is gone needs no more missiles, and an unknown one has to be found again.
                    None if known.is_none() && launches > 0 => orders.phase = Phase::Follow,
                    Some((c, (_, l))) if launches > 0 && unit.position.distance(c.at(now)) > l.range[0] * 1.2 => {}
                    _ => orders.phase = Phase::Escape { from: known.map_or(unit.position + unit.forward() * 1000.0, |c| c.at(now)), until: now + ESCAPE },
                }
            }
            _ => {}
        }
        let distance = |c: &Contact| unit.position.distance(c.at(now));
        let (flying, others): (Vec<&Contact>, Vec<&Contact>) = quarries.iter().partition(|c| c.class == Class::Aircraft);
        if orders.phase == Phase::Follow && !spent && can_fight(unit) {
            // Two pilots at most fight against the same enemy, and an enemy whom nobody fights comes first.
            let free = flying.iter().map(|c| (self.rivals(unit, c.id), *c)).filter(|(rivals, _)| *rivals < 2);
            if let Some((_, c)) = free.min_by(|a, b| a.0.cmp(&b.0).then(distance(a.1).total_cmp(&distance(b.1)))) {
                orders.phase = Phase::Fight { target: c.id };
            }
        }
        if orders.phase == Phase::Follow && !orders.homeward {
            // Missiles that are already on their way, also those of others, may make an attack needless.
            let free: Vec<&Contact> = others.iter().copied().filter(|c| self.in_flight(unit.id, c.id) == 0 && self.attackers(unit, c.id) == 0).collect();
            let nearest = free.iter().filter(|c| self.weapon_against(unit, Some(c)).is_some()).min_by(|a, b| distance(a).total_cmp(&distance(b)));
            if let Some(c) = nearest {
                // The missiles are shared out among all targets that are left.
                let left = self.assigned(unit).count().max(1) as u32;
                let loaded = launchers(unit).filter(|(_, l)| suits(l, c.class)).fold(0u32, |sum, (i, _)| sum.saturating_add(unit.equipment[i].count));
                orders.phase = Phase::Attack { target: c.id, launches: loaded.div_ceil(left) };
            }
        }
        if let Some(danger) = danger {
            // A fire radar alone does not stop a pilot who is about to launch.
            let committed = !danger.near && matches!(orders.phase, Phase::Attack { target, .. } if self.close_to_launch(unit, target));
            if !committed {
                orders.phase = Phase::Evade { danger: danger.clone(), until: now + CALM_AFTER };
            }
        }
        if orders.phase != before {
            orders.waiting = None;
        }
    }

    pub(crate) fn weapon_against<'a>(&self, unit: &'a Unit, contact: Option<&Contact>) -> Option<(usize, &'a Launcher)> {
        launchers(unit).find(|(_, l)| contact.is_some_and(|c| suits(l, c.class)))
    }

    fn close_to_launch(&self, unit: &Unit, target: ContactId) -> bool {
        let contact = self.contact(unit, target);
        contact.zip(self.weapon_against(unit, contact)).is_some_and(|(c, (_, l))| unit.position.distance(c.at(self.time())) < 1.3 * launch_distance(l))
    }

    /// Approaches a target below its radar horizon and launches when the distance is right.
    pub(super) fn press_attack(&self, unit: &Unit, contact: &Contact, sound: f64, launches: &mut Vec<usize>) -> Leg {
        let now = self.time();
        let line = contact.at(now) - unit.position;
        let direction = line.with_y(0.0).normalize_or(DVec3::NEG_Z);
        let (mut altitude, mut speed) = (LOW, ATTACK_MACH * sound);
        if let Some((i, l)) = self.weapon_against(unit, Some(contact)).filter(|(_, l)| l.at_radars) {
            // A radar is only heard from above the horizon. One that has fallen silent is waited for at a distance.
            let (distance, limit) = (line.length(), launch_distance(l));
            let heard = self.transmits(unit, contact);
            if heard && distance < limit && unit.forward().angle_between(direction) < LAUNCH_ANGLE && now >= unit.equipment[i].ready {
                launches.push(i);
            }
            let direction = if heard || distance > limit { direction } else { direction.cross(DVec3::Y) };
            return Leg { direction, altitude: AFAR, speed: LAUNCH_MACH * sound, clearance: LOW_CLEARANCE, dive: DIVE, turn: GENTLE };
        }
        if let Some((i, l)) = self.weapon_against(unit, Some(contact)) {
            // The aircraft slows down on the last kilometres before the launch.
            if line.length() < launch_distance(l) + 3000.0 {
                speed = LAUNCH_MACH * sound;
            }
            if line.length() < launch_distance(l) {
                if now - contact.seen > STALE {
                    altitude = PEEK;
                } else if unit.forward().angle_between(direction) < LAUNCH_ANGLE && now >= unit.equipment[i].ready && self.open(unit, i, contact.id) {
                    launches.push(i);
                }
            }
        }
        Leg { direction, altitude, speed, clearance: LOW_CLEARANCE, dive: DIVE, turn: GENTLE }
    }
}

/// Distance at which a pilot launches: well inside the longest range, so that the target cannot run out of it.
fn launch_distance(launcher: &Launcher) -> f64 {
    launcher.range[0] + LAUNCH_SHARE * (*launcher.range[1] - *launcher.range[0])
}
