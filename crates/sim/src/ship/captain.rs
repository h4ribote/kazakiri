//! Automatic captains: they follow routes, lay mines, go after their targets and launch at them. How they find what hides under water is decided in `chase`.

use crate::picture::{Contact, ContactId};
use crate::pilot::{LAUNCH_SHARE, Orders, STALE, circle, launchers};
use crate::ship::beach::Stage;
use crate::ship::heading;
use crate::unit::{MotionState, Unit, UnitId};
use crate::weapons::{controls, suits};
use crate::world::World;
use glam::DVec3;
use kazakiri_data::unit::motion::Ship;
use kazakiri_data::unit::{Class, Component, Motion};

/// Missiles that a ship sends at a target before the result is known.
const SALVO: usize = 2;
/// Speed of a ship that circles a target, as a share of the highest.
const CIRCLING: f64 = 0.7;
/// Radius of the circle on which a ship searches a lost target, in turning radii.
const SEARCH_CIRCLE: f64 = 2.5;

impl World {
    /// Commands a ship for one moment.
    pub(crate) fn sail(&mut self, id: UnitId) {
        let now = self.time();
        let unit = self.get(id).unwrap();
        let Motion::Ship(spec) = &unit.kind.def.motion else { return };
        let mut orders = unit.orders.clone();
        let route = orders.given.route.as_ref().and_then(|r| self.progress.mission.routes.get(r));
        // A ship would circle for ever around a point inside of its sharpest turn.
        let abeam = unit.forward().with_y(0.0).normalize_or(DVec3::X).cross(DVec3::Y) * *spec.turning_radius;
        let reached = |p: DVec3| {
            let line = p - unit.position.with_y(0.0);
            line.length() < (spec.turning_radius * 0.7).max(*spec.length) || [abeam, -abeam].iter().any(|center| line.distance(*center) < 0.95 * *spec.turning_radius)
        };
        let point = self.next_point(&mut orders, reached);
        let course = route.map(|r| point.map_or((None, 0.0), |p| (Some(heading(p - unit.position)), *r.speed)));

        let free: Vec<usize> = launchers(unit).map(|(i, _)| i).filter(|i| !controls(unit, *i)).collect();
        let cannon = |launcher: usize| self.shell(&unit.kind.equipment[launcher].spec).is_some();
        // Cannons go on firing while their shells are on the way.
        let due = |launcher: usize, c: &Contact| cannon(launcher) || self.in_flight(id, c.id) < SALVO;
        let fresh: Vec<&Contact> = self.surface_targets(unit).filter(|c| c.is_fresh(now, STALE)).collect();
        let pairs: Vec<(usize, ContactId)> = fresh.iter().flat_map(|c| free.iter().filter(|i| due(**i, c) && self.reaches(unit, **i, c)).map(|i| (*i, c.id))).collect();
        let ready = pairs.iter().copied().find(|(launcher, target)| self.open(unit, *launcher, *target) && self.can_release(unit, *launcher, Some(*target)).is_ok());
        // Launchers that have to turn follow the first target that one of them can hit.
        let target = pairs.first().map(|p| p.1).or_else(|| self.surface_targets(unit).find(|c| self.weapon_against(unit, Some(c)).is_some()).map(|c| c.id));
        let mut plan = self.go_hunting(unit, spec, &mut orders.chase);
        let strike = plan.as_ref().and_then(|p| self.strikes_with(unit, p));
        let target = plan.as_ref().and_then(|p| p.target).map(|(id, _)| id).or(target);
        // One decision pings once.
        let pings = orders.chase.plan.as_mut().is_some_and(|p| std::mem::take(&mut p.ping));
        // Landing comes before the route.
        let tack = self.go_ashore(unit, &mut orders, spec);
        let landing = tack.as_ref().filter(|t| t.goal.is_none()).map(|t| (t.course, t.speed));
        let ramp = (orders.landing == Stage::Back && unit.orders.landing == Stage::Ashore).then(|| unit.kind.def.holds().map(|(i, ..)| i).collect::<Vec<_>>());
        let depth = plan.as_ref().and_then(|p| p.depth);
        // What a hunter has found comes before the route, and its search after everything else.
        let engaged = plan.take_if(|p| p.engaged && tack.is_none()).map(|p| (Some(p.course), p.speed));
        let point = if tack.is_some() || engaged.is_some() { None } else { point };
        let course = tack.as_ref().map(|t| (Some(t.course), t.speed.max(0.0))).or(engaged).or(course);
        // The line to a beach leaves no room for a course that only keeps the weapons toward known enemies.
        let on_route = course.is_some() && tack.is_none();
        let course = course.or_else(|| self.hunt(unit, &mut orders, spec).map(|(course, speed)| (Some(course), speed))).or(plan.map(|p| (Some(p.course), p.speed)));
        let MotionState::Ship(state) = &unit.motion else { return };
        // Aircraft that come down to the deck need a ship that goes straight on.
        let steady = self.expects_landing(id);
        let ordered = course.filter(|_| !steady).map_or((state.course, state.order), |(course, speed)| (course.unwrap_or(state.heading), speed));
        let lays = self.lays(unit, orders.laid);
        orders.laid = if lays.is_some() { Some(unit.position) } else { orders.laid };
        let answer = self.dodge(unit, spec, &mut orders.dodge).unwrap_or_else(|| self.answer_attack(unit, spec, ordered, on_route, &mut orders.alarm));

        let unit = self.get_mut(id).unwrap();
        (unit.orders, unit.target) = (orders, target);
        if let (MotionState::Ship(state), Motion::Ship(spec)) = (&mut unit.motion, &unit.kind.def.motion) {
            (state.course, state.order) = ordered;
            let distance = point.map(|p| p.distance(unit.position)).or(tack.and_then(|t| t.goal));
            state.goal = distance.filter(|_| answer.course.is_none() && !steady).unwrap_or(f64::INFINITY);
            (state.defensive, state.landing) = (answer.course, landing);
            // A boat that has to stay on the surface because of its holes does so.
            if let Some(depth) = depth.filter(|_| state.sparing(spec).is_infinite())
                && let Some(dive) = &mut state.dive
            {
                dive.ordered = depth;
            }
        }
        // The ramp comes up before the ship leaves.
        ramp.into_iter().flatten().for_each(|i| unit.equipment[i].on = false);
        if let Some(launcher) = answer.decoy {
            self.release_from(id, launcher, None).expect("the release was found possible");
        }
        if let Some(launcher) = lays {
            self.release_from(id, launcher, None).expect("the release was found possible");
        }
        if let Some((launcher, target)) = ready {
            self.release_from(id, launcher, Some(target)).expect("the launch was found possible");
        }
        if let Some((launcher, target)) = strike {
            // The first try may only open the doors.
            _ = self.release_from(id, launcher, target);
        }
        if pings {
            _ = self.ping(id);
        }
    }

    /// Ordered targets, and on ships that stay on the surface also those above the water that they hunt.
    fn surface_targets<'a>(&'a self, unit: &'a Unit) -> impl Iterator<Item = &'a Contact> {
        let hunts = unit.orders.given.hunt.is_some() && unit.dive().is_none();
        let hunted = self.known(unit.id).iter().filter(move |c| hunts && c.hostile && !c.under && c.class != Class::Submarine && self.is_hunted(&unit.orders.given, c));
        self.attackable(unit).chain(hunted)
    }

    /// Course and speed of a ship toward an ordered target: up to a distance at which its longest weapon hits, and then around the target. A target that has been lost is searched where it was last seen.
    fn hunt(&self, unit: &Unit, orders: &mut Orders, spec: &Ship) -> Option<(f64, f64)> {
        let known = self.surface_targets(unit).find_map(|c| Some((c, self.longest_reach(unit, c.class)?)));
        if let Some((c, distance)) = known {
            orders.sought = Some((c.unit, c.position));
            return Some(keep_distance(unit, spec, c.at(self.time()), c.velocity_at(self.time()), distance));
        }
        let (target, mut place) = orders.sought.filter(|(target, _)| self.assigned(unit).any(|a| a == *target))?;
        if let Some(c) = unit.side.and_then(|s| self.picture(s).contacts.iter().find(|c| c.unit == target)) {
            place = c.position;
            orders.sought = Some((target, place));
        }
        Some(keep_distance(unit, spec, place, DVec3::ZERO, SEARCH_CIRCLE * spec.turning_radius))
    }

    /// Distance from which the weapon with the longest range that suits a class is used.
    fn longest_reach(&self, unit: &Unit, class: Class) -> Option<f64> {
        let guns = unit.kind.equipment.iter().zip(&unit.equipment).filter(|(_, s)| s.active() && s.count > 0).filter_map(|(e, _)| if let Component::Gun(g) = &e.spec { Some([0.0, *g.range]) } else { None });
        let ranges = launchers(unit).filter(|(_, l)| suits(l, class)).map(|(_, l)| [*l.range[0], *l.range[1]]).chain(guns);
        ranges.max_by(|a, b| a[1].total_cmp(&b[1])).map(|[short, long]| short + LAUNCH_SHARE * (long - short))
    }
}

/// Course and speed of a ship that lead to a moving place up to a distance, and then around it on the side to which the ship already points.
pub(super) fn keep_distance(unit: &Unit, spec: &Ship, place: DVec3, velocity: DVec3, distance: f64) -> (f64, f64) {
    let line = (place - unit.position).with_y(0.0);
    if line.length() > 1.05 * distance {
        return (heading(line), *spec.max_speed);
    }
    let clockwise = circle(unit.position, place, distance);
    let outward = (-line).normalize_or(DVec3::X);
    let other = outward * (2.0 * clockwise.dot(outward)) - clockwise;
    let around = if clockwise.dot(unit.forward()) < other.dot(unit.forward()) { other } else { clockwise };
    let way = around * (CIRCLING * spec.max_speed) + velocity.with_y(0.0);
    (heading(way), way.length().min(*spec.max_speed))
}
