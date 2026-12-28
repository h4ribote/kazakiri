//! Course of a mission: triggers, objectives and the outcome.

use crate::event::{Event, Status};
use crate::unit::{SideId, UnitId};
use crate::world::World;
use glam::DVec3;
use kazakiri_data::Mission;
use kazakiri_data::mission::{Action, Condition, Orders, Zone};
use kazakiri_data::unit::{Class, Component};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// Height above the ground at which an aircraft counts as flying.
const AIRBORNE_HEIGHT: f64 = 5.0;
/// Speed below which an aircraft stands still.
const STANDING: f64 = 0.5;

pub struct Progress {
    pub mission: Arc<Mission>,
    /// State of the objectives in the order of the mission.
    pub objectives: Vec<Status>,
    pub outcome: Option<bool>,
    /// State of the triggers in the order of the mission.
    triggers: Vec<TriggerState>,
    /// Units that have been in the world, by their name in the mission.
    pub(crate) appeared: BTreeMap<String, UnitId>,
    /// Orders given to units that still wait.
    pub(crate) orders: BTreeMap<String, Orders>,
    /// Classes that each unit has released.
    pub(crate) launched: BTreeSet<(UnitId, Class)>,
    /// Sides of which a unit that counts for `side_destroyed` has been in the world.
    pub(crate) fielded: BTreeSet<SideId>,
    detected: BTreeSet<(SideId, UnitId)>,
    /// Pairs of a listener and a unit that it has heard in the water.
    pub(crate) heard: BTreeSet<(UnitId, UnitId)>,
    grounded: BTreeSet<UnitId>,
    flown: BTreeSet<UnitId>,
    /// Mines of the fields by the names of these.
    pub(crate) fields: BTreeMap<String, Vec<UnitId>>,
}

#[derive(Clone, Debug, Default)]
struct TriggerState {
    /// The condition was true at the last look.
    met: bool,
    /// Times at which the actions run.
    due: Vec<f64>,
    runs: u32,
}

impl Progress {
    pub fn new(mission: Arc<Mission>) -> Progress {
        let objectives = mission.objectives.values().map(|o| if o.hidden { Status::Hidden } else { Status::Open }).collect();
        let triggers = vec![TriggerState::default(); mission.triggers.len()];
        Progress {
            mission,
            objectives,
            outcome: None,
            triggers,
            appeared: BTreeMap::new(),
            orders: BTreeMap::new(),
            launched: BTreeSet::new(),
            fielded: BTreeSet::new(),
            detected: BTreeSet::new(),
            heard: BTreeSet::new(),
            grounded: BTreeSet::new(),
            flown: BTreeSet::new(),
            fields: BTreeMap::new(),
        }
    }
}

/// Whether a place lies in a zone.
fn within(zone: &Zone, place: DVec3) -> bool {
    let (x, z) = zone.at.xz();
    (place.x - x).hypot(place.z - z) <= *zone.radius && zone.altitude.is_none_or(|[low, high]| (*low..=*high).contains(&place.y))
}

impl World {
    /// Runs the triggers whose conditions have become true. After the decision the radio is silent, because its messages are about a course that is over, but everything else goes on.
    pub(crate) fn progress(&mut self) {
        self.remember();
        // The messages of the moment of the decision belong to it.
        let decided = self.progress.outcome.is_some();
        let mission = self.progress.mission.clone();
        for (i, trigger) in mission.triggers.values().enumerate() {
            let now = self.time();
            let met = self.holds(&trigger.when);
            let state = &mut self.progress.triggers[i];
            if met && !state.met && (trigger.repeat || (state.runs == 0 && state.due.is_empty())) {
                state.due.push(now + *trigger.delay);
            }
            state.met = met;
            let ready = state.due.iter().filter(|t| **t <= now).count();
            state.due.retain(|t| *t > now);
            state.runs += ready as u32;
            for _ in 0..ready {
                trigger.actions.iter().filter(|a| !(decided && matches!(a, Action::Message { .. }))).for_each(|a| self.act(a));
            }
        }
        self.judge();
    }

    /// Notes what conditions ask about the past.
    fn remember(&mut self) {
        for (i, picture) in self.pictures.iter().enumerate() {
            self.progress.detected.extend(picture.contacts.iter().map(|c| (SideId(i), c.unit)));
        }
        for unit in self.units.iter().filter(|u| u.alive()) {
            if unit.grounded() {
                self.progress.grounded.insert(unit.id);
            } else if unit.flies() && unit.position.y - self.terrain.surface(unit.position.x, unit.position.z) > unit.kind.center.y + AIRBORNE_HEIGHT {
                self.progress.flown.insert(unit.id);
            }
        }
    }

    /// Units in the world that the player controls or may take over, in the order of the mission.
    pub fn seats(&self) -> Vec<UnitId> {
        let mission = &self.progress.mission;
        let open = mission.units.iter().filter(|(name, p)| p.playable || **name == mission.player);
        open.filter_map(|(name, _)| self.progress.appeared.get(name).copied()).filter(|id| self.get(*id).is_some_and(|u| u.alive())).collect()
    }

    /// Whether a unit of the mission has been in the world or in a carrier and is destroyed.
    fn lost(&self, name: &str) -> bool {
        self.progress.appeared.get(name).is_some_and(|id| self.get(*id).is_none_or(|u| !u.alive()) && self.carried(*id).is_none())
    }

    /// Whether the player could take over a unit that is still to be unloaded.
    fn carries_seats(&self) -> bool {
        let mission = &self.progress.mission;
        self.units.iter().flat_map(|u| &u.cargo).any(|c| c.unit.name == mission.player || mission.units.get(&c.unit.name).is_some_and(|p| p.playable))
    }

    /// Whether a side has a vehicle in a zone and none of its enemies has one.
    fn held(&self, zone: &Zone, side: Option<SideId>) -> bool {
        let inside = self.units.iter().filter(|u| u.alive() && u.class() == Class::Vehicle && within(zone, u.position));
        let (own, hostile) = inside.fold((false, false), |(own, hostile), u| (own || u.side == side, hostile || self.hostile(u.side, side)));
        own && !hostile
    }

    fn holds(&self, condition: &Condition) -> bool {
        let progress = &self.progress;
        let mission = &progress.mission;
        let id = |name: &String| progress.appeared.get(name).copied();
        let alive = |name: &String| id(name).and_then(|i| self.get(i)).filter(|u| u.alive());
        match condition {
            Condition::Start => true,
            Condition::All(list) => list.iter().all(|c| self.holds(c)),
            Condition::Any(list) => list.iter().any(|c| self.holds(c)),
            Condition::Not(c) => !self.holds(c),
            Condition::Time(t) => self.time() >= **t,
            Condition::Destroyed(units) => units.iter().all(|u| self.lost(u)),
            Condition::Damaged(unit) => self.lost(unit) || id(unit).and_then(|i| self.get(i).or_else(|| self.carried(i))).is_some_and(|u| u.health < u.kind.def.health),
            Condition::SideDestroyed(side) => {
                let side = self.side(side);
                side.is_some_and(|s| progress.fielded.contains(&s)) && !self.units.iter().filter(|u| u.alive()).flat_map(|u| u.cargo.iter().map(|c| &c.unit).chain([u])).any(|u| u.side == side && u.kind.def.fights())
            }
            // A carried unit is where its carrier is.
            Condition::Inside { unit, zone } => alive(unit).or_else(|| self.carrier_of(id(unit)?)).is_some_and(|u| within(&mission.zones[zone], u.position)),
            Condition::Held { zone, side } => self.held(&mission.zones[zone], self.side(side)),
            Condition::Cleared { field, left } => progress.fields.get(field).is_some_and(|all| all.iter().filter(|m| self.get(**m).is_some_and(|u| u.alive())).count() <= *left as usize),
            Condition::Detected { unit, by } => id(unit).zip(self.side(by)).is_some_and(|(u, side)| progress.detected.contains(&(side, u))),
            Condition::Heard { unit, by } => id(by).zip(id(unit)).is_some_and(|pair| progress.heard.contains(&pair)),
            Condition::Launched { by, class } => id(by).is_some_and(|u| progress.launched.contains(&(u, *class))),
            Condition::Spent { unit, launcher } => id(unit).is_some_and(|by| {
                let Some(Component::Launcher(l)) = self.kinds.get(&mission.units[unit].unit).ok().and_then(|k| k.def.components.get(launcher)) else { return false };
                let silent = self.get(by).or_else(|| self.carried(by)).is_none_or(|u| !u.alive() || u.kind.component(launcher).is_none_or(|i| u.equipment[i].count == 0 || !u.equipment[i].working));
                silent && !self.units.iter().any(|u| u.kind.id == l.unit && u.launch.is_some_and(|launch| launch.by == by))
            }),
            Condition::Airborne(unit) => alive(unit).is_some_and(|u| progress.grounded.contains(&u.id) && progress.flown.contains(&u.id) && u.flies()),
            Condition::Landed { unit, airfield } => alive(unit).is_some_and(|u| {
                let (x, z) = (u.position.x, u.position.z);
                let there = match airfield {
                    // Helicopters stand beside the runway.
                    Some(name) => self.terrain.strip(name).is_some_and(|s| s.on_runway(x, z) || (u.hover().is_some() && s.outside(x, z) == 0.0)),
                    None => u.lashed().is_none(),
                };
                progress.flown.contains(&u.id) && u.grounded() && u.velocity.length() < STANDING && there
            }),
            Condition::OnDeck { unit, ship } => alive(unit).is_some_and(|u| progress.flown.contains(&u.id) && u.lashed().is_some_and(|l| Some(l.ship) == id(ship))),
            Condition::SetUp(unit) => alive(unit).is_some_and(|u| u.is_set_up()),
            Condition::Manned(unit) => alive(unit).is_some_and(|u| u.id == self.player()),
            Condition::Carried(unit) => id(unit).is_some_and(|u| self.carried(u).is_some()),
            Condition::Done(trigger) => mission.triggers.get_index_of(trigger).is_some_and(|i| progress.triggers[i].runs > 0),
            Condition::Complete(objective) => mission.objectives.get_index_of(objective).is_some_and(|i| progress.objectives[i] == Status::Complete),
        }
    }

    fn act(&mut self, action: &Action) {
        match action {
            Action::Message { text, from, speaker, instead } => {
                let speaks = |name: &String| self.progress.appeared.contains_key(name) && !self.lost(name);
                let lives = speaker.is_empty() || speaker.iter().any(speaks);
                if lives || instead.is_some() {
                    self.events.push(Event::Message { from: if lives { from } else { instead }.clone(), text: text.clone() });
                }
            }
            Action::Spawn(units) => {
                let mission = self.progress.mission.clone();
                // Carriers appear before what they carry, and nothing appears inside of one that is gone.
                for inside in [false, true] {
                    for name in units.iter().filter(|name| mission.units[*name].start.follows() == inside) {
                        if self.has_start(&mission.units[name].start) && !self.progress.appeared.contains_key(name) {
                            self.place(name, &mission.units[name]).expect("placements are checked when the mission is loaded");
                        }
                    }
                }
            }
            Action::Restart(units) => units.iter().for_each(|name| self.restart(name)),
            Action::Reveal(o) => self.decide(o, Status::Open),
            Action::Complete(o) => self.decide(o, Status::Complete),
            Action::Fail(o) => self.decide(o, Status::Failed),
            Action::Order { unit, orders } => match self.progress.appeared.get(unit) {
                Some(id) => self.give(*id, (**orders).clone()),
                None => {
                    self.progress.orders.insert(unit.clone(), (**orders).clone());
                }
            },
            Action::End { success } => self.finish(*success),
        }
    }

    /// Changes the state of an objective. Complete and failed ones stay as they are.
    fn decide(&mut self, name: &str, status: Status) {
        let Some(i) = self.progress.mission.objectives.get_index_of(name) else { return };
        let old = self.progress.objectives[i];
        if old == Status::Hidden || (old == Status::Open && status != Status::Open) {
            self.progress.objectives[i] = status;
            self.events.push(Event::Objective { name: name.to_string(), status });
        }
    }

    /// Derives the outcome from the objectives and the fate of the player.
    fn judge(&mut self) {
        let mission = self.progress.mission.clone();
        let required: Vec<Status> = mission.objectives.values().zip(&self.progress.objectives).filter(|(o, _)| o.required).map(|(_, s)| *s).collect();
        if required.contains(&Status::Failed) {
            self.finish(false);
        } else if !required.is_empty() && required.iter().all(|s| *s == Status::Complete) {
            self.finish(true);
        } else if mission.player_must_survive && self.seats().is_empty() && !self.carries_seats() {
            self.finish(false);
        }
    }

    /// Decides the mission. Only the first decision counts.
    fn finish(&mut self, success: bool) {
        if self.progress.outcome.is_none() {
            self.progress.outcome = Some(success);
            self.events.push(Event::Ended { success });
        }
    }
}
