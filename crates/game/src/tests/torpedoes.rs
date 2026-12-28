//! Torpedoes and depth rockets by keys: a sound as a target, the release, what the display tells of them, and noisemakers.

use super::{Game, packs};
use crate::combat::{target, target_sound};
use crate::pace::Pace;
use crate::session::Session;
use bevy::input::ButtonState;
use bevy::prelude::*;
use kazakiri_data::unit::Class;
use kazakiri_sim::Event;
use kazakiri_sim::glam::DVec3;

const DUEL: &str = r##"
name = "Duel"
map = "std:archipelago"
player = "own"
[sides.blue]
name = "Blue"
color = "#4f9dff"
enemies = ["red"]
[sides.red]
name = "Red"
color = "#ff5a4f"
[units.own]
unit = "std:submarine"
side = "blue"
start = { at = [-12000, -1000], heading = "20deg", speed = "5kt", depth = "40m" }
[units.hunter]
unit = "std:corvette"
side = "blue"
playable = true
start = { at = [-14000, -3500], heading = "20deg", speed = "8kt" }
[units.prey]
unit = "std:freighter"
side = "red"
start = { at = [-11000, 2200], heading = "110deg", speed = "9kt" }
[objectives.look]
text = "Look"
[triggers.end]
when = { time = "3600s" }
do = [{ complete = "look" }]
"##;

fn torpedoes(game: &Game) -> usize {
    game.get::<Session>().world.units().iter().filter(|u| u.alive() && u.class() == Class::Torpedo).count()
}

#[test]
fn a_sound_becomes_the_target_of_a_torpedo_by_keys() {
    let folder = packs(&[("missions/duel.toml", DUEL)]);
    let mut game = Game::new(folder.path());
    game.fly("extra:duel");
    game.run(60 * 30);
    game.press(KeyCode::KeyT);
    game.run(3);
    let chosen = |game: &Game| (target(game.get::<Session>(), game.unit()).is_some(), target_sound(game.get::<Session>(), game.unit()).is_some());
    assert_eq!(chosen(&game), (false, true), "only a sound is known");
    assert!(game.shows("about ") && game.shows("READY TO LAUNCH"));
    game.press(KeyCode::Space);
    assert_eq!((torpedoes(&game), game.equipment("torpedo").count), (1, 15));
    game.run(60 * 3);
    assert!(game.shows("TORPEDO 1  ON WIRE"));
    // Too fast for the wire, the boat leaves the torpedo to itself.
    let own = game.unit().id;
    game.0.world_mut().resource_mut::<Session>().world.get_mut(own).unwrap().velocity *= 4.0;
    game.run(30);
    assert!(game.shows("TORPEDO 1  SEARCHES ALONE"));
}

#[test]
fn a_hostile_torpedo_is_an_alarm_and_the_key_for_decoys_fits_it() {
    let folder = packs(&[("missions/duel.toml", DUEL)]);
    let mut game = Game::new(folder.path());
    game.fly("extra:duel");
    game.press(KeyCode::KeyN);
    game.run(20);
    assert_eq!(game.unit().name, "hunter");
    let left = |game: &Game| ["noisemaker", "decoy"].map(|name| game.equipment(name).count);
    let full = left(&game);
    game.press(KeyCode::KeyC);
    assert_eq!(left(&game), [full[0], full[1] - 1], "chaff without a torpedo");
    game.0.world_mut().resource_mut::<Pace>().rate = 4;
    let ahead = game.unit().position.with_y(-10.0) + game.unit().forward() * 1800.0;
    let mut session = game.0.world_mut().resource_mut::<Session>();
    let red = session.world.side("red");
    session.world.insert(&"std:torpedo".into(), red, ahead, DVec3::Z * 28.0).unwrap();
    game.run(60 * 2);
    assert!(game.shows("TORPEDO  0") || game.shows("TORPEDO  3"), "the alarm tells the bearing");
    assert_eq!(game.get::<Pace>().rate, 1);
    game.press(KeyCode::KeyC);
    assert_eq!(left(&game), [full[0] - 1, full[1] - 1]);
}

#[test]
fn a_ping_and_a_held_key_send_a_pattern_of_depth_rockets_at_a_boat() {
    let mission = DUEL.replace("player = \"own\"", "player = \"hunter\"\nplayer_must_survive = false").replace("\"std:freighter\"", "\"std:red_submarine\"").replace("at = [-11000, 2200], heading = \"110deg\", speed = \"9kt\"", "at = [-13300, -1700], heading = \"110deg\", speed = \"4kt\", depth = \"40m\"");
    let folder = packs(&[("missions/duel.toml", &mission)]);
    let mut game = Game::new(folder.path());
    game.fly("extra:duel");
    game.press(KeyCode::KeyP);
    game.arm("gun");
    game.press(KeyCode::KeyT);
    game.run(60 * 6);
    assert!(target(game.get::<Session>(), game.unit()).is_some_and(|c| c.under), "the ping has found the boat");
    assert!(game.shows("NOT UNDER WATER") && !game.shows("READY TO FIRE"));
    game.arm("rocket");
    game.run(60 * 2);
    assert!(game.shows("READY TO FIRE"));
    let full = game.equipment("rocket").count;
    game.hold(KeyCode::Space, ButtonState::Pressed);
    game.run(60 * 4);
    game.hold(KeyCode::Space, ButtonState::Released);
    let left = game.equipment("rocket").count;
    assert!((7..=10).contains(&(full - left)), "{} rockets in four seconds", full - left);
    game.run(60 * 2);
    assert_eq!(game.equipment("rocket").count, left);
    let mut below = 0;
    // Those that miss sink to the ground.
    for _ in 0..60 * 40 {
        game.run(1);
        let events = &game.get::<Session>().events;
        below += events.iter().filter(|e| matches!(e, Event::Exploded { at, on_water: true, .. } if at.y < -2.0)).count();
    }
    assert_eq!(below as u32, full - left, "all go off under water");
}

#[test]
fn a_tube_on_deck_releases_at_a_place_on_the_map() {
    let folder = packs(&[("missions/duel.toml", DUEL)]);
    let mut game = Game::new(folder.path());
    game.fly("extra:duel");
    game.press(KeyCode::KeyN);
    game.run(20);
    game.arm("torpedo_l");
    let place = game.unit().position - game.unit().attitude * DVec3::X * 1500.0;
    let own = game.unit().id;
    game.0.world_mut().resource_mut::<Session>().order(own, kazakiri_sim::Order::Spot(Some(kazakiri_sim::glam::DVec2::new(place.x, place.z))));
    game.run(60 * 4);
    game.press(KeyCode::Space);
    assert_eq!(torpedoes(&game), 1);
    let mut wet = false;
    for _ in 0..60 * 4 {
        game.run(1);
        let session = game.get::<Session>();
        assert!(!session.events.iter().any(|e| matches!(e, Event::Exploded { .. })));
        wet |= session.world.units().iter().any(|u| u.torpedo().is_some_and(|t| t.wet));
    }
    assert!(wet);
}
