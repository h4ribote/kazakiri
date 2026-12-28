//! What the player has to know of radars, jammers and missiles that home on radars: noise that shortens the own reach, the sector of the own jammer, and when the own radar should fall silent.

use super::{AMBER, Frame, GREEN, WHITE, warning_place};
use crate::canvas::{Align, Canvas, width};
use crate::hands::Handling;
use crate::words::{bearing, degrees};
use bevy::prelude::{Color, Vec2};
use kazakiri_data::unit::Component;

/// Time in seconds before the arrival of a missile from which the player is told of it.
const EARLY: f64 = 90.0;

/// Clockwise angles from north in degrees of the edges of the sector that the own jammer covers while it works.
pub fn sector(frame: &Frame) -> Option<[f64; 2]> {
    let unit = frame.unit;
    let width = |i: &usize| if let Component::Jammer(j) = &unit.kind.equipment[*i].spec { j.azimuth.to_degrees() } else { 0.0 };
    let widest = frame.roles.jammers.iter().filter(|i| unit.equipment[**i].works()).map(width).fold(0.0, f64::max);
    let ahead = degrees(unit.forward());
    (widest > 0.0 && widest < 179.0).then_some([ahead - widest, ahead + widest])
}

/// Whether a radar of the unit that the player switches transmits.
fn is_loud(frame: &Frame) -> bool {
    frame.roles.radars.iter().any(|i| frame.unit.equipment[*i].works())
}

/// The most urgent warning: a missile that comes toward the unit and may home on its radar, or else noise in its radars.
pub fn warning(frame: &Frame) -> Option<(Color, String)> {
    let (world, words) = (&frame.session.world, frame.words);
    // Ships need their radars against missiles, and aircraft move away.
    let carries = !frame.roles.radars.is_empty() && frame.handling == Handling::Vehicle;
    if let Some(seconds) = world.menace(frame.unit).filter(|s| carries && *s < EARLY) {
        return Some(if is_loud(frame) { (frame.beat(AMBER), words.hunted(seconds)) } else { (GREEN, words.hidden(seconds)) });
    }
    world.jammed(frame.unit.id).first().map(|direction| (WHITE, words.jammed(&bearing(*direction))))
}

/// Writes the warning above that of ballistic missiles.
pub fn draw(canvas: &mut Canvas, frame: &Frame) {
    let Some((color, text)) = warning(frame) else { return };
    let size = 18.0;
    let half = width(&text, size) / 2.0;
    let at = canvas.beside(warning_place(canvas) - Vec2::Y * 102.0, half);
    canvas.plate(at - Vec2::X * half, at + Vec2::new(half, size + 6.0), 1.0);
    canvas.notice(at, Align::Center, size, color, text);
}
