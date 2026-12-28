//! Torpedoes: those of the unit that are on their way, and the alarm about hostile ones.

use super::flight::KNOTS;
use super::warnings::{Urgency, Warning};
use super::{AMBER, BLUE, DIM, Frame, GREEN, RED};
use crate::hands::Handling;
use crate::words::{Running, bearing, distance};
use bevy::prelude::Color;
use kazakiri_data::unit::Component;
use kazakiri_sim::Unit;
use kazakiri_sim::event::Refusal;

/// Torpedoes that are listed. Further ones are counted.
const LISTED: usize = 3;

/// Torpedoes of the own side on their way, in the order of their release.
pub fn running<'a>(frame: &Frame<'a>) -> impl Iterator<Item = &'a Unit> {
    let side = frame.unit.side;
    frame.session.world.units().iter().filter(move |u| u.alive() && u.torpedo().is_some() && u.side == side)
}

/// Greatest height and highest speed at which an aircraft releases a torpedo, which stand out while they are exceeded.
fn limits(frame: &Frame, weapon: usize) -> Option<(Color, String)> {
    let Component::Launcher(l) = &frame.unit.kind.equipment[weapon].spec else { return None };
    let exceeded = matches!(frame.session.world.can_launch(frame.unit.id, weapon), Err(Refusal::High | Refusal::Fast));
    (l.below.is_some() || l.slower.is_some()).then(|| (if exceeded { AMBER } else { DIM }, frame.words.limits(l.below.map(|h| *h), l.slower.map(|s| *s * KNOTS))))
}

/// Limits of the release, what leads each torpedo of the unit while such a weapon is chosen, and the way that it still runs.
pub fn lines(frame: &Frame) -> Vec<(Color, String)> {
    let world = &frame.session.world;
    let Some(weapon) = frame.selection.component(&frame.roles).filter(|w| world.runs(&frame.unit.kind.equipment[*w].spec)) else { return vec![] };
    let own: Vec<&Unit> = running(frame).filter(|u| u.launch.is_some_and(|l| l.by == frame.unit.id)).collect();
    let line = |(i, u): (usize, &&Unit)| {
        let (state, color) = match u {
            u if u.is_homing() => (Running::Homes, GREEN),
            u if u.is_wired() => (Running::Wired, BLUE),
            _ => (Running::Alone, AMBER),
        };
        (color, format!("{} {}  {}  {}", frame.words.running(Running::Torpedo), i + 1, frame.words.running(state), distance(u.run_left().unwrap_or(0.0))))
    };
    let mut lines: Vec<(Color, String)> = limits(frame, weapon).into_iter().chain(own.iter().enumerate().take(LISTED).map(line)).collect();
    let more = own.len().saturating_sub(LISTED);
    lines.extend((more > 0).then(|| (DIM, format!("+{more}"))));
    lines
}

/// Warns a ship of the nearest hostile torpedo.
pub fn warning(frame: &Frame) -> Option<Warning> {
    let line = frame.session.world.torpedoes_near(frame.unit.id).into_iter().next().filter(|_| frame.handling == Handling::Ship)?;
    Some(Warning::new(Urgency::Torpedo, 28.0, frame.beat(RED), format!("{}  {}  {}", frame.words.running(Running::Alarm), bearing(line), distance(line.length()))))
}
