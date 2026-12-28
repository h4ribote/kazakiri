//! What turns the large map into the screen of a radar for whoever commands a radar plane: how far its radars see and where they are blind, and what flies there.

use super::flight::KNOTS;
use super::{AMBER, DIM, Frame, GRAY, GREEN, RED};
use crate::combat::{known, target};
use crate::hands::Handling;
use crate::words::{Words, bearing, distance};
use bevy::prelude::{Alpha, Color};
use kazakiri_data::unit::component::{Radar, RadarRole};
use kazakiri_data::unit::{Class, Component};
use kazakiri_sim::Contact;
use kazakiri_sim::glam::{DVec2, DVec3};
use kazakiri_sim::ship::wrap;
use kazakiri_sim::{Kind, Unit};
use std::f64::consts::{PI, TAU};

/// Radar cross section in square metres of a fighter, for which the outer circle is drawn.
const FIGHTER: f64 = 5.0;
/// Height in metres of what flies low, and factor of the square root of a height that gives the way to the horizon of a radar.
const LOW: f64 = 100.0;
const HORIZON: f64 = 4120.0;
/// Color of everything that the radars do not see.
pub const BLIND: Color = GRAY;

/// Distance at which a radar finds a fighter.
fn sees(radar: &Radar) -> f64 {
    *radar.range * FIGHTER.powf(0.25)
}

/// Radars of a unit that search the sky, with their indices.
fn searchers(kind: &Kind) -> impl Iterator<Item = (usize, &Radar)> {
    let radars = kind.equipment.iter().enumerate().filter_map(|(i, e)| if let Component::Radar(r) = &e.spec { Some((i, r)) } else { None });
    radars.filter(|(_, r)| r.role == RadarRole::Search && Class::Aircraft.sought(&r.detects))
}

/// Farthest distance at which a unit finds a fighter by itself, or 0 without a radar for that.
pub fn reach(kind: &Kind) -> f64 {
    searchers(kind).map(|(_, r)| sees(r)).fold(0.0, f64::max)
}

/// Circle around the unit with its name.
#[derive(Debug, PartialEq)]
pub struct Ring {
    pub radius: f64,
    pub name: &'static str,
    pub color: Color,
}

/// The sight of the radars of a unit on the map.
#[derive(Debug, Default)]
pub struct Cover {
    pub rings: Vec<Ring>,
    /// Sectors in which no radar looks: the way to the outer end of both edges, and the direction of the middle, to the east and to the south.
    pub gaps: Vec<([DVec2; 2], DVec2)>,
}

/// Sectors in which no radar looks, as clockwise angles from north of their beginning and end, given the middle and the half width of every sector that is seen.
fn gaps(sectors: &[(f64, f64)]) -> Vec<[f64; 2]> {
    let covered = |angle: f64| sectors.iter().any(|(middle, half)| wrap(angle - middle).abs() < half - 1e-6);
    let mut edges: Vec<f64> = sectors.iter().filter(|(_, half)| *half < PI - 1e-6).flat_map(|(middle, half)| [middle - half, middle + half]).map(|a| a.rem_euclid(TAU)).filter(|a| !covered(*a)).collect();
    edges.sort_by(f64::total_cmp);
    let next = |i: usize| if i + 1 < edges.len() { edges[i + 1] } else { edges[0] + TAU };
    (0..edges.len()).map(|i| [edges[i], next(i)]).filter(|[a, b]| b - a > 1e-6 && !covered((a + b) / 2.0)).collect()
}

pub fn cover(frame: &Frame) -> Cover {
    let unit = frame.unit;
    let working: Vec<(usize, &Radar)> = searchers(&unit.kind).filter(|(i, _)| unit.equipment[*i].works()).collect();
    let far = working.iter().map(|(_, r)| sees(r)).fold(0.0, f64::max);
    if frame.handling != Handling::Crew || far == 0.0 {
        return Cover::default();
    }
    let words = frame.words;
    let height = frame.position.y.max(1.0);
    let mut rings = vec![Ring { radius: far, name: words.scope_fighter, color: GREEN.with_alpha(0.5) }];
    let low = HORIZON * (height.sqrt() + LOW.sqrt());
    if low < far {
        rings.push(Ring { radius: low, name: words.scope_low, color: GREEN.with_alpha(0.4) });
    }
    let steepest = working.iter().map(|(_, r)| -*r.elevation[0]).fold(0.0, f64::max);
    let blind = if steepest < PI / 2.0 - 1e-3 { height / steepest.max(1e-3).tan() } else { 0.0 };
    if blind > 0.0 && blind < far {
        rings.push(Ring { radius: blind, name: words.scope_below, color: BLIND });
    }
    let heading = |i: usize| {
        let way = unit.attitude * unit.mount(i, 0).direction;
        way.x.atan2(-way.z)
    };
    let sectors: Vec<(f64, f64)> = working.iter().map(|(i, r)| (heading(*i), *r.azimuth)).collect();
    let way = |a: f64| DVec2::new(a.sin(), -a.cos());
    Cover { rings, gaps: gaps(&sectors).into_iter().map(|[a, b]| ([a, b].map(|e| way(e) * far), way((a + b) / 2.0))).collect() }
}

/// Height, speed and course of something that flies.
pub fn flight(contact: &Contact, now: f64) -> String {
    let v = contact.velocity_at(now);
    format!("{}  {:.0} kt  {}", distance(contact.at(now).y.max(0.0)), v.length() * KNOTS, bearing(v))
}

/// The place where a contact in the air will be in a minute.
pub fn ahead(contact: &Contact, now: f64) -> DVec3 {
    contact.at(now) + contact.velocity_at(now) * 60.0
}

fn way(from: &Unit, contact: &Contact, now: f64) -> DVec3 {
    contact.at(now) - from.position
}

/// What a crew reports: whether its radars are silent, how many aircraft of the enemy it sees and where the nearest one is, and the state of the chosen contact.
pub fn report(frame: &Frame) -> Vec<(Color, String)> {
    if frame.handling != Handling::Crew {
        return vec![];
    }
    let (words, unit, now): (&Words, _, _) = (frame.words, frame.unit, frame.session.world.time());
    let mut lines = vec![];
    if searchers(&unit.kind).all(|(i, _)| !unit.equipment[i].works()) {
        lines.push((AMBER, words.scope_silent.to_string()));
    }
    let flying = || known(frame.session, unit).filter(|c| c.hostile && c.class == Class::Aircraft);
    let near = flying().min_by(|a, b| way(unit, a, now).length().total_cmp(&way(unit, b, now).length()));
    lines.push(match near {
        Some(c) => (RED, words.enemies_in_the_air(flying().count(), &distance(way(unit, c, now).length()), &bearing(way(unit, c, now)))),
        None => (GREEN, words.scope_clear.to_string()),
    });
    if let Some(c) = target(frame.session, unit) {
        let line = way(unit, c, now);
        let mut text = format!("{}  {}  {}", words.class(c.class), distance(line.length()), bearing(line));
        if c.class == Class::Aircraft || c.class == Class::Missile {
            text = format!("{text}\n{}", flight(c, now));
        }
        lines.extend(text.lines().map(|l| (DIM, l.to_string())));
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gaps_lie_where_no_radar_looks() {
        let degrees = |sectors: &[(f64, f64)]| {
            let sectors: Vec<_> = sectors.iter().map(|(m, h)| (m.to_radians(), h.to_radians())).collect();
            gaps(&sectors).iter().map(|g| g.map(|a| a.to_degrees().round())).collect::<Vec<_>>()
        };
        assert_eq!(degrees(&[(0.0, 180.0)]), Vec::<[f64; 2]>::new(), "a turning dish sees all around");
        assert_eq!(degrees(&[(90.0, 60.0), (270.0, 60.0)]), [[150.0, 210.0], [330.0, 390.0]]);
        assert_eq!(degrees(&[(0.0, 60.0), (90.0, 60.0)]), [[150.0, 300.0]], "the edges between two sectors that overlap do not count");
        assert_eq!(degrees(&[(0.0, 60.0)]), [[60.0, 300.0]]);
    }
}
