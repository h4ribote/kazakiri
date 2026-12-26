//! Radio messages and short notes, which fade out after enough time to read them.

use super::{AMBER, GREEN, RED, WHITE};
use crate::canvas::{Canvas, width};
use crate::session::{Content, Session};
use crate::words::Words;
use bevy::prelude::{Alpha, Color, Resource, Vec2};
use kazakiri_data::unit::Component;
use kazakiri_sim::Event;
use kazakiri_sim::event::Status;

const FADING: f64 = 1.5;
/// Lines that are shown at the same time.
const MOST_LINES: usize = 5;
/// Size of the letters and width at which a text breaks.
const SIZE: f32 = 17.0;
const WIDEST: f32 = 476.0;

struct Line {
    from: String,
    text: String,
    color: Color,
    until: f64,
}

#[derive(Resource, Default)]
pub struct Radio {
    lines: Vec<Line>,
}

/// Time to read a text; Japanese characters say more than letters.
fn reading_time(text: &str) -> f64 {
    5.0 + text.chars().map(|c| if c.is_ascii() { 0.06 } else { 0.14 }).sum::<f64>()
}

/// Opacity of a line that ends at a time.
fn opacity(until: f64, now: f64) -> f32 {
    ((until - now) / FADING).clamp(0.0, 1.0) as f32
}

impl Radio {
    fn add(&mut self, from: &str, text: &str, color: Color, now: f64) {
        self.lines.push(Line { from: from.into(), text: text.into(), color, until: now + reading_time(text) });
        let excess = self.lines.len().saturating_sub(MOST_LINES);
        self.lines.drain(..excess);
    }

    pub fn listen(&mut self, session: &Session, content: &Content, language: &str, words: &Words) {
        let now = session.time();
        self.lines.retain(|l| l.until > now);
        for event in &session.events {
            match event {
                Event::Message { from, text } => self.add(from.as_ref().map_or("", |f| f.get(language)), text.get(language), WHITE, now),
                Event::Objective { name, status } => {
                    let Some(objective) = session.world.mission().mission.objectives.get(name) else { continue };
                    let color = match status {
                        Status::Hidden => continue,
                        Status::Open => AMBER,
                        Status::Complete => GREEN,
                        Status::Failed => RED,
                    };
                    let heading = if *status == Status::Open { words.objectives } else { words.status(*status) };
                    self.add(heading, objective.text.get(language), color, now);
                }
                Event::Refused { unit, component, reason } if *unit == session.world.player() => {
                    let kind = session.player().map(|u| &u.kind);
                    let launcher = kind.and_then(|k| Some(&k.equipment[k.component(component)?].spec));
                    let name = match launcher {
                        Some(Component::Launcher(l)) => content.kinds.get(&l.unit).map_or(component.as_str(), |k| k.def.name.get(language)),
                        _ => component,
                    };
                    // A key that is pressed again replaces its earlier answer.
                    self.lines.retain(|l| l.from != name);
                    self.add(name, words.refusal(*reason), AMBER, now - 3.0);
                }
                _ => {}
            }
        }
    }

    pub fn draw(&self, canvas: &mut Canvas, now: f64) {
        let mut y = 40.0;
        for line in &self.lines {
            let k = opacity(line.until, now);
            let heading = if line.from.is_empty() { 0.0 } else { 17.0 };
            let height = heading + SIZE * 1.2 * rows(&line.text, WIDEST / SIZE) as f32;
            let across = width(&line.text, SIZE).max(width(&line.from, 13.0)).min(WIDEST);
            canvas.plate(Vec2::new(20.0, y), Vec2::new(20.0 + across, y + height), k);
            if heading > 0.0 {
                canvas.paragraph(Vec2::new(20.0, y), WIDEST, 13.0, AMBER.with_alpha(k), line.from.clone());
            }
            canvas.paragraph(Vec2::new(20.0, y + heading), WIDEST, SIZE, line.color.with_alpha(k), line.text.clone());
            y += height + 14.0;
        }
    }
}

/// Number of rows that a text needs, with a width in units of the font size.
fn rows(text: &str, widest: f32) -> usize {
    text.lines().map(|l| (width(l, 1.0) / widest).ceil().max(1.0) as usize).sum::<usize>().max(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_fade_at_their_end() {
        assert_eq!((opacity(10.0, 2.0), opacity(10.0, 11.0)), (1.0, 0.0));
        assert!((opacity(10.0, 9.25) - 0.5).abs() < 1e-6);
        assert!(reading_time("敵の駆逐艦が北の水道に向かっている") > reading_time("Go north") + 1.0);
    }

    #[test]
    fn long_messages_take_more_rows() {
        assert_eq!((rows("", 24.0), rows("Turn left", 24.0), rows(&"海".repeat(30), 24.0), rows("a\nb", 24.0)), (1, 1, 2, 2));
    }

    #[test]
    fn old_lines_give_way() {
        let mut radio = Radio::default();
        (0..9).for_each(|i| radio.add("", &i.to_string(), WHITE, 0.0));
        assert_eq!(radio.lines.iter().map(|l| l.text.as_str()).collect::<Vec<_>>(), ["4", "5", "6", "7", "8"]);
    }
}
