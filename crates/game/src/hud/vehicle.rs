//! State of a vehicle: speed and heading, the brake, and a figure that shows how hull, turret and view lie to each other.

use super::{AMBER, DENSE, DIM, Frame, GREEN, WHITE, condition, right_column, sight, speed, status_corner, warning_place};
use crate::canvas::{Align, Canvas, turned, width};
use crate::words::degrees;
use bevy::prelude::{Alpha, Vec2};
use kazakiri_data::unit::Motion;
use kazakiri_sim::unit::MotionState;

/// Width of the bar that shows the progress of setting up and of loading, and of the state of the unit.
pub const SCALE: f32 = 176.0;

pub fn draw(canvas: &mut Canvas, frame: &Frame) {
    let unit = frame.unit;
    let (MotionState::Vehicle(state), Motion::Vehicle(spec)) = (&unit.motion, &unit.kind.def.motion) else { return };
    if !frame.show.large_map {
        sight::draw(canvas, frame);
    }
    speed(canvas, frame, format!("{:.0} km/h", state.speed.abs() * 3.6));
    figure(canvas, frame, (*spec.width / *spec.length) as f32);

    let corner = status_corner(canvas) + Vec2::Y * 79.0;
    // Water knows no brakes.
    let note = if state.is_afloat() { Some(frame.words.afloat) } else { unit.drive.brake.then_some(frame.words.brake) };
    let row = if note.is_some() { 23.0 } else { 0.0 };
    canvas.plate(corner - Vec2::Y * (4.0 + row), corner + Vec2::new(SCALE, 19.0), DENSE);
    if let Some(note) = note {
        canvas.text(corner - Vec2::Y * row, Align::Left, 16.0, WHITE, note);
    }
    condition(canvas, frame, corner);
    progress(canvas, frame);
}

/// Shows with a bar how far loading, unloading or setting up has come, and tells whether any of this is under way. The large map covers the place of the bar and names the progress itself.
pub fn progress(canvas: &mut Canvas, frame: &Frame) -> bool {
    let Some((text, share)) = passing(frame).or_else(|| unfolding(frame)) else { return false };
    if frame.show.large_map {
        return true;
    }
    let at = warning_place(canvas);
    let half = SCALE.max(width(&text, 20.0) + 12.0) / 2.0;
    canvas.plate(at - Vec2::X * half, at + Vec2::new(half, 32.0), 1.0);
    canvas.text(at, Align::Center, 20.0, AMBER, text);
    let bar = at + Vec2::new(-SCALE / 2.0, 29.0);
    canvas.line(bar, bar + Vec2::X * SCALE, 1.4, DIM.with_alpha(0.3));
    canvas.line(bar, bar + Vec2::X * SCALE * share as f32, 3.0, AMBER);
    true
}

/// The same as a line for the large map.
pub fn progress_line(frame: &Frame) -> Option<String> {
    // The text about setting up has its share already.
    passing(frame).map(|(text, share)| format!("{text}  ({:.0} %)", (share * 100.0).floor())).or_else(|| unfolding(frame).map(|(text, _)| text))
}

/// Which unit gets into or out of the own one, or the own one into a carrier, with the share that is done.
fn passing(frame: &Frame) -> Option<(String, f64)> {
    let (world, own) = (&frame.session.world, frame.unit.id);
    let (carrier, transfer) = world.units().iter().filter_map(|u| Some((u, u.transfer?))).find(|(u, t)| u.id == own || t.unit == own)?;
    let other = if carrier.id == own { world.get(transfer.unit).or_else(|| world.carried(transfer.unit)) } else { Some(carrier) };
    let name = other.map_or("", |u| u.label.get(frame.language));
    Some((frame.words.passing(transfer.loads, name), transfer.share()))
}

/// Progress of setting up or packing, or what keeps a vehicle at rest that its driver wants to move, with the share that is done.
fn unfolding(frame: &Frame) -> Option<(String, f64)> {
    let (share, wanted) = frame.session.world.setup(frame.unit).filter(|_| !frame.unit.is_packed())?;
    let drive = frame.hands.drive;
    let held = wanted && (drive.throttle != 0.0 || drive.turn != 0.0);
    if share >= 1.0 && wanted && !held {
        return None;
    }
    Some((if held { frame.words.pack_first.to_string() } else { frame.words.unfolded(share, wanted) }, share))
}

/// The unit from above with the direction of the view at the top.
pub fn figure(canvas: &mut Canvas, frame: &Frame, slenderness: f32) {
    let (radius, length) = (46.0, 27.0);
    let middle = right_column(canvas, frame.handling, frame.show) + Vec2::new(radius + 2.0, radius - 26.0);
    canvas.disc(middle, radius, bevy::prelude::Color::srgba(0.0, 0.05, 0.08, 0.55));
    canvas.reserve(middle - radius, middle + radius);
    canvas.circle(middle, radius, 1.2, DIM.with_alpha(0.4));
    let view = degrees(frame.forward());
    let relative = |direction| (degrees(direction) - view).to_radians() as f32;

    // The opening angle of the picture.
    let half = frame.lens.half_width();
    for side in [-half, half] {
        canvas.line(middle, middle + turned(side) * radius, 1.0, WHITE.with_alpha(0.3));
    }
    let ahead = turned(relative(frame.unit.forward()));
    let side = ahead.perp() * length * slenderness;
    let [front, rear] = [ahead * length, -ahead * length].map(|d| middle + d);
    canvas.path(&[front - side, front + side, rear + side, rear - side, front - side], 1.8, GREEN);
    // The nose of the hull is marked.
    canvas.path(&[front - side - ahead * 9.0, front, front + side - ahead * 9.0], 1.4, GREEN);

    if let Some(lay) = &frame.lay {
        let barrel = turned(relative(lay.direction));
        canvas.circle(middle, length * slenderness * 0.75, 1.8, AMBER);
        canvas.line(middle + barrel * length * slenderness * 0.75, middle + barrel * (radius - 5.0), 2.6, AMBER);
    }
}
