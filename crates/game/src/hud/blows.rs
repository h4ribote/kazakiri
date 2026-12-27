//! Marks that tell from which side the own unit is hit, and how badly. A crew hears and feels the direction, but does not know from where the shot was fired.

use super::{AMBER, Frame, RED};
use crate::canvas::{Align, Canvas, turned, width};
use crate::hands::Handling;
use crate::session::Session;
use crate::words::Words;
use bevy::prelude::{Alpha, Color, Resource, Vec2};
use kazakiri_sim::glam::DVec3;
use kazakiri_sim::{Event, Unit, UnitId};

/// Time in seconds for which a mark is shown, the last part of which it fades.
const SHOWN: f64 = 3.0;
const FADING: f64 = 1.0;
/// Angle in radians within which hits count as coming from the same side.
const SAME: f64 = 0.4;
/// Marks that are shown at the same time.
const MOST: usize = 4;
/// Share of the health whose loss within the time of a mark is heavy, and the share that is left from which every hit is.
const HEAVY: f64 = 0.15;
const FRAIL: f64 = 0.3;
/// Radius of the ring around the middle of the picture, and half of the angle that a mark takes on it.
const RING: f32 = 104.0;
const HALF: f32 = 0.36;
/// The same ring in a cockpit with instruments, where it runs around the glass: the height of its middle and its radius as shares of the height of the picture.
const GLASS: [f32; 2] = [0.39, 0.24];
/// Color of the rim of the picture after heavy damage.
const BLOOD: Color = Color::srgb(0.62, 0.05, 0.02);
/// Angle in radians from the plane of the wings from which a hit counts as coming from above or below.
const STEEP: f64 = 0.6;

/// Hits from one side.
struct Blow {
    /// Direction in world axes, unless the unit has run into something.
    from: Option<DVec3>,
    /// Lost share of the full health.
    loss: f64,
    last: f64,
}

#[derive(Resource, Default)]
pub struct Blows {
    /// Unit that the marks are about.
    unit: Option<UnitId>,
    recent: Vec<Blow>,
    /// Last time at which the damage was heavy.
    heavy: Option<f64>,
}

impl Blows {
    /// Looks for hits on the unit of the player in the last advance.
    pub fn watch(&mut self, session: &Session) {
        let (now, player) = (session.time(), session.world.player());
        if self.unit != Some(player) {
            *self = Blows { unit: Some(player), ..Default::default() };
        }
        self.recent.retain(|b| now - b.last < SHOWN);
        let Some(unit) = session.player() else { return };
        let full = unit.kind.def.health;
        for event in &session.events {
            if let Event::Damaged { unit: hit, damage, from, .. } = event
                && *hit == player
            {
                self.add(*from, damage / full, unit.health / full, now);
            }
        }
    }

    fn add(&mut self, from: Option<DVec3>, loss: f64, left: f64, now: f64) {
        let same = |b: &&mut Blow| match (b.from, from) {
            (Some(a), Some(b)) => a.angle_between(b) < SAME,
            (a, b) => a == b,
        };
        match self.recent.iter_mut().find(same) {
            Some(blow) => (blow.from, blow.loss, blow.last) = (from, blow.loss + loss, now),
            None => self.recent.push(Blow { from, loss, last: now }),
        }
        if self.recent.len() > MOST {
            self.recent.remove(0);
        }
        if self.loss() >= HEAVY || left < FRAIL {
            self.heavy = Some(now);
        }
    }

    /// Share of the health that the shown hits have cost.
    fn loss(&self) -> f64 {
        self.recent.iter().map(|b| b.loss).sum()
    }
}

/// Opacity of a mark after the last hit.
fn opacity(age: f64) -> f32 {
    ((SHOWN - age) / FADING).clamp(0.0, 1.0) as f32
}

/// Side of an aircraft from which a hit comes, as an hour of the clock with 12 at the nose, and whether it comes from above or below.
fn clock(unit: &Unit, from: DVec3) -> (u32, Option<bool>) {
    let local = unit.attitude.inverse() * from;
    let hour = (local.x.atan2(-local.z).to_degrees() / 30.0).round().rem_euclid(12.0) as u32;
    let rise = local.y.clamp(-1.0, 1.0).asin();
    (if hour == 0 { 12 } else { hour }, (rise.abs() > STEEP).then_some(rise > 0.0))
}

/// What has happened, in words, or `None` when nothing but armor was hit. Only a pilot, whose surroundings have no horizon, is also told the direction.
fn report(words: &Words, unit: &Unit, handling: Handling, blows: &Blows, heavy: bool) -> Option<String> {
    let percent = (blows.loss() * 100.0).round();
    if percent < 1.0 && !heavy {
        return None;
    }
    let mut parts = vec![if heavy { words.heavy_damage } else { words.struck }.to_string()];
    let latest = blows.recent.iter().filter(|b| b.from.is_some()).max_by(|a, b| a.last.total_cmp(&b.last));
    if let Some(from) = latest.and_then(|b| b.from).filter(|_| matches!(handling, Handling::Aircraft | Handling::Helicopter)) {
        let (hour, above) = clock(unit, from);
        parts.push(words.clock(hour, above));
    }
    parts.push(format!("-{:.0} %", percent.max(1.0)));
    Some(parts.join("  "))
}

/// Middle and radius of the ring on which the marks lie.
fn ring(size: Vec2, instruments: bool) -> (Vec2, f32) {
    if instruments { (Vec2::new(size.x / 2.0, size.y * GLASS[0]), size.y * GLASS[1]) } else { (size / 2.0, RING) }
}

/// Thick marks on a ring around the middle of the picture or around the glass of a cockpit, whose upper end lies ahead of the viewer and whose lower end behind, and a red rim of the picture after heavy damage.
pub(super) fn draw(canvas: &mut Canvas, frame: &Frame, instruments: bool) {
    let (now, blows) = (frame.session.time(), frame.blows);
    let Some(last) = blows.recent.iter().map(|b| b.last).max_by(f64::total_cmp) else { return };
    let heavy = blows.heavy.map_or(0.0, |t| opacity(now - t));
    if heavy > 0.0 {
        canvas.rim(canvas.size.y * 0.13, BLOOD.with_alpha(0.6 * heavy));
    }
    let (middle, radius) = ring(canvas.size, instruments);
    for blow in &blows.recent {
        let Some(from) = blow.from else { continue };
        let color = if blow.loss >= HEAVY / 2.0 || heavy > 0.0 { RED } else { AMBER }.with_alpha(opacity(now - blow.last));
        let angle = frame.lens.around(from);
        let thickness = 5.0 + 7.0 * (blow.loss / HEAVY).min(1.0) as f32;
        canvas.arc(middle, radius, angle - HALF, angle + HALF, thickness, color);
        // The point shows inward, as the shot came.
        let (out, side) = (turned(angle), turned(angle).perp());
        canvas.fill(&[middle + out * (radius - 20.0), middle + out * (radius - 6.0) + side * 9.0, middle + out * (radius - 6.0) - side * 9.0], color);
    }
    let (size, color) = if heavy > 0.0 { (24.0, RED) } else { (17.0, AMBER) };
    if let Some(text) = report(frame.words, frame.unit, frame.handling, blows, heavy > 0.0) {
        // The own unit lies behind the text, or in a cockpit the keys between the glass and the instruments.
        let (at, half, strength) = (middle + Vec2::Y * (radius + 10.0), width(&text, size) / 2.0, opacity(now - last));
        canvas.plate(at - Vec2::X * half, at + Vec2::new(half, size), strength);
        canvas.text(at, Align::Center, size, color.with_alpha(strength), text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::tests::{ashore, flight};

    fn hit(session: &mut Session, blows: &mut Blows, from: Option<DVec3>, share: f64) {
        let player = session.world.player();
        let full = session.player().unwrap().kind.def.health;
        session.world.get_mut(player).unwrap().health -= share * full;
        session.events = vec![Event::Damaged { unit: player, by: None, damage: share * full, from }];
        blows.watch(session);
        session.events.clear();
    }

    #[test]
    fn hits_from_one_side_share_a_mark() {
        let (mut session, mut blows) = (ashore(), Blows::default());
        for angle in [0.0f64, 0.1, 0.2] {
            hit(&mut session, &mut blows, Some(DVec3::new(angle.sin(), 0.0, -angle.cos())), 0.01);
        }
        assert!(blows.recent.len() == 1 && (blows.loss() - 0.03).abs() < 1e-9 && blows.heavy.is_none());
        hit(&mut session, &mut blows, Some(DVec3::X), 0.01);
        hit(&mut session, &mut blows, None, 0.01);
        assert_eq!(blows.recent.len(), 3);
        let other = session.world.find("ship").unwrap().id;
        session.events = vec![Event::Damaged { unit: other, by: None, damage: 50.0, from: Some(DVec3::Z) }];
        blows.watch(&session);
        assert_eq!(blows.recent.len(), 3, "the hits of others do not count");
        (0..40).for_each(|_| session.advance(0.1));
        blows.watch(&session);
        assert!(blows.recent.is_empty(), "marks end");
    }

    #[test]
    fn heavy_damage_is_one_great_loss_or_many_small_ones_or_any_at_the_end() {
        let heavy = |before: f64, shares: &[f64]| {
            let (mut session, mut blows) = (ashore(), Blows::default());
            let player = session.world.player();
            session.world.get_mut(player).unwrap().health *= before;
            shares.iter().for_each(|s| hit(&mut session, &mut blows, Some(DVec3::X), *s));
            blows.heavy.is_some()
        };
        assert_eq!([heavy(1.0, &[0.05]), heavy(1.0, &[0.3]), heavy(1.0, &[0.05; 4]), heavy(0.2, &[0.01])], [false, true, true, true]);
    }

    #[test]
    fn a_new_seat_begins_without_marks() {
        let (mut session, mut blows) = (ashore(), Blows::default());
        hit(&mut session, &mut blows, Some(DVec3::X), 0.3);
        let next = session.seat(1).unwrap();
        session.board(next);
        session.advance(0.1);
        blows.watch(&session);
        assert!(blows.recent.is_empty() && blows.heavy.is_none());
    }

    #[test]
    fn pilots_are_told_the_hour_of_the_clock() {
        let session = flight();
        let unit = session.player().unwrap();
        let hour = |right: f64, up: f64, ahead: f64| clock(unit, (unit.attitude * DVec3::new(right, up, -ahead)).normalize());
        assert_eq!([hour(0.0, 0.0, 1.0), hour(1.0, 0.1, 0.0), hour(-0.1, 0.0, -1.0), hour(-1.0, 0.0, 0.0)], [(12, None), (3, None), (6, None), (9, None)]);
        assert_eq!([hour(0.5, -1.0, -0.9).1, hour(0.5, 2.0, 1.0).1], [Some(false), Some(true)]);
        let mut blows = Blows::default();
        blows.add(Some(unit.attitude * DVec3::new(0.87, 0.0, 0.5)), 0.124, 0.8, 0.0);
        let text = |blows: &Blows, handling, heavy| report(&Words::of("en"), unit, handling, blows, heavy);
        assert_eq!([text(&blows, Handling::Aircraft, false), text(&blows, Handling::Ship, true)].map(Option::unwrap), ["TAKING HITS  4 O'CLOCK  -12 %", "HEAVY DAMAGE  -12 %"]);
        let mut scratched = Blows::default();
        scratched.add(Some(DVec3::X), 0.001, 0.9, 0.0);
        assert_eq!(text(&scratched, Handling::Vehicle, false), None, "armor that holds is no news");
    }
}
