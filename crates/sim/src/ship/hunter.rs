//! Automatic ships that hunt: they share out the zone, sprint and drift through it, find submarines from two sides, ping and attack them, and circle where they have lost one.

use super::captain::keep_distance;
use super::chase::{Arm, KNOT, Plan, Prey, Scene, Sign, meeting};
use super::{heading, wrap};
use glam::{DQuat, DVec3};
use kazakiri_data::unit::Class;

/// Speeds in metres per second: while the ship listens, on its way to something and around it.
const LISTENING: f64 = 6.0 * KNOT;
const APPROACH: f64 = 14.0 * KNOT;
const AROUND: f64 = 10.0 * KNOT;
/// Share of its highest speed with which a ship sprints, goes over a boat, and crosses the zone if it looks for nothing under water.
const SPRINT: f64 = 0.75;
const PASSING: f64 = 0.65;
const CRUISE: f64 = 0.6;
/// Time in seconds of a sprint and of the drift after it.
const SPELL: f64 = 240.0;
/// Distance in metres between two lanes of the search, and the part of a lane within the zone that is used.
const LANE: f64 = 5000.0;
const INSIDE: f64 = 0.85;
/// Time in seconds after which a ship gives up a lane that it does not get through, beyond twice the usual one.
const DELAY: f64 = 300.0;
/// Distance in metres from which a ship sprints to a trace.
const FAR: f64 = 6000.0;
/// Ships that deal with one boat. The others go on searching.
const PAIR: usize = 2;
/// Angle and distance at which the second one listens for a crossing bearing, and the distance to that place at which it slows down.
const CROSSING: f64 = 1.3;
const BESIDE: f64 = 3500.0;
const THERE: f64 = 800.0;
/// Time in seconds of a leg that tells the distance, and its angle to the bearing.
const LEG: f64 = 150.0;
const ACROSS: f64 = 0.8;
/// Errors of a place in metres below which a ship pings, sends a torpedo and fires rockets.
const PINGS: f64 = 1000.0;
const RUNS: f64 = 500.0;
const PRECISE: f64 = 150.0;
/// Distance to a boat as a share of the range of the weapon, the largest one in metres, from which pings still find it, and the share of both that is left as long as the place is not precise.
const STAND: f64 = 0.5;
const SHADOW: f64 = 2500.0;
const CLOSER: f64 = 0.5;
/// Distance from which a ship goes over a boat to drop charges: as a multiple of the shortest range of its rockets, and in metres without rockets.
const BENEATH: f64 = 1.5;
const OVER: f64 = 3000.0;
/// Rockets of one pattern, and the time in seconds until its effect is known.
const PATTERN: u32 = 12;
const EFFECT: f64 = 30.0;
/// Distance in metres from the stern within which a charge is dropped at a boat, and depth of a boat that no echo has told.
const DROPS: f64 = 60.0;
const USUAL_DEPTH: f64 = 60.0;
/// Error of a lost place in metres above which it is no use to circle around it.
const ROUGH: f64 = 1500.0;
/// Search around a lost place: its first radius in metres, its growth in metres per second, the time in seconds that it takes and the time between two pings.
const LOST: f64 = 500.0;
const ESCAPES: f64 = 8.0 * KNOT;
const SEARCH: f64 = 1800.0;
const CALLS: f64 = 60.0;

/// Progress of a ship on the hunt.
#[derive(Clone, Debug, Default)]
pub(super) struct Sweep {
    sign: Option<Sign>,
    /// The crew has put the torpedoes that run now down to a boat that it knew of.
    explained: bool,
    /// Number of the present way through the lanes, with its end and the time at which it is given up.
    way: usize,
    end: Option<(DVec3, f64)>,
    /// Side of the bearing on which the present leg lies, and the end of that leg.
    leg: Option<(f64, f64)>,
    /// Rockets that were left when the pattern began, and the time from which the next one may begin.
    pattern: Option<u32>,
    rests: f64,
}

pub(super) fn decide(scene: &Scene, s: &mut Sweep) -> Plan {
    let now = scene.now;
    let prey = scene.prey.iter().find(|p| p.class == Class::Submarine);
    // A torpedo tells from where somebody has shot, whom the crew looks for as soon as it has got away.
    let shot = scene.torpedo.filter(|_| scene.classes.contains(&Class::Submarine)).map(|way| Sign::of_shot(scene.here() + way, now));
    // Where nobody was found after a rough direction, nothing is left to look for.
    let is_over = |sign: &Sign| scene.is_settled(sign) || now - sign.time > SEARCH || sign.error > ROUGH && sign.at.distance(scene.here()) < THERE;
    let last = prey.map(Sign::of).or(s.sign);
    s.explained = shot.is_some() && (s.explained || last.is_some());
    s.sign = last.filter(|sign| !is_over(sign)).or(shot.filter(|_| !s.explained));
    let place = prey.map(|p| p.at).or(s.sign.map(|sign| sign.at));
    // The ships know where the others of their side are.
    let rank = place.map_or(PAIR, |at| scene.partners.iter().filter(|(id, p)| *id != scene.unit.id && (p.distance(at), *id) < (scene.here().distance(at), scene.unit.id)).count());
    let mut plan = match (prey, s.sign) {
        (Some(p), _) if rank < PAIR || is_near(scene, p) => attack(scene, s, p, rank),
        (None, Some(sign)) if rank < PAIR => circle(scene, &sign),
        _ => sweep(scene, s),
    };
    // Whoever has fired a torpedo is near, and knows of the ship anyway.
    plan.ping |= shot.is_some() && s.sign.is_some();
    plan.ping &= scene.ping.is_some();
    plan
}

/// Whether a weapon reaches the prey from about here.
fn is_near(scene: &Scene, p: &Prey) -> bool {
    [Arm::Rocket, Arm::Torpedo].iter().filter_map(|arm| scene.weapon(*arm, p.class)).any(|w| p.at.distance(scene.here()) < *w.launcher.range[1])
}

/// Speed that alternates between sprints, in which the ship hears little, and drifts, in which it listens. Neighbours take turns.
fn spell(scene: &Scene) -> f64 {
    let index = scene.partners.iter().position(|(id, _)| *id == scene.unit.id).unwrap_or(0);
    if ((scene.now / SPELL) as usize + index).is_multiple_of(2) { LISTENING } else { SPRINT * *scene.spec.max_speed }
}

/// Finds out where a boat is, gets into range and attacks it with what suits best.
fn attack(scene: &Scene, s: &mut Sweep, p: &Prey, rank: usize) -> Plan {
    let now = scene.now;
    let line = p.at - scene.here();
    let (far, bearing) = (line.length(), heading(line));
    let weapon = |arm: Arm| scene.weapon(arm, p.class);
    let rocket = weapon(Arm::Rocket).map(|w| [*w.launcher.range[0], *w.launcher.range[1]]);
    let ping = scene.ping.is_some_and(|range| p.error < PINGS && far < range + p.error);
    let mut plan = Plan { engaged: true, target: Some((p.id, p.class)), ping, ..Plan::default() };

    let precise = p.depth.is_some() && p.error < PRECISE;
    let over = weapon(Arm::Charge).filter(|_| p.fixed && match rocket {
        Some([near, _]) => far < BENEATH * near,
        None => precise && p.running == 0 && far < OVER,
    });
    let drops = over.is_some_and(|w| {
        let later = p.at + p.velocity * (p.depth.unwrap_or(USUAL_DEPTH) / w.speed);
        let stern = scene.here() - scene.unit.forward().with_y(0.0) * (*scene.spec.length / 2.0);
        later.distance(stern) < DROPS + p.error / 2.0
    });
    plan.fire = if drops {
        Some(Arm::Charge)
    } else if precise && rocket.is_some_and(|[near, most]| (near..most).contains(&far)) && begins(scene, s) {
        Some(Arm::Rocket)
    } else {
        (p.error < RUNS && p.running == 0 && scene.runs_to(p)).then_some(Arm::Torpedo)
    };

    (plan.course, plan.speed) = if over.is_some() {
        let speed = PASSING * *scene.spec.max_speed;
        let ahead = line + p.velocity * meeting(line, p.velocity, speed).unwrap_or(0.0);
        // Close above the boat the ship goes straight on.
        (if ahead.length() < *scene.spec.length { scene.heading } else { heading(ahead) }, speed)
    } else if let Some((_, first)) = scene.partners.iter().filter(|_| rank == 1).filter(|(id, _)| *id != scene.unit.id).min_by(|a, b| a.1.distance(p.at).total_cmp(&b.1.distance(p.at))) {
        let from = (*first - p.at).normalize_or(DVec3::X) * BESIDE;
        let places = [CROSSING, -CROSSING].map(|angle| p.at + DQuat::from_rotation_y(angle) * from - scene.here());
        let way = if places[0].length() < places[1].length() { places[0] } else { places[1] };
        if way.length() < THERE { (bearing, LISTENING) } else { (heading(way), if way.length() > FAR { spell(scene) } else { APPROACH }) }
    } else if !p.fixed {
        let leg = s.leg.filter(|(_, until)| now < *until).unwrap_or_else(|| {
            let side = s.leg.map_or(if wrap(scene.heading - bearing) < 0.0 { -1.0 } else { 1.0 }, |(side, _)| -side);
            (side, now + LEG)
        });
        s.leg = Some(leg);
        (bearing + leg.0 * ACROSS, AROUND)
    } else {
        let torpedo = weapon(Arm::Torpedo).map(|w| *w.launcher.range[1]);
        // Through the layer an echo only comes back from nearby.
        let share = if precise { 1.0 } else { CLOSER };
        let distance = share * rocket.map(|r| r[1]).or(torpedo).map_or(SHADOW, |range| (STAND * range).min(SHADOW));
        let (course, speed) = keep_distance(scene.unit, scene.spec, p.at, p.velocity, distance);
        (course, speed.min(if far > FAR { spell(scene) } else if far > 1.05 * distance { APPROACH } else { AROUND }))
    };
    if p.fixed {
        s.leg = None;
    }
    plan
}

/// Whether the ship may fire a rocket now, which it does in patterns with a pause after each.
fn begins(scene: &Scene, s: &mut Sweep) -> bool {
    let left: u32 = scene.weapons.iter().filter(|w| w.arm == Arm::Rocket).map(|w| w.left).sum();
    if scene.now < s.rests {
        return false;
    }
    if s.pattern.get_or_insert(left).saturating_sub(left) >= PATTERN {
        (s.pattern, s.rests) = (None, scene.now + EFFECT);
        return false;
    }
    true
}

/// Hurries to the place at which a boat was lost, and circles around it as far away as the boat may have got. A rough place is only a direction in which to go on listening.
fn circle(scene: &Scene, sign: &Sign) -> Plan {
    if sign.error > ROUGH {
        return Plan { engaged: true, course: heading(sign.at - scene.here()), speed: spell(scene), ..Plan::default() };
    }
    let radius = LOST + ESCAPES * (scene.now - sign.time);
    let (course, speed) = keep_distance(scene.unit, scene.spec, sign.at, DVec3::ZERO, radius);
    let far = sign.at.distance(scene.here()) > radius + THERE;
    let ping = !far && scene.unit.pinged().is_none_or(|t| scene.now - t > CALLS);
    Plan { engaged: true, course, speed: speed.min(if far { SPRINT * *scene.spec.max_speed } else { APPROACH }), ping, ..Plan::default() }
}

/// End of a way through the lanes of the own part of the zone, or `None` if no water there is deep enough.
fn end(scene: &Scene, way: usize) -> Option<DVec3> {
    let (middle, radius) = scene.zone;
    let index = scene.partners.iter().position(|(id, _)| *id == scene.unit.id).unwrap_or(0);
    let width = 2.0 * radius / scene.partners.len().max(1) as f64;
    let lanes = lanes(width);
    // The lanes follow each other to and fro, each from the end at which the last one was left.
    let (lane, second) = ((way / 2) % (2 * lanes), way % 2 == 1);
    let lane = if lane < lanes { lane } else { 2 * lanes - 1 - lane };
    let east = -radius + width * (index as f64 + (lane as f64 + 0.5) / lanes as f64);
    let north = INSIDE * (radius * radius - east * east).max(0.0).sqrt() * if second == (way / 2).is_multiple_of(2) { -1.0 } else { 1.0 };
    (0..10).map(|i| middle + DVec3::new(east, 0.0, -north * (1.0 - i as f64 / 10.0))).find(|p| scene.is_deep(*p))
}

/// Number of lanes in a strip of the zone.
fn lanes(width: f64) -> usize {
    ((width / LANE).round() as usize).max(1)
}

/// Searches the own part of the zone lane by lane.
fn sweep(scene: &Scene, s: &mut Sweep) -> Plan {
    let here = scene.here();
    s.leg = None;
    let dives = scene.classes.contains(&Class::Submarine) && scene.unit.sonars().next().is_some();
    let speed = if dives { spell(scene) } else { CRUISE * *scene.spec.max_speed };
    if s.end.is_none_or(|(end, until)| here.distance(end) < 2.0 * *scene.spec.turning_radius || scene.now > until) {
        let all = 4 * lanes(2.0 * scene.zone.1 / scene.partners.len().max(1) as f64);
        // The search begins at the nearest lane.
        let first = || (0..all).step_by(2).filter_map(|w| Some((w, end(scene, w)?))).min_by(|a, b| a.1.distance(here).total_cmp(&b.1.distance(here)));
        let next = if s.end.is_none() { first() } else { (1..=all).find_map(|i| Some((s.way + i, end(scene, s.way + i)?))) };
        let (way, end) = next.unwrap_or((s.way, scene.zone.0));
        s.way = way;
        s.end = Some((end, scene.now + DELAY + 2.0 * here.distance(end) / LISTENING));
    }
    Plan { engaged: false, course: s.end.map_or(scene.heading, |(end, _)| heading(end - here)), speed, ..Plan::default() }
}
