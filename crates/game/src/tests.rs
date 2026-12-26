//! The complete game without a renderer, played with synthetic keys and mouse movements.

use crate::hud::Show;
use crate::menu::Menu;
use crate::panels::{Act, Button};
use crate::pilot::Hands;
use crate::place::{Phase, Screen};
use crate::session::{Chosen, Content, Notice, Seed, Session};
use crate::settings::Settings;
use crate::view::{self, View};
use crate::{furnish, models::Wardrobe};
use bevy::input::ButtonState;
use bevy::input::keyboard::{Key, KeyboardInput};
use bevy::input::mouse::{MouseButtonInput, MouseScrollUnit, MouseWheel};
use bevy::log::LogPlugin;
use bevy::prelude::*;
use bevy::render::RenderPlugin;
use bevy::render::pipelined_rendering::PipelinedRenderingPlugin;
use bevy::render::settings::{RenderCreation, WgpuSettings};
use bevy::time::TimeUpdateStrategy;
use bevy::window::{ExitCondition, PrimaryWindow, WindowResolution};
use bevy::winit::WinitPlugin;
use kazakiri_data::Id;
use std::path::Path;
use std::sync::Arc;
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

struct Game(App);

impl Game {
    fn new(packs: &Path) -> Game {
        let kazakiri_check::Content { library, kinds, playable, problems, .. } = kazakiri_check::load(packs);
        let menu = Menu::new(&library, "en", playable, problems.iter().map(|p| p.to_string()).collect());
        let window = Window { resolution: WindowResolution::new(WINDOW.x as u32, WINDOW.y as u32), ..default() };
        let plugins = DefaultPlugins
            .set(AssetPlugin { file_path: packs.to_string_lossy().into_owned(), ..default() })
            .set(RenderPlugin { render_creation: RenderCreation::Automatic(Box::new(WgpuSettings { backends: None, ..default() })), ..default() })
            .set(WindowPlugin { primary_window: Some(window), exit_condition: ExitCondition::DontExit, ..default() })
            .disable::<WinitPlugin>()
            .disable::<LogPlugin>()
            .disable::<PipelinedRenderingPlugin>();
        let mut app = App::new();
        app.add_plugins(plugins);
        app.insert_resource(Chosen(menu.missions[0].clone())).insert_resource(Seed(Some(1))).insert_state(Screen::Menu);
        furnish(&mut app, Content { library: Arc::new(library), kinds, packs: packs.into() }, Settings { language: "en".into(), ..default() }, menu);
        app.insert_resource(Show::at_first()).insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(1.0 / 60.0)));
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

    fn click(&mut self) {
        for state in [ButtonState::Pressed, ButtonState::Released] {
            self.0.world_mut().write_message(MouseButtonInput { button: MouseButton::Left, state, window: Entity::PLACEHOLDER });
            self.run(1);
        }
        self.run(1);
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
        for _ in 0..20_000 {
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
