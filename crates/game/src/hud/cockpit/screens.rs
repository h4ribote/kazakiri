//! Pages of the screens in the cockpit.

use super::super::combat::comrades;
use super::super::tactical::plot;
use super::super::{AMBER, BLUE, GREEN, RED, sonar};
use super::dials::scope;
use super::{Cabin, FACE, SOFT, WHITE, names};
use crate::combat::{known, target};
use crate::ink::{Ink, Pen, Surface, turned};
use crate::models::is_loaded;
use crate::words::degrees;
use bevy::prelude::{Alpha, Color, Vec2};
use kazakiri_data::instrument::Page;
use kazakiri_data::unit::{Class, Component};
use kazakiri_sim::Contact;
use kazakiri_sim::glam::{DVec2, DVec3};
use std::f32::consts::TAU;

/// Distance of the farthest corner of the map relative to its range.
pub const CORNER: f64 = 1.9;
const COAST: Color = Color::srgb(0.72, 0.66, 0.44);

/// Drawing area of a page. Sizes are those of a screen 164 mm wide, and grow and shrink with others.
struct Sheet<'a> {
    ink: &'a mut Ink,
    on: &'a Surface,
    u: f32,
}

impl Sheet<'_> {
    const LETTER: f32 = 0.0100;
    const ROW: f32 = 0.0135;

    fn pen(&self, width: f32, color: Color) -> Pen {
        Pen::new(width * self.u, color)
    }

    fn line(&mut self, a: Vec2, b: Vec2, width: f32, color: Color) {
        self.ink.line(self.on, a, b, self.pen(width, color));
    }

    fn ring(&mut self, points: &[Vec2], width: f32, color: Color) {
        self.ink.ring(self.on, points, self.pen(width, color));
    }

    /// Text in a row that counts from the upper edge, or from the lower one if it is negative, at the left side for -1 and at the right one for 1.
    fn text(&mut self, side: f32, row: i32, color: Color, text: &str) {
        let (h, u) = (self.on.half, self.u);
        let y = if row >= 0 { h.y - (0.0145 + row as f32 * Self::ROW) * u } else { -h.y + (0.005 + (-1 - row) as f32 * Self::ROW) * u };
        self.ink.text(self.on, Vec2::new(side * (h.x - 0.005 * u), y), side, Self::LETTER * u, self.pen(0.0011, color), text);
    }
}

pub fn draw(ink: &mut Ink, on: &Surface, page: Page, cabin: &Cabin) {
    ink.area(on, &on.outline(), FACE);
    let mut sheet = Sheet { ink, on, u: on.half.min_element() / 0.082 };
    match page {
        Page::Radar => radar(&mut sheet, cabin),
        Page::Stores => stores(&mut sheet, cabin),
        Page::Engine => engine(&mut sheet, cabin),
        Page::Map => map(&mut sheet, cabin),
        Page::Threats => {
            scope(sheet.ink, on, cabin, on.half.min_element() * 0.94);
            sheet.text(-1.0, 0, SOFT, "THREATS");
        }
    }
}

fn contact_color(contact: &Contact) -> Color {
    if contact.hostile { RED } else { WHITE }
}

/// Contacts by bearing from the nose and distance, within the sector that the radar covers.
fn radar(sheet: &mut Sheet, cabin: &Cabin) {
    let (h, u, frame) = (sheet.on.half, sheet.u, cabin.frame);
    let (low, high, wide) = (-h.y + 0.022 * u, h.y - 0.020 * u, h.x - 0.008 * u);
    let own = frame.roles.radars.first();
    let sector = own.map_or(60.0, |i| if let Component::Radar(r) = &frame.unit.kind.equipment[*i].spec { r.azimuth.to_degrees() as f32 } else { 60.0 });
    for k in [0.0, 0.5, 1.0] {
        let y = low + (high - low) * k;
        sheet.line(Vec2::new(-wide, y), Vec2::new(wide, y), 0.0005, SOFT);
        let x = wide * (k * 2.0 - 1.0);
        sheet.line(Vec2::new(x, low), Vec2::new(x, high), 0.0005, SOFT);
    }
    let on = own.is_some_and(|i| frame.unit.equipment[*i].works());
    if on {
        let sweep = ((frame.session.time() * 0.8).fract() * 4.0 - 2.0).abs() as f32 - 1.0;
        sheet.line(Vec2::new(wide * sweep, low), Vec2::new(wide * sweep, high), 0.0008, GREEN.with_alpha(0.5));
    }
    let chosen = target(frame.session, frame.unit);
    for c in known(frame.session, frame.unit).filter(|c| c.class != Class::Structure || c.hostile) {
        let way = c.at(frame.session.time()) - frame.position;
        let bearing = ((degrees(way) - cabin.heading + 540.0).rem_euclid(360.0) - 180.0) as f32;
        let share = (way.length() / cabin.range) as f32;
        if bearing.abs() > sector || share > 1.0 {
            continue;
        }
        let at = Vec2::new(bearing / sector * wide, low + (high - low) * share);
        let r = if matches!(c.class, Class::Missile | Class::Torpedo | Class::Mine) { 0.0018 } else { 0.0030 } * u;
        sheet.ink.area(sheet.on, &[Vec2::new(-r, -r), Vec2::new(r, -r), Vec2::new(r, r), Vec2::new(-r, r)].map(|d| (at + d).clamp(-h, h)), contact_color(c));
        if chosen.is_some_and(|t| t.id == c.id) {
            let r = 0.0068 * u;
            sheet.ring(&[Vec2::new(-r, -r), Vec2::new(r, -r), Vec2::new(r, r), Vec2::new(-r, r)].map(|d| at + d), 0.0010, WHITE);
        }
    }
    let state = if own.is_some_and(|i| !frame.unit.equipment[*i].working) { "BROKEN" } else if on { "RADAR" } else { "OFF" };
    sheet.text(-1.0, 0, if on { GREEN } else { AMBER }, state);
    sheet.text(1.0, 0, GREEN, &format!("{:.0} KM", cabin.range / 1000.0));
    if let Some(t) = chosen {
        let way = t.at(frame.session.time()) - frame.position;
        sheet.text(-1.0, -1, WHITE, &t.class.to_string().to_uppercase());
        sheet.text(1.0, -1, WHITE, &format!("{:.1} {:03.0}", way.length() / 1000.0, degrees(way).round() % 360.0));
    }
}

/// Outline of an aircraft with what hangs on it, and the counts.
fn stores(sheet: &mut Sheet, cabin: &Cabin) {
    let (frame, u) = (cabin.frame, sheet.u);
    let (unit, roles) = (frame.unit, &frame.roles);
    // Right half from the nose to the tail, in shares of the half span.
    const OUTLINE: [(f32, f32); 8] = [(0.0, 0.92), (0.11, 0.62), (0.15, 0.22), (1.0, -0.22), (1.0, -0.38), (0.20, -0.38), (0.36, -0.74), (0.0, -0.66)];
    // The same of a helicopter, whose stubs lie at the same height.
    const HELICOPTER: [(f32, f32); 11] = [(0.0, 0.92), (0.20, 0.74), (0.24, 0.05), (1.0, -0.04), (1.0, -0.24), (0.24, -0.26), (0.09, -0.42), (0.06, -0.62), (0.32, -0.64), (0.32, -0.74), (0.0, -0.74)];
    let (span, middle) = (0.056 * u, Vec2::Y * 0.014 * u);
    let outline = if cabin.wings.is_some() { &OUTLINE[..] } else { &HELICOPTER[..] };
    for side in [-1.0, 1.0] {
        let points: Vec<Vec2> = outline.iter().map(|p| middle + Vec2::new(p.0 * side, p.1) * span).collect();
        points.windows(2).for_each(|w| sheet.line(w[0], w[1], 0.0007, SOFT));
    }
    let half_span = unit.kind.hull.high.x.max(1.0) as f32;
    for i in &roles.weapons {
        let (Component::Launcher(l), state) = (&unit.kind.equipment[*i].spec, &unit.equipment[*i]) else { continue };
        let chosen = Some(*i) == cabin.weapon();
        // Weapons from a bay have no place of their own.
        for (n, mount) in unit.kind.equipment[*i].mounts.iter().enumerate().filter(|_| l.shown) {
            let at = middle + Vec2::new(mount.at.x as f32 / half_span * span, -0.20 * span);
            let body = [(-0.0018, -0.010), (0.0018, -0.010), (0.0018, 0.008), (0.0, 0.012), (-0.0018, 0.008)].map(|p| at + Vec2::from(p) * u);
            match is_loaded(n, l.mounts.len(), l.count, state.count) {
                true => sheet.ink.area(sheet.on, &body, if !state.working { AMBER } else if chosen { GREEN } else { SOFT }),
                false => sheet.ring(&body, 0.0006, SOFT),
            }
        }
    }
    sheet.text(-1.0, 0, SOFT, "STORES");
    let mut lines: Vec<(String, Color)> = vec![];
    for (n, (i, name)) in roles.weapons.iter().zip(&cabin.weapons).enumerate() {
        let state = &unit.equipment[*i];
        let color = if !state.working || state.count == 0 { AMBER } else if Some(*i) == cabin.weapon() { GREEN } else { SOFT };
        lines.push((format!("{} {name} {}", n + 1, state.count), color));
    }
    for i in &roles.countermeasures {
        let state = &unit.equipment[*i];
        lines.push((format!("C {} {}", names::load(&unit.kind, *i, &frame.content.kinds), state.count), if state.working && state.count > 0 { SOFT } else { AMBER }));
    }
    // The last lines have the most room.
    let count = lines.len() as i32;
    for (n, (text, color)) in lines.into_iter().enumerate() {
        sheet.text(-1.0, n as i32 - count, color, &text);
    }
}

/// Longest time in minutes that is told. An idling engine would need many hours, which no flight does.
const LONGEST: f64 = 240.0;

/// Time that the fuel lasts at the present power.
fn endurance(minutes: f64) -> String {
    if minutes > LONGEST { "--- MIN".into() } else { format!("{minutes:.0} MIN") }
}

/// Power and fuel as columns, the time that the fuel lasts, and what is extended or damaged.
fn engine(sheet: &mut Sheet, cabin: &Cabin) {
    let (u, h) = (sheet.u, sheet.on.half);
    let reheats = cabin.wings.as_ref().is_some_and(|w| w.reheat > 0.01);
    let name = if cabin.wings.is_some() { "RPM" } else { "TRQ" };
    let columns = [(name, cabin.power, format!("{:.0}", cabin.power * 100.0), if reheats { AMBER } else { GREEN }), ("FUEL", cabin.fuel / cabin.full, format!("{:.1}", cabin.fuel / 1000.0), if cabin.thirsty { AMBER } else { GREEN })];
    let (low, high) = (-h.y + 0.030 * u, h.y - 0.036 * u);
    for (i, (name, value, text, color)) in columns.into_iter().enumerate() {
        let x = -h.x + (0.022 + i as f32 * 0.036) * u;
        let r = 0.007 * u;
        let top = low + (high - low) * value.clamp(0.0, 1.0) as f32;
        sheet.ink.area(sheet.on, &[Vec2::new(x - r, low), Vec2::new(x + r, low), Vec2::new(x + r, top), Vec2::new(x - r, top)], color);
        sheet.ring(&[Vec2::new(x - r, low), Vec2::new(x + r, low), Vec2::new(x + r, high), Vec2::new(x - r, high)], 0.0007, SOFT);
        let pen = sheet.pen(0.0011, color);
        sheet.ink.text(sheet.on, Vec2::new(x, high + 0.006 * u), 0.0, Sheet::LETTER * u, pen, &text);
        sheet.ink.text(sheet.on, Vec2::new(x, low - 0.016 * u), 0.0, Sheet::LETTER * u * 0.9, Pen { color: SOFT, ..pen }, name);
    }
    let minutes = cabin.fuel / cabin.burns.max(1e-3) / 60.0;
    let health = cabin.frame.unit.health / cabin.frame.unit.kind.def.health * 100.0;
    let moving = |now: f64, out: &'static str| if now < 0.01 { ("UP", SOFT) } else if now > 0.99 { (out, GREEN) } else { ("MOVES", AMBER) };
    let (gear, gear_color) = moving(cabin.gear, "DOWN");
    let flaps = cabin.wings.as_ref().map(|w| moving(w.flaps, "DOWN"));
    let rows = [
        if reheats { ("REHEAT".to_string(), AMBER) } else { (String::new(), SOFT) },
        (endurance(minutes), if minutes < 10.0 { AMBER } else { GREEN }),
        (format!("GEAR {gear}"), gear_color),
        flaps.map_or((String::new(), SOFT), |(flaps, color)| (format!("FLAP {flaps}"), color)),
        (format!("HULL {:.0}", health.floor().max(1.0)), if health < 100.0 { AMBER } else { SOFT }),
    ];
    for (i, (text, color)) in rows.iter().enumerate() {
        sheet.text(1.0, 1 + 2 * i as i32, *color, text);
    }
}

/// Place of the letter for the north on a line from the own aircraft: the first one that lies on the page and at a distance from all marks, or else the first one on the page.
fn letter_place(on: &Surface, own: Vec2, way: Vec2, marks: &[Vec2], room: f32) -> Vec2 {
    let places = [0.50, 0.36, 0.64, 0.24].map(|k| own + way * k);
    let mut fitting = places.into_iter().filter(|p| on.holds(*p, room / 2.0));
    let first = fitting.clone().next();
    fitting.find(|p| marks.iter().all(|m| m.distance(*p) > room)).or(first).unwrap_or(places[0])
}

/// Coast, objectives, contacts, sounds, buoys and comrades around the aircraft, with its heading at the top, and the state of a sonar on a cable.
fn map(sheet: &mut Sheet, cabin: &Cabin) {
    let (frame, h, u) = (cabin.frame, sheet.on.half, sheet.u);
    // More of the land ahead is of interest than of that behind.
    let own = Vec2::new(0.0, -h.y * 0.35);
    let reach = h.y - own.y;
    let place = |p: DVec3| {
        let q = plot((p - frame.position).with_y(0.0), cabin.heading, cabin.range);
        own + Vec2::new(q.x, -q.y) * reach
    };
    for [a, b] in cabin.coast {
        sheet.line(place(DVec3::new(a.x, 0.0, a.y)), place(DVec3::new(b.x, 0.0, b.y)), 0.0007, COAST);
    }
    for k in [0.5, 1.0] {
        sheet.ink.arc(sheet.on, own, reach * k, 0.0, TAU, sheet.pen(0.0005, SOFT));
    }
    let diamond = |at: Vec2, r: f32| [Vec2::NEG_Y, Vec2::X, Vec2::Y, Vec2::NEG_X].map(|d| at + d * r * u);
    for goal in &frame.others {
        sheet.ring(&diamond(place(goal.at), 0.0028), 0.0008, AMBER.with_alpha(0.7));
    }
    if let Some(goal) = &frame.goal {
        sheet.ring(&diamond(place(goal.at), 0.0045), 0.0011, AMBER);
    }
    for buoy in sonar::buoys(frame) {
        let at = place(buoy.at);
        if sheet.on.holds(at, 0.004 * u) {
            sheet.ink.arc(sheet.on, at, 0.0020 * u, 0.0, TAU, sheet.pen(if buoy.hears { 0.0014 } else { 0.0007 }, buoy.color));
        }
    }
    for mark in sonar::marks(frame, 2.0 * cabin.range) {
        let place = |p: DVec2| place(DVec3::new(p.x, 0.0, p.y));
        for ([a, b], width) in mark.line.into_iter().map(|l| (l, 0.0007)).chain(mark.likely.map(|l| (l, 0.0018))) {
            sheet.line(place(a), place(b), width, mark.color);
        }
        mark.ellipse.windows(2).for_each(|pair| sheet.line(place(pair[0]), place(pair[1]), 0.0007, mark.color));
    }
    for (unit, matters) in comrades(frame) {
        let at = place(unit.position);
        if sheet.on.holds(at, 0.004 * u) {
            let r = if matters { 0.0026 } else { 0.0018 } * u;
            sheet.ink.area(sheet.on, &[Vec2::new(-r, -r), Vec2::new(r, -r), Vec2::new(0.0, r)].map(|d| at + d), BLUE);
        }
    }
    let chosen = target(frame.session, frame.unit).map(|c| c.id);
    for c in known(frame.session, frame.unit).filter(|c| c.class != Class::Structure || c.hostile) {
        let at = place(c.at(frame.session.time()));
        if sheet.on.holds(at, 0.004 * u) {
            let r = if matches!(c.class, Class::Missile | Class::Torpedo | Class::Mine) { 0.0018 } else { 0.0028 } * u;
            sheet.ink.area(sheet.on, &[Vec2::new(-r, -r), Vec2::new(r, -r), Vec2::new(r, r), Vec2::new(-r, r)].map(|d| at + d), contact_color(c));
        }
        if chosen == Some(c.id) {
            let r = 0.0068 * u;
            sheet.ring(&[Vec2::new(-r, -r), Vec2::new(r, -r), Vec2::new(r, r), Vec2::new(-r, r)].map(|d| at + d), 0.0010, WHITE);
        }
    }
    let nose = [(-0.0040, -0.0045), (0.0, 0.0070), (0.0040, -0.0045)].map(|p| own + Vec2::from(p) * u);
    sheet.ring(&nose, 0.0011, WHITE);
    let contacts = known(frame.session, frame.unit).map(|c| c.at(frame.session.time()));
    let goals = frame.others.iter().chain(&frame.goal).map(|g| g.at);
    let marks: Vec<Vec2> = contacts.chain(goals).chain(comrades(frame).iter().map(|(unit, _)| unit.position)).map(place).collect();
    let at = letter_place(sheet.on, own, turned(-cabin.heading.to_radians() as f32) * reach, &marks, 0.013 * u);
    let pen = sheet.pen(0.0011, WHITE);
    sheet.ink.text(sheet.on, at - Vec2::Y * 0.004 * u, 0.0, 0.0085 * u, pen, "N");
    sheet.text(1.0, 0, GREEN, &format!("{:.0} KM", cabin.range / 1000.0));
    if let Some(dip) = sonar::Dip::of(frame) {
        sheet.text(-1.0, -1, dip.color(), &dip.label());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ink::tests::surface;

    #[test]
    fn only_sensible_times_are_told() {
        assert_eq!([9.6, 239.0, 504.0, f64::INFINITY].map(endurance), ["10 MIN", "239 MIN", "--- MIN", "--- MIN"]);
    }

    #[test]
    fn the_letter_for_the_north_steps_aside() {
        let (on, own, room) = (surface(false), Vec2::new(0.0, -0.035), 0.015);
        let up = Vec2::Y * 0.135;
        let usual = letter_place(&on, own, up, &[], room);
        assert_eq!(usual, own + up * 0.5);
        let beside = letter_place(&on, own, up, &[usual + Vec2::X * 0.004], room);
        assert!(beside.x == 0.0 && beside.distance(usual) > room, "it stays on the line to the north");
        assert!(on.holds(letter_place(&on, own, -up, &[], room), room / 2.0), "it stays on the page while the aircraft flies south");
        let crowd: Vec<Vec2> = (0..40).map(|i| own + up * i as f32 / 40.0).collect();
        assert_eq!(letter_place(&on, own, up, &crowd, room), usual);
    }
}
