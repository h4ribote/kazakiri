//! Working instruments of an aircraft, which take the place of the flat displays while the player sits before them. Where they lie and what they show comes from the model.

mod dials;
mod glass;
mod names;
mod screens;

use super::flight::{self, Danger};
use super::tactical::{Coast, fitting};
use super::{Frame, GREEN, INSIDE, RED, by_itself, combat, cue, glide, helicopter, missile_alarm, sight, vehicle, warning_place};
use crate::canvas::{Align, Canvas, width};
use crate::combat::{target, warnings};
use crate::ink::{Ink, Pen, Surface};
use crate::models::Posts;
use crate::words::{bearing, degrees};
use bevy::prelude::{Color, Resource, Vec2, Vec3};
use kazakiri_data::Instrument;
use kazakiri_data::instrument::{CLOCK, Page, Paint};
use kazakiri_data::unit::component::RadarRole;
use kazakiri_sim::glam::{DQuat, DVec2, DVec3};
use kazakiri_sim::picture::Threat;
use kazakiri_sim::Unit;
use std::collections::BTreeMap;

/// Marks that are less important than others, and faces behind the glass of an instrument.
const SOFT: Color = Color::srgb(0.24, 0.66, 0.33);
const FACE: Color = Color::srgb(0.03, 0.04, 0.045);
const WHITE: Color = Color::srgb(0.90, 0.92, 0.90);

fn color(paint: Paint) -> Color {
    match paint {
        Paint::Green => GREEN,
        Paint::Amber => super::AMBER,
        Paint::Red => RED,
        Paint::Blue => super::BLUE,
        Paint::White => WHITE,
    }
}

/// Shown page of every screen on which the pilot has turned one, by the name of the instrument.
#[derive(Resource, Default)]
pub struct Pages(BTreeMap<String, usize>);

impl Pages {
    fn of(&self, name: &str, pages: &[Page]) -> Page {
        pages[self.0.get(name).copied().unwrap_or(0) % pages.len()]
    }

    /// Turns a page of the screen that is nearest to a direction in body axes. Of several equally near ones the first in the model counts.
    pub fn turn(&mut self, unit: &Unit, ahead: DVec3) {
        let Some(model) = &unit.kind.model else { return };
        let Some(eye) = model.mounts.get("eye").map(|m| m.at) else { return };
        let screens = model.instruments.iter().filter_map(|(name, i)| if let Instrument::Screen(s) = i { Some((name, s)) } else { None }).filter(|(_, s)| s.pages.len() > 1);
        let nearest = screens.min_by_key(|(_, s)| ((s.at - eye).angle_between(ahead).to_degrees() / 3.0).round() as i32);
        if let Some((name, _)) = nearest {
            *self.0.entry(name.clone()).or_default() += 1;
        }
    }
}

/// What only winged aircraft have.
struct Wings {
    mach: f64,
    alpha: f64,
    /// The angle of attack is of interest.
    steep: bool,
    /// Speed in m/s for a landing, once the gear is down.
    wanted: Option<f64>,
    flaps: f64,
    airbrake: f64,
    reheat: f64,
}

/// What the instruments of one frame read.
struct Cabin<'a> {
    frame: &'a Frame<'a>,
    velocity: DVec3,
    /// The same relative to the deck of a ship that is near a helicopter.
    drift: DVec3,
    /// Speed that the instruments show, and altitude above the sea.
    indicated: f64,
    altitude: f64,
    /// Load factor in g.
    load: f64,
    grounded: bool,
    gear: f64,
    /// Power of the engines as a share of the highest.
    power: f64,
    /// Fuel in kilograms, its share of the capacity, whether it is little, and how much is burnt per second.
    fuel: f64,
    full: f64,
    thirsty: bool,
    burns: f64,
    wings: Option<Wings>,
    attitude: DQuat,
    /// Place of the eye in body axes.
    eye: Vec3,
    /// Height above ground or water.
    height: f64,
    /// Heading in degrees.
    heading: f64,
    dangers: Vec<Danger>,
    threats: Vec<Threat>,
    /// Range of the map in metres, and the coast within it.
    range: f64,
    coast: &'a [[DVec2; 2]],
    /// Names of the weapons in the order of the keys.
    weapons: Vec<String>,
}

impl Cabin<'_> {
    /// Direction in the world as one in body axes.
    fn body(&self, direction: DVec3) -> Vec3 {
        (self.attitude.inverse() * direction).as_vec3()
    }

    /// Value of an input, or nothing if the aircraft has no such component.
    fn value(&self, input: &str) -> Option<f64> {
        match input {
            "height" => Some(self.height),
            "course" => self.frame.goal.as_ref().map(|g| degrees(g.at - self.frame.position).to_radians()),
            CLOCK => Some(self.frame.session.time()),
            _ => self.frame.unit.input(input),
        }
    }

    fn hears(&self, role: RadarRole) -> bool {
        self.threats.iter().any(|t| t.role == role)
    }

    /// Whether the aircraft does something by itself that the pilot has not in the hands.
    fn flies_itself(&self) -> bool {
        self.frame.hands.held.is_some() || self.frame.unit.controls.landing.is_some() || (self.wings.is_none() && !self.grounded && helicopter::doing(self.frame).is_some())
    }

    /// Whether a condition holds. Those of components and wings that the aircraft does not have never do.
    fn holds(&self, when: &str) -> bool {
        let unit = self.frame.unit;
        if let Some((name, part)) = when.split_once('.') {
            let Some(component) = unit.kind.component(name).map(|i| &unit.equipment[i]) else { return false };
            return match part {
                "on" => component.active(),
                "broken" => !component.working,
                _ => component.count == 0,
            };
        }
        let extended = |now: f64| now > 0.01;
        let winged = |holds: fn(&Wings) -> bool| self.wings.as_ref().is_some_and(holds);
        match when {
            "missile" => self.hears(RadarRole::Seeker),
            "lock" => self.hears(RadarRole::Fire),
            "searched" => self.hears(RadarRole::Search),
            "pull_up" => self.dangers.contains(&Danger::PullUp),
            "stall" => self.dangers.contains(&Danger::Stall),
            "engine_out" => unit.hover().is_some_and(|s| s.broken),
            "no_fuel" => self.fuel <= 0.0,
            "low_fuel" => self.thirsty,
            "gear_up" => self.dangers.contains(&Danger::GearUp),
            "gear" => self.gear > 0.99,
            "gear_moving" => extended(self.gear) && self.gear < 0.99,
            "flaps" => winged(|w| w.flaps > 0.01),
            // On the ground the same lever works on the wheels.
            "airbrake" => winged(|w| w.airbrake > 0.01) || (self.grounded && unit.controls.brake),
            "reheat" => winged(|w| w.reheat > 0.01),
            "damaged" => unit.health < unit.kind.def.health,
            "autopilot" => self.flies_itself(),
            "ready" => self.weapon().is_some_and(|w| combat::readiness(self.frame, w).is_ok()),
            _ => false,
        }
    }

    /// Component of the chosen weapon.
    fn weapon(&self) -> Option<usize> {
        self.frame.selection.component(&self.frame.roles)
    }
}

/// Face of an instrument where it is now.
fn surface(instrument: &Instrument, unit: &Unit, posts: &Posts) -> Surface {
    let face = instrument.face();
    let (at, right, up) = ((face.at - unit.kind.center).as_vec3(), face.right.as_vec3(), face.up.as_vec3());
    let half = Vec2::from(face.half.map(|h| h as f32));
    match instrument.part() {
        Some(part) => {
            let moved = posts.moved(unit, part);
            Surface { at: moved.transform_point3(at), right: moved.transform_vector3(right), up: moved.transform_vector3(up), half, round: face.round }
        }
        None => Surface { at, right, up, half, round: face.round },
    }
}

pub fn draw(canvas: &mut Canvas, ink: &mut Ink, frame: &Frame, coast: &mut Coast, pages: &Pages, posts: &Posts) {
    let unit = frame.unit;
    let Some(model) = &unit.kind.model else { return };
    let attitude = frame.session.shown(unit).1;
    let range = fitting(frame);
    let common = Cabin {
        frame,
        velocity: unit.velocity,
        drift: unit.velocity,
        indicated: 0.0,
        altitude: unit.position.y,
        load: 1.0,
        grounded: unit.grounded(),
        gear: 0.0,
        power: 0.0,
        fuel: 0.0,
        full: 0.0,
        thirsty: false,
        burns: 0.0,
        wings: None,
        attitude,
        eye: (attitude.inverse() * (frame.lens.eye - frame.position)).as_vec3(),
        height: 0.0,
        heading: degrees(attitude * DVec3::NEG_Z),
        dangers: vec![],
        threats: warnings(frame.session, unit),
        range,
        // The map shows more in front of the aircraft than its range, and corners that lie farther away.
        coast: coast.within(DVec2::new(frame.position.x, frame.position.z), range * screens::CORNER),
        weapons: names::weapons(&unit.kind, &frame.roles.weapons, &frame.content.kinds),
    };
    let cabin = if let (Some(state), Some(craft)) = (unit.flight(), &unit.kind.aircraft) {
        let (flow, height) = (state.flow(), flight::height(frame, state, craft));
        Cabin {
            indicated: state.indicated_speed(),
            load: state.load.y,
            gear: state.gear,
            power: state.power,
            fuel: state.fuel,
            full: *craft.spec.mass.fuel,
            thirsty: flight::is_thirsty(state, craft),
            burns: state.consumption(craft),
            wings: Some(Wings { mach: flow.mach, alpha: flow.alpha, steep: flight::is_steep(state, craft), wanted: glide::wanted(state, craft), flaps: state.flaps, airbrake: state.airbrake, reheat: state.reheat }),
            height,
            dangers: flight::dangers(state, craft, height, unit.controls.gear),
            ..common
        }
    } else if let (Some(state), Some(craft)) = (unit.hover(), &unit.kind.helicopter) {
        let floor = helicopter::floor(frame, craft);
        Cabin {
            drift: state.velocity - floor.frame(state.position),
            indicated: state.indicated_speed(),
            load: state.load,
            gear: state.gear,
            power: state.effort * state.power,
            fuel: state.fuel,
            full: *craft.spec.mass.fuel,
            thirsty: helicopter::is_thirsty(state, craft),
            burns: state.consumption(craft),
            height: helicopter::height(&floor, frame.position, craft),
            dangers: helicopter::dangers(state, craft, &floor, unit.controls.wish.gear),
            ..common
        }
    } else {
        return;
    };
    ink.pose = (frame.position, attitude);
    let mut pane = None;
    for (name, instrument) in &model.instruments {
        let on = surface(instrument, unit, posts);
        match instrument {
            Instrument::HeadUp(_) => {
                glass::draw(ink, &on, &cabin);
                pane = Some(on);
            }
            Instrument::Attitude(_) => dials::attitude(ink, &on, &cabin),
            Instrument::Situation(_) => dials::situation(ink, &on, &cabin),
            Instrument::Threats(_) => dials::threats(ink, &on, &cabin),
            Instrument::Gauge(g) => dials::gauge(ink, &on, g, cabin.value(&g.input)),
            Instrument::Digits(d) => dials::digits(ink, &on, d, cabin.value(&d.input)),
            Instrument::Lamps(l) => dials::lamps(ink, &on, l, &cabin),
            Instrument::Screen(s) => screens::draw(ink, &on, pages.of(name, &s.pages), &cabin),
        }
    }
    glass::beyond(ink, pane.as_ref(), &cabin);
    if cabin.wings.is_none() {
        // The turret of a helicopter follows the eyes of the pilot.
        sight::from_seat(canvas, frame);
        if !vehicle::progress(canvas, frame) && !frame.show.large_map {
            combat::offers(canvas, frame);
        }
    }

    // Without the glass in the picture the most important things stand on the picture itself. A model without a glass shows speed and altitude on its panel.
    let sees = |s: &Surface| frame.lens.inside(attitude * (s.at - cabin.eye).as_dvec3(), 0.0).is_some();
    let first = pane.or_else(|| model.instruments.values().next().map(|i| surface(i, unit, posts)));
    if !first.as_ref().is_some_and(sees) {
        state_line(canvas, &cabin);
    }
    if !pane.as_ref().is_some_and(sees) {
        away(canvas, &cabin);
    }
    // The glass tells by itself that the automatic pilot flies, but not where it lands.
    if let Some(text) = flight::held(frame).filter(|_| pane.is_none() || unit.controls.landing.is_some()) {
        by_itself(canvas, &text, INSIDE);
    }
}

/// Speed, altitude and heading in one line at the lower edge, and whether the automatic pilot flies.
fn state_line(canvas: &mut Canvas, cabin: &Cabin) {
    let auto = if cabin.flies_itself() { "   AUTO" } else { "" };
    let text = format!("{:.0} kt   {:.0} m   {}{auto}", cabin.indicated * flight::KNOTS, cabin.altitude, bearing(cabin.frame.unit.forward()));
    let (at, half) = (Vec2::new(canvas.size.x / 2.0, canvas.size.y - 36.0), width(&text, 18.0) / 2.0);
    canvas.plate(at - Vec2::X * half, at + Vec2::new(half, 20.0), 1.4);
    canvas.text(at, Align::Center, 18.0, GREEN, text);
}

/// Alarms, and arrows toward the target and a missile, for a pilot who does not see them on the glass.
fn away(canvas: &mut Canvas, cabin: &Cabin) {
    let frame = cabin.frame;
    missile_alarm(canvas, frame);
    if let Some(danger) = cabin.dangers.first() {
        canvas.notice(warning_place(canvas), Align::Center, 32.0, super::AMBER, frame.words.danger(*danger));
    }

    // The arrows stay near the edge, so that they do not cover the instruments.
    if let Some(threat) = cabin.threats.iter().find(|t| t.role == RadarRole::Seeker && frame.lens.inside(t.direction, 0.0).is_none()) {
        // The alarm says already what the arrow stands for.
        cue(canvas, frame, threat.direction, frame.beat(RED), String::new(), 0.44);
    }
    if let Some(contact) = target(frame.session, frame.unit) {
        let way = contact.at(frame.session.time()) - frame.lens.eye;
        if frame.lens.inside(way, 0.0).is_none() {
            let text = format!("{} {}", frame.words.class(contact.class), crate::words::distance(way.length()));
            let c = cue(canvas, frame, way, combat::paint(contact, frame.session.time()), text, 0.48);
            canvas.caption(&c.places, c.size, c.color, c.text);
        }
    }
}

/// Pen for a line on an instrument, whose width in metres belongs to a face with a radius of 37 mm and grows with it.
fn pen(on: &Surface, width: f32, color: Color) -> Pen {
    Pen::new(width * on.half.min_element() / 0.037, color)
}

#[cfg(test)]
mod tests {
    use super::*;
    use kazakiri_data::Library;
    use kazakiri_sim::{Kinds, World};

    /// The standard aircraft in the air, with instruments of its own.
    fn equipped(instruments: &str) -> (tempfile::TempDir, World) {
        let model = std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packs/std/models/fighter/model.toml")).unwrap();
        let bare = model.split("[instruments]").next().unwrap();
        let folder = crate::tests::packs(&[
            ("models/seat/model.toml", &format!("{bare}\n[instruments]\n{instruments}")),
            ("units/seat.toml", "extends = 'std:interceptor'\nmodel = 'extra:seat'"),
            ("missions/seat.toml", "extends = 'std:training'\nunits.viper.unit = 'extra:seat'"),
        ]);
        std::fs::copy(folder.path().join("std/models/fighter/fighter.glb"), folder.path().join("extra/models/seat/fighter.glb")).unwrap();
        let library = Library::load(folder.path()).unwrap();
        let kinds = Kinds::new(&library).unwrap();
        let world = World::new(&library, &kinds, &"extra:seat".into(), 1).unwrap();
        (folder, world)
    }

    const SCREENS: &str = "left = { type = 'screen', at = [-0.2, 2.67, 4.4], size = ['0.16m', '0.16m'], pages = ['stores', 'engine'] }
right = { type = 'screen', at = [0.2, 2.67, 4.4], size = ['0.16m', '0.16m'], pages = ['radar', 'map', 'threats'] }
single = { type = 'screen', at = [0, 2.67, 4.4], size = ['0.16m', '0.16m'], pages = ['map'] }";

    #[test]
    fn pages_turn_on_the_screen_before_the_eyes() {
        let (_folder, world) = equipped(SCREENS);
        let unit = world.get(world.player()).unwrap();
        let mut pages = Pages::default();
        let shown = |pages: &Pages| {
            ["left", "right"].map(|name| {
                let Instrument::Screen(s) = &unit.kind.model.as_ref().unwrap().instruments[name] else { panic!() };
                pages.of(name, &s.pages)
            })
        };
        assert_eq!(shown(&pages), [Page::Stores, Page::Radar]);
        let (ahead, right) = (DVec3::new(0.0, -0.1, -1.0), DVec3::new(0.3, -0.3, -1.0));
        pages.turn(unit, ahead);
        assert_eq!(shown(&pages), [Page::Engine, Page::Radar], "both are equally near, so that the first one counts");
        pages.turn(unit, right);
        pages.turn(unit, right);
        assert_eq!(shown(&pages), [Page::Engine, Page::Threats]);
        pages.turn(unit, right);
        pages.turn(unit, ahead);
        assert_eq!(shown(&pages), [Page::Stores, Page::Radar], "the first page follows the last one");
    }
}
