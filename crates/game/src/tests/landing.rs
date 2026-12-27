//! The key that lands an aircraft, a drone and a helicopter by itself, and the ways to take them back.

use super::*;
use crate::settings::Piloting;

fn mission(unit: &str, start: &str) -> String {
    format!(
        "name = 'Home'\norder = 904\nmap = 'std:lowlands'\nplayer = 'me'\n[sides.blue]\nname = 'Blue'\ncolor = '#4f9dff'\nenemies = ['red']\n[sides.red]\nname = 'Red'\ncolor = '#ff5a4f'\n[units.me]\nunit = '{unit}'\nside = 'blue'\nstart = {start}\n[units.far]\nunit = 'std:truck'\nside = 'red'\nstart = {{ at = [-3500, -2000] }}\n"
    )
}

impl Game {
    fn heading_home(unit: &str, start: &str, piloting: Piloting) -> (tempfile::TempDir, Game) {
        let folder = packs(&[("missions/home.toml", &mission(unit, start))]);
        let mut game = Game::new(folder.path());
        game.0.world_mut().resource_mut::<Settings>().helicopter = piloting;
        game.fly("extra:home");
        (folder, game)
    }
}

#[test]
fn a_key_lands_a_fighter_and_the_stick_takes_it_back() {
    let (_folder, mut game) = Game::heading_home("std:interceptor", "{ at = [-9000, -9000], heading = '60deg', altitude = '900m', speed = '190m/s' }", Piloting::Keys);
    game.run(60);
    game.press(KeyCode::KeyL);
    game.run(60);
    assert!(game.unit().approach().is_some() && game.shows("LANDS BY ITSELF") && game.shows("km") && game.shows("move the stick to take over"));
    // The automatic pilot may be in a turn, so that only the change of the bank tells who has the stick.
    let right = |g: &Game| g.unit().attitude * DVec3::X;
    let before = game.unit().attitude;
    game.shove(Vec2::X * 100.0);
    game.run(90);
    assert!(game.unit().approach().is_none() && !game.shows("LANDS BY ITSELF"));
    let c = &game.unit().controls;
    assert!(c.aim.is_none() && c.roll.is_some_and(|r| r > 0.1), "aim {:?}, roll {:?}", c.aim, c.roll);
    let turned = (before.inverse() * right(&game)).y;
    assert!(turned < -0.1, "the right wing goes down as the mouse says: {turned:.2}");

    // The same key gives it back, and the second press goes on straight and level.
    game.press(KeyCode::KeyL);
    game.run(60);
    game.press(KeyCode::KeyL);
    game.run(60);
    assert!(game.unit().approach().is_none() && game.shows("AUTOPILOT HOLDS LEVEL"));
    game.press(KeyCode::KeyL);
    game.until("the landing", 600, |g| g.unit().grounded() && g.unit().velocity.length() < 0.5);
    game.run(60);
    assert!(game.get::<Hands>().lands.is_none() && game.unit().controls.lever == 0.0 && !game.shows("LANDS BY ITSELF"));
    // From here on the player has everything in his hands again.
    game.keep(KeyCode::ShiftLeft, "the power", 20, |g| g.unit().velocity.length() > 10.0);
}

#[test]
fn a_key_lands_a_drone_that_keys_guide() {
    let (_folder, mut game) = Game::heading_home("std:drone", "{ at = [-8000, -4000], heading = '0deg', altitude = '500m', speed = '45m/s' }", Piloting::Keys);
    game.run(60);
    game.press(KeyCode::KeyL);
    game.run(60);
    assert!(game.unit().approach().is_some() && game.shows("a key for flying takes over"));
    game.hold(KeyCode::KeyD, ButtonState::Pressed);
    game.run(30);
    game.hold(KeyCode::KeyD, ButtonState::Released);
    game.run(10);
    assert!(game.unit().approach().is_none() && game.get::<Hands>().course.is_some());
    game.press(KeyCode::KeyL);
    game.until("the landing", 700, |g| g.unit().grounded() && g.unit().velocity.length() < 0.5);
    game.run(60);
    assert!(game.shows("hold Shift to lift off"));
}

#[test]
fn a_key_sets_a_helicopter_down_near_by() {
    for piloting in [Piloting::Keys, Piloting::Stick] {
        let (_folder, mut game) = Game::heading_home("std:helicopter", "{ at = [-6500, -1500], altitude = '90m' }", piloting);
        game.run(60);
        let start = game.unit().position;
        game.press(KeyCode::KeyL);
        game.run(60);
        assert!(game.shows("LANDS BY ITSELF"));
        game.until("the landing", 90, |g| g.unit().grounded());
        game.run(60);
        assert!((game.unit().position - start).with_y(0.0).length() < 250.0 && game.shows("hold Shift to lift off"));
        game.keep(KeyCode::ShiftLeft, "the climb", 40, |g| g.unit().flies());
    }
}
