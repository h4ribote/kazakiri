//! Warning of ballistic missiles, and the places at which they come down as far as the unit knows.

use super::{Frame, RED, WHITE, warning_place};
use crate::canvas::{Align, Canvas, width};
use crate::combat::known;
use crate::words::{bearing, distance};
use bevy::prelude::{Color, Vec2};
use kazakiri_data::unit::Class;
use kazakiri_sim::Contact;
use kazakiri_sim::falling::{Flight, Impact, flight};

fn look(frame: &Frame, contact: &Contact) -> Flight {
    if !contact.hostile || contact.class != Class::Missile {
        return Flight::Other;
    }
    let (now, terrain) = (frame.session.world.time(), &frame.session.world.terrain);
    flight(contact.at(now), contact.velocity_at(now), |p| terrain.surface(p.x, p.z))
}

/// Whether a contact flies as only a ballistic missile does.
pub fn is_ballistic(frame: &Frame, contact: &Contact) -> bool {
    look(frame, contact) != Flight::Other
}

/// Text beside a missile in the picture: its distance, after its name if it is ballistic.
pub fn label(frame: &Frame, contact: &Contact, distance: String) -> String {
    if is_ballistic(frame, contact) { format!("{} {distance}", frame.words.ballistic) } else { distance }
}

/// Places at which ballistic missiles come down, the next one first.
pub fn impacts(frame: &Frame) -> Vec<Impact> {
    let mut impacts: Vec<Impact> = known(frame.session, frame.unit).filter_map(|c| if let Flight::Falls(i) = look(frame, c) { Some(i) } else { None }).collect();
    impacts.sort_by(|a, b| a.seconds.total_cmp(&b.seconds));
    impacts
}

/// The warning in words, with the time, the distance and the bearing of the next place at which one comes down.
pub fn warning(frame: &Frame) -> Option<(Color, String)> {
    if let Some(i) = impacts(frame).first() {
        let way = (i.place - frame.position).with_y(0.0);
        return Some((frame.beat(RED), frame.words.comes_down(i.seconds, &distance(way.length()), &bearing(way))));
    }
    known(frame.session, frame.unit).any(|c| is_ballistic(frame, c)).then(|| (WHITE, frame.words.ballistic_seen.to_string()))
}

/// Writes the warning above the alarm about missiles that attack the unit itself.
pub fn draw(canvas: &mut Canvas, frame: &Frame) {
    let Some((color, text)) = warning(frame) else { return };
    let size = 20.0;
    let half = width(&text, size) / 2.0;
    let at = canvas.beside(warning_place(canvas) - Vec2::Y * 72.0, half);
    canvas.plate(at - Vec2::X * half, at + Vec2::new(half, size + 6.0), 1.0);
    canvas.notice(at, Align::Center, size, color, text);
}
