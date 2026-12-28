//! Radio messages and short notes, which fade out after enough time to read them.

use super::combat::loaded_name;
use super::{AMBER, GREEN, RED, WHITE};
use crate::canvas::{Align, Canvas, LINE, rows, width, wrap};
use crate::session::{Content, Session};
use crate::words::{Hearing, Words};
use bevy::prelude::{Alpha, Color, Resource, Vec2};
use kazakiri_data::unit::Component;
use kazakiri_sim::Event;
use kazakiri_sim::event::{Refusal, Status};
use kazakiri_sim::sensors::sonar::PING;
use kazakiri_sim::setup::SETUP;

const FADING: f64 = 1.5;
/// Lines that are shown at the same time.
const MOST_LINES: usize = 5;
/// Size of the letters of a text and of its sender, and width at which both break.
const SIZE: f32 = 17.0;
const SMALL: f32 = 13.0;
const WIDEST: f32 = 476.0;
/// Space below a message.
const GAP: f32 = 14.0;

struct Line {
    from: String,
    text: String,
    color: Color,
    until: f64,
}

/// Message as the pause shows it again, with its sender, which may be empty.
#[derive(Clone, Debug, PartialEq)]
pub struct Said {
    pub from: String,
    pub text: String,
}

/// Messages that are kept for the pause.
const KEPT: usize = 10;

#[derive(Resource, Default)]
pub struct Radio {
    lines: Vec<Line>,
    /// The last messages, the newest at the end.
    pub said: Vec<Said>,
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

    /// Removes everything that is shown.
    #[cfg(test)]
    pub fn forget(&mut self) {
        self.lines.clear();
    }

    /// Shows a short answer to a key. The same one does not pile up.
    pub fn note(&mut self, text: &str, now: f64) {
        self.lines.retain(|l| l.text != text);
        self.add("", text, AMBER, now - 3.0);
    }

    pub fn listen(&mut self, session: &Session, content: &Content, language: &str, words: &Words) {
        let now = session.time();
        self.lines.retain(|l| l.until > now);
        for event in &session.events {
            match event {
                Event::Message { from, text } => {
                    let (from, text) = (from.as_ref().map_or("", |f| f.get(language)), text.get(language));
                    self.add(from, text, WHITE, now);
                    self.said.push(Said { from: from.into(), text: text.into() });
                    let excess = self.said.len().saturating_sub(KEPT);
                    self.said.drain(..excess);
                }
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
                    let weapon = || session.player().and_then(|u| Some(loaded_name(&u.kind, u.kind.component(component)?, &content.kinds, words, language)));
                    let name = match component.as_str() {
                        SETUP => words.setup.into(),
                        PING => words.hearing(Hearing::Ping).into(),
                        _ => weapon().unwrap_or_default(),
                    };
                    // A key that is pressed again replaces its earlier answer.
                    self.lines.retain(|l| l.from != name);
                    let is_hold = session.player().and_then(|u| u.kind.def.components.get(component)).is_some_and(|c| matches!(c, Component::Hold(_)));
                    let text = if is_hold && *reason == Refusal::Empty { words.nothing_carried } else { words.refusal(*reason) };
                    self.add(&name, text, AMBER, now - 3.0);
                }
                Event::Served { unit, goods, done } if *unit == session.world.player() => self.note(if *done { words.served(*goods) } else { words.service(*goods) }, now),
                Event::Destroyed { unit, .. } => {
                    if let Some(member) = session.comrade(*unit).filter(|m| m.matters) {
                        self.add(member.label.get(language), words.fallen, RED, now);
                    }
                }
                _ => {}
            }
        }
    }

    /// Lists the messages at the left between two heights, up to an edge that belongs to other displays. Without room for all, the newest ones are shown, and at least the last one.
    pub fn draw(&self, canvas: &mut Canvas, now: f64, edge: f32, [top, bottom]: [f32; 2]) {
        // The plate reaches beyond the text.
        let widest = WIDEST.min(edge - 20.0 - 14.0);
        let mut left = bottom - top;
        let mut shown = vec![];
        for line in self.lines.iter().rev() {
            let (from, text) = (wrap(&line.from, SMALL, widest), wrap(&line.text, SIZE, widest));
            let heading = if from.is_empty() { 0.0 } else { rows(&from) * SMALL * LINE + 1.4 };
            let height = heading + rows(&text) * SIZE * LINE;
            left -= height + GAP;
            if left < 0.0 && !shown.is_empty() {
                break;
            }
            shown.push((line, from, text, heading, height));
        }
        let mut y = top;
        for (line, from, text, heading, height) in shown.into_iter().rev() {
            let k = opacity(line.until, now);
            let across = text.lines().map(|l| width(l, SIZE)).chain(from.lines().map(|l| width(l, SMALL))).fold(0.0, f32::max);
            canvas.plate(Vec2::new(20.0, y), Vec2::new(20.0 + across, y + height), k);
            canvas.text(Vec2::new(20.0, y), Align::Left, SMALL, AMBER.with_alpha(k), from);
            canvas.text(Vec2::new(20.0, y + heading), Align::Left, SIZE, line.color.with_alpha(k), text);
            y += height + GAP;
        }
    }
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
    fn messages_leave_the_compass_free() {
        let mut radio = Radio::default();
        radio.add("戦闘指揮所の当直士官", "ウォーデン、護衛に感謝する。港まであと 7 海里だ。北西に高速の小型艦 2、ミサイル艇とみられる。注意せよ。", WHITE, 0.0);
        let mut canvas = Canvas::default();
        canvas.size = Vec2::new(1138.0, 853.0);
        let edge = super::super::sight::compass_edge(&canvas);
        radio.draw(&mut canvas, 0.0, edge, [40.0, f32::INFINITY]);
        assert!(canvas.is_taken(bevy::math::Rect::new(20.0, 40.0, 60.0, 60.0)));
        assert!(!canvas.is_taken(bevy::math::Rect::new(edge, 0.0, canvas.size.x, canvas.size.y)));
    }

    #[test]
    fn old_lines_give_way() {
        let mut radio = Radio::default();
        (0..9).for_each(|i| radio.add("", &i.to_string(), WHITE, 0.0));
        assert_eq!(radio.lines.iter().map(|l| l.text.as_str()).collect::<Vec<_>>(), ["4", "5", "6", "7", "8"]);
    }
}
