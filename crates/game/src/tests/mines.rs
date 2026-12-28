//! Mines by keys: the chart on the large map, the warning of those ahead, and laying them.

use super::{Game, packs};
use crate::atlas::Atlas;
use crate::pace::Pace;
use crate::session::Session;
use bevy::prelude::*;
use kazakiri_data::unit::Class;
use kazakiri_sim::glam::DVec2;

const STRAIT: &str = r##"
name = "Strait"
map = "std:archipelago"
player = "own"
player_must_survive = false
[sides.blue]
name = "Blue"
color = "#4f9dff"
enemies = ["red"]
[sides.red]
name = "Red"
color = "#ff5a4f"
[units.own]
unit = "std:corvette"
side = "blue"
start = { at = [-13000, -2700], heading = "10deg", speed = "8kt" }
[units.boat]
unit = "std:submarine"
side = "blue"
playable = true
start = { at = [-13900, -3300], heading = "10deg", speed = "4kt", depth = "30m" }
[routes.channel]
points = [[-13000, -2600], [-12700, -900], [-12000, 900]]
speed = "10kt"
[fields.strait]
unit = "std:mine"
side = "blue"
at = [-12600, -500]
radius = "900m"
count = 30
swept = { channel = "300m" }
[fields.ahead]
unit = "std:mine"
side = "red"
at = [-12940, -2360]
radius = "3m"
count = 1
[objectives.look]
text = "Look"
[triggers.end]
when = { time = "3600s" }
do = [{ complete = "look" }]
"##;

#[test]
fn the_display_shows_the_chart_and_warns_of_a_mine_that_a_ping_has_found() {
    let folder = packs(&[("missions/strait.toml", STRAIT)]);
    let mut game = Game::new(folder.path());
    game.fly("extra:strait");
    assert!(game.shows("5 km") && !game.shows("20 km"), "the round display shows the surroundings between mines");
    game.press(KeyCode::Tab);
    game.run(5);
    assert!(!game.shows("MINEFIELD"), "the names would cover the field from afar");
    game.0.world_mut().resource_mut::<Atlas>().look(DVec2::ZERO, 6.0);
    game.run(2);
    assert!(game.shows("MINEFIELD") && game.shows("SWEPT WAY"));
    game.press(KeyCode::Tab);
    game.run(5);
    assert!(!game.shows("MINE IN"), "nobody has told of the red mine");
    game.0.world_mut().resource_mut::<Pace>().rate = 4;
    game.press(KeyCode::KeyP);
    game.run(10);
    assert!(game.shows("MINE IN") && game.get::<Pace>().rate == 1);
}

#[test]
fn a_boat_lays_a_mine_by_a_key_and_finds_it_on_its_chart() {
    let folder = packs(&[("missions/strait.toml", STRAIT)]);
    let mut game = Game::new(folder.path());
    game.fly("extra:strait");
    game.press(KeyCode::KeyN);
    game.run(20);
    assert_eq!(game.unit().name, "boat");
    let charted = |game: &Game| game.get::<Session>().world.charted(game.unit().id).count();
    game.arm("mine");
    game.run(5);
    assert!(game.shows("READY TO LAUNCH"));
    game.press(KeyCode::Space);
    assert_eq!((charted(&game), game.equipment("mine").count), (31, 7));
    let own = game.unit().id;
    let laid = game.get::<Session>().world.units().iter().filter(|u| u.class() == Class::Mine && u.launch.is_some_and(|l| l.by == own)).count();
    assert_eq!(laid, 1);
}
