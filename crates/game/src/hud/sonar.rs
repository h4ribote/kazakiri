//! What the sonars of the unit tell: directions as lines, places with the ellipse of their error, the state of the sonars, and how to make a place of a direction.

use super::combat::Row;
use super::flight::KNOTS;
use super::{AMBER, BLUE, DIM, Frame, GRAY, GREEN, RED, WHITE, warning_place};
use crate::canvas::{Align, BESIDE, Canvas, wrap};
use crate::combat::target_sound;
use crate::words::{Hearing, Words, bearing, distance};
use bevy::prelude::{Alpha, Color, Vec2};
use kazakiri_data::unit::component::Sonar;
use kazakiri_sim::event::Refusal;
use kazakiri_sim::glam::{DVec2, DVec3};
use kazakiri_sim::Contact;
use kazakiri_sim::sensors::Sound;
use kazakiri_sim::ship::Stage;
use kazakiri_sim::sound;
use std::f64::consts::TAU;

/// Range in metres of the ordinary sonar that the distance of the own noise refers to.
const ORDINARY: f64 = 4000.0;
/// Share of the hearing below which the unit counts as too fast, and distance of the own noise from which it counts as loud.
const DEAF: f64 = 0.35;
const LOUD: f64 = 10_000.0;
/// Seconds after the last sound over which a line fades, and the share of its strength that stays.
const FADING: f64 = 45.0;
const FAINT: f32 = 0.25;
/// Corners of an ellipse.
const CORNERS: usize = 28;
/// Time after the first sound in seconds between which the player is told how to find a place, and time for which a ping is announced.
const TEACHING: [f64; 2] = [20.0, 50.0];
const ANNOUNCED: f64 = 5.0;

/// Something that is heard, as both displays draw it.
pub struct Mark {
    pub color: Color,
    /// Line from the listener toward the source and beyond, as far as the display reaches. The place is not known.
    pub line: Option<[DVec2; 2]>,
    /// Part of the line where the source probably is.
    pub likely: Option<[DVec2; 2]>,
    /// Edge of the area that contains the source with a probability of 95 %. The place is known.
    pub ellipse: Vec<DVec2>,
    /// Most likely place, for the target of the unit only.
    pub target: Option<DVec2>,
    pub name: &'static str,
}

fn flat(p: DVec3) -> DVec2 {
    DVec2::new(p.x, p.z)
}

/// Marks for everything that the unit hears, with lines of a length in metres.
pub fn marks(frame: &Frame, length: f64) -> Vec<Mark> {
    let world = &frame.session.world;
    let now = world.time();
    let look = |s: &Sound| world.known(frame.unit.id).iter().any(|c| c.id == s.id && !c.is_heard());
    let chosen = target_sound(frame.session, frame.unit).map(|s| s.id);
    let target = |s: &Sound| (chosen == Some(s.id)).then(|| s.plot(now).at);
    world.sounds(frame.unit.id).iter().filter(|s| !look(s)).map(|s| Mark { target: target(s), ..mark(s, now, length, name(frame, s)) }).collect()
}

/// What the crew takes a source for. Large and fast ships are told by their noise, as soon as their place is known.
pub fn name(frame: &Frame, source: &Sound) -> &'static str {
    if frame.session.world.loudness(source).is_some_and(|noise| noise > sound::LOUD) { frame.words.loud_ship() } else { frame.words.source(source.class) }
}

fn mark(sound: &Sound, now: f64, length: f64, name: &'static str) -> Mark {
    let hue = match sound.hostile {
        Some(true) => RED,
        Some(false) => GRAY,
        None => WHITE,
    };
    let left = (1.0 - (now - sound.time) / FADING) as f32;
    let color = hue.with_alpha(left.clamp(FAINT, 0.9));
    let plot = sound.plot(now);
    let ([long, short], along) = plot.ellipse();
    if sound.is_fixed() {
        // The ellipse of the standard deviation is that much smaller than the one with 95 % of all places.
        const WIDER: f64 = 2.45;
        let corner = |i: usize| plot.at + (along * long * (i as f64 / CORNERS as f64 * TAU).cos() + along.perp() * short * (i as f64 / CORNERS as f64 * TAU).sin()) * WIDER;
        return Mark { color, line: None, likely: None, ellipse: (0..=CORNERS).map(corner).collect(), target: None, name };
    }
    let (from, way) = (flat(sound.from), flat(sound.direction).normalize_or(DVec2::NEG_Y));
    let middle = (plot.at - from).dot(way);
    let ends = [middle - long, middle + long].map(|d| d.clamp(0.0, length));
    Mark { color, line: Some([from, from + way * length]), likely: (ends[1] > ends[0]).then(|| ends.map(|d| from + way * d)), ellipse: vec![], target: None, name }
}

/// The same for a contact, whose class counts alone unless it is only heard.
pub fn contact(frame: &Frame, contact: &Contact) -> &'static str {
    let sound = frame.session.world.sounds(frame.unit.id).iter().find(|s| contact.is_heard() && s.id == contact.id);
    sound.map_or(frame.words.class(contact.class), |s| name(frame, s))
}

/// State of the towed sonar and of the pings with their keys, how well the unit hears, and how far it is heard.
pub fn rows(frame: &Frame) -> Vec<Row> {
    let (unit, words) = (frame.unit, frame.words);
    let row = |key: &str, name: Hearing, value: String, color: Color| Row { key: key.into(), name: words.hearing(name).into(), value, color };
    let text = |text: Hearing| words.hearing(text).to_string();
    let mut rows = vec![];
    for (i, sonar) in unit.sonars().filter(|(_, s)| s.towed.is_some()) {
        let state = &unit.equipment[i];
        let (value, color) = match state {
            s if !s.working => (words.broken.into(), AMBER),
            s if !s.on && s.out == 0.0 => (words.folded.into(), DIM),
            s if s.out < 1.0 => (words.refusal(Refusal::Folded).into(), AMBER),
            _ if unit.trails(sonar) => (text(Hearing::Listens), GREEN),
            _ => (text(if is_slow(sonar, unit.velocity.length()) { Hearing::TooSlow } else { Hearing::TooFast }), AMBER),
        };
        rows.push(row("G", Hearing::Towed, value, color));
    }
    rows.extend(Dip::of(frame).map(|dip| row("", Hearing::Dipped, dip.text(words), dip.color())));
    if unit.sonars().any(|(_, s)| s.ping.is_some()) {
        let (value, color) = match frame.session.world.can_ping(unit) {
            Ok(_) => (text(Hearing::Ready), GREEN),
            // A helicopter on its way does not mean to ping.
            Err(reason) => (words.refusal(reason).to_string(), if matches!(reason, Refusal::NotReady | Refusal::NoWater | Refusal::High | Refusal::Fast) { DIM } else { AMBER }),
        };
        rows.push(row("P", Hearing::Ping, value, color));
    }
    // What makes no noise in the water hears equally well at any speed at which its sonar works.
    if unit.sonars().next().is_some() && unit.kind.def.noise.is_some() {
        let best = unit.sonars().filter(|(i, _)| unit.listens(*i)).map(|(_, s)| unit.hearing(s)).fold(0.0, f64::max);
        let reach = sound::distance(unit.noise(), ORDINARY, 1.0);
        rows.push(row("", Hearing::Ears, format!("{:.0} %  {}", best * 100.0, distance(reach)), if best < DEAF || reach > LOUD { AMBER } else { GREEN }));
    }
    rows
}

/// State of the sonar on the cable of a helicopter.
pub enum Dip {
    Broken,
    Off,
    /// It hears at a depth in metres, above or below the layer if there is one.
    Works(f64, Option<Stage>),
    /// It is at a depth on its way down or up.
    Lowers(f64),
    Raises(f64),
    /// The helicopter has to be below a height in metres or a speed in knots before it goes down.
    High(f64),
    Fast(f64),
    NoWater,
}

impl Dip {
    pub fn of(frame: &Frame) -> Option<Dip> {
        let (unit, world) = (frame.unit, &frame.session.world);
        let (i, spec) = unit.dipped()?;
        let state = &unit.equipment[i];
        let depth = world.dips_to(unit)?;
        Some(match world.can_dip(unit) {
            _ if !state.working => Dip::Broken,
            _ if !state.on => Dip::Off,
            Ok(()) if unit.listens(i) => Dip::Works(depth, world.layer().map(|layer| if depth < layer { Stage::AboveLayer } else { Stage::BelowLayer })),
            Ok(()) => Dip::Lowers(state.out * depth),
            Err(_) if state.out > 0.0 => Dip::Raises(state.out * depth),
            Err(Refusal::High) => Dip::High(*spec.below),
            Err(Refusal::Fast) => Dip::Fast(*spec.slower * KNOTS),
            Err(_) => Dip::NoWater,
        })
    }

    pub fn color(&self) -> Color {
        match self {
            Dip::Works(..) => GREEN,
            Dip::Off | Dip::High(_) | Dip::NoWater => DIM,
            Dip::Broken | Dip::Lowers(_) | Dip::Raises(_) | Dip::Fast(_) => AMBER,
        }
    }

    fn text(&self, words: &Words) -> String {
        match self {
            Dip::Broken => words.broken.into(),
            Dip::Off => words.off.into(),
            Dip::Works(depth, side) => format!("{depth:.0} m  {}", side.map_or(words.hearing(Hearing::Listens), |s| words.stage(s))),
            Dip::Lowers(depth) => format!("{} {depth:.0} m", words.hearing(Hearing::Lowers)),
            Dip::Raises(depth) => format!("{} {depth:.0} m", words.hearing(Hearing::Raises)),
            Dip::High(below) => words.limits(Some(*below), None),
            Dip::Fast(slower) => words.limits(None, Some(*slower)),
            Dip::NoWater => words.refusal(Refusal::NoWater).into(),
        }
    }

    /// The same in the short words of a screen in the cockpit.
    pub fn label(&self) -> String {
        match self {
            Dip::Broken => "DIP BROKEN".into(),
            Dip::Off => "DIP OFF".into(),
            Dip::Works(depth, None) => format!("DIP {depth:.0}M"),
            Dip::Works(depth, Some(side)) => format!("DIP {depth:.0}M {} LYR", if *side == Stage::AboveLayer { "ABOVE" } else { "BELOW" }),
            Dip::Lowers(depth) => format!("DIP DOWN {depth:.0}M"),
            Dip::Raises(depth) => format!("DIP UP {depth:.0}M"),
            Dip::High(below) => format!("DIP <{below:.0}M"),
            Dip::Fast(slower) => format!("DIP <{slower:.0}KT"),
            Dip::NoWater => "DIP NO WATER".into(),
        }
    }
}

/// Buoy of the own side, as both displays draw it.
pub struct Buoy {
    pub at: DVec3,
    pub color: Color,
    /// It hears something now.
    pub hears: bool,
}

/// Time in seconds after a sound for which a buoy counts as hearing it.
const HEARS: f64 = 5.0;

/// Buoys that listen for the side of the unit.
pub fn buoys<'a>(frame: &Frame<'a>) -> impl Iterator<Item = Buoy> + use<'a> {
    let world = &frame.session.world;
    world.listeners(frame.unit).map(|u| {
        let hears = world.sounds(u.id).iter().any(|s| world.time() - s.time < HEARS);
        Buoy { at: u.position, color: if hears { GREEN } else { BLUE }, hears }
    })
}

/// Whether a ship is too slow for the cable of a sonar.
fn is_slow(sonar: &Sonar, speed: f64) -> bool {
    sonar.towed.is_some_and(|t| speed < *t.speed[0])
}

/// Announces pings of others, and tells once for every sound how its place is found.
pub fn notices(canvas: &mut Canvas, frame: &Frame) {
    let world = &frame.session.world;
    let (now, sounds) = (world.time(), world.sounds(frame.unit.id));
    let below = warning_place(canvas) - Vec2::Y * 42.0;
    // The alarm about a torpedo stands there, and nothing is more urgent.
    if !world.torpedoes_near(frame.unit.id).is_empty() {
        return;
    }
    if let Some(s) = sounds.iter().filter(|s| s.pinged.is_some_and(|t| now - t < ANNOUNCED)).max_by(|a, b| a.pinged.partial_cmp(&b.pinged).unwrap()) {
        announce(canvas, below, 24.0, frame.beat(AMBER), &format!("{} {}", frame.words.hearing(Hearing::Pinged), bearing(s.direction)));
    } else if sounds.iter().any(|s| !s.is_fixed() && (TEACHING[0]..TEACHING[1]).contains(&(now - s.since))) {
        announce(canvas, below, 16.0, WHITE, frame.words.hearing(if frame.unit.dipped().is_some() { Hearing::PingToFind } else { Hearing::TurnToFind }));
    }
}

/// Writes a notice in as many lines as the free part of the picture needs.
fn announce(canvas: &mut Canvas, at: Vec2, size: f32, color: Color, text: &str) {
    let text = wrap(text, size, canvas.edge() - 2.0 * BESIDE);
    canvas.notice(at, Align::Center, size, color, text);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::atlas::area;
    use crate::hands::Handling;
    use crate::session::Session;
    use crate::session::tests::trial;
    use bevy::prelude::Rect;
    use kazakiri_data::unit::Class;
    use kazakiri_sim::{Drive, Order};

    /// The sonar practice after some seconds on a straight course.
    fn listening(seconds: f64) -> Session {
        let mut session = trial("std:sonar_training");
        let own = session.world.player();
        session.order(own, Order::Dive(40.0));
        for _ in 0..(seconds / 0.1) as usize {
            session.order(own, Order::Drive(Drive { throttle: 0.2, turn: 0.0, brake: false }));
            session.advance(0.1);
        }
        session
    }

    #[test]
    fn notices_fit_beside_the_large_map() {
        for (size, language) in [Vec2::new(1477.0, 831.0), Vec2::new(1130.0, 850.0)].into_iter().flat_map(|s| ["ja", "en"].map(|l| (s, l))) {
            let words = Words::of(language);
            for (letters, text) in [(24.0, format!("{} 270", words.hearing(Hearing::Pinged))), (16.0, words.hearing(Hearing::TurnToFind).to_string())] {
                let mut canvas = Canvas::default();
                canvas.size = size;
                let map = area(size, Handling::Ship);
                canvas.cover(map);
                let at = warning_place(&canvas) - Vec2::Y * 42.0;
                announce(&mut canvas, at, letters, WHITE, &text);
                canvas.chart(map, map, Rect::new(0.0, 0.0, 1.0, 1.0), WHITE);
                let shown = canvas.around_map();
                assert!(shown.len() == 1 && shown[0].1.min.x >= 0.0 && shown[0].1.max.x <= map.min.x, "{shown:?} beside {map:?} in {size}");
            }
        }
    }

    #[test]
    fn directions_are_lines_and_places_are_ellipses() {
        let mut session = listening(40.0);
        let (own, now) = (session.world.player(), session.time());
        let unit = session.player().unwrap();
        let sound = session.world.sounds(own).iter().max_by(|a, b| a.strength.total_cmp(&b.strength)).expect("the boat hears the freighter").clone();
        let line = mark(&sound, now, 30_000.0, "");
        let [from, to] = line.line.expect("the distance is open");
        assert!(from.distance(flat(unit.position)) < 100.0 && (from.distance(to) - 30_000.0).abs() < 1.0 && line.ellipse.is_empty());
        let source = session.world.units().iter().filter(|u| u.id != own).min_by(|a, b| (flat(a.position) - from).angle_to(to - from).abs().total_cmp(&(flat(b.position) - from).angle_to(to - from).abs())).unwrap();
        assert!((flat(source.position) - from).angle_to(to - from).abs() < 0.06, "the line leads to a ship");
        // A line fades while nothing is heard.
        let alpha = |seconds: f64| mark(&sound, sound.time + seconds, 1.0, "").color.alpha();
        assert!(alpha(0.0) > alpha(20.0) && alpha(20.0) > alpha(58.0) && alpha(58.0) >= FAINT);
        // An echo tells the place.
        session.order(own, Order::Ping);
        session.advance(0.2);
        let found = session.world.sounds(own).iter().find(|s| s.is_fixed()).expect("the ping finds something").clone();
        let place = mark(&found, session.time(), 30_000.0, "");
        let middle = place.ellipse[1..].iter().sum::<DVec2>() / CORNERS as f64;
        assert!(place.line.is_none() && place.ellipse.len() == CORNERS + 1 && middle.distance(found.plot(session.time()).at) < 1.0);
        assert!(found.class.is_some_and(|c| c == Class::Ship));
    }
}
