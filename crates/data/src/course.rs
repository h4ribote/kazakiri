//! Course that the triggers of a mission can take: those that can never run, and units that are spawned before what they start in.

use crate::mission::{Action, Condition, Mission, Start, Trigger};
use crate::problem::Item;
use std::collections::BTreeSet;

/// What has happened as far as it can happen, given by the triggers that can run.
#[derive(Clone)]
struct Course<'a> {
    mission: &'a Mission,
    runs: BTreeSet<&'a str>,
}

/// Finds triggers that can never run and units that are spawned too early. Names that refer to nothing, units that nobody spawns and objectives that nobody completes are mistakes of another kind, and count as reachable here.
pub fn check(mission: &Mission) -> Vec<(Item, String)> {
    let mut found = stuck(mission);
    found.extend(early(mission));
    found
}

fn trigger_item(name: &str) -> Item {
    Item::default().key("triggers").key(name)
}

/// Triggers of which none can be the first to run. Of those that wait for each other only one is reported.
fn stuck(mission: &Mission) -> Vec<(Item, String)> {
    let mut found = vec![];
    let mut course = Course { mission, runs: BTreeSet::new() }.settled();
    loop {
        let dead: Vec<&str> = mission.triggers.keys().map(String::as_str).filter(|name| !course.runs.contains(name)).collect();
        let obstacle = |course: &Course, name: &str| course.obstacle(&trigger_item(name).key("when"), &mission.triggers[name].when);
        let others = |name: &str| Course { mission, runs: mission.triggers.keys().map(String::as_str).filter(|other| *other != name).collect() };
        // The cause is a trigger that needs its own run, or one that all others together cannot help.
        let cause = dead.iter().find_map(|name| {
            let needs_itself = obstacle(&course.with(name), name).is_none();
            let mistake = if needs_itself { obstacle(&course, name) } else { obstacle(&others(name), name) };
            Some((*name, mistake?))
        });
        let Some((name, (item, reason))) = cause.or_else(|| dead.first().and_then(|name| Some((*name, obstacle(&course, name)?)))) else { return found };
        let after = course.with(name);
        let lost: Vec<String> = mission.objectives.keys().filter(|o| !course.completes(o) && after.completes(o)).map(|o| format!("\"{o}\"")).collect();
        let lost = if lost.is_empty() { String::new() } else { format!(" and nothing completes the objective {}", lost.join(", ")) };
        found.push((item, format!("the trigger \"{name}\" never runs{lost}: {reason}")));
        course = after;
    }
}

impl<'a> Course<'a> {
    /// Course in which a further trigger runs, with everything that follows from it.
    fn with(&self, trigger: &'a str) -> Course<'a> {
        let mut course = self.clone();
        course.runs.insert(trigger);
        course.settled()
    }

    /// Adds triggers until no other one can run.
    fn settled(mut self) -> Course<'a> {
        loop {
            let next = self.mission.triggers.iter().filter(|(name, _)| !self.runs.contains(name.as_str())).find(|(_, t)| self.obstacle(&Item::default(), &t.when).is_none());
            let Some((name, _)) = next else { return self };
            self.runs.insert(name);
        }
    }

    /// Whether one of the triggers that run does something, or none of the mission does it at all.
    fn does(&self, what: impl Fn(&Action) -> bool) -> bool {
        let mut all = self.mission.triggers.iter().filter(|(_, t)| t.actions.iter().any(&what)).map(|(name, _)| name.as_str()).peekable();
        all.peek().is_none() || all.any(|name| self.runs.contains(name))
    }

    fn completes(&self, objective: &str) -> bool {
        self.does(|a| matches!(a, Action::Complete(o) if o == objective))
    }

    /// Whether a unit can have been in the world.
    fn appears(&self, unit: &str) -> bool {
        self.mission.units.get(unit).is_none_or(|p| !p.waits) || self.does(|a| brings(a, unit))
    }

    /// Entry of a condition for which it can never be true, with the reason.
    fn obstacle(&self, item: &Item, condition: &Condition) -> Option<(Item, String)> {
        let mission = self.mission;
        match condition {
            Condition::All(all) => return all.iter().enumerate().find_map(|(i, c)| self.obstacle(&item.key("all").index(i), c)),
            Condition::Any(any) => {
                let mut all = any.iter().enumerate().map(|(i, c)| self.obstacle(&item.key("any").index(i), c));
                return all.next().unwrap_or_else(|| Some((item.key("any"), "an empty list is never true".into()))).filter(|_| all.all(|o| o.is_some()));
            }
            Condition::Not(c) => return is_certain(c).then(|| (item.key("not"), "this is true from the start".into())),
            Condition::Done(name) => return (mission.triggers.contains_key(name) && !self.runs.contains(name.as_str())).then(|| (item.key("done"), format!("it waits for \"{name}\", which cannot run first"))),
            Condition::Complete(name) => {
                if !mission.objectives.contains_key(name) {
                    return None;
                }
                let completed = mission.triggers.values().flat_map(|t| &t.actions).any(|a| matches!(a, Action::Complete(o) if o == name));
                let reason = if !completed { format!("no trigger completes the objective \"{name}\"") } else { format!("the objective \"{name}\" cannot be completed first") };
                return (!completed || !self.completes(name)).then(|| (item.key("complete"), reason));
            }
            Condition::SideDestroyed(side) | Condition::Held { side, .. } => {
                let empty = mission.sides.contains_key(side) && !mission.units.iter().any(|(name, p)| p.side == *side && self.appears(name));
                return empty.then(|| (item.clone(), format!("no unit of the side \"{side}\" can appear first")));
            }
            _ => {}
        }
        let absent = units(condition).into_iter().find(|name| !self.appears(name))?;
        Some((item.clone(), format!("the unit \"{absent}\" cannot appear first")))
    }
}

/// Whether an action puts a unit into the world.
fn brings(action: &Action, unit: &str) -> bool {
    matches!(action, Action::Spawn(units) | Action::Restart(units) if units.iter().any(|u| u == unit))
}

/// Whether a condition is true from the start and always.
fn is_certain(condition: &Condition) -> bool {
    match condition {
        Condition::Start => true,
        Condition::Time(t) => **t <= 0.0,
        Condition::All(all) => all.iter().all(is_certain),
        Condition::Any(any) => any.iter().any(is_certain),
        _ => false,
    }
}

/// Units that must have been in the world for a condition to be true. Conditions that contain others name none.
fn units(condition: &Condition) -> Vec<&String> {
    match condition {
        Condition::Start | Condition::All(_) | Condition::Any(_) | Condition::Not(_) | Condition::Time(_) | Condition::SideDestroyed(_) | Condition::Held { .. } | Condition::Cleared { .. } | Condition::Done(_) | Condition::Complete(_) => vec![],
        Condition::Destroyed(units) => units.iter().collect(),
        Condition::Heard { unit, by } => vec![unit, by],
        Condition::OnDeck { unit, ship } => vec![unit, ship],
        Condition::Launched { by, .. } => vec![by],
        Condition::Damaged(unit) | Condition::Airborne(unit) | Condition::SetUp(unit) | Condition::Manned(unit) | Condition::Carried(unit) => vec![unit],
        Condition::Inside { unit, .. } | Condition::Detected { unit, .. } | Condition::Spent { unit, .. } | Condition::Landed { unit, .. } => vec![unit],
    }
}

/// Units that a trigger spawns before the unit in, on or before which they start.
fn early(mission: &Mission) -> Vec<(Item, String)> {
    let mut found = vec![];
    let order = Order { mission };
    // A trigger that repeats may have an effect the next time.
    for (name, trigger) in mission.triggers.iter().filter(|(_, t)| !t.repeat) {
        for (i, action) in trigger.actions.iter().enumerate() {
            let Action::Spawn(units) = action else { continue };
            for (n, unit) in units.iter().enumerate() {
                let Some(carrier) = mission.units.get(unit).and_then(|p| carrier(&p.start)) else { continue };
                if units.iter().any(|u| u == carrier) || mission.units.get(carrier).is_none_or(|p| !p.waits) {
                    continue;
                }
                let later = |(other, t): (&String, &Trigger)| {
                    let at = t.actions.iter().position(|a| brings(a, carrier))?;
                    Some(if other == name { at > i } else { order.is_later(other, name) })
                };
                let bringers: Vec<bool> = mission.triggers.iter().filter_map(later).collect();
                if !bringers.is_empty() && bringers.iter().all(|later| *later) {
                    found.push((trigger_item(name).key("do").index(i).key("spawn").index(n), format!("\"{unit}\" starts in or on \"{carrier}\", which is only spawned later, so that this has no effect; spawn both together")));
                }
            }
        }
    }
    found
}

/// Unit without which another one cannot start.
fn carrier(start: &Start) -> Option<&str> {
    if let Start::Approach(a) = start { Some(&a.to) } else { start.carrier() }
}

/// Order in which triggers run, as far as it follows from the mission alone.
struct Order<'a> {
    mission: &'a Mission,
}

impl Order<'_> {
    /// Whether a trigger certainly runs for the first time only after another one has.
    fn is_later(&self, later: &str, first: &str) -> bool {
        let (soonest, latest) = (self.span(later, &mut vec![]).0, self.span(first, &mut vec![]).1);
        // Of those that run at the same moment, the one that is written first comes first.
        let place = |name: &str| self.mission.triggers.get_index_of(name);
        self.follows(&self.mission.triggers[later].when, first, &mut vec![]) || soonest > latest || (soonest == latest && latest.is_finite() && place(later) > place(first))
    }

    /// Whether a condition only becomes true after a trigger has run.
    fn follows<'b>(&'b self, condition: &'b Condition, trigger: &str, seen: &mut Vec<&'b str>) -> bool {
        match condition {
            Condition::All(all) => all.iter().any(|c| self.follows(c, trigger, seen)),
            Condition::Any(any) => !any.is_empty() && any.iter().all(|c| self.follows(c, trigger, seen)),
            Condition::Done(name) => self.comes_after(name, trigger, seen),
            Condition::Complete(objective) => self.all_after(|a| matches!(a, Action::Complete(o) if o == objective), trigger, seen),
            other => units(other).into_iter().any(|unit| self.mission.units.get(unit).is_some_and(|p| p.waits) && self.all_after(|a| brings(a, unit), trigger, seen)),
        }
    }

    fn comes_after<'b>(&'b self, name: &'b str, trigger: &str, seen: &mut Vec<&'b str>) -> bool {
        if name == trigger {
            return true;
        }
        let Some(other) = self.mission.triggers.get(name).filter(|_| !seen.contains(&name)) else { return false };
        seen.push(name);
        let after = self.follows(&other.when, trigger, seen);
        seen.pop();
        after
    }

    /// Whether everything that does something runs only after a trigger, or is that trigger.
    fn all_after<'b>(&'b self, what: impl Fn(&Action) -> bool, trigger: &str, seen: &mut Vec<&'b str>) -> bool {
        let doers: Vec<&String> = self.mission.triggers.iter().filter(|(_, t)| t.actions.iter().any(&what)).map(|(name, _)| name).collect();
        !doers.is_empty() && doers.into_iter().all(|name| self.comes_after(name, trigger, seen))
    }

    /// Earliest and latest time in seconds at which a trigger runs for the first time. Without a known end the latest one is infinite.
    fn span<'b>(&'b self, name: &'b str, seen: &mut Vec<&'b str>) -> (f64, f64) {
        let Some(trigger) = self.mission.triggers.get(name).filter(|_| !seen.contains(&name)) else { return (0.0, f64::INFINITY) };
        seen.push(name);
        let (soonest, latest) = self.holds(&trigger.when, seen);
        seen.pop();
        (soonest + *trigger.delay, latest + *trigger.delay)
    }

    /// Earliest and latest time at which a condition becomes true.
    fn holds<'b>(&'b self, condition: &'b Condition, seen: &mut Vec<&'b str>) -> (f64, f64) {
        match condition {
            Condition::Start => (0.0, 0.0),
            Condition::Time(t) => (**t, **t),
            Condition::All(all) => all.iter().map(|c| self.holds(c, seen)).fold((0.0, 0.0), |a, b| (a.0.max(b.0), a.1.max(b.1))),
            Condition::Any(any) => any.iter().map(|c| self.holds(c, seen)).fold((f64::INFINITY, f64::INFINITY), |a, b| (a.0.min(b.0), a.1.min(b.1))),
            Condition::Done(name) => self.span(name, seen),
            _ => (0.0, f64::INFINITY),
        }
    }
}
