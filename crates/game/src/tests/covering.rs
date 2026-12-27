//! The large map shares the picture with the other displays.

use super::*;
use crate::canvas::Canvas;
use crate::hud;
use crate::words::Words;
use bevy::window::WindowResized;

/// One unit of every kind that a player can lead, in the order of its key.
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
";

impl Game {
    fn resize(&mut self, size: Vec2) {
        let mut windows = self.0.world_mut().query_filtered::<(Entity, &mut Window), With<PrimaryWindow>>();
        let (window, mut state) = windows.single_mut(self.0.world_mut()).unwrap();
        state.resolution.set(size.x, size.y);
        self.0.world_mut().write_message(WindowResized { window, width: size.x, height: size.y });
        self.run(2);
        assert!((self.get::<Canvas>().size * self.get::<UiScale>().0 - size).abs().max_element() < 0.1, "the displays fill {size}");
    }

    fn speak(&mut self, language: &str) {
        self.0.world_mut().resource_mut::<Settings>().language = language.into();
        self.0.insert_resource(Words::of(language));
    }

    /// Hits the unit of the player from the east, so lightly that several hits together are no heavy damage.
    fn strike(&mut self) {
        let own = self.unit().id;
        let damage = 0.011* self.unit().kind.def.health;
        let mut session = self.0.world_mut().resource_mut::<Session>();
        session.world.get_mut(own).unwrap().health -= damage;
        session.events = vec![kazakiri_sim::Event::Damaged { unit: own, by: None, damage, from: Some(DVec3::X) }];
        self.0.world_mut().run_schedule(crate::session::Tick);
    }
}

#[test]
fn nothing_from_outside_lies_on_the_large_map() {
    let folder = packs(&[("missions/fleet.toml", FLEET)]);
    let mut game = Game::new(folder.path());
    game.0.world_mut().resource_mut::<Pace>().budget = f64::INFINITY;
    game.fly("extra:fleet");
    let mut led = vec![];
    for _ in 0..5 {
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
    assert_eq!(led.len(), 5, "every kind of control takes part: {led:?}");
    assert!(!game.get::<hud::Show>().large_map);
}
