//! The complete game without a renderer, played with synthetic keys and mouse movements.

mod ballistic;
mod beach;
mod below_the_layer;
mod bombs;
mod carrier;
mod covering;
mod displays;
mod drone;
mod first_wave;
mod helicopter;
mod hunter;
mod jamming;
mod landing;
mod mines;
mod post;
mod practice;
mod radar_plane;
pub mod ready;
mod ridge;
mod torpedoes;
mod umbrella;
mod wrecks;

use crate::atlas::Atlas;
use crate::checks::Checks;
use crate::combat::{DIGITS, Roles};
use crate::hands::{Handling, Hands};
use crate::hud::Show;
use crate::menu::Menu;
use crate::models::Shown;
use crate::pace::Pace;
use crate::panels::{Act, Button};
use crate::place::{Phase, Screen, Viewpoint};
use crate::scenery::Aimed;
use crate::session::{Chosen, Content, Notice, Seed, Session};
use crate::settings::Settings;
use crate::view::{self, View};
use crate::{
    furnish,
    models::{Posts, Wardrobe},
};
use bevy::ecs::schedule::SingleThreadedExecutor;
use bevy::input::ButtonState;
use bevy::input::keyboard::{Key, KeyboardInput};
use bevy::input::mouse::{MouseButtonInput, MouseMotion, MouseScrollUnit, MouseWheel};
use bevy::log::LogPlugin;
use bevy::prelude::*;
use bevy::render::RenderPlugin;
use bevy::render::pipelined_rendering::PipelinedRenderingPlugin;
use bevy::render::settings::{RenderCreation, WgpuSettings};
use bevy::tasks::{AsyncComputeTaskPool, ComputeTaskPool, IoTaskPool, TaskPoolBuilder, available_parallelism};
use bevy::time::TimeUpdateStrategy;
use bevy::window::{ExitCondition, PrimaryWindow, WindowResolution};
use bevy::winit::WinitPlugin;
use kazakiri_check::Definitions;
use kazakiri_data::Id;
use kazakiri_data::unit::component::RadarRole;
use kazakiri_sim::glam::{DQuat, DVec2, DVec3};
use kazakiri_sim::unit::{EquipmentState, MotionState};
use kazakiri_sim::{Defence, Unit};
use std::path::Path;
use std::time::Duration;

const WINDOW: Vec2 = Vec2::new(1280.0, 720.0);

fn copy(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap().map(|e| e.unwrap()) {
        let target = to.join(entry.file_name());
        if entry.path().is_dir() { copy(&entry.path(), &target) } else { _ = std::fs::copy(entry.path(), target).unwrap() }
    }
}

/// The standard pack together with a pack "extra" that has the given files.
pub fn packs(files: &[(&str, &str)]) -> tempfile::TempDir {
    let folder = tempfile::tempdir().unwrap();
    copy(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packs/std"), &folder.path().join("std"));
    let pack = ("pack.toml", "name = { en = 'Extra', ja = '追加' }\nversion = '1'\nrequires = ['std']");
    for (path, text) in files.iter().chain([&pack]) {
        let path = folder.path().join("extra").join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    folder
}

/// The standard pack together with the ships and vehicles for the tests, whose pack is called "extra".
pub fn trial_packs() -> tempfile::TempDir {
    let folder = packs(&[]);
    copy(&Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/pack"), &folder.path().join("extra"));
    folder
}

/// An app on the threads that all tests share: every core builds land in the background, and the work of a frame, which is small without a renderer, is not divided any further.
pub fn app() -> App {
    let pool = |threads: usize| move || TaskPoolBuilder::new().num_threads(threads).build();
    IoTaskPool::get_or_init(pool(4));
    AsyncComputeTaskPool::get_or_init(pool(available_parallelism()));
    ComputeTaskPool::get_or_init(pool(1));
    App::new()
}

struct Game(App);

impl Game {
    /// The game after all checks. Its systems run one after the other, because waking other threads would take longer than most of them.
    fn new(packs: &Path) -> Game {
        let mut game = Game::early(ready::definitions(packs), packs, |_| false);
        game.0.world_mut().resource_mut::<Schedules>().iter_mut().for_each(|(_, schedule)| _ = schedule.set_executor(SingleThreadedExecutor::new()));
        game.run(1);
        assert!(!game.0.world().contains_resource::<Checks>());
        game
    }

    /// The game as soon as enough is known of the missions, while the checks go on. Its systems run side by side as in the program.
    fn early(definitions: Definitions, packs: &Path, enough: impl Fn(&Menu) -> bool) -> Game {
        let (content, menu, checks) = crate::open(definitions, packs.into(), "en", None, None, enough);
        let window = Window { resolution: WindowResolution::new(WINDOW.x as u32, WINDOW.y as u32), ..default() };
        let plugins = DefaultPlugins
            .set(AssetPlugin { file_path: packs.to_string_lossy().into_owned(), ..default() })
            .set(RenderPlugin { render_creation: RenderCreation::Automatic(Box::new(WgpuSettings { backends: None, ..default() })), ..default() })
            .set(WindowPlugin { primary_window: Some(window), exit_condition: ExitCondition::DontExit, ..default() })
            .disable::<WinitPlugin>()
            .disable::<LogPlugin>()
            .disable::<PipelinedRenderingPlugin>();
        let mut app = app();
        app.add_plugins(plugins);
        app.insert_resource(Chosen(menu.missions[0].clone())).insert_resource(Seed(Some(1))).insert_state(Screen::Menu);
        furnish(&mut app, content, Settings { language: "en".into(), ..default() }, menu);
        app.insert_resource(checks).insert_resource(Show::at_first()).insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(1.0 / 60.0)));
        app.world_mut().spawn(view::camera());
        app.finish();
        app.cleanup();
        let mut game = Game(app);
        game.run(3);
        game
    }

    fn standard() -> Game {
        Game::new(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packs"))
    }

    fn run(&mut self, frames: usize) {
        (0..frames).for_each(|_| self.0.update());
    }

    fn get<R: Resource>(&self) -> &R {
        self.0.world().resource::<R>()
    }

    fn window(&mut self) -> Mut<'_, Window> {
        self.0.world_mut().query_filtered::<&mut Window, With<PrimaryWindow>>().single_mut(self.0.world_mut()).unwrap()
    }

    fn hold(&mut self, key: KeyCode, state: ButtonState) {
        self.0.world_mut().write_message(KeyboardInput { key_code: key, logical_key: Key::Enter, state, text: None, repeat: false, window: Entity::PLACEHOLDER });
        self.run(1);
    }

    fn press(&mut self, key: KeyCode) {
        self.hold(key, ButtonState::Pressed);
        self.hold(key, ButtonState::Released);
    }

    fn point(&mut self, place: Vec2) {
        self.window().set_cursor_position(Some(place));
        self.0.world_mut().write_message(CursorMoved { window: Entity::PLACEHOLDER, position: place, delta: None });
        self.run(1);
    }

    fn button(&mut self, button: MouseButton, state: ButtonState) {
        self.0.world_mut().write_message(MouseButtonInput { button, state, window: Entity::PLACEHOLDER });
        self.run(1);
    }

    fn click(&mut self) {
        self.button(MouseButton::Left, ButtonState::Pressed);
        self.button(MouseButton::Left, ButtonState::Released);
        self.run(1);
    }

    /// Moves the mouse while it belongs to the game.
    fn shove(&mut self, delta: Vec2) {
        self.0.world_mut().write_message(MouseMotion { delta });
        self.run(1);
    }

    fn unit(&self) -> &Unit {
        self.get::<Session>().player().unwrap()
    }

    fn named(&self, name: &str) -> &Unit {
        self.get::<Session>().world.find(name).unwrap()
    }

    fn equipment(&self, name: &str) -> &EquipmentState {
        &self.unit().equipment[self.unit().kind.component(name).unwrap()]
    }

    /// Chooses a weapon by its number.
    fn arm(&mut self, name: &str) {
        let roles = Roles::of(&self.unit().kind, &self.get::<Content>().kinds);
        let component = self.unit().kind.component(name).unwrap();
        let number = roles.weapons.iter().position(|w| *w == component).unwrap();
        self.press(DIGITS[number]);
    }

    /// Destroys a unit as a hit would.
    fn sink(&mut self, name: &str) {
        let id = self.named(name).id;
        let mut session = self.0.world_mut().resource_mut::<Session>();
        let unit = session.world.get_mut(id).unwrap();
        (unit.health, unit.destroyed) = (0.0, Some(0.0));
    }

    /// Whether a visible text contains some words.
    fn shows(&mut self, words: &str) -> bool {
        let world = self.0.world_mut();
        world.query::<(&Text, &Visibility)>().iter(world).any(|(t, v)| *v != Visibility::Hidden && t.0.contains(words))
    }

    /// Heights of the letters of all visible texts that contain some words.
    fn letters(&mut self, words: &str) -> Vec<f32> {
        let world = self.0.world_mut();
        let all = world.query::<(&Text, &TextFont, &Visibility)>().iter(world).filter(|(t, _, v)| **v != Visibility::Hidden && t.0.contains(words)).collect::<Vec<_>>();
        all.into_iter().map(|(_, font, _)| if let FontSize::Px(size) = font.font_size { size } else { panic!("the canvas measures letters in pixels") }).collect()
    }

    /// Area of a button in the window.
    fn area(&mut self, act: Act) -> Rect {
        let mut buttons = self.0.world_mut().query::<(&Button, &ComputedNode, &UiGlobalTransform)>();
        let (_, node, place) = buttons.iter(self.0.world()).find(|b| b.0.0 == act).unwrap_or_else(|| panic!("there is no button {act:?}"));
        Rect::from_center_size(place.translation, node.size)
    }

    fn phase(&self) -> Option<Phase> {
        self.0.world().get_resource::<State<Phase>>().map(|s| *s.get())
    }

    fn wait_for(&mut self, wanted: Option<Phase>) {
        for _ in 0..200_000 {
            if self.phase() == wanted {
                return self.run(1);
            }
            self.run(1);
            std::thread::sleep(Duration::from_millis(1));
        }
        panic!("{wanted:?} is never reached, the phase is {:?}", self.phase());
    }

    fn choose(&mut self, mission: &str) {
        let index = self.get::<Menu>().missions.iter().position(|m| m.0 == mission).unwrap();
        self.0.world_mut().resource_mut::<Menu>().chosen = index;
        self.run(2);
    }

    fn fly(&mut self, mission: &str) {
        self.choose(mission);
        self.press(KeyCode::Enter);
        self.wait_for(Some(Phase::Running));
    }

    fn time(&self) -> f64 {
        self.get::<Session>().time()
    }

    /// The player's aircraft is lost, and the result appears after a while.
    fn lose(&mut self) {
        let player = self.get::<Session>().world.player();
        let mut session = self.0.world_mut().resource_mut::<Session>();
        let unit = session.world.get_mut(player).unwrap();
        (unit.health, unit.destroyed) = (0.0, Some(0.0));
        self.wait_for(Some(Phase::Result));
    }

    /// Numbers of entities, texts, meshes, materials and scenes.
    fn census(&mut self) -> [usize; 5] {
        let world = self.0.world_mut();
        let (entities, texts) = (world.query::<Entity>().iter(world).count(), world.query::<&Text>().iter(world).count());
        [entities, texts, world.resource::<Assets<Mesh>>().len(), world.resource::<Assets<StandardMaterial>>().len(), world.resource::<Assets<bevy::world_serialization::WorldAsset>>().len()]
    }
}

#[test]
fn missions_can_be_left_and_repeated() {
    let mut game = Game::standard();
    let mut left = vec![];
    for (mission, loses) in [("std:training", false), ("std:strike", true), ("std:training", false)] {
        game.fly(mission);
        assert!(game.0.world().contains_resource::<Session>());
        game.press(KeyCode::KeyV);
        assert!(game.get::<View>().cockpit);
        game.run(20);
        game.press(KeyCode::Escape);
        assert_eq!(game.phase(), Some(Phase::Paused));
        let time = game.time();
        game.run(20);
        assert_eq!(game.time(), time, "the mission stands still");
        game.press(KeyCode::Escape);
        assert_eq!(game.phase(), Some(Phase::Running));
        game.press(KeyCode::Escape);
        game.press(KeyCode::ArrowDown);
        game.press(KeyCode::Enter);
        assert_eq!((game.phase(), game.time()), (Some(Phase::Loading), 0.0), "restart");
        game.wait_for(Some(Phase::Running));
        assert!(!game.get::<View>().cockpit, "the view starts outside");
        if loses {
            game.lose();
            game.press(KeyCode::Enter);
            assert_eq!(game.phase(), Some(Phase::Loading), "try again");
            game.wait_for(Some(Phase::Running));
        }
        game.press(KeyCode::Escape);
        game.press(KeyCode::ArrowUp);
        game.press(KeyCode::Enter);
        game.wait_for(None);
        game.run(10);
        left.push(game.census());
    }
    // Some resources, which count as entities, appear with the first mission. The models of the last mission stay loaded.
    assert_eq!(left[1][..2], left[2][..2], "a mission leaves entities behind");
    assert_eq!(left[0][2..], left[2][2..], "a mission leaves assets behind");
}

#[test]
fn stray_clicks_do_no_harm() {
    let mut game = Game::standard();
    game.fly("std:training");
    game.run(30);
    game.point(WINDOW / 2.0);
    game.press(KeyCode::Escape);
    game.run(3);
    assert!(game.area(Act::Resume).contains(WINDOW / 2.0), "{:?}", game.area(Act::Resume));
    let time = game.time();
    game.click();
    assert!(game.phase() == Some(Phase::Running) && game.time() >= time, "a click in the middle continues the flight");

    game.lose();
    // The hand still moves the stick, and the shot was meant for the flight.
    let retry = game.area(Act::Restart).center();
    game.point(retry - Vec2::X * 60.0);
    game.point(retry);
    game.click();
    assert_eq!(game.phase(), Some(Phase::Result));
    game.run(40);
    game.click();
    assert_eq!(game.phase(), Some(Phase::Loading));
}

#[test]
fn missions_with_mistakes_are_explained() {
    let folder = packs(&[("missions/broken.toml", "extends = 'std:training'\nname = 'Broken'\norder = -5\nunits.viper.unit = 'extra:nothing'")]);
    let mut game = Game::new(folder.path());
    game.choose("extra:broken");
    game.press(KeyCode::Enter);
    assert!(game.0.should_exit().is_none() && game.phase().is_none(), "the key does nothing");
    // By keyboard to the mistakes and back.
    game.press(KeyCode::ArrowRight);
    game.press(KeyCode::ArrowRight);
    game.press(KeyCode::Enter);
    assert!(game.get::<Menu>().listing_problems);
    game.press(KeyCode::Enter);
    assert!(!game.get::<Menu>().listing_problems);
    game.fly("std:training");
    // A mission that fails only at its start leads back to the menu.
    game.press(KeyCode::Escape);
    game.press(KeyCode::ArrowUp);
    game.press(KeyCode::Enter);
    game.wait_for(None);
    game.0.insert_resource(Chosen(Id("std:nothing".into())));
    game.0.world_mut().resource_mut::<NextState<Screen>>().set(Screen::Mission);
    game.run(4);
    assert!(game.phase().is_none() && !game.get::<Notice>().0.is_empty());
}

#[test]
fn missions_become_startable_while_the_menu_is_open() {
    // The map has all places of the mission, and land that only its terrain shows to be too far away.
    let wide = "extends = 'std:archipelago'\nlayers.far = { type = 'plateau', at = ['36km', 0], radius = '5km', height = '5m', blend = '100m' }";
    let folder = packs(&[("maps/wide.toml", wide), ("missions/wide.toml", "extends = 'std:training'\nname = 'Wide'\nmap = 'extra:wide'\norder = -5")]);
    let read = || kazakiri_check::read(folder.path());
    let (_, menu, _) = crate::open(read(), folder.path().into(), "en", None, None, |_| true);
    assert!(menu.missions[0].0 == "extra:wide" && menu.missions.len() > 5 && menu.problems.is_empty());
    assert!(menu.playable.is_empty() && menu.awaited.len() == menu.missions.len());

    // Results may arrive during the first frames.
    let mut game = Game::early(read(), folder.path(), |_| true);
    let menu = game.get::<Menu>();
    assert_eq!(menu.problems.is_empty(), menu.awaited.contains(&menu.missions[0]));
    for _ in 0..60_000 {
        let menu = game.get::<Menu>();
        // A mission is either awaited, startable or one of those with a mistake.
        assert!(menu.awaited.is_disjoint(&menu.playable));
        // The checks end a moment after their last result.
        if menu.awaited.is_empty() && !game.0.world().contains_resource::<Checks>() {
            break;
        }
        game.run(1);
        std::thread::sleep(Duration::from_millis(1));
    }
    game.run(1);
    let menu = game.get::<Menu>();
    assert_eq!(menu.missions.iter().filter(|m| !menu.playable.contains(*m)).map(|m| m.0.as_str()).collect::<Vec<_>>(), ["extra:wide"]);
    assert!(menu.problems.len() == 1 && menu.problems[0].replace('\\', "/").contains("extra/maps/wide.toml") && menu.problems[0].contains("beyond the size of the map"), "{:?}", menu.problems);
    assert!(!game.0.world().contains_resource::<Checks>() && game.get::<Content>().terrains.len() > 2);
    game.fly("std:training");
}

#[test]
fn a_player_who_is_away_finds_the_mission_paused() {
    let mut game = Game::standard();
    game.choose("std:training");
    game.press(KeyCode::Enter);
    assert_eq!(game.phase(), Some(Phase::Loading));
    game.window().focused = false;
    game.wait_for(Some(Phase::Paused));
    assert!(game.time() < 0.05);
    game.window().focused = true;
    game.press(KeyCode::Enter);
    assert_eq!(game.phase(), Some(Phase::Running));
}

#[test]
fn both_sides_of_the_keyboard_move_the_lever() {
    let mut game = Game::standard();
    game.fly("std:training");
    let lever = |game: &Game| game.get::<Hands>().controls.lever;
    game.hold(KeyCode::ShiftRight, ButtonState::Pressed);
    game.run(30);
    game.hold(KeyCode::ShiftRight, ButtonState::Released);
    let more = lever(&game);
    assert!(more > 0.2, "{more}");
    game.hold(KeyCode::ControlRight, ButtonState::Pressed);
    game.run(20);
    assert!(lever(&game) < more - 0.1);
}

fn ship(unit: &Unit) -> &kazakiri_sim::ship::ShipState {
    let MotionState::Ship(state) = &unit.motion else { panic!("{} is no ship", unit.name) };
    state
}

#[test]
fn a_ship_is_steered_and_fires() {
    let folder = trial_packs();
    let mut game = Game::new(folder.path());
    game.fly("extra:convoy");
    let start = game.unit().drive.throttle;
    assert!((0.3..0.5).contains(&start), "the engines begin with the present speed: {start}");
    game.run(5);
    assert_eq!(game.unit().drive.throttle, start);
    assert!(game.shows("Morning Mist") && game.shows("engine telegraph"));
    game.press(KeyCode::KeyW);
    assert_eq!(game.unit().drive.throttle, 0.4);
    (0..4).for_each(|_| game.press(KeyCode::KeyS));
    assert!(game.unit().drive.throttle == -1.0 && game.shows("FULL ASTERN"));
    (0..5).for_each(|_| game.press(KeyCode::KeyW));
    game.hold(KeyCode::KeyD, ButtonState::Pressed);
    game.run(300);
    assert!(ship(game.unit()).helm > 0.5);
    game.hold(KeyCode::KeyD, ButtonState::Released);
    game.run(600);
    assert!(ship(game.unit()).helm.abs() < 0.1, "the rudder returns to the middle");

    for (defence, name) in [(Defence::Target, "TARGET ONLY"), (Defence::Hold, "HOLD"), (Defence::Free, "FREE")] {
        game.press(KeyCode::KeyB);
        assert!(game.unit().defence == defence && game.shows(name), "{name}");
    }

    // One key silences every search radar and leaves the others to the fire control.
    let radars = |game: &Game| -> Vec<bool> {
        let unit = game.unit();
        unit.kind.equipment.iter().zip(&unit.equipment).filter(|(e, _)| matches!(&e.spec, kazakiri_data::unit::Component::Radar(r) if r.role == RadarRole::Search)).map(|(_, s)| s.on).collect()
    };
    assert!(radars(&game).len() > 1);
    for on in [true, false, true] {
        assert!(radars(&game).iter().all(|r| *r == on), "{:?}", radars(&game));
        game.press(KeyCode::KeyR);
    }

    // The mouse turns the view and with it the cannon, but not the hull.
    game.arm("cannon");
    let (heading, azimuth) = (ship(game.unit()).heading, game.equipment("cannon").azimuth);
    game.shove(Vec2::new(400.0, 5.0));
    game.run(240);
    assert!(game.equipment("cannon").azimuth > azimuth + 0.3 && (ship(game.unit()).heading - heading).abs() < 0.3);
    let count = game.equipment("cannon").count;
    game.hold(KeyCode::Space, ButtonState::Pressed);
    game.run(60 * 8);
    game.hold(KeyCode::Space, ButtonState::Released);
    let left = game.equipment("cannon").count;
    assert!((3..=4).contains(&(count - left)), "{} shots in 8 s with 2.5 s between them", count - left);
    game.run(200);
    assert_eq!(game.equipment("cannon").count, left, "the released key stops the fire");
}

#[test]
fn a_submarine_dives_by_keys_and_looks_through_its_periscope() {
    let mut game = Game::standard();
    game.fly("std:submarine_training");
    let ordered = |game: &Game| game.unit().dive().unwrap().0.ordered;
    // Puts the boat at a depth at once.
    let sink = |game: &mut Game, depth: f64| {
        let mut session = game.0.world_mut().resource_mut::<Session>();
        let own = session.world.player();
        let MotionState::Ship(state) = &mut session.world.get_mut(own).unwrap().motion else { panic!("not a ship") };
        state.dive.as_mut().unwrap().sunk = depth;
        game.run(10);
    };
    let inside = |game: &Game| game.get::<View>().inside(game.get::<Session>(), game.get::<Posts>());
    let eye = |game: &Game| game.get::<Viewpoint>().0.y;
    let periscope = *game.unit().dive().unwrap().1.periscope;
    game.run(5);
    assert!(game.shows("one stage deeper") && game.shows("SURFACE") && ordered(&game) == 0.0);

    game.press(KeyCode::KeyQ);
    assert_eq!(ordered(&game), periscope);
    sink(&mut game, periscope);
    assert!(eye(&game) > 1.0, "the camera outside stays above the water");
    game.press(KeyCode::KeyV);
    game.run(5);
    assert!(inside(&game) && (1.5..4.0).contains(&eye(&game)), "the lens is {:.1} m above the water", eye(&game));
    // Without the periscope nobody sees anything from inside.
    game.press(KeyCode::KeyZ);
    game.run(60 * 5);
    assert!(!inside(&game) && game.equipment("periscope").out == 0.0 && game.equipment("link").out == 0.0 && !game.equipment("surface_radar").on);
    game.press(KeyCode::KeyZ);
    game.run(60 * 5);
    assert!(inside(&game) && game.equipment("periscope").out == 1.0);

    game.press(KeyCode::KeyQ);
    let deep = ordered(&game);
    assert!(deep > 100.0);
    sink(&mut game, 60.0);
    assert!(!inside(&game) && eye(&game) < -30.0, "the camera goes down with the boat: {:.0} m", eye(&game));
    assert!(game.shows("TOO DEEP") && game.shows("60 m"));
    game.press(KeyCode::KeyE);
    assert_eq!(ordered(&game), periscope);
    game.press(KeyCode::KeyE);
    assert_eq!(ordered(&game), 0.0);
    sink(&mut game, 2.0);
    assert!(inside(&game) && eye(&game) > 1.0, "the bridge is above the water again");
}

#[test]
fn a_tank_drives_and_its_guns_follow_the_view() {
    let folder = trial_packs();
    let mut game = Game::new(folder.path());
    game.fly("extra:patrol");
    game.run(30);
    assert_eq!(game.unit().defence, Defence::Hold, "only the player shoots");
    let from = game.unit().position;
    game.hold(KeyCode::KeyW, ButtonState::Pressed);
    game.run(240);
    let way = game.unit().position - from;
    assert!(way.length() > 10.0 && way.dot(game.unit().forward()) > 0.0, "{way}");
    game.hold(KeyCode::KeyW, ButtonState::Released);
    game.hold(KeyCode::KeyB, ButtonState::Pressed);
    game.run(240);
    assert!(game.unit().velocity.length() < 0.5 && game.shows("BRAKE"), "{}", game.unit().velocity);
    game.hold(KeyCode::KeyB, ButtonState::Released);

    let look = |game: &Game| game.get::<View>().look;
    let (facing, forward) = (look(&game), game.unit().forward());
    game.hold(KeyCode::KeyA, ButtonState::Pressed);
    game.run(120);
    game.hold(KeyCode::KeyA, ButtonState::Released);
    assert!(game.unit().forward().angle_between(forward) > 0.2 && look(&game) == facing, "the hull turns below a steady view");

    // The sight magnifies, and the mouse becomes slower in proportion.
    let fov = |game: &mut Game| {
        let mut cameras = game.0.world_mut().query::<&Projection>();
        let Projection::Perspective(p) = cameras.iter(game.0.world()).next().unwrap() else { panic!("the camera has no perspective") };
        p.fov
    };
    let turned = |game: &mut Game| {
        let before = look(game).x;
        game.shove(Vec2::X * 100.0);
        before - look(game).x
    };
    let (wide, step) = (fov(&mut game), turned(&mut game));
    game.button(MouseButton::Right, ButtonState::Pressed);
    game.run(2);
    let narrow = fov(&mut game);
    assert!((4.0..8.5).contains(&(wide / narrow)), "{wide} and {narrow}");
    let aimed = game.get::<Aimed>().0.expect("the scenery knows the place in the sight");
    assert!((game.get::<Session>().world.terrain.surface(aimed.x, aimed.z) - aimed.y).abs() < 0.5, "{aimed}");
    assert!((step / turned(&mut game) - game.get::<View>().power).abs() < 0.1);
    game.button(MouseButton::Right, ButtonState::Released);
    assert!(game.get::<Aimed>().0.is_none());

    // A gun fires while its trigger is held, and falls silent when the mission stands still.
    game.arm("roof_gun");
    game.run(120);
    let rounds = game.equipment("roof_gun").count;
    game.button(MouseButton::Left, ButtonState::Pressed);
    game.run(60);
    assert!(game.equipment("roof_gun").trigger && game.equipment("roof_gun").count < rounds);
    game.press(KeyCode::Escape);
    assert_eq!(game.phase(), Some(Phase::Paused));
    game.press(KeyCode::Escape);
    game.run(3);
    assert!(!game.equipment("roof_gun").trigger);
    let rounds = game.equipment("roof_gun").count;
    game.run(60);
    assert_eq!(game.equipment("roof_gun").count, rounds);
}

#[test]
fn tracks_show_one_part_at_a_time_and_the_sight_turns_with_the_turret() {
    let folder = trial_packs();
    let mut game = Game::new(folder.path());
    game.fly("extra:patrol");
    let visible = |game: &mut Game| -> Vec<String> {
        let world = game.0.world_mut();
        let mut parts = world.query::<(&Name, &Visibility)>();
        let names = parts.iter(world).filter(|(name, v)| name.ends_with("_hatch") && **v != Visibility::Hidden).map(|(name, _)| name.to_string());
        names.collect()
    };
    let mut seen = vec![];
    game.hold(KeyCode::KeyW, ButtonState::Pressed);
    for _ in 0..240 {
        game.run(1);
        let mut now = visible(&mut game);
        assert_eq!(now.len(), 1, "{now:?}");
        if seen.last() != now.last() {
            seen.append(&mut now);
        }
    }
    game.hold(KeyCode::KeyW, ButtonState::Released);
    assert!(seen.len() > 3 && seen.windows(3).all(|w| w[0] != w[2]), "{seen:?}");

    // The turret goes to the right side, and the sight in front of its axis goes with it.
    let sight = |game: &Game| game.get::<Posts>().of(game.unit())[1].unwrap();
    let ahead = sight(&game);
    game.shove(Vec2::X * std::f32::consts::FRAC_PI_2 / game.get::<Settings>().aim_speed);
    game.run(300);
    let aside = sight(&game);
    assert!(aside.x > ahead.x + 1.0 && aside.z > ahead.z + 1.0, "from {ahead} to {aside}");
}

impl Game {
    /// Angle between the barrel of a component of the player's unit and the part that shows it, whose front lies ahead at rest.
    fn beside(&mut self, component: &str, part: &str) -> f64 {
        let aimed = self.unit().muzzle(self.unit().kind.component(component).unwrap()).1;
        let (id, world) = (self.unit().id, self.0.world_mut());
        let mut roots = world.query::<(Entity, &Shown)>();
        let root = roots.iter(world).find(|(_, s)| s.unit == id).unwrap().0;
        let mut parts = world.query::<(Entity, &Name, &GlobalTransform)>();
        let own = |mut e: Entity| {
            while let Some(above) = world.get::<ChildOf>(e) {
                e = above.parent();
            }
            e == root
        };
        let (.., shown) = parts.iter(world).find(|(e, name, _)| name.as_str() == part && own(*e)).unwrap_or_else(|| panic!("there is no part \"{part}\""));
        (shown.rotation() * Vec3::NEG_Z).as_dvec3().angle_between(aimed)
    }

    /// Looks to another side and lets the mission go on without a picture, as before a single one.
    fn skip(&mut self, sideways: f32, seconds: usize) {
        self.0.world_mut().resource_mut::<View>().look.x += sideways;
        for _ in 0..seconds * 60 {
            self.0.world_mut().run_system_cached(crate::combat::aim).unwrap();
            crate::session::tick(self.0.world_mut(), 1.0 / 60.0);
        }
        self.0.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO));
        self.run(1);
    }
}

#[test]
fn barrels_are_drawn_where_the_simulation_shoots() {
    // The boat with the model from the guide for authors of packs.
    let folder = trial_packs();
    let guide = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/modding.md")).unwrap();
    let model = guide.split("```toml file=my_mod/models/boat/model.toml\n").nth(1).unwrap().split("```").next().unwrap();
    let boat = "name = 'Boat'\nclass = 'ship'\nsignature = { front = '9m2', side = '9m2', rear = '9m2' }\nmodel = 'extra:boat'\nmotion = { type = 'ship', length = '24m', beam = '6m', draft = '1m', center = [0, 0, 12], max_speed = '20kt', response = '9s', turning_radius = '99m' }\ncomponents.gun = { type = 'gun', mounts = ['gun'], range = '1km', rate = 9, rounds = 90, speed = '900m/s', damage = 1, spread = '1deg', turret = { rate = '60deg/s', azimuth = ['-150deg', '150deg'], elevation = ['-0.1deg', '0.1deg'] } }";
    let mission = "extends = 'extra:convoy'\nunits.ship.unit = 'extra:boat'";
    std::fs::create_dir_all(folder.path().join("extra/models/boat")).unwrap();
    for (path, content) in [("models/boat/model.toml", model.as_bytes()), ("models/boat/boat.glb", &kazakiri_testing::glb::boat()), ("units/boat.toml", boat.as_bytes()), ("missions/boat.toml", mission.as_bytes())] {
        std::fs::write(folder.path().join("extra").join(path), content).unwrap();
    }
    for (mission, component, part) in [("extra:boat", "gun", "turret"), ("extra:patrol", "gun", "gun"), ("extra:patrol", "roof_gun", "roof_gun")] {
        let mut game = Game::new(folder.path());
        game.fly(mission);
        game.run(60);
        let start = game.equipment(component).azimuth;
        assert!(game.beside(component, part) < 0.02, "{part} at rest is drawn {:.2} beside its barrel", game.beside(component, part));
        game.shove(Vec2::X * 0.8 / game.get::<Settings>().aim_speed);
        game.run(240);
        assert!(game.equipment(component).azimuth > start + 0.6 && game.beside(component, part) < 0.02, "{part} is drawn {:.2} beside its barrel", game.beside(component, part));
        let before = game.equipment(component).azimuth;
        game.skip(1.0, 4);
        assert!(game.equipment(component).azimuth < before - 0.6 && game.beside(component, part) < 0.02, "{part} is drawn {:.2} beside its barrel in a single picture", game.beside(component, part));
    }
}

#[test]
fn a_scout_sets_up_and_looks_from_its_mast() {
    let folder = trial_packs();
    std::fs::write(folder.path().join("extra/missions/scout.toml"), "extends = 'extra:patrol'\nunits.tank.unit = 'std:scout_car'").unwrap();
    let mut game = Game::new(folder.path());
    game.fly("extra:scout");
    assert!(game.shows("set up, pack") && game.shows("STOWED"));
    let eye = |game: &mut Game| {
        game.button(MouseButton::Right, ButtonState::Pressed);
        game.run(2);
        let height = game.get::<crate::place::Viewpoint>().0.y;
        game.button(MouseButton::Right, ButtonState::Released);
        height
    };
    let low = eye(&mut game);
    game.press(KeyCode::KeyG);
    game.run(60 * 6);
    assert!(game.shows("SETTING UP 5"), "half of the 12 s are over");
    game.hold(KeyCode::KeyW, ButtonState::Pressed);
    assert!(game.shows("PACK UP BEFORE MOVING"));
    // The large map covers the place of the banner and names the progress in its own small letters.
    let banner = game.letters("PACK UP BEFORE MOVING");
    game.press(KeyCode::Tab);
    game.run(2);
    let line = game.letters("PACK UP BEFORE MOVING");
    assert!(banner.len() == 1 && line.len() == 1 && line[0] < banner[0], "{banner:?} and {line:?}");
    game.press(KeyCode::Tab);
    game.run(2);
    assert_eq!(game.letters("PACK UP BEFORE MOVING"), banner);
    let place = game.unit().position;
    game.run(60 * 7);
    assert!(game.unit().is_set_up() && game.shows("READY") && !game.shows("SETTING UP") && game.unit().position.distance(place) < 0.1);
    let high = eye(&mut game);
    assert!((1.5..3.0).contains(&(high - low)), "from {low:.1} m to {high:.1} m");
    game.press(KeyCode::KeyG);
    game.run(60);
    assert!(game.shows("PACKING 1"));
    game.run(60 * 12);
    game.hold(KeyCode::KeyW, ButtonState::Released);
    assert!(game.unit().is_packed() && game.unit().position.distance(place) > 5.0);
}

#[test]
fn a_carrier_takes_a_team_along() {
    let folder = trial_packs();
    let mission = "extends = 'extra:patrol'\nunits.tank.unit = 'std:apc'\nunits.mate = { unit = 'std:team_watch', side = 'blue', name = 'Eagle Eye', start = { at = [60, -316] } }";
    std::fs::write(folder.path().join("extra/missions/lift.toml"), mission).unwrap();
    let mut game = Game::new(folder.path());
    game.fly("extra:lift");
    let mate = game.named("mate").id;
    let outside = |game: &Game| game.get::<Session>().world.get(mate).is_some();
    let pass = |game: &mut Game| {
        game.press(KeyCode::KeyF);
        game.run(60 * 8);
    };
    assert!(game.shows("load, unload") && game.shows("Eagle Eye") && game.shows("LOAD"));
    pass(&mut game);
    let share = game.unit().transfer.unwrap().share();
    assert!(outside(&game) && game.shows("LOADING: Eagle Eye") && (0.45..0.6).contains(&share), "4 s for the ramp and half of the 8 s are over: {share}");
    game.press(KeyCode::Tab);
    game.run(2);
    assert!(game.letters("LOADING: Eagle Eye").len() == 1 && game.shows("LOADING: Eagle Eye  (5"), "the map tells the share in the text");
    game.press(KeyCode::Tab);
    game.run(60 * 5);
    assert!(!outside(&game) && !game.shows("LOADING:") && game.shows("Eagle Eye") && game.shows("UNLOAD"));
    pass(&mut game);
    game.run(60 * 2);
    assert!(outside(&game) && !game.shows("UNLOADING:"));

    // Without anybody around the key says that the hold is empty, and a team that is a little too far away says so.
    let place = game.named("mate").position;
    let mut session = game.0.world_mut().resource_mut::<Session>();
    session.world.get_mut(mate).unwrap().position = place + DVec3::Z * 60.0;
    game.run(2);
    assert!(!game.shows("Eagle Eye") && game.shows("EMPTY"));
    game.press(KeyCode::KeyF);
    game.run(2);
    assert!(game.shows("TOO FAR"));
}

#[test]
fn an_empty_tank_finds_its_way_to_ammunition() {
    let folder = trial_packs();
    let mission = "extends = 'extra:patrol'\nunits.tank.unit = 'std:tank'\nunits.tank.loads = { gun = 0 }\nunits.mate = { unit = 'std:supply_truck', side = 'blue', name = 'Mule', playable = true, start = { at = [60, -316] } }";
    std::fs::write(folder.path().join("extra/missions/store.toml"), mission).unwrap();
    let mut game = Game::new(folder.path());
    game.fly("extra:store");
    let mate = game.named("mate").id;
    let move_mate = |game: &mut Game, way: f64| game.0.world_mut().resource_mut::<Session>().world.get_mut(mate).unwrap().position.z += way;
    move_mate(&mut game, 120.0);
    game.run(150);
    assert!(game.shows("SUPPLY: Mule  1") && !game.shows("TAKING AMMUNITION"), "the hint gives the distance and the bearing");
    move_mate(&mut game, -120.0);
    game.run(60 * 20);
    assert!(game.shows("TAKING AMMUNITION") && !game.shows("SUPPLY: ") && (2..=4).contains(&game.equipment("gun").count));
    for _ in 0..5 {
        if game.unit().name != "mate" {
            game.press(KeyCode::KeyN);
            game.run(10);
        }
    }
    let left = game.equipment("supply").stock;
    assert!((5.8..5.95).contains(&left) && game.shows(&format!("{left:.1} / 6")), "the truck tells what it has left: {left}");
}

#[test]
fn the_player_goes_on_in_another_unit() {
    let folder = trial_packs();
    let mut game = Game::new(folder.path());
    game.fly("extra:convoy");
    game.press(KeyCode::KeyV);
    game.press(KeyCode::KeyW);
    game.press(KeyCode::KeyN);
    game.run(2);
    assert_eq!((game.unit().name.as_str(), game.get::<Hands>().handling), ("tank", Handling::Vehicle));
    assert!(game.shows("Saber One") && game.shows("drive forward") && game.get::<View>().cockpit);
    game.run(20);
    assert!(!game.named("ship").manned && game.unit().manned, "the ship returns to its automatic pilot");
    assert_eq!((game.unit().defence, game.named("ship").defence), (Defence::Hold, Defence::Free));

    // The aircraft goes on with the power that its automatic pilot had set, and does not dive.
    game.press(KeyCode::KeyN);
    game.run(2);
    let lever = game.unit().controls.lever;
    assert!(game.unit().name == "wing" && lever > 0.1);
    game.run(180);
    let wing = game.unit();
    assert!((wing.controls.lever - lever).abs() < 1e-9 && wing.alive() && (wing.position.y - 1500.0).abs() < 300.0, "{}", wing.position);

    game.hold(KeyCode::ShiftLeft, ButtonState::Pressed);
    game.press(KeyCode::KeyN);
    game.hold(KeyCode::ShiftLeft, ButtonState::Released);
    game.run(2);
    assert_eq!(game.unit().name, "tank");

    game.sink("tank");
    game.run(60 * 8);
    assert_eq!(game.phase(), Some(Phase::Running), "other units are left");
    assert!(game.shows("VEHICLE LOST") && game.shows("N: take over"));
    game.press(KeyCode::KeyN);
    game.run(2);
    assert!(game.unit().name == "wing" && !game.shows("VEHICLE LOST"));
    game.press(KeyCode::KeyN);
    game.run(2);
    assert_eq!(game.unit().name, "ship");
    game.sink("wing");
    game.sink("ship");
    game.wait_for(Some(Phase::Result));
    assert!(game.shows("MISSION FAILED") && !game.shows("Go on"));
}

#[test]
fn time_runs_faster_until_something_happens() {
    let folder = trial_packs();
    let mut game = Game::new(folder.path());
    game.0.world_mut().resource_mut::<Pace>().budget = f64::INFINITY;
    game.fly("extra:convoy");
    let passed = |game: &mut Game| {
        let before = game.time();
        game.run(60);
        game.time() - before
    };
    assert!((passed(&mut game) - 1.0).abs() < 0.02);
    for (rate, text) in [(2.0, "TIME 2x"), (4.0, "TIME 4x"), (8.0, "TIME 8x"), (8.0, "TIME 8x")] {
        game.press(KeyCode::Period);
        let seconds = passed(&mut game);
        assert!((seconds - rate).abs() < 0.05 && game.shows(text), "{seconds} s at {rate}");
    }
    game.press(KeyCode::Comma);
    assert!((passed(&mut game) - 4.0).abs() < 0.05);
    game.press(KeyCode::KeyN);
    game.run(2);
    assert!(game.get::<Pace>().rate == 1 && !game.shows("TIME"), "a new seat needs attention");
}

#[test]
fn shallow_water_and_wrecks_end_the_acceleration() {
    let folder = trial_packs();
    let mut game = Game::new(folder.path());
    game.0.world_mut().resource_mut::<Pace>().budget = f64::INFINITY;
    game.fly("extra:convoy");
    let shoal = |game: &Game| {
        let world = &game.get::<Session>().world;
        world.shoal(world.player())
    };
    // The ship stands off the coast that lies ahead of it.
    let (from, along) = (game.unit().position, game.unit().forward().with_y(0.0).normalize());
    let coast = (0..400).map(|i| i as f64 * 50.0).find(|way| game.get::<Session>().world.terrain.ground((from + along * *way).x, (from + along * *way).z) > -8.0).expect("land lies ahead");
    let id = game.unit().id;
    let place = from + along * (coast - 3500.0);
    let mut session = game.0.world_mut().resource_mut::<Session>();
    session.world.get_mut(id).unwrap().position = place;
    session.order(id, kazakiri_sim::Order::Drive(kazakiri_sim::Drive { throttle: 1.0, ..default() }));
    game.run(3);
    assert_eq!(shoal(&game), None);
    (0..5).for_each(|_| game.press(KeyCode::KeyW));
    game.0.world_mut().resource_mut::<Pace>().rate = 8;
    for _ in 0..60 * 60 {
        if shoal(&game).is_some() {
            break;
        }
        assert_eq!(game.get::<Pace>().rate, 8);
        game.run(1);
    }
    assert!(shoal(&game).is_some_and(|way| way > 100.0) && game.get::<Pace>().rate == 1 && game.shows("SHALLOWS IN"));
    // The player may go on faster from there.
    game.0.world_mut().resource_mut::<Pace>().rate = 4;
    game.run(5);
    assert_eq!(game.get::<Pace>().rate, 4);
}

#[test]
fn an_aircraft_flies_level_until_the_new_pilot_moves_the_stick() {
    let folder = trial_packs();
    let mut game = Game::new(folder.path());
    game.fly("extra:patrol");
    game.run(30);
    // The automatic pilot is in the middle of a steep turn downward.
    let id = game.named("wing").id;
    let mut session = game.0.world_mut().resource_mut::<Session>();
    let MotionState::Aircraft(state) = &mut session.world.get_mut(id).unwrap().motion else { panic!("the wing does not fly") };
    let dive = DVec3::new(1.0, -0.35, -0.2).normalize();
    state.attitude = kazakiri_sim::flight::facing(dive) * DQuat::from_rotation_z(1.9);
    state.velocity = dive * 230.0;
    game.press(KeyCode::KeyN);
    game.run(2);
    assert!(game.unit().name == "wing" && game.shows("AUTOPILOT HOLDS LEVEL"));
    // A hand that comes to rest on the mouse does not count.
    game.shove(Vec2::new(6.0, -4.0));
    game.run(60 * 8);
    let level = |game: &Game| {
        let state = game.unit().flight().unwrap();
        (state.forward().y.abs() < 0.12, (state.attitude * DVec3::X).y.abs() < 0.1)
    };
    let height = game.unit().position.y;
    assert!(game.unit().alive() && height > 700.0 && level(&game) == (true, true), "{height} m, {:?}", level(&game));
    assert!(game.shows("AUTOPILOT HOLDS LEVEL"));
    game.run(60 * 20);
    assert!((game.unit().position.y - height).abs() < 300.0, "{} m after {height} m", game.unit().position.y);

    game.shove(Vec2::new(90.0, 0.0));
    game.run(60);
    let controls = &game.unit().controls;
    assert!(controls.aim.is_none() && controls.roll.is_some_and(|r| r > 0.05) && !game.shows("AUTOPILOT HOLDS LEVEL"));
    assert!((game.unit().flight().unwrap().attitude * DVec3::X).y < -0.1, "the stick rolls the aircraft");
}

/// Hostile unit whose contact the player has chosen.
fn victim(game: &Game) -> String {
    let session = game.get::<Session>();
    let own = game.unit();
    let contact = crate::combat::target(session, own).expect("a target is chosen");
    let hostile = session.world.units().iter().filter(|u| u.alive() && u.side.is_some() && u.side != own.side);
    hostile.min_by(|a, b| a.position.distance(contact.position).total_cmp(&b.position.distance(contact.position))).unwrap().name.clone()
}

#[test]
fn fire_ends_with_its_target_and_the_sight_opens_on_it() {
    let mut game = Game::standard();
    game.fly("std:tank_training");
    // At the marker the targets come into view.
    let id = game.unit().id;
    let mut session = game.0.world_mut().resource_mut::<Session>();
    let ground = session.world.terrain.ground(-6300.0, 3800.0);
    session.world.get_mut(id).unwrap().position = DVec3::new(-6300.0, ground + 1.5, 3800.0);
    game.run(300);
    let choose = |game: &mut Game| {
        game.press(KeyCode::KeyT);
        game.run(5);
    };
    choose(&mut game);

    // The sight opens on the target, wherever the player has looked, and follows the mouse from there.
    let error = |game: &Game| {
        let (view, session) = (game.get::<View>(), game.get::<Session>());
        let pose = view.pose(session, game.get::<Posts>());
        let contact = crate::combat::target(session, game.unit()).expect("a target is chosen");
        pose.forward().angle_between(contact.at(session.time()) - pose.eye)
    };
    game.shove(Vec2::X * 700.0);
    assert!(error(&game) > 0.5);
    // Where nothing is seen, the first press gives up the target and the next one says that there is none.
    game.press(KeyCode::KeyY);
    game.run(2);
    assert!(game.unit().target.is_none() && !game.shows("no target in the middle"));
    game.press(KeyCode::KeyY);
    game.run(2);
    assert!(game.unit().target.is_none() && game.shows("There is no target in the middle of the view"));
    choose(&mut game);
    game.button(MouseButton::Right, ButtonState::Pressed);
    assert!(error(&game) < 0.01, "{}", error(&game));
    game.shove(Vec2::X * 300.0);
    game.run(20);
    assert!((0.02..0.3).contains(&error(&game)), "{}", error(&game));
    game.button(MouseButton::Right, ButtonState::Released);

    game.arm("roof_gun");
    game.run(200);
    game.hold(KeyCode::Space, ButtonState::Pressed);
    game.run(60);
    assert!(game.equipment("roof_gun").trigger);
    // A kill by the own shot ends the contact and the fire at once.
    let name = victim(&game);
    let (own, id, above) = (game.unit().id, game.named(&name).id, game.named(&name).position + DVec3::Y * 40.0);
    let world = &mut game.0.world_mut().resource_mut::<Session>().world;
    world.get_mut(id).unwrap().health = 0.01;
    world.release(&Id("std:shell_120".into()), own, above, DVec3::NEG_Y * 800.0, None).unwrap();
    game.run(10);
    assert!(!game.get::<Session>().world.get(id).unwrap().alive(), "the shell hits");
    assert!(crate::combat::target(game.get::<Session>(), game.unit()).is_none() && !game.equipment("roof_gun").trigger);
    game.run(2);
    assert!(game.shows("DESTROYED") && !game.shows("CLOSURE"), "the data of the target disappear with it");
    // Another target needs another press.
    choose(&mut game);
    assert!(game.unit().target.is_some() && !game.equipment("roof_gun").trigger);
    game.hold(KeyCode::Space, ButtonState::Released);
    game.hold(KeyCode::Space, ButtonState::Pressed);
    game.run(3);
    assert!(game.equipment("roof_gun").trigger);
    game.hold(KeyCode::Space, ButtonState::Released);
    // Fire at a place goes on for as long as the key is held.
    game.0.world_mut().resource_mut::<Session>().order(own, kazakiri_sim::Order::Target(None));
    game.run(5);
    game.hold(KeyCode::Space, ButtonState::Pressed);
    game.run(60);
    assert!(game.unit().target.is_none() && game.equipment("roof_gun").trigger);
}

#[test]
fn the_sight_of_a_ship_looks_past_its_own_masts() {
    // Whether any unit hides a part together with its whole model.
    let hidden = |game: &mut Game, part: &str| {
        let world = game.0.world_mut();
        let named: Vec<Entity> = world.query::<(Entity, &Name)>().iter(world).filter(|(_, n)| n.as_str() == part).map(|(e, _)| e).collect();
        assert!(!named.is_empty(), "no unit has the part {part}");
        let up = |e: &Entity| world.get::<ChildOf>(*e).map(|c| c.parent());
        named.iter().any(|e| std::iter::successors(up(e), up).any(|above| world.get::<Visibility>(above) == Some(&Visibility::Hidden)))
    };
    let mut game = Game::standard();
    for (mission, part, past) in [("std:ship_training", "ciws_aft.ciws_azimuth", true), ("std:tank_training", "turret", false)] {
        game.fly(mission);
        assert!(!hidden(&mut game, part));
        game.button(MouseButton::Right, ButtonState::Pressed);
        game.run(5);
        assert!(game.get::<View>().magnified && hidden(&mut game, part) == past, "{mission}");
        game.button(MouseButton::Right, ButtonState::Released);
        game.run(5);
        assert!(!hidden(&mut game, part), "{mission}: the model comes back");
        game.0.world_mut().resource_mut::<NextState<Screen>>().set(Screen::Menu);
        game.run(5);
    }
}

#[test]
fn a_mouse_button_does_not_stay_down_in_another_window() {
    let folder = trial_packs();
    let mut game = Game::new(folder.path());
    game.fly("extra:patrol");
    game.arm("roof_gun");
    game.run(60);
    game.button(MouseButton::Left, ButtonState::Pressed);
    game.button(MouseButton::Right, ButtonState::Pressed);
    game.run(10);
    assert!(game.equipment("roof_gun").trigger && game.get::<View>().magnified);
    // The buttons come up while another window has the focus, which nobody reports.
    game.0.world_mut().write_message(bevy::window::WindowFocused { window: Entity::PLACEHOLDER, focused: false });
    game.run(3);
    assert_eq!(game.phase(), Some(Phase::Paused));
    game.press(KeyCode::Escape);
    game.run(5);
    assert_eq!(game.phase(), Some(Phase::Running));
    assert!(!game.get::<ButtonInput<MouseButton>>().any_pressed([MouseButton::Left, MouseButton::Right]));
    assert!(!game.equipment("roof_gun").trigger && !game.get::<View>().magnified);
}

#[test]
fn comrades_are_marked_and_their_loss_is_reported() {
    let mut game = Game::standard();
    game.fly("std:convoy");
    game.press(KeyCode::KeyH);
    // The freighters sail on the right side. The mark does not have to share its place with the reticle.
    let way = game.named("petrel").position - game.unit().position;
    let turn = game.unit().forward().angle_between(way) as f32;
    game.shove(Vec2::X * turn * 0.75 / game.get::<Settings>().aim_speed);
    game.run(3);
    assert!(game.shows("Petrel 1."), "a freighter that nobody can board has its name and distance");
    for (name, label) in [("petrel", "Petrel"), ("viper", "Viper")] {
        game.0.world_mut().resource_mut::<Pace>().rate = 4;
        // The event as the simulation reports it, which the screen has to notice.
        let id = game.named(name).id;
        game.0.world_mut().resource_mut::<Session>().events = vec![kazakiri_sim::Event::Destroyed { unit: id, by: None }];
        game.0.world_mut().run_schedule(crate::session::Tick);
        game.run(1);
        assert!(game.shows("has been lost") && game.shows(label), "{name}");
        assert_eq!(game.get::<Pace>().rate, 1);
    }
}

#[test]
fn refused_guns_and_seats_are_explained() {
    let folder = trial_packs();
    let mut game = Game::new(folder.path());
    game.fly("extra:patrol");
    game.arm("roof_gun");
    game.run(60);
    let gun = game.unit().kind.component("roof_gun").unwrap();
    let id = game.unit().id;
    game.0.world_mut().resource_mut::<Session>().world.get_mut(id).unwrap().equipment[gun].count = 0;
    game.press(KeyCode::Space);
    game.run(2);
    assert!(game.shows("EMPTY") && game.shows("GUN") && !game.shows("roof_gun"));
    assert!(!game.shows("no other unit"));
    game.sink("wing");
    game.sink("ship");
    game.run(2);
    game.press(KeyCode::KeyN);
    game.run(1);
    assert!(game.shows("no other unit"));
    // A tank without a jammer and decoys has no keys for them.
    assert!(game.shows("drive forward") && !game.shows("jammer"));
}

#[test]
fn the_wrong_kind_of_target_is_named_before_its_distance() {
    let mut game = Game::standard();
    game.fly("std:strike");
    game.lift("viper", DVec3::Y * 900.0);
    let mut session = game.0.world_mut().resource_mut::<Session>();
    let (blue, red, at) = (session.world.side("blue").unwrap(), session.world.side("red"), session.player().unwrap().position);
    // An aircraft nearer than the shortest range of the missile against ships.
    let jet = session.world.insert(&Id("std:interceptor".into()), red, at + DVec3::NEG_Z * 1300.0, DVec3::NEG_Z * 220.0).unwrap();
    let contact = session.world.observe(blue, jet);
    let own = session.world.player();
    session.order(own, kazakiri_sim::Order::Target(contact));
    game.run(3);
    assert!(game.shows("AIRCRAFT 1.") && game.shows("WRONG KIND OF TARGET") && !game.shows("TOO CLOSE"));
}

#[test]
fn hits_on_the_own_unit_show_their_side_and_heavy_ones_more() {
    let folder = trial_packs();
    let mut game = Game::new(folder.path());
    game.fly("extra:patrol");
    let shot = |game: &mut Game, share: f64| {
        let own = game.unit().id;
        let damage = share * game.unit().kind.def.health;
        let mut session = game.0.world_mut().resource_mut::<Session>();
        session.world.get_mut(own).unwrap().health -= damage;
        session.events = vec![kazakiri_sim::Event::Damaged { unit: own, by: None, damage, from: Some(DVec3::X) }];
        game.0.world_mut().run_schedule(crate::session::Tick);
        game.run(1);
    };
    shot(&mut game, 0.05);
    assert!(game.shows("TAKING HITS  -5 %") && !game.shows("O'CLOCK"));
    shot(&mut game, 0.3);
    assert!(game.shows("HEAVY DAMAGE  -35 %") && !game.shows("TAKING HITS"));
    game.run(60 * 4);
    assert!(!game.shows("HEAVY DAMAGE"));
}

impl Game {
    fn turn_wheel(&mut self, lines: f32) {
        self.0.world_mut().write_message(MouseWheel { unit: MouseScrollUnit::Line, x: 0.0, y: lines, window: Entity::PLACEHOLDER, phase: bevy::input::touch::TouchPhase::Moved });
        self.run(2);
    }

    /// Holds a key for a number of frames.
    fn lean(&mut self, key: KeyCode, frames: usize) {
        self.hold(key, ButtonState::Pressed);
        self.run(frames);
        self.hold(key, ButtonState::Released);
    }
}

#[test]
fn the_large_map_has_the_mouse_while_it_is_open() {
    let folder = trial_packs();
    let mut game = Game::new(folder.path());
    game.fly("extra:patrol");
    let own = game.unit().position;
    let at_home = |game: &Game| game.get::<Atlas>().point().distance(DVec2::new(own.x, own.z)) < 10.0;
    let (distance, sight) = (game.get::<View>().distance, game.unit().sight);
    game.press(KeyCode::Tab);
    game.run(1);
    let half = game.get::<Atlas>().half;
    assert!(at_home(&game) && half >= 5000.0);
    game.turn_wheel(3.0);
    assert!(game.get::<Atlas>().half < half * 0.6 && game.get::<View>().distance == distance);
    game.lean(KeyCode::PageDown, 20);
    assert!(game.get::<Atlas>().half > half * 0.7);
    // To the right on the map is the east, whatever the view shows.
    game.shove(Vec2::new(60.0, 0.0));
    let east = game.get::<Atlas>().point();
    assert!(east.x > own.x + 300.0 && (east.y - own.z).abs() < 30.0);
    game.lean(KeyCode::ArrowUp, 20);
    let north = game.get::<Atlas>().point();
    assert!(north.y < east.y - 300.0 && (north.x - east.x).abs() < 1.0);
    assert_eq!(game.unit().sight, sight, "the view stands still");
    // The left button chooses, and a tank has no weapon for mere places.
    let shells = game.equipment("gun").count;
    game.click();
    assert!(game.shows("No weapon of this unit fires at places") && game.unit().spot.is_none());
    game.run(60);
    assert_eq!(game.equipment("gun").count, shells, "the button of the map does not fire");
    game.press(KeyCode::Home);
    assert!(at_home(&game));
    game.press(KeyCode::Tab);
    game.turn_wheel(-2.0);
    game.shove(Vec2::new(60.0, 0.0));
    assert!(game.get::<View>().distance > distance && game.unit().sight != sight);
}

#[test]
fn a_howitzer_is_led_by_the_map() {
    let folder = packs(&[(
        "missions/battery.toml",
        "name = 'Battery'\nmap = 'std:lowlands'\nplayer = 'howitzer'\nsides = { blue = { name = 'Blue', color = '#4f9dff', enemies = ['red'] }, red = { name = 'Red', color = '#ff5a4f' } }
        units.howitzer = { unit = 'std:howitzer', side = 'blue', start = { at = [-6450, -3300] }, set_up = true }
        units.scout = { unit = 'std:tank', side = 'blue', start = { at = [-6550, -3300] } }
        units.foe = { unit = 'std:truck', side = 'red', start = { at = [-5240, -4094] } }",
    )]);
    let mut game = Game::new(folder.path());
    game.fly("extra:battery");
    assert_eq!(game.unit().kind.id.0, "std:howitzer");
    game.press(KeyCode::Tab);
    game.run(1);
    assert!(game.get::<Atlas>().half > 15_000.0, "the map shows all towns within the reach of the gun");
    assert!(game.shows("CHOOSE A PLACE OR TARGET ON THE MAP"));
    let shells = game.equipment("gun").count;
    game.press(KeyCode::Space);
    game.run(30);
    assert_eq!(game.equipment("gun").count, shells, "what the player looks at does not count on the map");

    // A place five kilometres to the west.
    game.lean(KeyCode::PageUp, 50);
    game.lean(KeyCode::ArrowLeft, 30);
    let place = game.get::<Atlas>().point();
    game.press(KeyCode::Enter);
    game.run(2);
    let spot = game.unit().spot.expect("a chosen place");
    assert!(DVec2::new(spot.x, spot.z).distance(place) < 1.0 && game.shows("FLIGHT") && game.shows("SPREAD"));
    game.hold(KeyCode::Space, ButtonState::Pressed);
    game.run(60 * 20);
    game.hold(KeyCode::Space, ButtonState::Released);
    assert!(game.equipment("gun").count < shells && game.shows("UNDER WAY") && game.shows("IMPACT IN"));

    // The scout is far too near to this place.
    let near = game.named("scout").position + DVec3::new(-30.0, 0.0, 0.0);
    let id = game.unit().id;
    game.0.world_mut().resource_mut::<Session>().order(id, kazakiri_sim::Order::Spot(Some(DVec2::new(near.x, near.z))));
    game.run(3);
    assert!(!game.shows("FRIENDLY UNITS NEAR"), "a flat shot is no high arc");
    game.0.world_mut().resource_mut::<Session>().order(id, kazakiri_sim::Order::Spot(Some(place)));
    let scout = game.named("scout").id;
    game.0.world_mut().resource_mut::<Session>().world.get_mut(scout).unwrap().position = spot + DVec3::X * 100.0;
    game.run(3);
    assert!(game.shows("FRIENDLY UNITS NEAR"));

    // The cursor on a contact chooses it, and the key for nothing clears it.
    let (blue, foe) = (game.get::<Session>().world.side("blue").unwrap(), game.named("foe").id);
    let contact = game.0.world_mut().resource_mut::<Session>().world.observe(blue, foe);
    game.press(KeyCode::Home);
    let to = game.named("foe").position - game.unit().position;
    game.0.world_mut().resource_mut::<Atlas>().look(DVec2::new(to.x, to.z), 1.0);
    game.press(KeyCode::Enter);
    game.run(1);
    assert!(contact.is_some() && game.unit().target == contact && game.unit().spot.is_none() && game.shows("VEHICLE"));
    game.press(KeyCode::Backspace);
    game.run(1);
    assert!(game.unit().target.is_none() && game.unit().spot.is_none());
}

#[test]
fn an_aircraft_keeps_its_stick_while_the_map_is_open() {
    let mut game = Game::standard();
    game.fly("std:strike");
    game.lift("viper", DVec3::Y * 900.0);
    game.press(KeyCode::Tab);
    game.run(1);
    let place = game.get::<Atlas>().point();
    game.shove(Vec2::new(40.0, 0.0));
    assert!(game.get::<Hands>().stick.x > 0.0 && game.get::<Atlas>().point().distance(place) < 1.0);
    let stick = game.get::<Hands>().stick;
    game.button(MouseButton::Right, ButtonState::Pressed);
    game.shove(Vec2::new(0.0, 40.0));
    assert!(game.get::<Hands>().stick == stick && game.get::<Atlas>().point().y > place.y + 1000.0);
    game.button(MouseButton::Right, ButtonState::Released);
}

/// Texts on the instruments in the last frame.
#[derive(Resource, Default)]
struct Written(Vec<(String, Color)>);

impl Game {
    /// Keeps what is written on the instruments from now on.
    fn read_instruments(&mut self) {
        self.0.init_resource::<Written>().add_systems(Update, (|ink: Res<crate::ink::Ink>, mut written: ResMut<Written>| written.0 = ink.texts.clone()).after(crate::canvas::Draw).before(crate::ink::print));
    }

    fn reads(&self, text: &str) -> bool {
        self.get::<Written>().0.iter().any(|t| t.0 == text)
    }

    /// Takes the aircraft of the player into the air at an offset from a unit, with its nose to the north.
    fn lift(&mut self, name: &str, offset: DVec3) {
        let (at, id) = (self.named(name).position + offset, self.unit().id);
        let mut session = self.0.world_mut().resource_mut::<Session>();
        let unit = session.world.get_mut(id).unwrap();
        let MotionState::Aircraft(state) = &mut unit.motion else { panic!("{name} does not fly") };
        let velocity = DVec3::NEG_Z * 220.0;
        (state.position, state.velocity, state.attitude, state.on_wheels, state.gear) = (at, velocity, kazakiri_sim::flight::facing(velocity), false, 0.0);
        (unit.position, unit.velocity, unit.attitude) = (at, velocity, state.attitude);
        self.0.world_mut().resource_mut::<Hands>().controls.gear = false;
    }
}

#[test]
fn instruments_replace_the_flat_displays() {
    let mut game = Game::standard();
    game.read_instruments();
    game.fly("std:strike");
    game.press(KeyCode::KeyH);
    game.run(5);
    assert!(game.shows(" kt") && game.shows("POWER") && !game.reads("STORES"));
    game.press(KeyCode::KeyV);
    game.run(2);
    assert!(!game.shows(" kt") && !game.shows("POWER") && game.shows("Objectives"), "only texts of the mission remain");
    // Nothing can be released on the ground.
    let missing: Vec<&str> = ["STORES", "GANNET 4", "WAIT", "RADAR", "COURSE", "0:00"].into_iter().filter(|t| !game.reads(t)).collect();
    assert!(missing.is_empty(), "{missing:?} in {:?}", game.get::<Written>().0);
    game.press(KeyCode::Digit2);
    assert!(game.reads("GUN 675") && !game.reads("GANNET 4"), "the glass names the chosen weapon");
    game.press(KeyCode::Digit1);

    // The head at the panel does not see the glass any more.
    let fov = |game: &mut Game| {
        let mut cameras = game.0.world_mut().query::<&Projection>();
        let Projection::Perspective(p) = cameras.iter(game.0.world()).next().unwrap() else { panic!("the camera has no perspective") };
        p.fov
    };
    let wide = fov(&mut game);
    game.press(KeyCode::KeyZ);
    game.run(90);
    assert!(game.shows("0 kt") && fov(&mut game) < wide * 0.6);
    game.press(KeyCode::KeyZ);
    game.run(90);
    assert!(!game.shows(" kt") && (fov(&mut game) - wide).abs() < 1e-3);

    let turn = |game: &mut Game, lines: f32| {
        game.0.world_mut().write_message(MouseWheel { unit: MouseScrollUnit::Line, x: 0.0, y: lines, window: Entity::PLACEHOLDER, phase: bevy::input::touch::TouchPhase::Moved });
        game.run(2);
    };
    turn(&mut game, 20.0);
    assert!(fov(&mut game) < wide * 0.5);
    turn(&mut game, -20.0);

    // The first screen with several pages shows the next one, and comes back to the first.
    game.press(KeyCode::KeyM);
    assert!(!game.reads("STORES") && game.reads("GEAR DOWN") && game.reads("RADAR"));
    game.press(KeyCode::KeyM);
    assert!(game.reads("STORES") && !game.reads("GEAR DOWN"));
    game.press(KeyCode::KeyV);
    game.run(2);
    assert!(game.shows(" kt") && !game.reads("STORES"));
}

#[test]
fn aircraft_without_instruments_keep_the_flat_displays() {
    let model = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packs/std/models/fighter/model.toml")).unwrap();
    let bare = format!("{}\n[flames]{}", model.split("[instruments]").next().unwrap(), model.split("[flames]").nth(1).unwrap());
    let folder = packs(&[("models/bare/model.toml", &bare), ("units/bare.toml", "extends = 'std:interceptor'\nmodel = 'extra:bare'"), ("missions/bare.toml", "extends = 'std:training'\nunits.viper.unit = 'extra:bare'")]);
    std::fs::copy(folder.path().join("std/models/fighter/fighter.glb"), folder.path().join("extra/models/bare/fighter.glb")).unwrap();
    let mut game = Game::new(folder.path());
    game.read_instruments();
    game.fly("extra:bare");
    game.press(KeyCode::KeyV);
    game.run(2);
    assert!(game.get::<View>().cockpit && game.shows(" kt") && game.shows("POWER") && game.get::<Written>().0.is_empty());
    let look = game.get::<View>().bent;
    game.press(KeyCode::KeyZ);
    game.run(20);
    assert_eq!(game.get::<View>().bent, look, "there is no panel to lean to");
}

#[test]
fn alarms_never_disappear_while_a_missile_attacks() {
    let mut game = Game::standard();
    game.read_instruments();
    game.fly("std:strike");
    game.press(KeyCode::KeyH);
    game.lift("destroyer", DVec3::new(-1500.0, 900.0, 11_000.0));
    let hunted = |game: &Game| {
        let world = &game.get::<Session>().world;
        world.threats(world.player()).iter().any(|t| t.role == RadarRole::Seeker)
    };
    for _ in 0..60 * 40 {
        if hunted(&game) {
            break;
        }
        game.run(1);
    }
    assert!(hunted(&game) && game.unit().alive(), "the destroyer shoots at the aircraft");
    let watch = |game: &mut Game, sees: fn(&mut Game) -> bool, what: &str| {
        for i in 0..30 {
            game.run(1);
            assert!(!hunted(game) || sees(game), "{what} in frame {i}");
        }
    };
    watch(&mut game, |g| g.shows("MISSILE"), "the picture from outside");
    game.press(KeyCode::Tab);
    watch(&mut game, |g| g.shows("MISSILE"), "the picture beside the large map");
    game.press(KeyCode::Tab);
    game.press(KeyCode::KeyV);
    game.run(1);
    watch(&mut game, |g| g.get::<Written>().0.iter().any(|t| t.0.contains("MISSILE") && t.1.alpha() > 0.5) && g.reads("M"), "the glass and the scope");
    game.press(KeyCode::KeyZ);
    game.run(60);
    watch(&mut game, |g| g.shows("MISSILE"), "the picture at the panel");
}

/// Runs a mission at a rate up to a time in the simulation, and tells the exact time with the place of the ship.
fn ship_after(rate: u32, seconds: f64) -> (f64, kazakiri_sim::glam::DVec3) {
    let folder = trial_packs();
    let mut game = Game::new(folder.path());
    game.0.world_mut().resource_mut::<Pace>().budget = f64::INFINITY;
    game.fly("extra:convoy");
    game.0.world_mut().resource_mut::<Pace>().rate = rate;
    while game.time() < seconds {
        game.run(1);
    }
    let world = &game.get::<Session>().world;
    (world.time(), world.find("ship").unwrap().position)
}

#[test]
fn accelerated_time_takes_the_same_steps() {
    let (slow, fast) = (ship_after(1, 12.0), ship_after(8, 12.0));
    // Frames end at different steps, during which the ship moves on evenly.
    let speed = (fast.1 - slow.1).length() / (fast.0 - slow.0).abs().max(1e-9);
    assert!(fast.0 != slow.0 || fast.1 == slow.1, "equal steps lead to equal places");
    assert!(fast.0 == slow.0 || (5.0..8.0).contains(&speed), "{speed} m/s between {slow:?} and {fast:?}");
}

#[test]
fn unusual_models_are_loaded() {
    let model = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packs/std/models/fighter/model.toml")).unwrap();
    let unit = |name: &str| format!("extends = 'std:interceptor'\nname = 'Test'\nmodel = 'extra:{name}'");
    let mission = |name: &str| format!("extends = 'std:training'\nunits.viper.unit = 'extra:{name}'");
    let folder = packs(&[("models/flat.toml", &model), ("models/deep/model.toml", &model), ("units/flat.toml", &unit("flat")), ("units/deep.toml", &unit("deep")), ("missions/flat.toml", &mission("flat")), ("missions/deep.toml", &mission("deep"))]);
    let original = std::fs::read(folder.path().join("std/models/fighter/fighter.glb")).unwrap();
    std::fs::write(folder.path().join("extra/models/fighter.glb"), &original).unwrap();
    std::fs::write(folder.path().join("extra/models/deep/fighter.glb"), with_missing_picture(&original)).unwrap();
    let mut game = Game::new(folder.path());
    game.fly("extra:flat");
    assert!(game.get::<Wardrobe>().loaded(&"extra:flat".into(), game.get::<AssetServer>()));
    game.press(KeyCode::Escape);
    game.press(KeyCode::ArrowUp);
    game.press(KeyCode::Enter);
    game.wait_for(None);
    // The picture never arrives, but the mission begins.
    game.fly("extra:deep");
    assert!(!game.get::<Wardrobe>().loaded(&"extra:deep".into(), game.get::<AssetServer>()));
}

/// Gives every material of a GLB file a picture that does not exist.
fn with_missing_picture(glb: &[u8]) -> Vec<u8> {
    let number = |at: usize| u32::from_le_bytes(glb[at..at + 4].try_into().unwrap()) as usize;
    let end = 20 + number(12);
    let mut content: serde_json::Value = serde_json::from_slice(&glb[20..end]).unwrap();
    content["images"] = serde_json::json!([{ "uri": "nothing.png" }]);
    content["textures"] = serde_json::json!([{ "source": 0 }]);
    for material in content["materials"].as_array_mut().unwrap() {
        material["pbrMetallicRoughness"]["baseColorTexture"] = serde_json::json!({ "index": 0 });
    }
    let mut json = content.to_string();
    json += &" ".repeat(json.len().next_multiple_of(4) - json.len());
    let mut all = b"glTF".to_vec();
    for part in [2, (20 + json.len() + glb.len() - end) as u32, json.len() as u32] {
        all.extend(part.to_le_bytes());
    }
    all.extend(b"JSON");
    all.extend(json.as_bytes());
    all.extend(&glb[end..]);
    all
}

#[test]
fn loading_can_be_left() {
    let mut game = Game::standard();
    game.choose("std:strike");
    game.press(KeyCode::Enter);
    assert_eq!(game.phase(), Some(Phase::Loading));
    game.press(KeyCode::Escape);
    assert_eq!(game.phase(), None);
    game.fly("std:training");
}

#[test]
fn long_lists_follow_the_choice_and_the_wheel() {
    let files: Vec<(String, String)> = (0..30).map(|i| (format!("missions/m{i:02}.toml"), format!("extends = 'std:training'\nname = 'A mission with a rather long name that needs two lines {i}'\norder = {}", 100 + i))).collect();
    let folder = packs(&files.iter().map(|(path, text)| (path.as_str(), text.as_str())).collect::<Vec<_>>());
    let mut game = Game::new(folder.path());
    let count = game.get::<Menu>().missions.len();
    let visible = Rect::from_corners(Vec2::new(0.0, 60.0), Vec2::new(WINDOW.x, WINDOW.y - 40.0));
    let check = |game: &mut Game| {
        game.run(3);
        let area = game.area(Act::Choose(game.get::<Menu>().chosen));
        assert!(visible.contains(area.min) && visible.contains(area.max), "row {} is at {area:?}", game.get::<Menu>().chosen);
        area
    };
    for _ in 1..count {
        game.press(KeyCode::ArrowDown);
        check(&mut game);
    }
    assert_eq!(game.get::<Menu>().chosen, count - 1);
    let last = check(&mut game);
    game.point(last.center());
    for _ in 0..100 {
        game.0.world_mut().write_message(MouseWheel { unit: MouseScrollUnit::Line, x: 0.0, y: 1.0, window: Entity::PLACEHOLDER, phase: bevy::input::touch::TouchPhase::Moved });
        game.run(1);
    }
    assert_eq!(game.get::<Menu>().chosen, count - 1, "the wheel moves the list and not the choice");
    let first = game.area(Act::Choose(0));
    assert!(visible.contains(first.min) && visible.contains(first.max), "the first row is at {first:?}");
    game.point(first.center());
    game.click();
    check(&mut game);
    assert_eq!(game.get::<Menu>().chosen, 0);
}
