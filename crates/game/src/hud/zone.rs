//! Distances from which the chosen missile reaches the chosen target, as a scale beside the target.

use super::{AMBER, DIM, Frame, GREEN};
use crate::canvas::Canvas;
use crate::combat::{Roles, Selection, target};
use crate::ink::{Ink, Pen, Surface};
use crate::session::{Content, Session};
use bevy::prelude::{Res, ResMut, Resource, Vec2};
use kazakiri_sim::{ContactId, Envelope};

/// Seconds between two calculations for the same weapon and target.
const INTERVAL: f64 = 0.1;

/// Last calculation, with the weapon and the target that it belongs to and its time.
#[derive(Resource, Default)]
pub struct Zone {
    of: Option<(usize, ContactId)>,
    time: f64,
    pub envelope: Option<Envelope>,
}

/// Where a target lies for a missile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// The warhead would not be ready in time.
    Near,
    /// The target cannot run away any more.
    Sure,
    /// The missile arrives only if the target keeps its course.
    Loose,
    Beyond,
}

pub fn place(envelope: &Envelope, distance: f64) -> Place {
    match distance {
        d if d < envelope.nearest => Place::Near,
        d if d <= envelope.sure => Place::Sure,
        d if d <= envelope.farthest => Place::Loose,
        _ => Place::Beyond,
    }
}

/// Calculates the distances again for the present weapon and target.
pub fn measure(session: Res<Session>, content: Res<Content>, selection: Res<Selection>, mut zone: ResMut<Zone>) {
    let now = session.time();
    let of = session.player().filter(|u| u.alive() && u.flight().is_some()).and_then(|unit| {
        let contact = target(&session, unit)?;
        Some((unit.id, selection.component(&Roles::of(&unit.kind, &content.kinds))?, contact))
    });
    let Some((unit, weapon, contact)) = of else {
        *zone = Zone::default();
        return;
    };
    if zone.of == Some((weapon, contact.id)) && (0.0..INTERVAL).contains(&(now - zone.time)) {
        return;
    }
    *zone = Zone { of: Some((weapon, contact.id)), time: now, envelope: session.world.envelope(unit, weapon, contact) };
}

/// Heights on a scale from 0 to 1: of the three distances, and of the target.
struct Scale {
    marks: [f32; 3],
    target: f32,
}

impl Scale {
    fn new(envelope: &Envelope, distance: f64) -> Scale {
        // The farthest distance stays in the same place until the target lies far beyond it.
        let whole = (envelope.farthest * 1.25).max(distance * 1.05).max(1.0);
        let at = |d: f64| (d / whole) as f32;
        Scale { marks: [at(envelope.nearest), at(envelope.sure), at(envelope.farthest)], target: at(distance) }
    }
}

/// Half of the height of the scale, and its distance from the middle of the mark of the target.
const HALF: f32 = 34.0;
const ASIDE: f32 = 32.0;

/// Scale at the right of the mark of the target in the picture. The bar tells where the target cannot run away, and the arrow where it is.
pub fn draw(canvas: &mut Canvas, frame: &Frame, mark: Vec2, distance: f64) {
    let Some(envelope) = &frame.zone.envelope else { return };
    let scale = Scale::new(envelope, distance);
    let at = |share: f32| mark + Vec2::new(ASIDE, HALF - 2.0 * HALF * share);
    let [near, sure, far] = scale.marks;
    canvas.reserve(at(1.0) - Vec2::new(4.0, 2.0), at(0.0) + Vec2::new(16.0, 2.0));
    canvas.line(at(0.0), at(1.0), 1.2, DIM);
    if sure > near {
        canvas.line(at(near), at(sure), 5.5, GREEN);
    }
    canvas.line(at(far) - Vec2::X * 5.0, at(far) + Vec2::X * 5.0, 1.8, GREEN);
    let tip = at(scale.target) + Vec2::X * 4.0;
    let color = if place(envelope, distance) == Place::Sure { GREEN } else { AMBER };
    canvas.fill(&[tip, tip + Vec2::new(10.0, -5.5), tip + Vec2::new(10.0, 5.5)], color);
}

/// The same on the glass of a cockpit, with a pen for lines and the size of the symbols relative to the natural one.
pub fn write(ink: &mut Ink, on: &Surface, pen: Pen, k: f32, mark: Vec2, envelope: &Envelope, distance: f64) {
    let scale = Scale::new(envelope, distance);
    let half = 0.017 * k;
    // The scale stays on the glass, on the side of the target where there is room.
    let side = if mark.x + 0.026 * k < on.half.x { 1.0 } else { -1.0 };
    let at = |share: f32| mark + Vec2::new(side * 0.016 * k, half * (2.0 * share - 1.0));
    let [near, sure, far] = scale.marks;
    ink.line(on, at(0.0), at(1.0), pen);
    if sure > near {
        ink.line(on, at(near), at(sure), Pen { width: pen.width * 2.8, ..pen });
    }
    ink.line(on, at(far) - Vec2::X * 0.0028 * k, at(far) + Vec2::X * 0.0028 * k, pen);
    let tip = at(scale.target) + Vec2::X * side * 0.002 * k;
    let back = |up: f32| tip + Vec2::new(side * 0.0055 * k, up * 0.003 * k);
    ink.path(on, &[back(1.0), tip, back(-1.0)], pen);
}

#[cfg(test)]
mod tests {
    use super::*;

    const ENVELOPE: Envelope = Envelope { nearest: 1500.0, sure: 12_000.0, farthest: 30_000.0 };

    #[test]
    fn distances_have_their_place() {
        assert_eq!([1000.0, 1500.0, 12_000.0, 20_000.0, 31_000.0].map(|d| place(&ENVELOPE, d)), [Place::Near, Place::Sure, Place::Sure, Place::Loose, Place::Beyond]);
    }

    #[test]
    fn the_scale_shows_the_target_at_every_distance() {
        for distance in [0.0, 9000.0, 30_000.0, 90_000.0] {
            let scale = Scale::new(&ENVELOPE, distance);
            assert!((0.0..=1.0).contains(&scale.target) && scale.marks.is_sorted() && scale.marks[2] < 1.0, "{distance}");
        }
        let [a, b] = [9000.0, 20_000.0].map(|d| Scale::new(&ENVELOPE, d).marks);
        assert_eq!(a, b, "the marks stand still while the target comes closer");
    }
}
