//! Displays over the picture of a mission: the state of the own unit, contacts and weapons, the tactical display, messages and objectives.

mod blows;
mod cockpit;
mod combat;
mod drone;
mod falling;
mod flight;
mod flood;
mod glide;
mod helicopter;
pub mod hits;
mod map;
mod mines;
mod noise;
mod post;
mod radio;
mod scope;
mod shells;
mod ship;
mod shore;
mod sonar;
mod sight;
mod supply;
mod tactical;
mod torpedo;
mod vehicle;
mod warnings;
mod zone;

use crate::atlas::{Atlas, area};
use crate::chart::Chart;
use crate::canvas::{Align, BESIDE, Canvas, Draw, LINE, Lens, lens, rows, width, wrap};
use crate::combat::{Roles, Selection};
use crate::hands::{ANOTHER, Handling, Hands};
use crate::ink::Ink;
use crate::models::Posts;
use crate::pace::Pace;
use crate::place::{Phase, Screen, Stage, Viewpoint};
use crate::session::{Content, Scripted, Session, Tick, begin, boarded};
use crate::settings::{Piloting, Settings};
use crate::view::{Gaze, Subject, View};
use crate::words::{Lesson, Whereabouts, Words, bearing};
use bevy::diagnostic::{DiagnosticsStore, FrameTimeDiagnosticsPlugin};
use bevy::input::common_conditions::input_just_pressed;
use bevy::prelude::*;
use bevy::render::renderer::RenderAdapterInfo;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use kazakiri_data::mission::Mark;
use kazakiri_data::quantity::Point;
use kazakiri_data::unit::Motion;
use kazakiri_sim::event::Status;
use kazakiri_sim::glam::DVec3;
use kazakiri_sim::gunnery::Lay;
use kazakiri_sim::{Kind, Unit, World as Sim};
use kazakiri_terrain::Terrain;
use blows::Blows;
use cockpit::Pages;
use hits::Hits;
use shells::Shells;
use ship::Advice;
use tactical::Coast;
use zone::Zone;

pub use combat::Hindrance;
pub use flight::Danger;
pub use radio::{Radio, Said};
pub use scope::reach;

pub const GREEN: Color = Color::srgb(0.42, 1.0, 0.52);
pub const DIM: Color = Color::srgba(0.42, 1.0, 0.52, 0.65);
pub const AMBER: Color = Color::srgb(1.0, 0.76, 0.26);
pub const RED: Color = Color::srgb(1.0, 0.36, 0.28);
/// Own missiles.
pub const BLUE: Color = Color::srgb(0.50, 0.82, 1.0);
/// Contacts that belong to nobody hostile.
pub const GRAY: Color = Color::srgb(0.80, 0.78, 0.72);
pub const WHITE: Color = Color::srgb(0.93, 0.96, 0.97);

/// Parts of the display that the player switches.
#[derive(Resource, Default)]
pub struct Show {
    pub help: bool,
    /// Frame rate and graphics processor.
    pub details: bool,
    pub large_map: bool,
    /// Time under way until the first help hides by itself; zero when it has done so.
    pub introduction: f64,
    /// Kinds of controls whose help opens by itself when the player meets them.
    pub strange: Vec<Handling>,
}

impl Show {
    /// What a player sees at first.
    pub fn at_first() -> Show {
        Show { strange: vec![Handling::Aircraft, Handling::Drone, Handling::Crew, Handling::Helicopter, Handling::Ship, Handling::Vehicle, Handling::Post], ..default() }
    }

    /// Opens the help of controls that the player has not had before.
    fn introduce(&mut self, handling: Handling) {
        if self.strange.contains(&handling) {
            self.strange.retain(|h| *h != handling);
            (self.help, self.introduction) = (true, 15.0);
        }
    }

    /// Hides the first help after some time under way.
    fn travel(&mut self, seconds: f64) {
        if self.introduction > 0.0 {
            self.introduction -= seconds;
            self.help &= self.introduction > 0.0;
        }
    }
}

/// When the player took the present seat, and whether another one came before.
#[derive(Resource, Default)]
struct Arrival {
    time: f64,
    changed: bool,
}

/// Time in seconds in which the picture opens after a change of the seat, and in which the name of the unit is shown.
const OPENING: f64 = 0.5;
const NAMED: f64 = 4.0;

/// Tells the player why a key does nothing: no other unit is left to take over, nobody is around to be loaded, or an aircraft on the ground should land.
fn answer(keys: Res<ButtonInput<KeyCode>>, session: Res<Session>, words: Res<Words>, mut radio: ResMut<Radio>) {
    if keys.just_pressed(KeyCode::KeyN) && session.seat(1).is_none() {
        radio.note(words.no_seat, session.time());
    }
    let Some(unit) = session.player().filter(|u| u.alive()) else { return };
    if keys.just_pressed(ANOTHER) && unit.kind.def.holds().next().is_some() && session.world.next_passenger(unit.id).is_none() {
        radio.note(words.no_passenger, session.time());
    }
    if keys.just_pressed(KeyCode::KeyL) && Handling::of(&unit.kind).is_in_the_air() && unit.grounded() {
        radio.note(words.already_down, session.time());
    }
}

fn switch(keys: Res<ButtonInput<KeyCode>>, mut show: ResMut<Show>) {
    if keys.just_pressed(KeyCode::KeyH) {
        show.help = !show.help;
        show.introduction = 0.0;
    }
    if keys.just_pressed(KeyCode::F3) {
        show.details = !show.details;
    }
    if keys.just_pressed(KeyCode::Tab) {
        show.large_map = !show.large_map;
    }
}

/// Turns to the next page of the screen that lies nearest to where the pilot looks.
fn turn_page(session: Res<Session>, view: Res<View>, posts: Res<Posts>, mut pages: ResMut<Pages>) {
    if let Some(unit) = session.player().filter(|_| view.has_instruments(&session)) {
        let ahead = session.shown(unit).1.inverse() * view.pose(&session, &posts).forward();
        pages.turn(unit, ahead);
    }
}

/// Saves the picture of the window under the first free number.
fn photograph(mut commands: Commands) {
    let name = (1..).map(|i| format!("screenshot-{i}.png")).find(|n| !std::path::Path::new(n).exists()).unwrap();
    commands.spawn(Screenshot::primary_window()).observe(save_to_disk(name));
}

/// What the displays of one frame are made from.
struct Frame<'a> {
    session: &'a Session,
    content: &'a Content,
    /// Texts of the interface; those of packs come in `language`.
    words: &'a Words,
    language: &'a str,
    lens: Lens,
    unit: &'a Unit,
    /// Shown position of the unit.
    position: DVec3,
    roles: Roles,
    selection: &'a Selection,
    /// Where the selected weapon points.
    lay: Option<Lay>,
    /// Distances from which the selected missile reaches the target.
    zone: &'a Zone,
    show: &'a Show,
    /// Place of the nearest open objective that the unit can reach, and those of all others.
    goal: Option<Goal>,
    others: Vec<Goal>,
    hands: &'a Hands,
    handling: Handling,
    piloting: Piloting,
    view: &'a View,
    /// Place in the middle of a free view.
    gaze: DVec3,
    hits: &'a Hits,
    blows: &'a Blows,
    advice: &'a Advice,
    atlas: &'a Atlas,
    chart: &'a Chart,
    shells: &'a Shells,
}

impl Frame<'_> {
    /// Direction in the middle of the picture.
    fn forward(&self) -> DVec3 {
        self.lens.forward()
    }

    /// Color of an alarm, whose strength beats but which never disappears.
    fn beat(&self, color: Color) -> Color {
        let strong = ((self.session.time() * 5.0) as u64).is_multiple_of(2);
        if strong { color } else { color.with_alpha(color.alpha() * 0.7) }
    }
}

/// Place of an open objective.
struct Goal {
    text: String,
    at: DVec3,
    /// Radius of its area, unless it is a mere place.
    radius: Option<f64>,
}

/// Places of the open objectives in the order of the mission.
fn goals(world: &Sim, language: &str) -> Vec<Goal> {
    let progress = world.mission();
    let mission = &progress.mission;
    let open = mission.objectives.values().zip(&progress.objectives).filter(|(_, status)| **status == Status::Open);
    open.filter_map(|(o, _)| {
        let (place, radius): (Point, Option<f64>) = match o.mark.as_ref()? {
            Mark::Zone(name) => mission.zones.get(name).map(|z| (z.at, Some(*z.radius)))?,
            Mark::At(place) => (*place, None),
        };
        let (x, z) = place.xz();
        Some(Goal { text: o.text.get(language).to_string(), at: DVec3::new(x, world.terrain.surface(x, z), z), radius })
    })
    .collect()
}

/// Whether a unit gets to the border between land and water: an aircraft, a vehicle that swims, a landing ship or a hovercraft.
fn goes_anywhere(kind: &Kind) -> bool {
    match &kind.def.motion {
        Motion::Ship(s) => s.beaching.is_some() || s.cushion.is_some(),
        Motion::Vehicle(v) => v.swims.is_some(),
        _ => true,
    }
}

/// Takes out the nearest place that a kind of unit can reach: water for ships, land for vehicles, and any for those that go anywhere.
fn nearest(goals: &mut Vec<Goal>, (handling, anywhere): (Handling, bool), from: DVec3, terrain: &Terrain) -> Option<Goal> {
    let suits = |g: &Goal| match handling {
        _ if anywhere => true,
        Handling::Aircraft | Handling::Drone | Handling::Crew | Handling::Helicopter => true,
        Handling::Ship => terrain.ground(g.at.x, g.at.z) < 0.0,
        Handling::Vehicle => terrain.ground(g.at.x, g.at.z) >= 0.0,
        // A post goes nowhere, and only looks out for the nearest place.
        Handling::Post => true,
    };
    let far = |i: &usize| (goals[*i].at - from).with_y(0.0).length();
    let first = (0..goals.len()).filter(|i| suits(&goals[*i])).min_by(|a, b| far(a).total_cmp(&far(b)))?;
    Some(goals.remove(first))
}

pub struct HudPlugin;

impl Plugin for HudPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(FrameTimeDiagnosticsPlugin::default())
            .init_resource::<Show>()
            .init_resource::<Radio>()
            .init_resource::<Coast>()
            .init_resource::<Arrival>()
            .init_resource::<Hits>()
            .init_resource::<Blows>()
            .init_resource::<Advice>()
            .init_resource::<Shells>()
            .init_resource::<Pages>()
            .init_resource::<Zone>()
            .add_systems(OnEnter(Screen::Mission), (|mut radio: ResMut<Radio>, mut hits: ResMut<Hits>, mut blows: ResMut<Blows>, mut advice: ResMut<Advice>, mut shells: ResMut<Shells>| (*radio, *hits, *blows, *advice, *shells) = default(), (tactical::survey, arrive).run_if(resource_exists::<Session>)).after(begin))
            .add_systems(Tick, |session: Res<Session>, mut hits: ResMut<Hits>, mut blows: ResMut<Blows>, mut advice: ResMut<Advice>, mut shells: ResMut<Shells>| {
                hits.watch(&session);
                blows.watch(&session);
                advice.watch(&session);
                shells.watch(&session);
            })
            .add_systems(Tick, |session: Res<Session>, settings: Res<Settings>, words: Res<Words>, content: Res<Content>, mut radio: ResMut<Radio>| radio.listen(&session, &content, &settings.language, &words))
            .add_systems(Tick, arrive.run_if(boarded))
            .add_systems(Tick, |session: Res<Session>, mut show: ResMut<Show>| {
                // An aircraft on the ground is not under way yet.
                if session.player().is_some_and(|u| !u.grounded()) {
                    show.travel(session.elapsed);
                }
            })
            .add_systems(Update, (switch, answer, turn_page.run_if(input_just_pressed(KeyCode::KeyM))).chain().in_set(Stage::Input).run_if(not(resource_exists::<Scripted>)))
            .add_systems(Update, photograph.run_if(input_just_pressed(KeyCode::F12).and_then(not(resource_exists::<Scripted>))))
            .add_systems(Update, (zone::measure, draw).chain().in_set(Draw).run_if(not(in_state(Phase::Loading))));
    }
}

/// Takes note of a new seat.
fn arrive(session: Res<Session>, mut arrival: ResMut<Arrival>, mut show: ResMut<Show>, mut pages: ResMut<Pages>) {
    *arrival = Arrival { time: session.time(), changed: session.time() > 0.0 };
    *pages = Pages::default();
    if let Some(unit) = session.player() {
        show.introduce(Handling::of(&unit.kind));
    }
}

fn draw(
    (session, content, words, settings): (Res<Session>, Res<Content>, Res<Words>, Res<Settings>), (hands, selection, show, view, gaze): (Res<Hands>, Res<Selection>, Res<Show>, Res<View>, Res<Gaze>),
    (radio, hits, mut coast, phase, arrival, pace): (Res<Radio>, Res<Hits>, ResMut<Coast>, Res<State<Phase>>, Res<Arrival>, Res<Pace>), (viewpoint, camera): (Res<Viewpoint>, Single<(&Transform, &Projection), With<Camera3d>>), diagnostics: Res<DiagnosticsStore>, adapter: Option<Res<RenderAdapterInfo>>,
    (pages, posts, blows, advice, atlas, chart, shells, zone): (Res<Pages>, Res<Posts>, Res<Blows>, Res<Advice>, Res<Atlas>, Res<Chart>, Res<Shells>, Res<Zone>), (mut canvas, mut ink): (ResMut<Canvas>, ResMut<Ink>),
) {
    let canvas = &mut *canvas;
    let instruments = view.has_instruments(&session);
    let language = settings.language.as_str();
    let size = canvas.size;
    if show.details {
        details(canvas, &diagnostics, adapter.as_deref());
    }
    // The displays belong to the seat of the player.
    if view.subject != Subject::Player {
        return;
    }
    let since = session.time() - arrival.time;
    if arrival.changed && since < OPENING {
        canvas.panel(Vec2::ZERO, size, Color::srgba(0.0, 0.02, 0.03, 1.0 - (since / OPENING) as f32));
    }
    // The large map takes its part of the picture from everything else.
    let map = (show.large_map && session.player().is_some_and(|u| u.alive())).then(|| area(size, hands.handling));
    if let Some(map) = map {
        canvas.cover(map);
    }
    // Ships, vehicles and helicopters have a compass beside the messages, and a cockpit has its glass there.
    let room = match (map, hands.handling) {
        (Some(map), Handling::Drone | Handling::Crew | Handling::Helicopter) if !instruments => sight::compass_edge(canvas).min(map.min.x - 12.0),
        (Some(map), _) => map.min.x - 12.0,
        _ if instruments => size.x / 2.0 - 160.0,
        (None, Handling::Aircraft) => f32::INFINITY,
        (None, _) => sight::compass_edge(canvas),
    };
    let mut top = 40.0;
    // At the panel, the first help would lie on the instruments.
    if show.help && !(instruments && view.at_panel && show.introduction > 0.0) {
        let unit = session.player();
        let speed = unit.and_then(|u| u.flight().zip(u.kind.aircraft.as_ref())).map(|(state, craft)| craft.approach_speed(state.mass(craft)) * flight::KNOTS);
        let roles = unit.map(|u| Roles::of(&u.kind, &content.kinds)).unwrap_or_default();
        let equipped = unit.and_then(|u| u.kind.model.as_ref()).is_some_and(|m| !m.instruments.is_empty());
        let lesson = match hands.handling {
            Handling::Aircraft => Lesson::Aircraft { place: unit.map_or(Whereabouts::Ground, whereabouts), speed },
            Handling::Drone => Lesson::Drone { piloting: settings.helicopter },
            Handling::Crew => Lesson::Crew,
            Handling::Helicopter => Lesson::Helicopter { piloting: settings.helicopter, retracts: unit.and_then(|u| u.kind.helicopter.as_ref()).is_some_and(|h| h.spec.gear.is_some()) },
            Handling::Ship if unit.is_some_and(|u| u.dive().is_some()) => Lesson::Submarine,
            Handling::Ship => Lesson::Ship,
            Handling::Vehicle => Lesson::Vehicle,
            Handling::Post => Lesson::Post,
        };
        let end = help(canvas, &words.help(lesson, roles.keys(), equipped), instruments);
        if instruments {
            top = end + 20.0;
        }
    }
    // A cockpit has no numbers on the left.
    let bottom = if instruments { f32::INFINITY } else { numbers_top(canvas, hands.handling, &show) };
    radio.draw(canvas, session.time(), room, [top, bottom]);
    // The map names the objectives at their places.
    if map.is_none() {
        objectives(canvas, &session, language, &words);
    }
    // The panel with the result says the same.
    let playing = *phase != Phase::Result;
    if let Some(success) = session.world.mission().outcome.filter(|_| playing) {
        canvas.notice(Vec2::new(size.x / 2.0, size.y * 0.15), Align::Center, 34.0, if success { GREEN } else { RED }, if success { words.success } else { words.failure });
    }
    if pace.rate > 1 {
        let text = format!("{} {}x", words.time, pace.rate);
        let half = width(&text, 18.0) / 2.0;
        let at = canvas.beside(Vec2::new(size.x / 2.0, if hands.handling == Handling::Aircraft { 54.0 } else { 88.0 }), half);
        canvas.plate(at - Vec2::X * half, at + Vec2::new(half, 18.0), 1.0);
        canvas.text(at, Align::Center, 18.0, AMBER, text);
    }
    let Some(unit) = session.player().filter(|u| u.alive()) else {
        if playing {
            let at = Vec2::new(size.x / 2.0, size.y * 0.25);
            canvas.notice(at, Align::Center, 32.0, AMBER, words.lost(hands.handling));
            if session.seat(1).is_some() {
                canvas.notice(at + Vec2::Y * 44.0, Align::Center, 20.0, WHITE, words.next_unit);
            }
        }
        return;
    };
    let (position, handling) = (session.shown(unit).0, Handling::of(&unit.kind));
    let roles = Roles::of(&unit.kind, &content.kinds);
    let mut others = goals(&session.world, language);
    let frame = Frame {
        lens: lens(canvas, &viewpoint, *camera),
        position,
        lay: selection.component(&roles).and_then(|w| session.world.lay(unit.id, w)),
        zone: &zone,
        roles,
        goal: nearest(&mut others, (handling, goes_anywhere(&unit.kind)), position, &session.world.terrain),
        others,
        session: &session,
        content: &content,
        words: &words,
        language,
        unit,
        selection: &selection,
        show: &show,
        handling,
        piloting: handling.piloting(settings.helicopter),
        hands: &hands,
        view: &view,
        gaze: gaze.0,
        hits: &hits,
        blows: &blows,
        advice: &advice,
        atlas: &atlas,
        chart: &chart,
        shells: &shells,
    };
    blows::draw(canvas, &frame, instruments);
    if instruments {
        cockpit::draw(canvas, &mut ink, &frame, &mut coast, &pages, &posts);
        if show.large_map {
            map::draw(canvas, &frame, &mut coast);
        }
        return;
    }
    // Warnings only make room for what always stands at the same place, so that they come before everything that moves.
    let end = warnings::draw(canvas, warnings::OUTSIDE, warnings::all(&frame, false));
    if since < NAMED {
        let color = |c: Color| c.with_alpha(((NAMED - since) as f32).min(1.0));
        let at = Vec2::new(size.x / 2.0, (size.y * 0.33).max(end));
        let (name, kind) = (unit.label.get(language), unit.kind.def.name.get(language));
        canvas.notice(at, Align::Center, 26.0, color(WHITE), name);
        if kind != name {
            canvas.notice(at + Vec2::Y * 32.0, Align::Center, 15.0, color(GRAY), kind);
        }
    }
    match frame.handling {
        Handling::Aircraft => flight::draw(canvas, &frame),
        Handling::Drone | Handling::Crew => drone::draw(canvas, &frame),
        Handling::Helicopter => helicopter::draw(canvas, &frame),
        Handling::Ship => {
            ship::draw(canvas, &frame);
            flood::draw(canvas, &frame);
        }
        Handling::Vehicle => vehicle::draw(canvas, &frame),
        Handling::Post => post::draw(canvas, &frame),
    }
    if !show.large_map {
        tactical::draw(canvas, &frame, &mut coast);
    }
    // Captions of moving things come last and take the room that everything else leaves.
    combat::draw(canvas, &frame);
    if show.large_map {
        map::draw(canvas, &frame, &mut coast);
    }
}

/// Strength of the background of small scales and texts that lie over bright foam.
const DENSE: f32 = 1.25;

/// Room above the speed of a ship or a vehicle for its heading.
const HEADING: f32 = 22.0;

/// Upper edge of the speed on the left, above which the messages stand.
fn numbers_top(canvas: &Canvas, handling: Handling, show: &Show) -> f32 {
    match handling {
        Handling::Aircraft => flight::columns(canvas, show)[0].y,
        Handling::Drone | Handling::Crew => drone::numbers_end(canvas).y - drone::NUMBERS.y,
        Handling::Helicopter => helicopter::numbers_end(canvas).y - helicopter::NUMBERS.y,
        Handling::Ship | Handling::Vehicle | Handling::Post => left_column(canvas).y - HEADING,
    }
}

/// Speed of a ship or a vehicle with the heading of its hull.
fn speed(canvas: &mut Canvas, frame: &Frame, speed: String) {
    let Vec2 { x: left, y: top } = left_column(canvas);
    canvas.plate(Vec2::new(left - 100.0, top - HEADING), Vec2::new(left, top + 54.0), DENSE);
    canvas.text(Vec2::new(left, top - HEADING), Align::Right, 14.0, DIM, frame.words.speed);
    canvas.text(Vec2::new(left, top), Align::Right, 26.0, GREEN, speed);
    canvas.text(Vec2::new(left, top + 35.0), Align::Right, 17.0, GREEN, format!("{} {}", frame.words.heading, bearing(frame.unit.forward())));
}

/// Upper left corner of the state of the own unit.
fn status_corner(canvas: &Canvas) -> Vec2 {
    Vec2::new(20.0, canvas.size.y - 108.0)
}

/// Health of the own unit as a share, with a bar.
fn condition(canvas: &mut Canvas, frame: &Frame, at: Vec2) {
    let share = (frame.unit.health / frame.unit.kind.def.health).clamp(0.0, 1.0) as f32;
    let color = match share {
        s if s > 0.6 => GREEN,
        s if s > 0.3 => AMBER,
        _ => RED,
    };
    canvas.text(at, Align::Left, 14.0, DIM, frame.words.hull(frame.handling));
    // A damaged unit never seems whole, and one that still lives never seems lost.
    let percent = (share * 100.0).floor().max(1.0);
    canvas.text(at + Vec2::new(78.0, -3.0), Align::Left, 18.0, color, format!("{percent:.0} %"));
    let bar = at + Vec2::new(0.0, 18.0);
    canvas.line(bar, bar + Vec2::X * 176.0, 1.4, DIM.with_alpha(0.3));
    canvas.line(bar, bar + Vec2::X * 176.0 * share, 2.4, color);
}

/// Named values of an aircraft above its condition at the lower left.
fn state_rows(canvas: &mut Canvas, frame: &Frame, rows: &[(&str, (String, Color))]) {
    let (across, row) = (176.0, 22.0);
    let corner = status_corner(canvas) + Vec2::Y * 79.0;
    let top = corner.y - 8.0 - rows.len() as f32 * row;
    canvas.plate(Vec2::new(corner.x, top), corner + Vec2::new(across, 19.0), DENSE);
    for (i, (name, (value, color))) in rows.iter().enumerate() {
        let y = top + i as f32 * row;
        canvas.text(Vec2::new(corner.x, y + 1.0), Align::Left, 14.0, DIM, *name);
        canvas.text(Vec2::new(corner.x + across, y), Align::Right, 16.0, *color, value.clone());
    }
    condition(canvas, frame, corner);
}

/// Shares of the height of the picture at which it stands what an aircraft does by itself: below the aircraft in the view from outside, and above the panel in the cockpit.
const OUTSIDE: f32 = 0.63;
const INSIDE: f32 = 0.17;

/// Tells what an aircraft goes on doing while no key is held, at a share of the height of the picture. Its parts stand below each other where the help or the large map leave too little room, and it moves aside for both.
fn by_itself(canvas: &mut Canvas, text: &str, share: f32) {
    let (size, top) = (18.0, canvas.size.y * share);
    let [left, right] = canvas.free_between(top - 5.0, top + 3.0 * size * LINE).map(|x| x.clamp(0.0, canvas.size.x));
    let widest = right - left - 4.0 * BESIDE;
    let text = if width(text, size) > widest { wrap(&text.replace("   ", "\n"), size, widest) } else { text.to_string() };
    let half = text.lines().map(|l| width(l, size)).fold(0.0, f32::max) / 2.0;
    let room = half + 2.0 * BESIDE;
    let at = Vec2::new((canvas.size.x / 2.0).max(left + room).min(right - room), top);
    canvas.plate(at - Vec2::X * half, at + Vec2::new(half, size * (1.0 + (rows(&text) - 1.0) * LINE)), 1.0);
    canvas.text(at, Align::Center, size, AMBER, text);
}

/// Upper left corner of the column with the state of the turret and the target, which stands beside the large map while that is open.
fn right_column(canvas: &Canvas, handling: Handling, show: &Show) -> Vec2 {
    Vec2::new(beside_map(canvas, handling, show, 345.0, 160.0), canvas.size.y * 0.42)
}

/// Horizontal place at a distance from the middle of the picture, or farther to the left where something of a width still fits beside the large map.
fn beside_map(canvas: &Canvas, handling: Handling, show: &Show, from_middle: f32, width: f32) -> f32 {
    let usual = canvas.size.x / 2.0 + from_middle;
    if show.large_map { usual.min(area(canvas.size, handling).min.x - width) } else { usual }
}

/// Upper end of the speed and of everything below it on the left.
fn left_column(canvas: &Canvas) -> Vec2 {
    Vec2::new(canvas.size.x / 2.0 - 345.0, canvas.size.y * 0.42)
}

/// Widest line of an objective, which leaves the heading in the middle free.
const WIDEST: f32 = 420.0;

fn objectives(canvas: &mut Canvas, session: &Session, language: &str, words: &Words) {
    let progress = session.world.mission();
    let open: Vec<_> = progress.mission.objectives.values().zip(&progress.objectives).filter(|(_, s)| **s == Status::Open).map(|(o, _)| o).collect();
    if open.is_empty() {
        return;
    }
    let size = 16.0;
    let texts: Vec<String> = open.iter().map(|o| if o.required { o.text.get(language).to_string() } else { format!("{} ({})", o.text.get(language), words.optional) }).map(|t| wrap(&t, size, WIDEST)).collect();
    let widest = texts.iter().flat_map(|t| t.lines()).map(|l| width(l, size)).fold(width(words.objectives, 14.0), f32::max);
    let height = 21.0 + texts.iter().map(|t| rows(t) * size * LINE + 3.0).sum::<f32>();
    let corner = Vec2::new(canvas.size.x - 20.0 - widest, 18.0);
    canvas.plate(corner, corner + Vec2::new(widest, height - 3.0), 1.0);
    canvas.text(corner, Align::Left, 14.0, AMBER, words.objectives);
    let mut y = corner.y + 21.0;
    for text in texts {
        let high = rows(&text) * size * LINE + 3.0;
        canvas.text(Vec2::new(corner.x, y), Align::Left, size, WHITE, text);
        y += high;
    }
}

fn whereabouts(unit: &Unit) -> Whereabouts {
    match unit {
        u if u.flies() => Whereabouts::Air,
        u if u.lashed().is_some() => Whereabouts::Deck,
        _ => Whereabouts::Ground,
    }
}

/// Meaning of the keys, between the speed and the state of the unit, or in a cockpit beside the glass and above the instruments. Gives its lower edge.
fn help(canvas: &mut Canvas, text: &str, in_cockpit: bool) -> f32 {
    let size = 13.0;
    let room = Vec2::new(text.lines().map(|l| width(l, size)).fold(0.0, f32::max), rows(text) * size * LINE);
    let corner = Vec2::new(18.0, if in_cockpit { 46.0 } else { canvas.size.y - 124.0 - room.y });
    let (a, b) = (corner - Vec2::new(10.0, 6.0), corner + room + Vec2::new(10.0, 6.0));
    canvas.panel(a, b, Color::srgba(0.02, 0.05, 0.08, 0.72));
    canvas.explain(Rect::from_corners(a, b));
    canvas.text(corner, Align::Left, size, WHITE, text);
    b.y
}

fn details(canvas: &mut Canvas, diagnostics: &DiagnosticsStore, adapter: Option<&RenderAdapterInfo>) {
    let read = |path| diagnostics.get(path).and_then(|d| d.smoothed()).unwrap_or(0.0);
    let text = format!("{:.0} fps  {:.2} ms  {}", read(&FrameTimeDiagnosticsPlugin::FPS), read(&FrameTimeDiagnosticsPlugin::FRAME_TIME), adapter.map_or("", |a| a.name.as_str()));
    canvas.text(Vec2::new(18.0, 14.0), Align::Left, 14.0, GREEN, text);
}

/// Caption that waits until all symbols are drawn.
struct Caption {
    /// Possible places, the best one first.
    places: Vec<(Vec2, Align)>,
    size: f32,
    color: Color,
    text: String,
}

/// Arrow that points to something outside of the view, at a distance from the middle in shares of the height.
fn cue(canvas: &mut Canvas, frame: &Frame, direction: DVec3, color: Color, text: String, reach: f32) -> Caption {
    let toward = frame.lens.toward(direction);
    let side = toward.perp();
    let tip = canvas.size / 2.0 + toward * canvas.size.y * reach;
    canvas.fill(&[tip, tip - toward * 20.0 + side * 10.0, tip - toward * 20.0 - side * 10.0], color);
    let middle = tip - toward * 10.0;
    canvas.reserve(middle - 9.0, middle + 9.0);
    let size = 15.0;
    // The label is wider than high, so it needs more room beside the arrow than above or below it.
    let beside = |d: Vec2| (middle + d * (18.0 + d.x.abs() * width(&text, size) / 2.0 + d.y.abs() * 9.0) - Vec2::Y * 9.0, Align::Center);
    let places = [-toward, side, -side, toward].map(beside).to_vec();
    Caption { places, size, color, text }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::words::SPECIAL_KEYS;

    #[test]
    fn help_leaves_the_state_of_the_unit_visible() {
        for size in [Vec2::new(1477.0, 831.0), Vec2::new(1506.0, 847.0), Vec2::new(1130.0, 850.0)] {
            let helicopter = |piloting| Lesson::Helicopter { piloting, retracts: true };
            let aircraft = |place| Lesson::Aircraft { place, speed: Some(140.0) };
            let lessons = [aircraft(Whereabouts::Ground), aircraft(Whereabouts::Deck), aircraft(Whereabouts::Air), helicopter(Piloting::Keys), helicopter(Piloting::Stick), Lesson::Drone { piloting: Piloting::Keys }, Lesson::Drone { piloting: Piloting::Stick }, Lesson::Crew, Lesson::Ship, Lesson::Submarine, Lesson::Vehicle, Lesson::Post];
            for (language, lesson) in ["ja", "en"].into_iter().flat_map(|l| lessons.map(|lesson| (l, lesson))) {
                let mut canvas = Canvas::default();
                canvas.size = size;
                // Aircraft and drones do not load with keys, only vehicles set up, only submarines have masts, and only they and ships have sonars.
                let mut systems = [true; SPECIAL_KEYS];
                systems[0] = matches!(lesson, Lesson::Helicopter { .. } | Lesson::Ship | Lesson::Vehicle);
                systems[1] = matches!(lesson, Lesson::Vehicle);
                systems[5] = matches!(lesson, Lesson::Submarine);
                systems[6..].fill(matches!(lesson, Lesson::Ship | Lesson::Submarine));
                help(&mut canvas, &Words::of(language).help(lesson, systems, true), false);
                let speed = match lesson {
                    Lesson::Aircraft { .. } => flight::columns(&canvas, &Show { help: true, ..default() })[0] + Vec2::Y * 97.0,
                    Lesson::Helicopter { .. } => helicopter::numbers_end(&canvas),
                    Lesson::Drone { .. } | Lesson::Crew => drone::numbers_end(&canvas),
                    _ => left_column(&canvas) + Vec2::Y * 100.0,
                };
                assert!(!canvas.is_taken(Rect::from_corners(Vec2::new(0.0, 60.0), speed)), "the speed at {size}");
                assert!(!canvas.is_taken(Rect::from_corners(status_corner(&canvas) - Vec2::new(8.0, 9.0), canvas.size)), "the state of the unit at {size}");
            }
        }
    }

    #[test]
    fn help_in_a_cockpit_leaves_the_glass_and_the_panel_visible() {
        for size in [Vec2::new(1477.0, 831.0), Vec2::new(1130.0, 850.0)] {
            let helicopter = |piloting| Lesson::Helicopter { piloting, retracts: true };
            let aircraft = |place| Lesson::Aircraft { place, speed: Some(140.0) };
            let lessons = [aircraft(Whereabouts::Ground), aircraft(Whereabouts::Deck), aircraft(Whereabouts::Air), helicopter(Piloting::Keys), helicopter(Piloting::Stick), Lesson::Crew];
            for (language, lesson) in ["ja", "en"].into_iter().flat_map(|l| lessons.map(|lesson| (l, lesson))) {
                let mut canvas = Canvas::default();
                canvas.size = size;
                // Only helicopters load, and nothing that flies sets up or has masts or sonars.
                let mut systems = [true; SPECIAL_KEYS];
                (systems[0], systems[1]) = (matches!(lesson, Lesson::Helicopter { .. }), false);
                systems[5..].fill(false);
                let end = help(&mut canvas, &Words::of(language).help(lesson, systems, true), true);
                assert!(end < size.y * 0.42, "the help ends at {end} of {}", size.y);
                assert!(!canvas.is_taken(Rect::from_corners(Vec2::new(0.0, end), size)), "the panel at {size}");
                assert!(!canvas.is_taken(Rect::from_corners(Vec2::new(size.x / 2.0 - 160.0, 0.0), size)), "the glass at {size}");
            }
        }
    }

    #[test]
    fn the_main_objective_is_the_nearest_that_the_unit_can_reach() {
        let session = crate::session::tests::afloat();
        let terrain = &session.world.terrain;
        let places = [("sea", DVec3::new(-30_000.0, 0.0, 30_000.0)), ("land", DVec3::new(60.0, 0.0, -300.0)), ("far sea", DVec3::new(-45_000.0, 0.0, 45_000.0))];
        assert!(terrain.ground(places[0].1.x, places[0].1.z) < 0.0 && terrain.ground(places[1].1.x, places[1].1.z) > 0.0);
        let main = |handling, count: usize, from| {
            let mut goals: Vec<Goal> = places.iter().rev().take(count).map(|(text, at)| Goal { text: text.to_string(), at: *at, radius: None }).collect();
            let first = nearest(&mut goals, (handling, false), from, terrain).map(|g| g.text);
            (first, goals.len())
        };
        let swimmer = nearest(&mut vec![Goal { text: "sea".into(), at: places[0].1, radius: None }], (Handling::Vehicle, true), DVec3::ZERO, terrain);
        assert_eq!(swimmer.map(|g| g.text), Some("sea".into()));
        let ashore = DVec3::new(0.0, 20.0, 0.0);
        assert_eq!(main(Handling::Ship, 3, ashore), (Some("sea".into()), 2));
        assert_eq!(main(Handling::Vehicle, 3, ashore), (Some("land".into()), 2));
        assert_eq!(main(Handling::Aircraft, 3, ashore), (Some("land".into()), 2));
        assert_eq!(main(Handling::Aircraft, 3, DVec3::new(-44_000.0, 900.0, 40_000.0)), (Some("far sea".into()), 2));
        assert_eq!(main(Handling::Vehicle, 1, ashore), (None, 1), "a tank is not led out to sea");
    }

    #[test]
    fn strange_controls_are_explained_once() {
        let mut show = Show::at_first();
        for (handling, opens) in [(Handling::Ship, true), (Handling::Ship, false), (Handling::Vehicle, true), (Handling::Aircraft, true), (Handling::Vehicle, false)] {
            show.introduce(handling);
            assert_eq!(show.help, opens, "{handling:?}");
            show.travel(14.0);
            assert_eq!(show.help, opens);
            show.travel(2.0);
            assert!(!show.help);
        }
        let mut scripted = Show::default();
        scripted.introduce(Handling::Ship);
        assert!(!scripted.help);
    }
}
