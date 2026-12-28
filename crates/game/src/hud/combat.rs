//! Boxes around contacts, the selected target, weapons and switches.

use super::flight::grade;
use super::map::report;
use super::sight::{is_rapid, loading};
use super::sonar;
use super::supply;
use super::torpedo;
use super::tactical::{self, diamond};
use super::zone::{self, Place, place};
use super::{AMBER, BLUE, Caption, DIM, Frame, GRAY, GREEN, Goal, RED, WHITE, cue, falling, right_column};
use crate::canvas::{Align, Canvas, LINE, rows, width, wrap};
use crate::combat::{at_places, expected, is_cannon, known, lacks_place, suits, target, target_sound};
use crate::hands::{Handling, Passage, passage};
use crate::words::{Words, bearing, distance};
use bevy::prelude::{Alpha, Color, Rect, Vec2};
use kazakiri_data::unit::component::Gun;
use kazakiri_data::unit::{Class, Component};
use kazakiri_sim::event::Refusal;
use kazakiri_sim::glam::DVec3;
use kazakiri_sim::unit::EquipmentState;
use kazakiri_sim::{Contact, ContactId, Kind, Kinds, Unit, UnitId};

/// Age from which a contact counts as stale and is drawn fainter.
pub const STALE: f64 = 3.0;

pub fn draw(canvas: &mut Canvas, frame: &Frame) {
    let chosen = target(frame.session, frame.unit);
    let columns = systems(canvas, frame);
    // The large map says this itself.
    if !frame.show.large_map {
        release(canvas, frame, &columns);
    }
    // An aircraft has the data of the target beside its mark.
    if frame.handling != Handling::Aircraft {
        let (words, now) = (frame.words, frame.session.time());
        if let Some(contact) = chosen {
            let (metres, closing) = approach(frame, contact);
            describe(canvas, frame, (sonar::contact(frame, contact), paint(contact, now)), (distance(metres), contact.at(now), Some(closing)));
        } else if let Some(sound) = target_sound(frame.session, frame.unit) {
            let at = expected(sound, now);
            let color = if sound.hostile == Some(true) { RED } else { WHITE };
            describe(canvas, frame, (words.source(sound.class), color), (words.about(&distance(at.distance(frame.position))), at, None));
        }
    }
    for column in &columns {
        canvas.plate(column.at, column.area().max - Vec2::new(8.0, 5.0), 1.0);
        column.rows.iter().enumerate().for_each(|(i, row)| row.draw(canvas, column.at + Vec2::Y * i as f32 * ROW, column.across));
    }

    let now = frame.session.time();
    let mut contacts: Vec<&Contact> = known(frame.session, frame.unit).collect();
    contacts.sort_by(|a, b| a.at(now).distance(frame.position).total_cmp(&b.at(now).distance(frame.position)));
    let mut captions: Vec<(u8, Caption)> = vec![];
    for contact in contacts {
        let is_chosen = chosen.is_some_and(|c| c.id == contact.id);
        let rank = rank(contact, is_chosen);
        captions.extend(designate(canvas, frame, contact, is_chosen).map(|c| (rank, c)));
    }
    if let Some(goal) = &frame.goal {
        captions.push((GOAL, objective(canvas, frame, goal)));
    }
    captions.extend(frame.others.iter().filter_map(|g| further(canvas, frame, g)).map(|c| (FURTHER, c)));
    captions.extend(friends(canvas, frame));
    // Equal ranks keep their order, in which the nearest contact comes first.
    captions.sort_by_key(|c| c.0);
    for (_, c) in captions {
        canvas.caption(&c.places, c.size, c.color, c.text);
    }
}

/// Places of the main objective, of comrades that matter, of other objectives and of all other comrades among the captions.
const GOAL: u8 = 2;
const PARTNER: u8 = 4;
const FURTHER: u8 = 5;
const COMRADE: u8 = 7;

/// Order in which captions get their room: the target, attacking missiles and torpedoes, the objective, hostile contacts, and all others.
fn rank(contact: &Contact, chosen: bool) -> u8 {
    match (chosen, contact.hostile, contact.class) {
        (true, ..) => 0,
        (_, true, Class::Missile | Class::Torpedo) => 1,
        (_, true, _) => 3,
        _ => 6,
    }
}

/// Living units of the own side beside that of the player, with whether they matter: those that do first, and then the nearest.
pub fn comrades<'a>(frame: &Frame<'a>) -> Vec<(&'a Unit, bool)> {
    let session = frame.session;
    let near = |u: &Unit| u.position.distance(frame.position);
    let others = session.world.units().iter().filter(|u| u.alive() && u.side == frame.unit.side && u.id != frame.unit.id && u.kind.def.fights());
    let mut all: Vec<(&Unit, bool)> = others.map(|u| (u, session.comrade(u.id).is_some_and(|m| m.matters))).collect();
    all.sort_by(|a, b| b.1.cmp(&a.1).then(near(a.0).total_cmp(&near(b.0))));
    all
}

/// Small marks above the units of the own side in the picture.
fn friends(canvas: &mut Canvas, frame: &Frame) -> Vec<(u8, Caption)> {
    let mut captions = vec![];
    for (unit, matters) in comrades(frame) {
        let place = frame.session.shown(unit).0;
        let Some(at) = frame.lens.inside(place - frame.lens.eye, 6.0) else { continue };
        let color = if matters { BLUE } else { BLUE.with_alpha(0.6) };
        let r = if matters { 6.0 } else { 4.5 };
        let tip = at - Vec2::Y * 9.0;
        canvas.path(&[tip - Vec2::new(r, r), tip, tip + Vec2::new(r, -r)], 1.8, color);
        canvas.reserve(tip - Vec2::new(r, r), tip + Vec2::X * r);
        let name = match unit.label.get(frame.language) {
            "" => unit.kind.def.name.get(frame.language),
            name => name,
        };
        let text = format!("{name} {}", distance(place.distance(frame.position)));
        captions.push((if matters { PARTNER } else { COMRADE }, Caption { places: around(tip - Vec2::Y * r / 2.0, r, 13.0, 1.0, [3, 1, 2, 0]), size: 13.0, color, text }));
    }
    captions
}

/// Color of a contact, which fades when it has not been seen for a while, or when only its shots or its noise have betrayed it.
pub fn paint(contact: &Contact, now: f64) -> Color {
    let color = if contact.hostile { RED } else { GRAY };
    if now - contact.seen > STALE || contact.is_traced() || contact.is_heard() { color.with_alpha(0.5) } else { color }
}

/// Speed at which the distance shrinks.
fn closure(from: DVec3, velocity: DVec3, target: DVec3, target_velocity: DVec3) -> f64 {
    (velocity - target_velocity).dot((target - from).normalize_or_zero())
}

/// Distance of a contact, and the speed at which the own unit comes nearer to it.
pub fn approach(frame: &Frame, contact: &Contact) -> (f64, f64) {
    let now = frame.session.time();
    let place = contact.at(now);
    (place.distance(frame.position), closure(frame.position, frame.unit.velocity, place, contact.velocity_at(now)))
}

/// Whether a contact has a mark in the picture. Buildings that belong to nobody would only hide what lies between them.
fn is_marked(contact: &Contact, chosen: bool) -> bool {
    chosen || contact.hostile || contact.class != Class::Structure
}

/// Marks a contact in the picture. Outside of the picture only the target has a mark.
fn designate(canvas: &mut Canvas, frame: &Frame, contact: &Contact, chosen: bool) -> Option<Caption> {
    if !is_marked(contact, chosen) {
        return None;
    }
    let now = frame.session.time();
    let place = contact.at(now);
    let (metres, closing) = approach(frame, contact);
    let color = paint(contact, now);
    let source = match contact {
        c if c.is_traced() => frame.words.traced,
        c if c.is_heard() => frame.words.heard,
        _ => "",
    };
    let kind = format!("{} {}{source}", sonar::contact(frame, contact), distance(metres));
    let Some(at) = frame.lens.inside(place - frame.lens.eye, 6.0) else {
        return chosen.then(|| cue(canvas, frame, place - frame.lens.eye, color, kind, 0.36));
    };
    if contact.class.is_shot() {
        let r = 9.0;
        diamond(canvas, at, r, color);
        canvas.reserve(at - r, at + r);
        return Some(Caption { places: around(at, r, 13.0, 1.0, [1, 2, 0, 3]), size: 13.0, color, text: falling::label(frame, contact, distance(metres)) });
    }
    let r = if chosen { 19.0 } else { 14.0 };
    // Corners only, so that the contact itself stays visible.
    for (x, y) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
        let corner = at + Vec2::new(x, y) * r;
        let arm = if chosen { r } else { r * 0.55 };
        canvas.path(&[corner - Vec2::X * x * arm, corner, corner - Vec2::Y * y * arm], if chosen { 2.2 } else { 1.6 }, color);
    }
    canvas.reserve(at - r, at + r);
    if chosen {
        zone::draw(canvas, frame, at, metres);
    }
    let text = if chosen && frame.handling == Handling::Aircraft { format!("{kind} {:+} m/s", closing.round() as i32) } else { kind };
    Some(Caption { places: around(at, r, 14.0, 1.0, [0, 3, 1, 2]), size: 14.0, color, text })
}

/// Places of a text with a number of lines around a symbol with a radius: below, to the right, to the left and above, in the given order.
fn around(at: Vec2, radius: f32, size: f32, lines: f32, order: [usize; 4]) -> Vec<(Vec2, Align)> {
    let (gap, high) = (radius + 5.0, lines * size * LINE);
    let all = [(Vec2::new(0.0, gap), Align::Center), (Vec2::new(gap, -high / 2.0), Align::Left), (Vec2::new(-gap, -high / 2.0), Align::Right), (Vec2::new(0.0, -gap - high), Align::Center)];
    order.map(|i| (at + all[i].0, all[i].1)).to_vec()
}

/// First line of the text of an objective, whose rest is in the list of objectives.
pub fn summary(text: &str, size: f32) -> String {
    let lines = wrap(text, size, 280.0);
    lines.split_once('\n').map(|(first, _)| format!("{first} ...")).unwrap_or(lines)
}

/// Small mark for one of the other objectives, only where it is seen.
fn further(canvas: &mut Canvas, frame: &Frame, goal: &Goal) -> Option<Caption> {
    let at = frame.lens.inside(goal.at - frame.lens.eye, 40.0)?;
    let (r, color) = (4.5, AMBER.with_alpha(0.7));
    diamond(canvas, at, r, color);
    canvas.reserve(at - r, at + r);
    let text = format!("{} {}", summary(&goal.text, 12.0), distance(goal.at.distance(frame.position)));
    Some(Caption { places: around(at, r, 12.0, 1.0, [3, 1, 2, 0]), size: 12.0, color, text })
}

fn objective(canvas: &mut Canvas, frame: &Frame, goal: &Goal) -> Caption {
    let direction = goal.at - frame.lens.eye;
    let metres = goal.at.distance(frame.position);
    // The edge of the picture belongs to other displays.
    let Some(at) = frame.lens.inside(direction, 40.0) else {
        // On a circle of its own, so that the arrow to a target in the same direction stays visible.
        return cue(canvas, frame, direction, AMBER, distance(metres), 0.29);
    };
    let top = at - Vec2::Y * 34.0;
    canvas.line(at, top, 1.2, AMBER.with_alpha(0.7));
    let r = 7.0;
    diamond(canvas, top, r, AMBER);
    canvas.reserve(top - r, top + r);
    let text = format!("{}\n{}", summary(&goal.text, 14.0), distance(metres));
    Caption { places: around(top, r, 14.0, rows(&text), [3, 1, 2, 0]), size: 14.0, color: AMBER, text }
}

/// Data of the selected target at the right of the flight data: its name with a color, its distance, its place and the speed at which the unit comes nearer, which is not known of a mere sound.
fn describe(canvas: &mut Canvas, frame: &Frame, (name, color): (&'static str, Color), (metres, place, closing): (String, DVec3, Option<f64>)) {
    let words = frame.words;
    // Ships show nothing else in this column.
    let corner = right_column(canvas, frame.handling, frame.show) + Vec2::Y * if frame.handling == Handling::Ship { -22.0 } else { 92.0 };
    canvas.plate(corner, corner + Vec2::new(142.0, 102.0), 1.0);
    canvas.text(corner, Align::Left, 14.0, DIM, words.target);
    canvas.text(corner + Vec2::Y * 18.0, Align::Left, 18.0, color, name);
    let closing = closing.map_or("---".into(), |c| format!("{:+} m/s", c.round() as i32));
    let rows = [(words.distance, metres), (words.bearing, bearing(place - frame.position)), (words.closure, closing)];
    for (i, (name, value)) in rows.into_iter().enumerate() {
        let y = 44.0 + i as f32 * 20.0;
        canvas.text(corner + Vec2::Y * (y + 2.0), Align::Left, 13.0, DIM, name);
        canvas.text(corner + Vec2::new(64.0, y), Align::Left, 16.0, WHITE, value);
    }
}

/// Name of what a launcher releases, or of a gun. Launchers of the same unit are numbered, and so are guns that would have the same name.
pub fn loaded_name(kind: &Kind, component: usize, kinds: &Kinds, words: &Words, language: &str) -> String {
    let equipment = &kind.equipment;
    if let Component::Launcher(l) = &equipment[component].spec {
        let name = kinds.get(&l.unit).map_or(equipment[component].name.clone(), |k| k.def.name.get(language).to_string());
        let alike: Vec<usize> = (0..equipment.len()).filter(|i| matches!(&equipment[*i].spec, Component::Launcher(o) if o.unit == l.unit)).collect();
        return match alike.iter().position(|i| *i == component) {
            Some(i) if alike.len() > 1 => format!("{name} {}", i + 1),
            _ => name,
        };
    }
    let own = |i: usize| match &equipment[i].spec {
        Component::Gun(Gun { name: Some(name), .. }) => name.get(language),
        spec => words.component(spec),
    };
    let name = own(component);
    let alike: Vec<usize> = (0..equipment.len()).filter(|i| matches!(equipment[*i].spec, Component::Gun(_)) && own(*i) == name).collect();
    match alike.iter().position(|g| *g == component) {
        Some(i) if alike.len() > 1 => format!("{name} {}", i + 1),
        _ => name.into(),
    }
}

/// Whether the selected gun could fire at the present mark.
fn can_fire(frame: &Frame, component: usize) -> Result<(), Refusal> {
    let Component::Gun(gun) = &frame.unit.kind.equipment[component].spec else { return Err(Refusal::Unknown) };
    let lay = frame.lay;
    // A gun without a turret is not laid on the target.
    let far = |c: &Contact| c.at(frame.session.time()).distance(frame.unit.position) > *gun.range;
    let sunk = |id: ContactId| known(frame.session, frame.unit).any(|c| c.id == id && c.under);
    match &frame.unit.equipment[component] {
        e if !e.active() => Err(Refusal::Broken),
        e if e.count == 0 => Err(Refusal::Empty),
        e if e.out < 1.0 => Err(Refusal::Folded),
        e if e.works() && !frame.unit.works(component) => Err(Refusal::UnderWater),
        _ if lay.and_then(|l| l.target).is_some_and(sunk) => Err(Refusal::UnderWater),
        _ if lay.is_some_and(|l| l.beyond) || target(frame.session, frame.unit).is_some_and(far) => Err(Refusal::TooFar),
        _ if lay.is_some_and(|l| !l.settled) => Err(Refusal::NotReady),
        _ => Ok(()),
    }
}

fn name(frame: &Frame, component: usize) -> String {
    loaded_name(&frame.unit.kind, component, &frame.content.kinds, frame.words, frame.language)
}

/// Why a weapon should not or cannot be used now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Hindrance {
    Unsuitable,
    Blocked,
    Loading,
    /// The turret does not reach the direction, however long it turns.
    Outside,
    Turning,
    /// The weapon fires at places, and none is chosen on the large map.
    NoPlace,
    /// A torpedo has neither a contact nor a sound nor a place to run to.
    NoQuarry,
    /// The weapon works only after the vehicle has set up.
    Packed,
    /// The missile gets there only as long as the target does not turn away.
    Loose,
    /// The missile does not get there.
    Beyond,
    /// The bomb would strike before its fuse is armed.
    TooLow,
    Refused(Refusal),
}

/// Whether a component waits for the crew to set the vehicle up.
fn is_put_away(unit: &Unit, component: usize) -> bool {
    unit.unfolds(component) && unit.setup.is_some_and(|s| !s.wanted)
}

/// Where the target lies for the chosen missile, if that depends on more than the range of the launcher.
pub fn lies(frame: &Frame) -> Option<Place> {
    let contact = target(frame.session, frame.unit)?;
    Some(place(frame.zone.envelope.as_ref()?, approach(frame, contact).0))
}

/// Whether a weapon of the unit could be used now with a sensible result, or the most fundamental reason against it: first the weapon itself, then the kind of the target, its distance, and at last what only takes time.
pub fn readiness(frame: &Frame, weapon: usize) -> Result<(), Hindrance> {
    let spec = &frame.unit.kind.equipment[weapon].spec;
    let fits = target(frame.session, frame.unit).is_none_or(|c| suits(spec, c.class));
    let turns = frame.lay.is_some_and(|l| !l.settled);
    let kinds = &frame.content.kinds;
    let blocked = frame.lay.is_some_and(|l| l.settled && l.blocked) || frame.session.world.runs_aground(frame.unit.id, weapon);
    match if matches!(spec, Component::Gun(_)) { can_fire(frame, weapon) } else { frame.session.world.can_launch(frame.unit.id, weapon) } {
        Err(reason @ (Refusal::Unknown | Refusal::Broken | Refusal::Empty)) => Err(Hindrance::Refused(reason)),
        // Setting up takes long, so that it comes before the choice of a place.
        Err(_) if is_put_away(frame.unit, weapon) => Err(Hindrance::Packed),
        Err(Refusal::NoTarget) if frame.session.world.runs(spec) && !frame.show.large_map => Err(Hindrance::NoQuarry),
        Err(Refusal::NoTarget) if at_places(spec) => Err(Hindrance::NoPlace),
        Err(Refusal::NoTarget) => Err(Hindrance::Refused(Refusal::NoTarget)),
        _ if lacks_place(frame.session, frame.unit, weapon, frame.show) => Err(Hindrance::NoPlace),
        // The simulation leaves the choice to the player, who should know that it makes no sense.
        _ if !fits => Err(Hindrance::Unsuitable),
        Ok(()) if blocked => Err(Hindrance::Blocked),
        Ok(()) | Err(Refusal::NotReady | Refusal::Folded) if frame.lay.and_then(|l| l.drop).is_some_and(|d| d.too_low) && frame.unit.flies() => Err(Hindrance::TooLow),
        // Doors open by themselves for a release.
        Err(Refusal::Folded) if spec.setup().is_some() => Ok(()),
        Ok(()) => match lies(frame) {
            None | Some(Place::Sure) => Ok(()),
            Some(Place::Near) => Err(Hindrance::Refused(Refusal::TooClose)),
            Some(Place::Loose) => Err(Hindrance::Loose),
            Some(Place::Beyond) => Err(Hindrance::Beyond),
        },
        // The unit is busy with one of two things that take time.
        Err(Refusal::NotReady) if loading(frame, weapon).is_some() => Err(Hindrance::Loading),
        Err(Refusal::NotReady) if frame.lay.is_some_and(|l| l.outside) => Err(Hindrance::Outside),
        Err(Refusal::NotReady) if turns => Err(Hindrance::Turning),
        // The pause between two shots of a rapid cannon does not count.
        Err(Refusal::NotReady) if is_rapid(spec, kinds) && blocked => Err(Hindrance::Blocked),
        Err(Refusal::NotReady) if is_rapid(spec, kinds) => Ok(()),
        Err(reason) => Err(Hindrance::Refused(reason)),
    }
}

/// Name of a weapon with its count, and whether it could be launched now, with the text that says so.
fn state(frame: &Frame, weapon: usize) -> (String, bool, &'static str) {
    let spec = &frame.unit.kind.equipment[weapon].spec;
    let fires = matches!(spec, Component::Gun(_)) || matches!(spec, Component::Launcher(l) if is_cannon(l, &frame.content.kinds));
    let (ready, text) = match readiness(frame, weapon) {
        Ok(()) => (true, if fires { frame.words.ready_to_fire } else { frame.words.ready }),
        Err(hindrance) => (false, frame.words.hindrance(hindrance)),
    };
    (format!("{}  {}", name(frame, weapon), frame.unit.equipment[weapon].count), ready, text)
}

/// Seconds until the mark of a bomb reaches the chosen target, which a held trigger waits for.
pub fn waits(frame: &Frame) -> Option<f64> {
    frame.lay?.drop?.wait.filter(|w| *w < LONG_WAIT)
}

/// Seconds beyond which a countdown says nothing.
const LONG_WAIT: f64 = 100.0;

/// The same as a line of text, which stands out while the trigger is held.
fn countdown(frame: &Frame) -> Option<(Color, String)> {
    let held = frame.selection.component(&frame.roles).is_some_and(|w| frame.unit.equipment[w].trigger);
    waits(frame).map(|seconds| (if held { AMBER } else { DIM }, frame.words.release_in(seconds)))
}

/// The same as lines for the large map.
pub fn state_lines(frame: &Frame, weapon: usize) -> [(Color, String); 2] {
    let (name, ready, text) = state(frame, weapon);
    [(WHITE, name), (grade(ready), text.into())]
}

/// Selected weapon with its count and whether it could be launched now, and below it what is expected of fire in high arcs. All of it stands above the columns of the systems.
fn release(canvas: &mut Canvas, frame: &Frame, columns: &[Column]) {
    let Some(weapon) = frame.selection.component(&frame.roles) else { return };
    let (name, ready, text) = state(frame, weapon);
    let size = if ready { 20.0 } else { 16.0 };
    let further: Vec<(Color, String)> = countdown(frame).into_iter().chain(report(frame)).chain(torpedo::lines(frame)).chain(supply::hint(frame, weapon)).collect();
    let half = further.iter().map(|(_, t)| width(t, 15.0)).fold(width(&name, 17.0).max(width(text, size)), f32::max) / 2.0;
    let (middle, high) = (canvas.size.x / 2.0, 46.0 + 19.0 * further.len() as f32);
    let below = columns.iter().map(Column::area).filter(|c| c.min.x < middle + half + 8.0 && c.max.x > middle - half - 8.0).map(|c| c.min.y).fold(f32::INFINITY, f32::min);
    let at = Vec2::new(middle, (canvas.size.y * 0.69).min(below - high - 8.0));
    if frame.handling != Handling::Aircraft {
        // The own hull lies behind the text there.
        canvas.plate(at - Vec2::X * half, at + Vec2::new(half, high), 1.0);
    }
    canvas.notice(at, Align::Center, 17.0, WHITE, name);
    canvas.notice(at + Vec2::Y * 23.0, Align::Center, size, grade(ready), text);
    for (i, (color, line)) in further.into_iter().enumerate() {
        canvas.notice(at + Vec2::Y * (47.0 + 19.0 * i as f32), Align::Center, 15.0, color, line);
    }
}

/// Rows of a column of systems that have room below the help, and usually of every other one.
const ROWS: usize = 5;
/// Distance between two rows, and left end of the first column.
pub const ROW: f32 = 23.0;
const LEFT: f32 = 232.0;

/// One system with the key that belongs to it.
pub struct Row {
    pub key: String,
    pub name: String,
    pub value: String,
    pub color: Color,
}

impl Row {
    /// Draws the key and the name at the left and the value at the right of a width.
    pub fn draw(&self, canvas: &mut Canvas, at: Vec2, across: f32) {
        let indent = if self.key.is_empty() { 0.0 } else { 18.0 };
        canvas.text(at, Align::Left, 14.0, DIM, &self.key);
        canvas.text(at + Vec2::new(indent, -1.0), Align::Left, 16.0, self.color, &self.name);
        canvas.text(at + Vec2::new(across, -1.0), Align::Right, 16.0, self.color, &self.value);
    }
}

/// Carried units that are listed by name. Further ones are counted.
const LISTED: usize = 3;

/// Units inside of the own one, and what the key for loading would do now with one of them or with one around.
fn cargo(frame: &Frame) -> Vec<Row> {
    let (words, world, unit) = (frame.words, &frame.session.world, frame.unit);
    let row = |key: &str, name: &str, value: &str, color| Row { key: key.into(), name: name.into(), value: value.into(), color };
    let label = |id: UnitId| world.get(id).or_else(|| world.carried(id)).map_or("", |u| u.label.get(frame.language));
    if !frame.roles.carries {
        return if let Some(Passage::Aboard(carrier)) = passage(frame.session) { vec![row("F", label(carrier), words.get_in, GREEN)] } else { vec![] };
    }
    // Only what is possible now is offered.
    let near = world.next_passenger(unit.id).filter(|(_, result)| result.is_ok()).map(|(id, _)| label(id));
    if unit.cargo.is_empty() {
        return vec![near.map_or(row("F", words.component(&unit.kind.equipment[unit.kind.def.holds().next().unwrap().0].spec), words.nothing_carried, DIM), |name| row("F", name, words.load, GREEN))];
    }
    let leaves = world.can_unload(unit.id, None).is_ok();
    let mut rows: Vec<Row> = unit.cargo.iter().take(LISTED).enumerate().map(|(i, c)| if i == 0 && leaves { row("F", label(c.unit.id), words.unload, GREEN) } else { row(if i == 0 { "F" } else { "" }, label(c.unit.id), "", DIM) }).collect();
    let more = unit.cargo.len().saturating_sub(LISTED);
    rows.extend((more > 0).then(|| row("", &format!("+{more}"), "", DIM)));
    rows.extend(near.map(|name| row("K", name, words.load, GREEN)));
    rows
}

/// Whatever could be loaded or unloaded now, below a height that the warnings leave, for a pilot who sees no list of the systems.
pub fn offers(canvas: &mut Canvas, frame: &Frame, top: f32) {
    let rows: Vec<Row> = cargo(frame).into_iter().filter(|r| r.color == GREEN).collect();
    if rows.is_empty() {
        return;
    }
    let across = rows.iter().map(|r| 40.0 + width(&r.name, 16.0) + width(&r.value, 16.0)).fold(0.0, f32::max);
    let at = Vec2::new((canvas.size.x - across) / 2.0, top);
    canvas.plate(at, at + Vec2::new(across, rows.len() as f32 * ROW - 4.0), 1.4);
    rows.iter().enumerate().for_each(|(i, row)| row.draw(canvas, at + Vec2::Y * i as f32 * ROW, across));
}

/// Weapons, countermeasures and switches with the keys that belong to them, and what else is broken.
pub fn equipment(frame: &Frame) -> Vec<Row> {
    let words = frame.words;
    let roles = &frame.roles;
    let state = |i: usize| &frame.unit.equipment[i];
    let mut rows: Vec<Row> = vec![];
    let stowed = |i: usize| is_put_away(frame.unit, i);
    let count = |i: usize| match state(i) {
        s if !s.working => words.broken.to_string(),
        s if stowed(i) => format!("{} {}", words.folded, s.count),
        s => s.count.to_string(),
    };
    let usable = |i: usize| state(i).count > 0 && state(i).working;
    for (n, i) in roles.weapons.iter().enumerate() {
        let color = if n == frame.selection.weapon { GREEN } else { DIM };
        rows.push(Row { key: (n + 1).to_string(), name: name(frame, *i), value: count(*i), color: if usable(*i) { color } else { AMBER } });
    }
    if let Some((share, wanted)) = frame.session.world.setup(frame.unit) {
        let color = match share {
            1.0 if wanted => GREEN,
            0.0 if !wanted => DIM,
            _ => AMBER,
        };
        rows.push(Row { key: "G".into(), name: words.setup.into(), value: words.unfolded(share, wanted), color });
    }
    if let Some(ramp) = roles.ramps.first().map(|i| state(*i)).filter(|ramp| ramp.working) {
        let color = match ramp.out {
            1.0 if ramp.on => GREEN,
            0.0 if !ramp.on => DIM,
            _ => AMBER,
        };
        rows.push(Row { key: "G".into(), name: words.ramp_name.into(), value: words.ramp(ramp.out, ramp.on), color });
    }
    rows.extend(cargo(frame));
    rows.extend(supply::rows(frame));
    for i in &roles.countermeasures {
        rows.push(Row { key: "C".into(), name: name(frame, *i), value: count(*i), color: grade(usable(*i)) });
    }
    for (key, name, components) in [("J", words.jammer, &roles.jammers), ("R", words.radar, &roles.radars), ("Z", words.masts, &roles.masts)] {
        if components.is_empty() {
            continue;
        }
        let any = |is: fn(&EquipmentState) -> bool| components.iter().any(|i| is(state(*i)));
        // Too deep for its masts, a submarine cannot use what is switched on.
        let deep = !frame.unit.raises_masts();
        let (text, color) = if !any(|s| s.working) {
            (words.broken, AMBER)
        } else if !any(EquipmentState::active) {
            (words.off, DIM)
        } else if deep {
            (words.too_deep, AMBER)
        } else if any(|s| s.active() && s.out >= 1.0) {
            (words.on, GREEN)
        } else if components.iter().all(|i| stowed(*i)) {
            (words.folded, DIM)
        } else {
            (words.refusal(Refusal::Folded), AMBER)
        };
        rows.push(Row { key: key.into(), name: name.into(), value: text.into(), color });
    }
    rows.extend(super::sonar::rows(frame));
    // Weapons, countermeasures and towed sonars tell their loss in their own row, and so does the last jammer or radar.
    let told = |i: &usize| roles.weapons.contains(i) || roles.tails.contains(i) || roles.countermeasures.contains(i) || (roles.jammers.contains(i) && roles.jammers.iter().all(|j| !state(*j).working)) || (roles.radars.contains(i) && roles.radars.iter().all(|r| !state(*r).working)) || (roles.masts.contains(i) && roles.masts.iter().all(|m| !state(*m).working));
    for i in (0..frame.unit.equipment.len()).filter(|i| !state(*i).working && !told(i)) {
        rows.push(Row { key: String::new(), name: words.component(&frame.unit.kind.equipment[i].spec).into(), value: words.broken.into(), color: AMBER });
    }
    rows
}

/// Rows of systems below each other, with the place of the upper left one and their width.
struct Column {
    at: Vec2,
    across: f32,
    rows: Vec<Row>,
}

impl Column {
    /// Area with the frame of its background.
    fn area(&self) -> Rect {
        Rect::from_corners(self.at - Vec2::new(8.0, 5.0), self.at + Vec2::new(self.across + 8.0, (self.rows.len() - 1) as f32 * ROW + 23.0))
    }
}

/// Spreads rows over columns that end before an edge. They become higher only when they do not fit otherwise, and never those that stand below the help, whose right edge is given.
fn spread(rows: Vec<Row>, bottom: f32, edge: f32, help: f32) -> Vec<Column> {
    let count = rows.len();
    let across = |rows: &[Row]| rows.iter().map(|r| 34.0 + width(&r.name, 16.0) + width(&r.value, 16.0)).fold(200.0, f32::max);
    // Numbers of rows in the columns, or nothing if they would pass the edge.
    let divide = |highest: usize| {
        let (mut left, mut from, mut parts) = (LEFT, 0, vec![]);
        while from < count {
            let part = (count - from).min(if left < help { ROWS } else { highest });
            let right = left + across(&rows[from..from + part]);
            parts.push(part);
            if right + 8.0 > edge && highest < count {
                return None;
            }
            (left, from) = (right + 28.0, from + part);
        }
        Some(parts)
    };
    let parts = (ROWS..=count.max(ROWS)).find_map(divide).unwrap_or_default();
    let (mut left, mut rest, mut columns) = (LEFT, rows.into_iter(), vec![]);
    for part in parts {
        let rows: Vec<Row> = rest.by_ref().take(part).collect();
        let across = across(&rows);
        columns.push(Column { at: Vec2::new(left, bottom - (part - 1) as f32 * ROW), across, rows });
        left += across + 28.0;
    }
    columns
}

/// Room that the stick takes beside the systems.
const STICK: f32 = 24.0;
const BESIDE_STICK: f32 = 14.0;

/// Columns of the systems beside the state of the unit, which leave the round display and the stick free. An aircraft has its systems in the block of its own state.
fn systems(canvas: &Canvas, frame: &Frame) -> Vec<Column> {
    if frame.handling == Handling::Aircraft {
        return vec![];
    }
    let edge = if frame.show.large_map { canvas.size.x } else { tactical::edge(canvas, frame.handling) };
    let stick = if frame.handling.has_stick(frame.piloting) { 2.0 * STICK + BESIDE_STICK } else { 0.0 };
    spread(equipment(frame), canvas.size.y - 26.0, edge - stick, canvas.help_edge())
}

/// Middle of the stick at the lower edge, which makes room for the systems, and its radius.
pub fn stick_place(canvas: &Canvas, frame: &Frame) -> (Vec2, f32) {
    let middle = canvas.size.x / 2.0;
    let end = systems(canvas, frame).last().map_or(0.0, |c| c.area().max.x);
    (Vec2::new(if end > middle - STICK { end + BESIDE_STICK + STICK } else { middle }, canvas.size.y - 38.0), STICK)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn captions_stay_beside_their_symbol() {
        let at = Vec2::new(300.0, 200.0);
        for (place, align) in around(at, 14.0, 14.0, 2.0, [0, 1, 2, 3]) {
            let area = crate::canvas::area(place, align, 14.0, "SHIP\n12.0 km");
            assert!(area.intersect(bevy::math::Rect::from_center_half_size(at, Vec2::splat(14.0))).is_empty() && area.inflate(6.0).contains(at + (area.center() - at).clamp_length_max(14.0)));
        }
    }

    #[test]
    fn systems_end_before_the_round_display() {
        let rows = |count: usize, name: &str| (0..count).map(|_| Row { key: "1".into(), name: name.into(), value: "READY".into(), color: GREEN }).collect::<Vec<_>>();
        let sizes = |columns: &[Column]| columns.iter().map(|c| c.rows.len()).collect::<Vec<_>>();
        // The edge of a narrow window, and of a wide one.
        for (count, edge, help, wanted) in [(4, 814.0, 0.0, vec![4]), (14, 814.0, 0.0, vec![7, 7]), (14, 814.0, 340.0, vec![5, 9]), (14, 1195.0, 340.0, vec![5, 5, 4]), (0, 814.0, 0.0, vec![])] {
            let columns = spread(rows(count, "WEAPON"), 800.0, edge, help);
            assert_eq!(sizes(&columns), wanted, "{count} rows up to {edge}");
            assert!(columns.iter().all(|c| c.area().max.x <= edge && c.area().max.y == 823.0) && columns.windows(2).all(|c| c[0].area().max.x < c[1].area().min.x));
        }
        // Without enough room for two columns all rows stand in one, and none is lost.
        assert_eq!(sizes(&spread(rows(14, "A WEAPON WITH A LONG NAME"), 800.0, 700.0, 0.0)), [14]);
    }

    #[test]
    fn neutral_buildings_are_marked_only_as_targets() {
        let mut session = crate::session::tests::afloat();
        let (side, tank) = (session.player().unwrap().side.unwrap(), session.world.find("tank").unwrap().id);
        let id = session.world.observe(side, tank).unwrap();
        let contact = session.world.picture(side).get(id).unwrap().clone();
        let marked = |class, hostile, chosen| {
            let mut contact = contact.clone();
            (contact.class, contact.hostile) = (class, hostile);
            is_marked(&contact, chosen)
        };
        assert!(!marked(Class::Structure, false, false));
        assert!(marked(Class::Structure, false, true) && marked(Class::Structure, true, false) && marked(Class::Vehicle, false, false));
    }

    #[test]
    fn rapid_cannons_do_not_seem_to_load() {
        let content = crate::tests::ready::content(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packs"));
        let rapid = |unit: &str, component: &str| {
            let kind = content.kinds.get(&unit.into()).unwrap();
            is_rapid(&kind.equipment[kind.component(component).unwrap()].spec, &content.kinds)
        };
        assert!(rapid("std:missile_boat", "gun") && !rapid("std:tank", "gun") && !rapid("std:interceptor", "gannet"));
    }

    #[test]
    fn closure_is_positive_when_the_distance_shrinks() {
        let north = DVec3::NEG_Z;
        assert_eq!(closure(DVec3::ZERO, north * 200.0, north * 9000.0, DVec3::ZERO), 200.0);
        assert_eq!(closure(DVec3::ZERO, north * 200.0, north * 9000.0, north * 230.0), -30.0);
        assert_eq!(closure(DVec3::ZERO, DVec3::ZERO, DVec3::X * 100.0, DVec3::NEG_X * 300.0), 300.0);
        assert!(closure(DVec3::ZERO, DVec3::X * 200.0, north * 9000.0, DVec3::ZERO).abs() < 1e-9);
    }
}
