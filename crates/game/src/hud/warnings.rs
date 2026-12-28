//! The one place for warnings and notices, in the upper middle of the picture: every display hands in what it has to say, and all of it stands there line by line, the most urgent one first.

use super::{AMBER, DIM, Frame, RED, falling, flight, flood, helicopter, noise, ship, shore, sonar, torpedo, vehicle};
use crate::canvas::{Align, BESIDE, Canvas, LINE, rows, width, wrap};
use crate::combat::is_attacked;
use bevy::prelude::{Alpha, Color, Rect, Vec2};

/// How soon the player has to act, the most urgent first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Urgency {
    /// The unit strikes the ground or a mine within seconds.
    Crash,
    Missile,
    Torpedo,
    /// What helps against one of them.
    Evasion,
    /// A ballistic missile comes down.
    Fall,
    /// The unit does not get on, or soon will not.
    Danger,
    Flood,
    /// Others have noticed the unit or disturb it.
    Notice,
    /// Something that the crew does and that takes a while.
    Progress,
    Lesson,
}

pub struct Warning {
    pub urgency: Urgency,
    /// Height of its letters.
    pub size: f32,
    pub color: Color,
    pub text: String,
    /// Share of a bar below the text.
    pub share: Option<f64>,
}

impl Warning {
    pub fn new(urgency: Urgency, size: f32, color: Color, text: impl Into<String>) -> Warning {
        Warning { urgency, size, color, text: text.into(), share: None }
    }
}

/// Part of the picture in which the warnings stand: its upper and lower end as shares of the height, and the widest line of a text.
#[derive(Clone, Copy)]
pub struct Room {
    ends: [f32; 2],
    widest: f32,
}

/// Outside, the reticle and the marks of hits below stay free, and in a cockpit its glass, which is hardly wider than the warnings above it.
pub const OUTSIDE: Room = Room { ends: [0.17, 0.415], widest: 640.0 };
pub const INSIDE: Room = Room { ends: [0.05, 0.205], widest: 310.0 };

/// Frame of the background of a text, distance between two backgrounds, and height of the bar.
const FRAME: Vec2 = Vec2::new(8.0, 5.0);
const GAP: f32 = 3.0;
const BAR: f32 = 12.0;

/// Everything that the player of the unit has to know now. A glass that is in the picture shows missiles and dangers itself, and so does the large map with what lies on it.
pub fn all(frame: &Frame, on_glass: bool) -> Vec<Warning> {
    let missile = is_attacked(frame.session, frame.unit).then(|| Warning::new(Urgency::Missile, 32.0, frame.beat(RED), frame.words.missile_warning));
    let alarms = [missile, flight::warning(frame)].into_iter().flatten().filter(|_| !on_glass);
    let charted = [falling::warning(frame), noise::warning(frame), vehicle::progress(frame)].into_iter().flatten().filter(|_| !frame.show.large_map);
    let own = [helicopter::notice(frame), shore::warning(frame), flood::warning(frame), torpedo::warning(frame), sonar::notice(frame)].into_iter().flatten();
    alarms.chain(charted).chain(ship::warnings(frame)).chain(own).collect()
}

/// Breaks a text that is too wide between its parts, which two spaces divide, so that both lines become as equal as possible, and further wherever it has to.
fn fold(text: &str, size: f32, widest: f32) -> String {
    if width(text, size) <= widest {
        return text.into();
    }
    let longer = |(a, b): &(&str, &str)| width(a, size).max(width(b, size));
    let parts = text.match_indices("  ").map(|(i, _)| (text[..i].trim_end(), text[i..].trim_start())).min_by(|a, b| longer(a).total_cmp(&longer(b)));
    wrap(&parts.map_or(text.into(), |(a, b)| format!("{a}\n{b}")), size, widest)
}

/// Writes warnings below each other where nothing else stands. Those that find no room are left out, the least urgent first, but the most urgent one is always there. Gives the lower end of the last one.
pub fn draw(canvas: &mut Canvas, room: Room, mut all: Vec<Warning>) -> f32 {
    all.sort_by_key(|w| w.urgency);
    let [mut top, bottom] = room.ends.map(|share| canvas.size.y * share);
    let widest = room.widest.min(canvas.edge() - 2.0 * (BESIDE + FRAME.x));
    for (i, warning) in all.into_iter().enumerate() {
        let (size, text) = (warning.size, fold(&warning.text, warning.size, widest));
        let half = text.lines().map(|l| width(l, size)).fold(if warning.share.is_some() { vehicle::SCALE } else { 0.0 }, f32::max) / 2.0;
        let extent = Vec2::new(half, size * (1.0 + (rows(&text) - 1.0) * LINE) + if warning.share.is_some() { BAR } else { 0.0 });
        let place = |y: f32| canvas.beside(Vec2::new(canvas.size.x / 2.0, y), half);
        let is_free = |y: &f32| !canvas.is_taken(Rect::from_corners(place(*y) - Vec2::X * half - FRAME, place(*y) + extent + FRAME));
        let below = |end: f32| (0..).map(|n| top + n as f32).take_while(move |y| y + extent.y <= end);
        let Some(y) = below(bottom).find(is_free).or_else(|| (i == 0).then(|| below(canvas.size.y / 2.0).find(is_free).unwrap_or(top))) else { break };
        let at = place(y);
        canvas.plate(at - Vec2::X * half, at + extent, 1.2);
        canvas.text(at, Align::Center, size, warning.color, text);
        if let Some(share) = warning.share {
            let bar = at + Vec2::new(-vehicle::SCALE / 2.0, extent.y - 3.0);
            canvas.line(bar, bar + Vec2::X * vehicle::SCALE, 1.4, DIM.with_alpha(0.3));
            canvas.line(bar, bar + Vec2::X * vehicle::SCALE * share as f32, 3.0, AMBER);
        }
        top = y + extent.y + 2.0 * FRAME.y + GAP;
    }
    top
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::atlas::area;
    use crate::hands::Handling;
    use crate::words::{Hearing, Leaking, Running, Words, distance};

    /// Every warning that a ship can have at the same time, the least urgent first.
    fn crowd(words: &Words) -> Vec<Warning> {
        let new = |urgency, size, text: String| Warning::new(urgency, size, RED, text);
        vec![
            new(Urgency::Lesson, 16.0, words.hearing(Hearing::TurnToFind).into()),
            Warning { share: Some(0.4), ..new(Urgency::Progress, 20.0, words.unfolded(0.4, true)) },
            new(Urgency::Notice, 18.0, words.jammed("270")),
            new(Urgency::Flood, 20.0, words.leaking(Leaking::Danger).into()),
            new(Urgency::Danger, 28.0, format!("{} 400 m", words.shoal)),
            new(Urgency::Fall, 20.0, words.comes_down(45.0, "3.2 km", "270")),
            new(Urgency::Evasion, 24.0, words.turn_left.replace("{angle}", "120")),
            new(Urgency::Torpedo, 28.0, format!("{}  270  {}", words.running(Running::Alarm), distance(1500.0))),
            new(Urgency::Missile, 32.0, words.missile_warning.into()),
        ]
    }

    fn canvas(size: Vec2) -> Canvas {
        let mut canvas = Canvas::default();
        canvas.size = size;
        canvas
    }

    const SIZES: [Vec2; 3] = [Vec2::new(1511.0, 850.0), Vec2::new(1130.0, 850.0), Vec2::new(1984.0, 850.0)];

    #[test]
    fn warnings_stand_below_each_other_by_urgency() {
        for (size, language) in SIZES.into_iter().flat_map(|s| ["ja", "en"].map(|l| (s, l))) {
            let words = Words::of(language);
            let mut canvas = canvas(size);
            // A long message and long objectives stand in the way of wide lines only.
            let sides = [Rect::new(12.0, 35.0, size.x / 2.0 - 105.0, 200.0), Rect::new(size.x - 440.0, 13.0, size.x - 12.0, 160.0)];
            sides.iter().for_each(|s| canvas.reserve(s.min, s.max));
            let end = draw(&mut canvas, OUTSIDE, crowd(&words));
            let shown = canvas.backgrounds();
            assert!(shown.len() >= 4 && end <= size.y / 2.0, "{} of them at {size}", shown.len());
            assert!(shown.windows(2).all(|w| w[0].max.y <= w[1].min.y), "{shown:?}");
            assert!(shown.iter().all(|p| sides.iter().all(|s| s.intersect(*p).is_empty()) && p.min.x > 0.0 && p.max.x < size.x), "{shown:?} at {size}");
            let missile = canvas.background(words.missile_warning).unwrap();
            assert_eq!(missile, shown[0], "the most urgent one comes first");
            assert!(canvas.background(words.running(Running::Alarm)).unwrap() == shown[1] && canvas.background(&words.hearing(Hearing::TurnToFind)[..12]).is_none(), "the least urgent one is left out");
        }
    }

    #[test]
    fn long_warnings_break_between_their_parts() {
        assert_eq!(fold("JAMMED FROM 005  RADAR SEES LESS FAR", 18.0, 310.0), "JAMMED FROM 005\nRADAR SEES LESS FAR");
        assert_eq!(fold("BALLISTIC MISSILE FALLS  IN 45 s  3.2 km  270", 20.0, 310.0), "BALLISTIC MISSILE FALLS\nIN 45 s  3.2 km  270");
        assert_eq!(fold("SHALLOWS IN 400 m", 20.0, 310.0), "SHALLOWS IN 400 m");
        assert_eq!(fold("one two three", 10.0, 40.0), "one two\nthree", "without parts it breaks between words");
    }

    #[test]
    fn warnings_in_a_cockpit_end_above_the_glass() {
        for (size, language) in SIZES.into_iter().flat_map(|s| ["ja", "en"].map(|l| (s, l))) {
            for count in 1..=9 {
                let mut canvas = canvas(size);
                let all: Vec<Warning> = crowd(&Words::of(language)).into_iter().take(count).collect();
                let end = draw(&mut canvas, INSIDE, all);
                assert!(!canvas.backgrounds().is_empty() && end < size.y * 0.22 && canvas.backgrounds().iter().all(|p| p.width() < 330.0), "{end} with {count} of them at {size}");
            }
        }
    }

    #[test]
    fn warnings_fit_beside_the_large_map() {
        for (size, language) in SIZES.into_iter().flat_map(|s| ["ja", "en"].map(|l| (s, l))) {
            for handling in [Handling::Ship, Handling::Aircraft] {
                for warning in crowd(&Words::of(language)) {
                    let mut canvas = canvas(size);
                    let map = area(size, handling);
                    canvas.cover(map);
                    let text = warning.text.clone();
                    draw(&mut canvas, OUTSIDE, vec![warning]);
                    let shown = canvas.backgrounds();
                    assert!(shown.len() == 1 && shown[0].min.x >= 0.0 && shown[0].max.x <= map.min.x, "{text} at {shown:?} beside {map:?} in {size}");
                }
            }
        }
    }
}
