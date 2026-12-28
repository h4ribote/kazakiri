//! Automatic submarines that hunt: they listen from the depth, work out where a ship is by turning, get ahead of it, shoot and slip away.

use super::chase::{Arm, KNOT, Plan, Prey, Scene, Sign, meeting};
use super::dive::Stage;
use super::{along, heading, wrap};
use crate::picture::ContactId;
use glam::DVec3;
use kazakiri_data::unit::Component;
use std::f64::consts::{FRAC_PI_2, TAU};

/// Speeds in metres per second: on patrol, while the boat listens or slips away, and while it closes in on something faint and on something that it hears well.
const PATROL: f64 = 5.0 * KNOT;
const QUIET: f64 = 6.0 * KNOT;
const CLOSING: [f64; 2] = [8.0 * KNOT, 12.0 * KNOT];
/// Strength of a sound that stays audible at the faster one.
const CLEAR: f64 = 2.0;
/// Time in seconds between two turns on patrol, and the angle to either side of the way.
const WEAVE: f64 = 360.0;
const SWAY: f64 = 0.35;
/// Distance from the middle of the zone to the ends of the ways on patrol, as a share of its radius, and the angle from one to the next.
const ENDS: f64 = 0.75;
const AROUND: f64 = 0.38 * TAU;
/// Time in seconds of a leg that tells the distance, and its angle to the bearing.
const LEG: f64 = 180.0;
const ACROSS: f64 = 1.2;
/// Torpedoes at one target before the boat leaves, and at one whose noise tells that it is large.
const SALVO: [usize; 2] = [2, 4];
/// Time in seconds for which it slips away after an attack, and after one on itself.
const SLIP: f64 = 360.0;
const HIDE: f64 = 180.0;
/// Time in seconds for which the last sign of a target is worth a search.
const REMEMBERED: f64 = 900.0;
const ARRIVED: f64 = 1500.0;
/// Time in seconds without a report after which the boat goes up to its net, and that for which it stays there.
const REPORTS: f64 = 600.0;
const LOOK: f64 = 60.0;
/// Time in seconds between two pings in a duel.
const PINGS: f64 = 30.0;
/// Share of the greatest depth of its tubes that the boat uses.
const TUBES: f64 = 0.95;

/// Progress of a boat on the hunt.
#[derive(Clone, Debug, Default)]
pub(super) struct Stalk {
    /// Target that it follows, and the last sign of one.
    quarry: Option<ContactId>,
    sign: Option<Sign>,
    /// Side of the bearing on which the present leg lies, and the end of that leg.
    leg: Option<(f64, f64)>,
    /// Course away from an attack, and until when.
    slip: Option<(f64, f64)>,
    /// Depth to which it evades a torpedo.
    refuge: Option<f64>,
    /// Number of the way on patrol, and its end.
    way: u32,
    end: Option<DVec3>,
    /// Time from which it has been without reports, and that since which it looks for some.
    reported: Option<f64>,
    looks: Option<f64>,
}

/// Depth at which the boat hides, which its tubes still allow, and one on the other side of the layer, or well above the first without a layer.
fn depths(scene: &Scene) -> [f64; 2] {
    let Some((dive, spec)) = scene.unit.dive() else { return [0.0; 2] };
    let tubes = scene.weapons.iter().filter(|w| w.arm == Arm::Torpedo).filter_map(|w| w.launcher.depth).map(|d| TUBES * *d).fold(f64::INFINITY, f64::min);
    let stages = dive.stages(spec);
    let first = |wanted: &[Stage]| wanted.iter().find_map(|w| stages.iter().find(|(s, _)| s == w)).map_or(0.0, |(_, depth)| depth.min(tubes));
    let hidden = first(&[Stage::BelowLayer, Stage::Deep, Stage::AboveLayer, Stage::Periscope]);
    let above = first(&[Stage::AboveLayer, Stage::Periscope]);
    [hidden, if dive.layer.is_some() { above } else { above.max(hidden / 2.0) }]
}

pub(super) fn decide(scene: &Scene, s: &mut Stalk) -> Plan {
    let now = scene.now;
    let [hidden, other] = depths(scene);
    let sunk = scene.unit.dive().map_or(0.0, |(d, _)| d.sunk);
    let prey = || scene.prey.iter().filter(|p| scene.weapon(Arm::Torpedo, p.class).is_some());
    let quarry = prey().find(|p| p.ordered).or_else(|| prey().find(|p| Some(p.id) == s.quarry)).or_else(|| prey().next());
    s.quarry = quarry.map(|p| p.id);
    s.sign = quarry.map(Sign::of).or(s.sign);
    let still = Plan { engaged: true, course: scene.heading, speed: QUIET, depth: Some(hidden), target: quarry.map(|p| (p.id, p.class)), ..Plan::default() };

    // The course of an evasion belongs to the captain, while the depth and an answer at the attacker come from here.
    if scene.torpedo.is_some() {
        let refuge = *s.refuge.get_or_insert(if (sunk - hidden).abs() < (sunk - other).abs() { other } else { hidden });
        s.slip = Some((scene.heading, now + HIDE));
        let answer = quarry.filter(|p| p.running == 0 && scene.runs_to(p)).map(|_| Arm::Torpedo);
        let ping = quarry.is_none() && scene.unit.pinged().is_none_or(|t| now - t > PINGS);
        return Plan { depth: Some(refuge), fire: answer, ping, ..still };
    }
    s.refuge = None;
    if let Some((course, _)) = s.slip.filter(|(_, until)| now < *until) {
        // As long as torpedoes run on their wires, the boat goes on listening from the same side of the layer.
        let guides = quarry.is_some_and(|p| p.running > 0);
        return Plan { course, depth: Some(if guides { hidden } else { other }), ..still };
    }
    s.slip = None;
    match quarry {
        Some(p) => {
            (s.looks, s.end) = (None, None);
            s.reported = Some(now);
            attack(scene, s, p, still)
        }
        None => search(scene, s, hidden, still),
    }
}

/// Side of a bearing to which the boat already points.
fn side(scene: &Scene, bearing: f64) -> f64 {
    if wrap(scene.heading - bearing) < 0.0 { -1.0 } else { 1.0 }
}

/// Works out where a target is, gets into range and shoots.
fn attack(scene: &Scene, s: &mut Stalk, p: &Prey, still: Plan) -> Plan {
    let now = scene.now;
    let line = p.at - scene.here();
    let bearing = heading(line);
    if p.running >= SALVO[p.loud as usize] {
        let course = bearing + side(scene, bearing) * FRAC_PI_2;
        s.slip = Some((course, now + SLIP));
        return Plan { course, ..still };
    }
    if !p.fixed {
        let (side, _) = match s.leg {
            Some((side, until)) if now >= until => *s.leg.insert((-side, now + LEG)),
            Some(leg) => leg,
            None => *s.leg.insert((side(scene, bearing), now + LEG)),
        };
        return Plan { course: bearing + side * ACROSS, ..still };
    }
    s.leg = None;
    if scene.runs_to(p) {
        return Plan { fire: Some(Arm::Torpedo), ..still };
    }
    let speed = CLOSING[(p.strength > CLEAR) as usize];
    // What is faster than the boat is met as far ahead as it will be in the time that the way there takes.
    let time = meeting(line, p.velocity, speed).unwrap_or(line.length() / speed);
    Plan { course: heading(line + p.velocity * time), speed, ..still }
}

/// Goes to where something that was lost should be now, listens on long ways through the zone, and gets the reports of the net from time to time.
fn search(scene: &Scene, s: &mut Stalk, hidden: f64, still: Plan) -> Plan {
    let (now, here) = (scene.now, scene.here());
    s.leg = None;
    let expected = |sign: &Sign| sign.at + sign.velocity * (now - sign.time);
    s.sign = s.sign.filter(|sign| !scene.is_settled(sign) && now - sign.time < REMEMBERED && here.distance(expected(sign)) > ARRIVED);
    if let Some(sign) = &s.sign {
        return Plan { course: heading(expected(sign) - here), speed: CLOSING[0], ..still };
    }
    let plan = Plan { engaged: false, ..still };
    let Some((dive, spec)) = scene.unit.dive() else { return plan };
    let listens = scene.unit.kind.equipment.iter().any(|e| matches!(&e.spec, Component::Datalink(l) if l.mode.hears()));
    if listens && now - *s.reported.get_or_insert(now) > REPORTS {
        let arrived = dive.sunk <= *spec.periscope + 1.0;
        let since = if arrived { *s.looks.get_or_insert(now) } else { now };
        if now - since > LOOK {
            (s.reported, s.looks) = (Some(now), None);
        }
        return Plan { depth: Some(*spec.periscope), ..patrol(scene, s, plan) };
    }
    Plan { depth: Some(hidden), ..patrol(scene, s, plan) }
}

/// Course and speed on the present way through the zone, which leads to and fro so that the boat also hears what is behind it.
fn patrol(scene: &Scene, s: &mut Stalk, plan: Plan) -> Plan {
    let (here, (middle, radius)) = (scene.here(), scene.zone);
    if s.end.is_none_or(|end| here.distance(end) < 2.0 * *scene.spec.turning_radius) {
        // Neighbouring boats begin in different directions.
        let place = |way: u32| middle + along((way + scene.unit.id.0) as f64 * AROUND) * (ENDS * radius);
        let next = (1..=12).map(|i| s.way + i).find(|way| scene.is_deep(place(*way)));
        s.way = next.unwrap_or(s.way);
        s.end = Some(next.map_or(middle, place));
    }
    let way = s.end.unwrap_or(middle) - here;
    let sway = if ((scene.now / WEAVE) as u64).is_multiple_of(2) { SWAY } else { -SWAY };
    if here.distance(middle) > radius { Plan { course: heading(way), speed: CLOSING[1], ..plan } } else { Plan { course: heading(way) + sway, speed: PATROL, ..plan } }
}
