//! What ships, vehicles and helicopters share: the compass of the view, and the reticle with the place that the chosen weapon would hit.

use super::{AMBER, DIM, Frame, GREEN, RED, WHITE, hits};
use crate::canvas::{Align, BESIDE, Canvas};
use crate::combat::{can_be_target, is_cannon, is_dropper, known, target};
use crate::words::{bearing, degrees, distance};
use bevy::prelude::{Alpha, Color, Vec2};
use kazakiri_data::unit::{Class, Component};
use kazakiri_sim::glam::DVec3;
use kazakiri_sim::{Contact, Kinds, Lead};
use std::f32::consts::TAU;

pub fn draw(canvas: &mut Canvas, frame: &Frame) {
    compass(canvas, frame);
    hand_lead(canvas, frame);
    let middle = canvas.size / 2.0;
    reticle(canvas, frame, middle);
    hits::draw(canvas, frame, middle);
}

/// The reticle, the lead mark and the hits for a pilot who aims from the cockpit, where the instruments and not the aim take the middle of the picture.
pub fn from_seat(canvas: &mut Canvas, frame: &Frame) {
    hand_lead(canvas, frame);
    if let Some(middle) = frame.lens.inside(frame.gaze - frame.lens.eye, 20.0) {
        reticle(canvas, frame, middle);
        hits::draw(canvas, frame, middle);
    }
}

/// Units of the canvas per degree of the compass, and half of the width of the bearing in its middle.
const DEGREE: f32 = 1.7;
const NUMBER: f32 = 16.5;

/// Angle of a bearing to the right of another one, from -180 to 180 degrees.
fn right_of(bearing: f64, other: f64) -> f64 {
    (bearing - other + 180.0).rem_euclid(360.0) - 180.0
}

/// Half of the width of the compass, which leaves room for messages on the left and objectives on the right.
fn half_compass(canvas: &Canvas) -> f32 {
    ((canvas.size.x - 930.0) / 2.0).clamp(95.0, 230.0)
}

/// Left edge of the compass with its background.
pub fn compass_edge(canvas: &Canvas) -> f32 {
    canvas.size.x / 2.0 - half_compass(canvas) - 8.0
}

/// Band of bearings with that of the view in the middle, and marks for the bow or the nose, the target and the objectives.
fn compass(canvas: &mut Canvas, frame: &Frame) {
    let view = degrees(frame.forward());
    let half = half_compass(canvas);
    let middle = Vec2::new(canvas.size.x / 2.0, 44.0);
    // The large map cuts the band off at the right.
    let right = half.min(canvas.edge() - BESIDE - middle.x);
    if right < NUMBER {
        return;
    }
    canvas.plate(middle - Vec2::new(half, 30.0), middle + Vec2::new(right, 27.0), 1.0);
    canvas.text(middle - Vec2::Y * 33.0, Align::Center, 22.0, WHITE, bearing(frame.forward()));
    canvas.line(middle - Vec2::X * half, middle + Vec2::X * right, 1.2, DIM);
    for tick in (0..360).step_by(10) {
        let x = right_of(tick as f64, view) as f32 * DEGREE;
        if x < -half || x > right {
            continue;
        }
        let named = tick % 30 == 0;
        canvas.line(middle + Vec2::X * x, middle + Vec2::new(x, if named { 9.0 } else { 5.0 }), 1.2, DIM);
        if named && x > 10.0 - half && x < right - 10.0 {
            canvas.text(middle + Vec2::new(x, 11.0), Align::Center, 13.0, GREEN, format!("{tick:03}"));
        }
    }
    // Marks beyond the ends of the band stay there and are fainter.
    let mut mark = |direction: DVec3, color: Color, size: f32| {
        let x = right_of(degrees(direction), view) as f32 * DEGREE;
        let color = if x < -half || x > right { color.with_alpha(0.55) } else { color };
        let at = middle + Vec2::X * x.clamp(-half, right);
        canvas.fill(&[at - Vec2::Y, at + Vec2::new(-size, -size * 1.6), at + Vec2::new(size, -size * 1.6)], color);
    };
    for goal in &frame.others {
        mark(goal.at - frame.position, AMBER.with_alpha(0.7), 3.0);
    }
    if let Some(goal) = &frame.goal {
        mark(goal.at - frame.position, AMBER, 5.0);
    }
    if let Some(contact) = target(frame.session, frame.unit) {
        mark(contact.at(frame.session.time()) - frame.position, RED, 5.0);
    }
    mark(frame.unit.forward(), GREEN, 7.0);
}

/// Cross at the place at which the player aims, a ring where the barrel points or the shell would land, which is amber while the barrel turns or the place is out of reach, and red and crossed out if land stops the shell before the target, the measured distance, and the progress of loading.
fn reticle(canvas: &mut Canvas, frame: &Frame, middle: Vec2) {
    let (gap, long, wide) = if frame.view.magnified { (14.0, 34.0, 130.0) } else { (9.0, 12.0, 12.0) };
    for (d, length) in [(Vec2::X, wide), (Vec2::NEG_X, wide), (Vec2::Y, long), (Vec2::NEG_Y, long)] {
        canvas.line(middle + d * gap, middle + d * (gap + length), 1.6, GREEN);
    }
    canvas.reserve(middle - gap - 12.0, middle + gap + 12.0);

    let weapon = frame.selection.component(&frame.roles);
    let goal = frame.lay.and_then(|l| l.at).unwrap_or(frame.gaze);
    if let Some(lay) = &frame.lay {
        // While the barrel still turns, what lies in its way does not matter yet.
        let blocked = lay.settled && lay.blocked;
        let color = if blocked {
            RED
        } else if lay.settled && !lay.beyond {
            GREEN
        } else {
            AMBER
        };
        let place = lay.impact.unwrap_or(lay.from + lay.direction * goal.distance(lay.from));
        match frame.lens.inside(place - frame.lens.eye, 12.0) {
            Some(at) => {
                canvas.circle(at, 7.0, 2.0, color);
                if blocked {
                    for arm in [Vec2::new(9.0, 9.0), Vec2::new(9.0, -9.0)] {
                        canvas.line(at - arm, at + arm, 2.0, color);
                    }
                } else {
                    canvas.line(at - 0.5, at + 0.5, 2.6, color);
                }
            }
            None => {
                // The barrel points out of the picture, toward the side of the arrow.
                let toward = frame.lens.toward(place - frame.lens.eye);
                let (tip, side) = (middle + toward * 78.0, toward.perp() * 9.0);
                canvas.path(&[tip - toward * 9.0 + side, tip, tip - toward * 9.0 - side], 2.4, color);
            }
        }
    }

    // The large map begins just right of the middle, so that the numbers stand on the left while it is open.
    let (side, align) = if canvas.edge() < canvas.size.x { (-1.0, Align::Right) } else { (1.0, Align::Left) };
    let beside = middle + Vec2::new(side * (gap + 22.0), 12.0);
    let metres = goal.distance(frame.unit.position);
    // A line that meets neither land nor water measures nothing.
    let text = if metres < MEASURED { distance(metres) } else { "---".into() };
    canvas.notice(beside, align, 17.0, GREEN, text);
    if let Some((left, whole)) = weapon.and_then(|w| loading(frame, w)) {
        canvas.arc(middle, 32.0, 0.0, TAU * (1.0 - left / whole).clamp(0.0, 1.0) as f32, 3.0, AMBER);
        canvas.notice(beside + Vec2::Y * 21.0, align, 15.0, AMBER, format!("{} {left:.1} s", frame.words.reloading));
    }
}

/// Contact for which a gun or a cannon in the hands of the player would have to be aimed ahead: the chosen target, or else the hostile one nearest to the middle of the picture within its reach. Nothing under water is one.
fn prey<'a>(frame: &'a Frame, reach: f64) -> Option<&'a Contact> {
    let now = frame.session.time();
    let away = |c: &Contact| (c.at(now) - frame.lens.eye).angle_between(frame.forward());
    let suits = |c: &&Contact| can_be_target(c) && !c.under && c.class != Class::Structure && c.at(now).distance(frame.position) < reach;
    target(frame.session, frame.unit).filter(suits).or_else(|| known(frame.session, frame.unit).filter(suits).min_by(|a, b| away(a).total_cmp(&away(b))))
}

/// Mark in the picture on which the reticle or the gun cross has to lie to hit a moving contact, joined to the contact by a line.
fn lead(canvas: &mut Canvas, frame: &Frame, contact: &Contact, mark: DVec3) {
    let seen = frame.lens.direction(contact.at(frame.session.time()) - frame.lens.eye);
    let (Some(at), Some(from)) = (frame.lens.inside(mark, LEAD), seen) else { return };
    if at.distance(from) > LEAD {
        canvas.line(from, at - (at - from).normalize() * LEAD, 1.2, AMBER.with_alpha(0.6));
    }
    canvas.circle(at, LEAD, 2.0, AMBER);
}

/// Radius of the lead mark.
const LEAD: f32 = 9.0;

/// Lead mark of a weapon with a turret. The ring of the barrel covers it when the weapon follows the contact by itself.
fn hand_lead(canvas: &mut Canvas, frame: &Frame) {
    let Some(weapon) = frame.selection.component(&frame.roles) else { return };
    let reach = match &frame.unit.kind.equipment[weapon].spec {
        Component::Gun(g) => *g.range,
        Component::Launcher(l) if is_cannon(l, &frame.content.kinds) => *l.range[1],
        _ => return,
    };
    let follows = |c: &Contact| frame.lay.is_some_and(|l| l.target == Some(c.id));
    let Some(contact) = prey(frame, reach).filter(|c| !follows(c)) else { return };
    // Whoever aims at the middle of a contact at rest hits it anyway.
    let ahead = |l: &Lead| l.look.distance(contact.at(frame.session.time())) > NOTICED;
    if let Some(l) = frame.session.world.lead(frame.unit.id, weapon, contact).filter(ahead) {
        lead(canvas, frame, contact, l.look - frame.lens.eye);
    }
}

/// Distance in metres between a contact and its lead mark from which the mark is shown.
const NOTICED: f64 = 2.0;

/// Direction in the world of the barrel of the chosen gun of an aircraft, along which the rounds are seen to go, and the contact that it could hit with the direction that the barrel would need.
pub fn barrel<'a>(frame: &'a Frame) -> Option<(DVec3, Option<(&'a Contact, DVec3)>)> {
    let weapon = frame.selection.component(&frame.roles)?;
    let (Component::Gun(gun), Some(lay)) = (&frame.unit.kind.equipment[weapon].spec, frame.lay) else { return None };
    let needed = prey(frame, *gun.range * 1.3).and_then(|c| Some((c, frame.session.world.lead(frame.unit.id, weapon, c)?.direction)));
    Some((lay.direction, needed))
}

/// Sight of a gun of an aircraft in the view from outside: a cross along the barrel, and the place on which it has to lie to hit the target.
pub fn gunsight(canvas: &mut Canvas, frame: &Frame) {
    let Some((direction, needed)) = barrel(frame) else { return };
    if let Some(at) = frame.lens.inside(direction, 16.0) {
        canvas.reserve(at - 15.0, at + 15.0);
        for d in [Vec2::X, Vec2::NEG_X, Vec2::Y, Vec2::NEG_Y] {
            canvas.line(at + d * 5.0, at + d * 15.0, 1.6, GREEN);
        }
    }
    if let Some((contact, needed)) = needed {
        lead(canvas, frame, contact, needed);
    }
    hits::draw(canvas, frame, canvas.size / 2.0);
}

/// Longest distance that is shown.
const MEASURED: f64 = 29_000.0;

/// Remaining and whole time of loading a weapon, while it takes long enough to be noticed.
pub fn loading(frame: &Frame, component: usize) -> Option<(f64, f64)> {
    let state = &frame.unit.equipment[component];
    let spec = &frame.unit.kind.equipment[component].spec;
    let whole = match spec {
        Component::Launcher(l) => *l.interval,
        _ => return None,
    };
    let left = state.ready - frame.session.time();
    (state.working && state.count > 0 && !is_rapid(spec, &frame.content.kinds) && left > 0.0).then_some((left, whole))
}

/// Longest interval in seconds between two shots of a cannon that seems to fire without a pause.
const RAPID: f64 = 2.0;

/// Whether a cannon fires, or bombs leave, so quickly that the loading would only flicker.
pub fn is_rapid(weapon: &Component, kinds: &Kinds) -> bool {
    matches!(weapon, Component::Launcher(l) if *l.interval < RAPID && (is_cannon(l, kinds) || is_dropper(l, kinds)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bearings_lie_on_the_shorter_side() {
        assert_eq!([(10.0, 350.0), (350.0, 10.0), (200.0, 190.0), (0.0, 180.0)].map(|(a, b)| right_of(a, b)), [20.0, -20.0, 10.0, -180.0]);
    }
}
