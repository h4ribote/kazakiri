//! The displays share the picture with each other and with the large map.

use super::*;
use crate::canvas::Canvas;
use crate::hud;
use crate::panels::Log;
use crate::words::Words;
use bevy::window::WindowResized;
use kazakiri_sim::Event;

/// One unit of every kind that a player can lead, and a ship before a beach, in the order of its key. The last one has no speed.
const FLEET: &str = "
name = 'Fleet'
order = 904
map = 'std:kalvessa'
player = 'heron'
[sides.blue]
name = 'Blue'
color = '#4f9dff'
enemies = []
[units.heron]
unit = 'std:helicopter'
side = 'blue'
start = { at = [1087, -3024], heading = '273deg' }
playable = true
[units.scout]
unit = 'std:scout_car'
side = 'blue'
start = { at = [1180, -3024], heading = '267deg' }
playable = true
[units.kestrel]
unit = 'std:missile_boat'
side = 'blue'
start = { at = [-9000, -9200], heading = '275deg', speed = '10kt' }
playable = true
[units.viper]
unit = 'std:interceptor'
side = 'blue'
start = { at = [-6000, -6000], heading = '90deg', altitude = '2000m', speed = '220m/s' }
playable = true
[units.eye]
unit = 'std:drone'
side = 'blue'
start = { at = [-6500, -2000], heading = '90deg', altitude = '900m', speed = '45m/s' }
playable = true
[units.pelican]
unit = 'std:landing_craft'
side = 'blue'
start = { at = [200, -6850], heading = '0deg', speed = '4kt' }
playable = true
[units.argus]
unit = 'std:radar_plane'
side = 'blue'
start = { at = [-7000, -9000], heading = '90deg', altitude = '6000m', speed = '180m/s' }
playable = true
[units.merlin]
unit = 'std:team_kite'
side = 'blue'
start = { at = [1000, 6000], heading = '10deg' }
playable = true
";

impl Game {
    pub(super) fn resize(&mut self, size: Vec2) {
        let mut windows = self.0.world_mut().query_filtered::<(Entity, &mut Window), With<PrimaryWindow>>();
        let (window, mut state) = windows.single_mut(self.0.world_mut()).unwrap();
        state.resolution.set(size.x, size.y);
        self.0.world_mut().write_message(WindowResized { window, width: size.x, height: size.y });
        self.run(2);
        assert!((self.get::<Canvas>().size * self.get::<UiScale>().0 - size).abs().max_element() < 0.1, "the displays fill {size}");
    }

    pub(super) fn speak(&mut self, language: &str) {
        self.0.world_mut().resource_mut::<Settings>().language = language.into();
        self.0.insert_resource(Words::of(language));
    }

    /// Hits the unit of the player from the east, so lightly that several hits together are no heavy damage.
    fn strike(&mut self) {
        let own = self.unit().id;
        let damage = 0.011* self.unit().kind.def.health;
        let mut session = self.0.world_mut().resource_mut::<Session>();
        session.world.get_mut(own).unwrap().health -= damage;
        session.events = vec![Event::Damaged { unit: own, by: None, damage, from: Some(DVec3::X) }];
        self.0.world_mut().run_schedule(crate::session::Tick);
    }

    /// Lets five messages arrive at once that begin with their numbers.
    fn call(&mut self, text: &str) {
        let plain = |text: String| kazakiri_data::Text::Plain(text);
        self.0.world_mut().resource_mut::<Session>().events = (0..5).map(|i| Event::Message { from: Some(plain("HQ".into())), text: plain(format!("M{i} {text}")) }).collect();
        self.0.world_mut().run_schedule(crate::session::Tick);
        self.run(1);
    }
}

#[test]
fn messages_end_above_the_speed() {
    let folder = packs(&[("missions/fleet.toml", FLEET)]);
    let mut game = Game::new(folder.path());
    game.0.world_mut().resource_mut::<Pace>().budget = f64::INFINITY;
    game.fly("extra:fleet");
    let long = "ケストレルは遠くから操る無人機だ。V でカメラからの景色になる。A と D で曲がり、城跡の円へ向かえ。";
    let texts = [("ja", long), ("en", "Kestrel is a drone that you steer from afar. V shows what its camera sees. Turn with A and D, and head for the circle around the castle.")];
    for _ in 0..7 {
        for ((language, text), size, map) in texts.into_iter().flat_map(|t| [Vec2::new(960.0, 540.0), Vec2::new(1130.0, 850.0)].into_iter().flat_map(move |s| [false, true].map(|m| (t, s, m)))) {
            game.speak(language);
            game.resize(size);
            if game.get::<hud::Show>().large_map != map {
                game.press(KeyCode::Tab);
            }
            game.call(text);
            let place = format!("{} in {language} at {size}, map: {map}", game.unit().name);
            let canvas = game.get::<Canvas>();
            let speed = [" kt", " km/h"].iter().find_map(|unit| canvas.background(unit)).unwrap_or_else(|| panic!("no speed for {place}"));
            let shown: Vec<(usize, Rect)> = (0..5).filter_map(|i| Some((i, canvas.background(&format!("M{i} "))?))).collect();
            assert!(shown.len() >= if map { 1 } else { 2 } && shown.iter().rev().zip((0..5).rev()).all(|((i, _), newest)| *i == newest), "{shown:?} for {place}");
            for (i, area) in shown {
                assert!(area.intersect(speed).is_empty(), "message {i} at {area:?} lies on the speed at {speed:?} for {place}");
            }
        }
        if game.get::<hud::Show>().large_map {
            game.press(KeyCode::Tab);
        }
        game.press(KeyCode::KeyN);
        game.run(2);
    }
}

/// Area of an entity in the window.
fn place_of(game: &Game, entity: Entity) -> Rect {
    let entity = game.0.world().entity(entity);
    Rect::from_center_size(entity.get::<UiGlobalTransform>().unwrap().translation, entity.get::<ComputedNode>().unwrap().size)
}

#[test]
fn the_pause_shows_the_last_messages_beside_its_buttons() {
    let mut game = Game::standard();
    game.fly("std:training");
    game.0.world_mut().resource_mut::<hud::Radio>().said.clear();
    game.press(KeyCode::Escape);
    let logs = |game: &mut Game| game.0.world_mut().query::<(&Log, &Children)>().iter(game.0.world()).map(|(_, c)| c[0]).collect::<Vec<_>>();
    assert!(logs(&mut game).is_empty(), "nothing was said yet");
    game.press(KeyCode::Escape);
    for (language, text) in [("ja", "ケストレルは遠くから操る無人機だ。V でカメラからの景色になる。A と D で曲がり、城跡の円へ向かえ。"), ("en", "Kestrel is a drone that you steer from afar. V shows what its camera sees. Turn with A and D, and head for the castle.")] {
        game.speak(language);
        for batch in ["first", "second", "third"] {
            game.call(&format!("{batch} {text}"));
        }
        assert_eq!(game.get::<hud::Radio>().said.len(), 10);
        game.press(KeyCode::Escape);
        assert_eq!(game.phase(), Some(Phase::Paused));
        // The window can change its size meanwhile.
        for size in [Vec2::new(960.0, 540.0), Vec2::new(1130.0, 850.0), Vec2::new(1920.0, 1080.0)] {
            game.resize(size);
            let place = format!("{language} at {size}");
            assert!(game.shows(Words::of(language).last_messages) && game.shows("HQ") && game.shows("M4 third") && game.shows("M0 third") && !game.shows("first"), "{place}");
            let log = logs(&mut game);
            assert_eq!(log.len(), 1, "{place}");
            let log = place_of(&game, log[0]);
            let button = game.0.world_mut().query::<(&Button, &ChildOf)>().iter(game.0.world()).find(|b| b.0.0 == Act::Resume).unwrap().1.parent();
            assert!(log.min.cmpge(Vec2::ZERO).all() && log.max.y <= size.y && log.max.x < place_of(&game, button).min.x, "{log:?} for {place}");
            // Its texts lie in it, with the newest at the bottom.
            let newest = game.0.world_mut().query::<(Entity, &Text)>().iter(game.0.world()).filter(|(_, t)| t.0.starts_with("M4 third")).map(|(e, _)| e).collect::<Vec<_>>();
            assert!(newest.iter().any(|e| { let text = place_of(&game, *e); log.contains(text.min) && log.contains(text.max) && log.max.y - text.max.y < 30.0 * game.get::<UiScale>().0 }), "{place}");
        }
        game.press(KeyCode::Escape);
        assert!(logs(&mut game).is_empty());
    }
}

#[test]
fn nothing_from_outside_lies_on_the_large_map() {
    let folder = packs(&[("missions/fleet.toml", FLEET)]);
    let mut game = Game::new(folder.path());
    game.0.world_mut().resource_mut::<Pace>().budget = f64::INFINITY;
    game.fly("extra:fleet");
    let mut led = vec![];
    for _ in 0..8 {
        game.press(KeyCode::Tab);
        let (name, handling) = (game.unit().name.clone(), game.get::<Hands>().handling);
        led.push(handling);
        for (language, size, cockpit) in ["ja", "en"].into_iter().flat_map(|l| [Vec2::new(1600.0, 900.0), Vec2::new(960.0, 540.0)].into_iter().flat_map(move |s| [false, true].map(|c| (l, s, c)))) {
            game.speak(language);
            game.resize(size);
            if game.get::<View>().cockpit != cockpit {
                game.press(KeyCode::KeyV);
            }
            // A hit ends the acceleration.
            game.strike();
            game.0.world_mut().resource_mut::<Pace>().rate = 2;
            game.run(1);
            let place = format!("{name} in {language} at {size}, cockpit: {cockpit}");
            let words = Words::of(language);
            assert!(game.shows(words.struck), "the hit stays for {place}");
            assert!(game.shows(&format!("{} 2x", words.time)), "the acceleration stays for {place}");
            // In the cockpit the glass gives this hint.
            if name == "heron" && !cockpit {
                assert!(game.shows(words.climb_to_start), "the hint stays for {place}");
            }
            let canvas = game.get::<Canvas>();
            let (map, around) = (crate::atlas::area(canvas.size, handling), canvas.around_map());
            assert!(around.len() >= 4,"only {around:?} for {place}");
            for (text, area) in around {
                assert!(area.intersect(map).is_empty(), "{text:?} at {area:?} lies on the map at {map:?} for {place}");
            }
        }
        if game.get::<View>().cockpit {
            game.press(KeyCode::KeyV);
        }
        game.press(KeyCode::Tab);
        game.press(KeyCode::KeyN);
        game.run(2);
    }
    led.sort_by_key(|h| *h as usize);
    led.dedup();
    assert_eq!(led.len(), 7, "every kind of control takes part: {led:?}");
    assert!(!game.get::<hud::Show>().large_map);
}
