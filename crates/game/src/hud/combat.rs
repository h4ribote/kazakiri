//! Boxes around contacts, the selected target, weapons and switches.

use super::flight::grade;
use super::{AMBER, Caption, DIM, Frame, GRAY, GREEN, RED, WHITE, cue, right_column};
use crate::canvas::{Align, Canvas, LINE, rows, width, wrap};
use crate::combat::{known, suits, target};
use crate::words::{bearing, distance};
use bevy::prelude::{Alpha, Color, Vec2};
use kazakiri_data::unit::{Class, Component};
use kazakiri_sim::glam::DVec3;
use kazakiri_sim::Contact;

/// Age from which a contact counts as stale and is drawn fainter.
pub const STALE: f64 = 3.0;

pub fn draw(canvas: &mut Canvas, frame: &Frame) {
    let chosen = target(frame.session, frame.unit);
    if let Some(contact) = chosen {
        describe(canvas, frame, contact);
    }
    release(canvas, frame);
    systems(canvas, frame);

    let now = frame.session.time();
    let mut contacts: Vec<&Contact> = known(frame.session, frame.unit).collect();
    contacts.sort_by(|a, b| a.at(now).distance(frame.position).total_cmp(&b.at(now).distance(frame.position)));
    let mut captions: Vec<(u8, Caption)> = vec![];
    for contact in contacts {
        let is_chosen = chosen.is_some_and(|c| c.id == contact.id);
        let rank = rank(contact, is_chosen);
        captions.extend(designate(canvas, frame, contact, is_chosen).map(|c| (rank, c)));
    }
    if let Some(goal) = &frame.goal {
        captions.push((GOAL, objective(canvas, frame, goal.at, &goal.text)));
    }
    // Equal ranks keep their order, in which the nearest contact comes first.
    captions.sort_by_key(|c| c.0);
    for (_, c) in captions {
        canvas.caption(&c.places, c.size, c.color, c.text);
    }
}

/// Place of the objective among the captions.
const GOAL: u8 = 2;

/// Order in which captions get their room: the target, attacking missiles, the objective, and other contacts.
fn rank(contact: &Contact, chosen: bool) -> u8 {
    match (chosen, contact.hostile, contact.class) {
        (true, ..) => 0,
        (_, true, Class::Missile) => 1,
        (_, true, _) => 3,
        _ => 4,
    }
}

/// Color of a contact, which fades when it has not been seen for a while.
pub fn paint(contact: &Contact, now: f64) -> Color {
    let color = if contact.hostile { RED } else { GRAY };
    if now - contact.seen > STALE { color.with_alpha(0.5) } else { color }
}

/// Speed at which the distance shrinks.
fn closure(from: DVec3, velocity: DVec3, target: DVec3, target_velocity: DVec3) -> f64 {
    (velocity - target_velocity).dot((target - from).normalize_or_zero())
}

/// Marks a contact in the picture. Outside of the picture only the target has a mark.
fn designate(canvas: &mut Canvas, frame: &Frame, contact: &Contact, chosen: bool) -> Option<Caption> {
    let now = frame.session.time();
    let place = contact.at(now);
    let metres = place.distance(frame.position);
    let color = paint(contact, now);
    let Some(at) = frame.lens.inside(place - frame.lens.eye, 6.0) else {
        return chosen.then(|| cue(canvas, frame, place - frame.lens.eye, color, metres, 0.36));
    };
    if contact.class == Class::Missile {
        let r = 9.0;
        canvas.path(&[at - Vec2::Y * r, at + Vec2::X * r, at + Vec2::Y * r, at - Vec2::X * r, at - Vec2::Y * r], 1.8, color);
        canvas.reserve(at - r, at + r);
        return Some(Caption { places: around(at, r, 13.0, 1.0, [1, 2, 0, 3]), size: 13.0, color, text: distance(metres) });
    }
    let r = if chosen { 19.0 } else { 14.0 };
    // Corners only, so that the contact itself stays visible.
    for (x, y) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
        let corner = at + Vec2::new(x, y) * r;
        let arm = if chosen { r } else { r * 0.55 };
        canvas.path(&[corner - Vec2::X * x * arm, corner, corner - Vec2::Y * y * arm], if chosen { 2.2 } else { 1.6 }, color);
    }
    canvas.reserve(at - r, at + r);
    Some(Caption { places: around(at, r, 14.0, 1.0, [0, 3, 1, 2]), size: 14.0, color, text: format!("{} {}", frame.words.class(contact.class), distance(metres)) })
}

/// Places of a text with a number of lines around a symbol with a radius: below, to the right, to the left and above, in the given order.
fn around(at: Vec2, radius: f32, size: f32, lines: f32, order: [usize; 4]) -> Vec<(Vec2, Align)> {
    let (gap, high) = (radius + 5.0, lines * size * LINE);
    let all = [(Vec2::new(0.0, gap), Align::Center), (Vec2::new(gap, -high / 2.0), Align::Left), (Vec2::new(-gap, -high / 2.0), Align::Right), (Vec2::new(0.0, -gap - high), Align::Center)];
    order.map(|i| (at + all[i].0, all[i].1)).to_vec()
}

fn objective(canvas: &mut Canvas, frame: &Frame, place: DVec3, text: &str) -> Caption {
    let direction = place - frame.lens.eye;
    let metres = place.distance(frame.position);
    // The edge of the picture belongs to other displays.
    let Some(at) = frame.lens.inside(direction, 40.0) else {
        // On a circle of its own, so that the arrow to a target in the same direction stays visible.
        return cue(canvas, frame, direction, AMBER, metres, 0.29);
    };
    let top = at - Vec2::Y * 34.0;
    canvas.line(at, top, 1.2, AMBER.with_alpha(0.7));
    let r = 7.0;
    canvas.path(&[top - Vec2::Y * r, top + Vec2::X * r, top + Vec2::Y * r, top - Vec2::X * r, top - Vec2::Y * r], 1.8, AMBER);
    canvas.reserve(top - r, top + r);
    // The whole text is in the list of objectives.
    let lines = wrap(text, 14.0, 280.0);
    let text = match lines.split_once('\n') {
        Some((first, _)) => format!("{first} ...\n{}", distance(metres)),
        None => format!("{lines}\n{}", distance(metres)),
    };
    Caption { places: around(top, r, 14.0, rows(&text), [3, 1, 2, 0]), size: 14.0, color: AMBER, text }
}

/// Data of the selected target at the right of the flight data.
fn describe(canvas: &mut Canvas, frame: &Frame, contact: &Contact) {
    let now = frame.session.time();
    let place = contact.at(now);
    let words = frame.words;
    let corner = right_column(canvas, frame.show) + Vec2::Y * 92.0;
    canvas.plate(corner, corner + Vec2::new(142.0, 102.0), 1.0);
    let color = paint(contact, now);
    canvas.text(corner, Align::Left, 14.0, DIM, words.target);
    canvas.text(corner + Vec2::Y * 18.0, Align::Left, 18.0, color, words.class(contact.class));
    let rows = [
        (words.distance, distance(place.distance(frame.position))),
        (words.bearing, bearing(place - frame.position)),
        (words.closure, format!("{:+} m/s", closure(frame.position, frame.unit.velocity, place, contact.velocity).round() as i32)),
    ];
    for (i, (name, value)) in rows.into_iter().enumerate() {
        let y = 44.0 + i as f32 * 20.0;
        canvas.text(corner + Vec2::Y * (y + 2.0), Align::Left, 13.0, DIM, name);
        canvas.text(corner + Vec2::new(64.0, y), Align::Left, 16.0, WHITE, value);
    }
}

fn loaded_name<'a>(frame: &'a Frame, component: usize) -> &'a str {
    let equipment = &frame.unit.kind.equipment[component];
    let Component::Launcher(l) = &equipment.spec else { return &equipment.name };
    frame.content.kinds.get(&l.unit).map_or(&equipment.name, |k| k.def.name.get(frame.language))
}

/// Selected weapon with its count and whether it could be launched now.
fn release(canvas: &mut Canvas, frame: &Frame) {
    let Some(weapon) = frame.selection.component(&frame.roles) else { return };
    let count = frame.unit.equipment[weapon].count;
    let at = Vec2::new(canvas.size.x / 2.0, canvas.size.y * 0.69);
    canvas.notice(at, Align::Center, 17.0, WHITE, format!("{}  {count}", loaded_name(frame, weapon)));
    let fits = target(frame.session, frame.unit).is_none_or(|c| suits(&frame.unit.kind.equipment[weapon].spec, c.class));
    let (ready, text) = match frame.session.world.can_launch(frame.unit.id, weapon) {
        // The simulation leaves the choice to the player, who should know that it makes no sense.
        Ok(()) if !fits => (false, frame.words.unsuitable),
        Ok(()) => (true, frame.words.ready),
        Err(reason) => (false, frame.words.refusal(reason)),
    };
    canvas.notice(at + Vec2::Y * 23.0, Align::Center, if ready { 20.0 } else { 16.0 }, grade(ready), text);
}

/// Weapons, countermeasures and switches with the keys that belong to them.
fn systems(canvas: &mut Canvas, frame: &Frame) {
    let words = frame.words;
    let state = |i: usize| &frame.unit.equipment[i];
    let mut rows: Vec<(String, &str, String, Color)> = vec![];
    for (n, weapon) in frame.roles.weapons.iter().enumerate() {
        let e = state(*weapon);
        let color = if n == frame.selection.weapon { GREEN } else { DIM };
        rows.push(((n + 1).to_string(), loaded_name(frame, *weapon), if e.working { e.count.to_string() } else { words.broken.into() }, if e.count > 0 && e.working { color } else { AMBER }));
    }
    for i in &frame.roles.countermeasures {
        let e = state(*i);
        rows.push(("C".into(), loaded_name(frame, *i), if e.working { e.count.to_string() } else { words.broken.into() }, grade(e.count > 0 && e.working)));
    }
    for (key, name, component) in [("J", words.jammer, frame.roles.jammer), ("R", words.radar, frame.roles.radar)] {
        let Some(e) = component.map(state) else { continue };
        let text = if !e.working { words.broken } else if e.on { words.on } else { words.off };
        rows.push((key.into(), name, text.into(), if !e.working { AMBER } else if e.on { GREEN } else { DIM }));
    }
    let bottom = canvas.size.y - 26.0;
    let count = rows.len();
    // The column grows with long names of weapons.
    let across = rows.iter().map(|r| 34.0 + width(r.1, 16.0) + width(&r.2, 16.0)).fold(200.0, f32::max);
    if count > 0 {
        canvas.plate(Vec2::new(232.0, bottom - (count - 1) as f32 * 23.0), Vec2::new(232.0 + across, bottom + 18.0), 1.0);
    }
    for (i, (key, name, value, color)) in rows.into_iter().enumerate() {
        let at = Vec2::new(232.0, bottom - (count - 1 - i) as f32 * 23.0);
        canvas.text(at, Align::Left, 14.0, DIM, key);
        canvas.text(at + Vec2::new(18.0, -1.0), Align::Left, 16.0, color, name);
        canvas.text(at + Vec2::new(across, -1.0), Align::Right, 16.0, color, value);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn captions_stay_beside_their_symbol() {
        let at = Vec2::new(300.0, 200.0);
        for (place, align) in around(at, 14.0, 14.0, 2.0, [0, 1, 2, 3]) {
            let area = crate::canvas::area(place, align, 14.0, "SHIP\n12.0 km");
            assert!(area.intersect(bevy::math::Rect::from_center_half_size(at, Vec2::splat(14.0))).is_empty() && area.inflate(6.0).contains(at + (area.center() - at).clamp_length_max(14.0)));
        }
    }

    #[test]
    fn closure_is_positive_when_the_distance_shrinks() {
        let north = DVec3::NEG_Z;
        assert_eq!(closure(DVec3::ZERO, north * 200.0, north * 9000.0, DVec3::ZERO), 200.0);
        assert_eq!(closure(DVec3::ZERO, north * 200.0, north * 9000.0, north * 230.0), -30.0);
        assert_eq!(closure(DVec3::ZERO, DVec3::ZERO, DVec3::X * 100.0, DVec3::NEG_X * 300.0), 300.0);
        assert!(closure(DVec3::ZERO, DVec3::X * 200.0, north * 9000.0, DVec3::ZERO).abs() < 1e-9);
    }
}
