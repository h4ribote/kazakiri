//! What a landing ship or a hovercraft meets ahead: the water under its bow, the rise of the shore, and whether its cargo gets ashore there.

use super::warnings::{Urgency, Warning};
use super::{AMBER, BLUE, DENSE, DIM, Frame, GRAY, GREEN, right_column};
use crate::canvas::{Align, Canvas};
use crate::session::Session;
use crate::words::distance;
use bevy::prelude::{Alpha, Vec2};
use kazakiri_data::unit::Motion;
use kazakiri_sim::glam::DVec3;
use kazakiri_sim::ship::{GENTLY, Landfall};
use kazakiri_sim::unit::MotionState;

/// Size of the picture of the shore, and the row of text above and below it.
const PICTURE: Vec2 = Vec2::new(142.0, 48.0);
const ROW: f32 = 19.0;
/// Way ahead of the bow that it shows, in lengths of the ship and at least in metres, and its height in metres with the share of it that lies under water.
const AHEAD: f64 = 1.2;
const LEAST: f64 = 80.0;
const HEIGHT: f64 = 14.0;
const WATER: f64 = 0.6;
/// Points of the line of the ground.
const POINTS: usize = 36;
/// Time in seconds between two surveys of the shore.
const PAUSE: f64 = 0.25;

/// Share of the response time of a ship during which it still has to slow down before the beach.
const SLOWING: f64 = 0.45;

/// Last survey of the shore ahead of the player's ship, with its time.
#[derive(Default)]
pub struct Survey {
    at: f64,
    landfall: Option<Landfall>,
}

impl Survey {
    pub fn watch(&mut self, session: &Session) {
        let now = session.time();
        if now - self.at > PAUSE || now < self.at {
            *self = Survey { at: now, landfall: session.world.landfall(session.world.player()) };
        }
    }
}

/// Whether the display of the shore already tells about the ground ahead.
pub fn tells(frame: &Frame) -> bool {
    frame.advice.shore.landfall.is_some()
}

/// Whether a ship is made for shores.
fn lands(frame: &Frame) -> bool {
    matches!(&frame.unit.kind.def.motion, Motion::Ship(s) if s.beaching.is_some() || s.cushion.is_some())
}

/// Way in metres that is left to the shore.
fn left(frame: &Frame, speed: f64) -> Option<f64> {
    let survey = &frame.advice.shore;
    survey.landfall.map(|l| (l.way - speed.max(0.0) * (frame.session.time() - survey.at)).max(0.0))
}

/// Warns a landing ship that is too fast for the beach before it.
pub fn warning(frame: &Frame) -> Option<Warning> {
    let (MotionState::Ship(state), Motion::Ship(spec)) = (&frame.unit.motion, &frame.unit.kind.def.motion) else { return None };
    let too_fast = spec.beaching.is_some() && !state.beached && state.speed > GENTLY && left(frame, state.speed)? < state.speed * *spec.response * SLOWING;
    too_fast.then(|| Warning::new(Urgency::Danger, 26.0, AMBER, frame.words.too_fast_ashore))
}

pub fn draw(canvas: &mut Canvas, frame: &Frame) {
    let (MotionState::Ship(state), Motion::Ship(spec)) = (&frame.unit.motion, &frame.unit.kind.def.motion) else { return };
    if !lands(frame) || frame.show.large_map {
        return;
    }
    let (words, survey, left) = (frame.words, &frame.advice.shore, left(frame, state.speed));
    let corner = right_column(canvas, frame.handling, frame.show) + Vec2::Y * 88.0;
    canvas.plate(corner, corner + Vec2::new(PICTURE.x, PICTURE.y + 2.0 * ROW), DENSE);
    let terrain = &frame.session.world.terrain;
    let ahead = frame.unit.forward().with_y(0.0).normalize_or(DVec3::NEG_Z);
    let bow = frame.unit.position + ahead * *spec.length / 2.0;
    let height = |way: f64| {
        let p = bow + ahead * way;
        terrain.ground(p.x, p.z)
    };
    let depth = -height(0.0);
    canvas.text(corner, Align::Left, 14.0, DIM, words.under_the_bow);
    canvas.text(corner + Vec2::new(PICTURE.x, -3.0), Align::Right, 18.0, GREEN, if depth > 0.0 { format!("{depth:.1} m") } else { words.land.to_string() });

    let reach = (AHEAD * *spec.length).max(LEAST);
    let top = corner + Vec2::Y * ROW;
    // On land the picture rises with the bow.
    let base = (-depth).max(0.0);
    let at = |way: f64, height: f64| top + Vec2::new((way / reach) as f32 * PICTURE.x, ((1.0 - WATER - (height - base) / HEIGHT).clamp(0.0, 1.0)) as f32 * PICTURE.y);
    if base < WATER * HEIGHT {
        canvas.line(at(0.0, 0.0), at(reach, 0.0), 1.2, BLUE.with_alpha(0.7));
    }
    let ground: Vec<Vec2> = (0..=POINTS).map(|i| reach * i as f64 / POINTS as f64).map(|way| at(way, height(way))).collect();
    canvas.path(&ground, 2.0, GRAY);
    // The bow with its keel.
    let keel = spec.beaching.as_ref().map_or(*spec.draft, |b| *b.draft);
    canvas.fill(&[at(0.0, base + 2.0), at(0.0, base - keel), at(0.0, base + 2.0) - Vec2::X * 5.0], GREEN);

    let below = top + Vec2::Y * (PICTURE.y + 3.0);
    let Some((landfall, left)) = survey.landfall.zip(left) else { return };
    let color = if landfall.flaw.is_some() { AMBER } else { GREEN };
    if left < reach {
        let place = at(left, height(left));
        canvas.line(place.with_y(top.y), place, 1.6, color);
    }
    let text = match landfall.flaw {
        Some(flaw) => words.flaw(flaw).to_string(),
        None if state.beached => words.on_the_beach.to_string(),
        None => format!("{} {}", words.beach_fits, distance(left)),
    };
    canvas.text(below, Align::Left, 14.0, color, text);
}
