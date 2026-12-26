//! Displays over the picture of a mission: flight data, contacts and weapons, the tactical display, messages and objectives.

mod combat;
mod flight;
mod radio;
mod tactical;

use crate::canvas::{Align, Canvas, Draw, Lens, lens, width};
use crate::combat::{Roles, Selection};
use crate::pilot::Hands;
use crate::place::{Phase, Screen, Stage, Viewpoint};
use crate::session::{Content, Scripted, Session, Tick, begin};
use crate::settings::Settings;
use crate::view::{Subject, View};
use crate::words::{Words, distance};
use bevy::diagnostic::{DiagnosticsStore, FrameTimeDiagnosticsPlugin};
use bevy::input::common_conditions::input_just_pressed;
use bevy::prelude::*;
use bevy::render::renderer::RenderAdapterInfo;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use kazakiri_data::mission::Mark;
use kazakiri_data::quantity::Point;
use kazakiri_sim::event::Status;
use kazakiri_sim::glam::DVec3;
use kazakiri_sim::{Unit, World as Sim};
use radio::Radio;
use tactical::Coast;

pub const GREEN: Color = Color::srgb(0.42, 1.0, 0.52);
pub const DIM: Color = Color::srgba(0.42, 1.0, 0.52, 0.65);
pub const AMBER: Color = Color::srgb(1.0, 0.76, 0.26);
pub const RED: Color = Color::srgb(1.0, 0.36, 0.28);
pub const BLUE: Color = Color::srgb(0.50, 0.82, 1.0);
pub const WHITE: Color = Color::srgb(0.93, 0.96, 0.97);

/// Parts of the display that the player switches.
#[derive(Resource, Default)]
pub struct Show {
    pub help: bool,
    /// Frame rate and graphics processor.
    pub details: bool,
    pub large_map: bool,
    /// Time in the air until the first help hides by itself; zero when it has done so.
    pub introduction: f64,
}

impl Show {
    /// What a player sees at first.
    pub fn at_first() -> Show {
        Show { help: true, introduction: 15.0, ..default() }
    }

    /// Hides the first help after some time in the air.
    fn fly(&mut self, seconds: f64) {
        if self.introduction > 0.0 {
            self.introduction -= seconds;
            self.help &= self.introduction > 0.0;
        }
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
    show: &'a Show,
    goal: Option<Goal>,
}

impl Frame<'_> {
    /// Common beat of everything that blinks.
    fn blink(&self) -> bool {
        ((self.session.time() * 5.0) as u64).is_multiple_of(2)
    }
}

/// Place of the current objective.
struct Goal {
    text: String,
    at: DVec3,
}

/// The first open objective with a place.
fn goal(world: &Sim, language: &str) -> Option<Goal> {
    let progress = world.mission();
    let mission = &progress.mission;
    mission.objectives.values().zip(&progress.objectives).filter(|(_, status)| **status == Status::Open).find_map(|(o, _)| {
        let place: Point = match o.mark.as_ref()? {
            Mark::Zone(name) => mission.zones.get(name)?.at,
            Mark::At(place) => *place,
        };
        let (x, z) = place.xz();
        Some(Goal { text: o.text.get(language).to_string(), at: DVec3::new(x, world.terrain.surface(x, z), z) })
    })
}

pub struct HudPlugin;

impl Plugin for HudPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(FrameTimeDiagnosticsPlugin::default())
            .init_resource::<Show>()
            .init_resource::<Radio>()
            .init_resource::<Coast>()
            .add_systems(OnEnter(Screen::Mission), (|mut radio: ResMut<Radio>| *radio = Radio::default(), tactical::survey.run_if(resource_exists::<Session>)).after(begin))
            .add_systems(Tick, |session: Res<Session>, settings: Res<Settings>, words: Res<Words>, content: Res<Content>, mut radio: ResMut<Radio>| radio.listen(&session, &content, &settings.language, &words))
            .add_systems(Tick, |session: Res<Session>, mut show: ResMut<Show>| {
                if session.player().and_then(|u| u.flight()).is_some_and(|s| !s.on_wheels) {
                    show.fly(session.elapsed);
                }
            })
            .add_systems(Update, switch.in_set(Stage::Input).run_if(not(resource_exists::<Scripted>)))
            .add_systems(Update, photograph.run_if(input_just_pressed(KeyCode::F12).and_then(not(resource_exists::<Scripted>))))
            .add_systems(Update, draw.in_set(Draw).run_if(not(in_state(Phase::Loading))));
    }
}

fn draw(
    (session, content, words, settings): (Res<Session>, Res<Content>, Res<Words>, Res<Settings>), (hands, selection, show, view): (Res<Hands>, Res<Selection>, Res<Show>, Res<View>), (radio, coast, phase): (Res<Radio>, Res<Coast>, Res<State<Phase>>),
    (viewpoint, camera): (Res<Viewpoint>, Single<(&Transform, &Projection), With<Camera3d>>), diagnostics: Res<DiagnosticsStore>, adapter: Option<Res<RenderAdapterInfo>>, mut canvas: ResMut<Canvas>,
) {
    let canvas = &mut *canvas;
    let language = settings.language.as_str();
    let size = canvas.size;
    if show.details {
        details(canvas, &diagnostics, adapter.as_deref());
    }
    // The displays belong to the seat of the player.
    if view.subject != Subject::Player {
        return;
    }
    radio.draw(canvas, session.time());
    objectives(canvas, &session, language, &words);
    // The panel with the result says the same.
    let playing = *phase != Phase::Result;
    if let Some(success) = session.world.mission().outcome.filter(|_| playing) {
        canvas.text(Vec2::new(size.x / 2.0, size.y * 0.15), Align::Center, 34.0, if success { GREEN } else { RED }, if success { words.success } else { words.failure });
    }
    if show.help {
        help(canvas, &words);
    }
    let Some(unit) = session.player().filter(|u| u.alive()) else {
        if playing {
            canvas.text(Vec2::new(size.x / 2.0, size.y * 0.25), Align::Center, 32.0, AMBER, words.lost);
        }
        return;
    };
    let frame = Frame {
        lens: lens(canvas, &viewpoint, *camera),
        position: session.shown(unit).0,
        roles: Roles::of(&unit.kind),
        goal: goal(&session.world, language),
        session: &session,
        content: &content,
        words: &words,
        language,
        unit,
        selection: &selection,
        show: &show,
    };
    combat::draw(canvas, &frame);
    flight::draw(canvas, &frame, &hands);
    tactical::draw(canvas, &frame, &coast);
}

/// Upper left corner of the column with the altitude and the target. It makes room for the large tactical display.
fn right_column(canvas: &Canvas, show: &Show) -> Vec2 {
    Vec2::new(canvas.size.x / 2.0 + 345.0, if show.large_map { 122.0 } else { canvas.size.y * 0.42 })
}

/// Areas of the speed, and of the altitude with the target below it.
fn readouts(canvas: &Canvas, show: &Show) -> [Rect; 2] {
    let (left, right) = (Vec2::new(canvas.size.x / 2.0 - 345.0, canvas.size.y * 0.42), right_column(canvas, show));
    [Rect::from_corners(left - Vec2::new(102.0, 27.0), left + Vec2::new(8.0, 100.0)), Rect::from_corners(right - Vec2::new(8.0, 27.0), right + Vec2::new(150.0, 199.0))]
}

/// Whether a centered text would lie over the flight data.
fn covers(canvas: &Canvas, show: &Show, at: Vec2, size: f32, text: &str) -> bool {
    let widest = text.lines().map(|l| width(l, size)).fold(0.0, f32::max);
    let area = Rect::from_corners(at - Vec2::X * widest / 2.0, at + Vec2::new(widest / 2.0, size * 1.2 * text.lines().count() as f32));
    readouts(canvas, show).iter().any(|r| !r.intersect(area).is_empty())
}

/// Text centered at a symbol that moves over the picture. It is left out where it would cover the flight data.
fn caption(canvas: &mut Canvas, show: &Show, at: Vec2, size: f32, color: Color, text: String) {
    if !covers(canvas, show, at, size, &text) {
        canvas.text(at, Align::Center, size, color, text);
    }
}

fn objectives(canvas: &mut Canvas, session: &Session, language: &str, words: &Words) {
    let progress = session.world.mission();
    let open: Vec<_> = progress.mission.objectives.values().zip(&progress.objectives).filter(|(_, s)| **s == Status::Open).map(|(o, _)| o).collect();
    if open.is_empty() {
        return;
    }
    let (right, mut y) = (canvas.size.x - 20.0, 18.0);
    let lines: Vec<String> = open.iter().map(|o| if o.required { o.text.get(language).to_string() } else { format!("{} ({})", o.text.get(language), words.optional) }).collect();
    let widest = lines.iter().map(|l| width(l, 16.0)).fold(0.0, f32::max);
    canvas.plate(Vec2::new(right - widest, y), Vec2::new(right, y + 18.0 + 21.0 * lines.len() as f32), 1.0);
    canvas.text(Vec2::new(right, y), Align::Right, 14.0, AMBER, words.objectives);
    for line in lines {
        y += 21.0;
        canvas.text(Vec2::new(right, y), Align::Right, 16.0, WHITE, line);
    }
}

fn help(canvas: &mut Canvas, words: &Words) {
    let lines = words.help.lines().count() as f32;
    // Narrow enough to leave the speed visible in the smallest window.
    let (size, wide) = (13.0, 318.0);
    let height = lines * size * 1.2;
    let corner = Vec2::new(18.0, (canvas.size.y - height) * 0.45);
    let (a, b) = (corner - Vec2::splat(10.0), corner + Vec2::new(wide, height + 10.0));
    canvas.panel(a, b, Color::srgba(0.02, 0.05, 0.08, 0.72));
    canvas.text(corner, Align::Left, size, WHITE, words.help);
}

fn details(canvas: &mut Canvas, diagnostics: &DiagnosticsStore, adapter: Option<&RenderAdapterInfo>) {
    let read = |path| diagnostics.get(path).and_then(|d| d.smoothed()).unwrap_or(0.0);
    let text = format!("{:.0} fps  {:.2} ms  {}", read(&FrameTimeDiagnosticsPlugin::FPS), read(&FrameTimeDiagnosticsPlugin::FRAME_TIME), adapter.map_or("", |a| a.name.as_str()));
    canvas.text(Vec2::new(18.0, 14.0), Align::Left, 14.0, GREEN, text);
}

/// Arrow at the edge of the middle of the picture that points to something outside of the view.
fn cue(canvas: &mut Canvas, frame: &Frame, direction: DVec3, color: Color, metres: f64) {
    let toward = frame.lens.toward(direction);
    let side = toward.perp();
    let tip = canvas.size / 2.0 + toward * canvas.size.y * 0.36;
    canvas.fill(&[tip, tip - toward * 20.0 + side * 10.0, tip - toward * 20.0 - side * 10.0], color);
    let label = distance(metres);
    // The label is wider than high, so it needs more room beside the arrow than above or below it.
    let room = 28.0 + toward.x.abs() * width(&label, 15.0) / 2.0 + toward.y.abs() * 9.0;
    canvas.text(tip - toward * room - Vec2::Y * 9.0, Align::Center, 15.0, color, label);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn captions_leave_the_flight_data_free() {
        let mut canvas = Canvas::default();
        canvas.size = Vec2::new(1511.0, 850.0);
        let show = Show::default();
        let middle = canvas.size.x / 2.0;
        let covered = |x: f32, y: f32, text: &str| covers(&canvas, &show, Vec2::new(x, y), 14.0, text);
        assert!(!covered(middle, 360.0, "Sink the destroyer\n54.4 km"));
        assert!(covered(middle - 345.0, 360.0, "54.4 km"));
        assert!(covered(middle + 400.0, 360.0, "54.4 km"));
        assert!(!covered(middle + 400.0, 200.0, "54.4 km"));
        // A long text reaches the speed from further away.
        assert!(!covered(middle - 300.0, 360.0, "5 km"));
        assert!(covered(middle - 300.0, 360.0, "Sink the hostile destroyer"));
    }
}
