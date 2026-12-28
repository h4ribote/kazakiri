//! Torpedoes: those of the unit that are on their way, and the alarm about hostile ones.

use super::flight::KNOTS;
use super::{AMBER, BLUE, DIM, Frame, GREEN, RED, warning_place};
use crate::canvas::{Align, Canvas, width};
use crate::combat::is_attacked;
use crate::words::{Running, bearing, distance};
use bevy::prelude::{Color, Vec2};
use kazakiri_data::unit::Component;
use kazakiri_sim::Unit;
use kazakiri_sim::event::Refusal;

/// Torpedoes that are listed. Further ones are counted.
const LISTED: usize = 3;
/// Height of the letters of the alarm.
const ALARM: f32 = 28.0;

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

/// Warns of the nearest hostile torpedo, above the alarm about missiles if there is one.
pub fn alarm(canvas: &mut Canvas, frame: &Frame) {
    let Some(line) = frame.session.world.torpedoes_near(frame.unit.id).into_iter().next() else { return };
    let text = format!("{}  {}  {}", frame.words.running(Running::Alarm), bearing(line), distance(line.length()));
    let half = width(&text, ALARM) / 2.0;
    let rows = if is_attacked(frame.session, frame.unit) { 2.0 } else { 1.0 };
    let at = canvas.beside(warning_place(canvas) - Vec2::Y * 42.0 * rows, half);
    canvas.plate(at - Vec2::X * half, at + Vec2::new(half, ALARM + 6.0), 1.0);
    canvas.notice(at, Align::Center, ALARM, frame.beat(RED), text);
}
