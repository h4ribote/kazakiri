//! Ballistic missiles in the hands of a player, who raises and fires them by the map, and the warning before those of the enemy.

use super::*;

/// Two meadows in the sea.
const SHORES: &str = "name = 'Shores'\nsize = '120km'\nlayers.near = { type = 'plateau', at = [0, -15000], radius = '3km', height = '40m', blend = '800m' }\nlayers.far = { type = 'plateau', at = [0, 35000], radius = '3km', height = '40m', blend = '800m' }";

const DUEL: &str = "
name = 'Duel'
order = 905
map = 'extra:shores'
player = 'carrier'
[sides.blue]
name = 'Blue'
color = '#4f9dff'
enemies = ['red']
[sides.red]
name = 'Red'
color = '#ff5a4f'
enemies = ['blue']
[units.carrier]
unit = 'std:missile_carrier'
side = 'blue'
start = { at = [0, -15000] }
[units.outpost]
unit = 'std:radar_truck'
side = 'blue'
start = { at = [400, -15000] }
[units.rival]
unit = 'std:red_missile_carrier'
side = 'red'
start = { at = [0, 35000] }
set_up = true
orders = { bombard = 'beach' }
[zones.beach]
at = [2200, -15000]
radius = '300m'
";

#[test]
fn a_pilot_is_warned_of_a_ballistic_missile_in_the_cockpit_too() {
    let plane = "[units.wing]\nunit = 'std:interceptor'\nside = 'blue'\nplayable = true\nstart = { at = [0, -16000], altitude = '1500m', heading = '180deg', speed = '200m/s' }\n";
    let folder = packs(&[("maps/shores.toml", SHORES), ("missions/duel.toml", &(DUEL.to_string() + plane))]);
    let mut game = Game::new(folder.path());
    game.fly("extra:duel");
    game.press(KeyCode::KeyN);
    game.press(KeyCode::KeyV);
    game.run(2);
    assert!(game.unit().name == "wing" && game.get::<View>().has_instruments(game.get::<Session>()));
    game.wait("the warning", 90.0, |g| g.shows("BALLISTIC MISSILE DETECTED"));
    game.wait("the fall", 60.0, |g| g.shows("BALLISTIC MISSILE FALLS"));
}

#[test]
fn a_player_is_warned_of_a_ballistic_missile_and_answers_it() {
    let folder = packs(&[("maps/shores.toml", SHORES), ("missions/duel.toml", DUEL)]);
    let mut game = Game::new(folder.path());
    game.fly("extra:duel");
    game.press(KeyCode::KeyG);
    // The radar tells of the missile of the rival, and then of the time and the place of its fall.
    game.wait("the warning", 90.0, |g| g.shows("BALLISTIC MISSILE DETECTED"));
    assert!(!game.shows("BALLISTIC MISSILE FALLS"));
    game.wait("the fall", 60.0, |g| g.shows("BALLISTIC MISSILE FALLS"));
    let begun = game.time();
    game.press(KeyCode::Tab);
    game.run(2);
    assert!(game.shows("BALLISTIC MISSILE FALLS"));
    game.wait("the impact", 40.0, |g| !g.shows("BALLISTIC MISSILE"));
    let warning = game.time() - begun;
    assert!((5.0..35.0).contains(&warning) && game.unit().alive(), "{warning:.0} s");

    // The own missile leaves only when it stands, for the place that the player has chosen.
    let (id, place) = (game.unit().id, game.named("rival").position);
    game.0.world_mut().resource_mut::<Session>().order(id, kazakiri_sim::Order::Spot(Some(DVec2::new(place.x, place.z))));
    game.wait("the raising of the missiles", 100.0, |g| g.unit().is_set_up());
    game.press(KeyCode::Space);
    game.run(5);
    assert_eq!(game.equipment("launcher").count, 1);
    game.wait("the end of the rival", 90.0, |g| g.get::<Session>().world.find("rival").is_none_or(|u| !u.alive()));
}
