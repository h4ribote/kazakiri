//! A landing on a beach, played with the keys alone.

use super::*;

/// The seat of the landing craft in the practice.
fn landing_craft(game: &mut Game) {
    for _ in 0..20 {
        if game.unit().name == "pelican" {
            return;
        }
        game.press(KeyCode::KeyN);
        game.run(5);
    }
    panic!("the practice has no landing craft");
}

fn beached(game: &Game) -> bool {
    ship(game.unit()).beached
}

#[test]
fn keys_take_a_tank_ashore_and_the_boat_back_to_sea() {
    let mut game = Game::standard();
    game.fly("std:practice");
    landing_craft(&mut game);
    game.run(80);
    assert!(game.shows("Take the tank ashore") && game.shows("BOW DEPTH") && game.shows("RAMP") && game.shows("UP"));
    game.press(KeyCode::KeyW);
    game.press(KeyCode::KeyW);
    game.wait("the sight of the beach", 200.0, |g| g.shows("BEACH FITS"));
    assert!(!game.shows("SHALLOWS") && !game.shows("TOO FAST"));
    // Under way the ramp stays up.
    game.press(KeyCode::KeyG);
    game.run(5);
    assert!(!game.equipment("vehicles").on && game.shows("STOP FIRST"));
    game.wait("the beach", 300.0, |g| beached(g));
    game.run(20);
    assert!(game.shows("ON THE BEACH") && !game.shows("AGROUND") && game.unit().health == game.unit().kind.def.health);

    game.press(KeyCode::KeyG);
    game.run(60 * 7);
    assert!(game.equipment("vehicles").out == 1.0 && game.shows("DOWN") && game.shows("UNLOAD"));
    game.press(KeyCode::KeyF);
    game.until("the tank to leave", 12, |g| g.get::<Session>().world.find("anvil").is_some());
    game.until("the end of the lesson", 20, |g| g.has_done("tank") && g.tells("the boat backs off the beach"));
    (0..5).for_each(|_| game.press(KeyCode::KeyS));
    game.wait("the way back", 60.0, |g| !beached(g) && g.unit().velocity.length() > 1.6);
    assert!(!game.equipment("vehicles").on, "the ramp comes up by itself");
    let tank = game.named("anvil").position;
    assert!(game.get::<Session>().world.terrain.ground(tank.x, tank.z) > 0.0, "the tank drives inland");
}

#[test]
fn a_boat_that_is_too_fast_for_the_beach_is_warned() {
    let mut game = Game::standard();
    game.fly("std:practice");
    landing_craft(&mut game);
    (0..5).for_each(|_| game.press(KeyCode::KeyW));
    game.wait("the warning", 200.0, |g| g.shows("TOO FAST FOR THE BEACH"));
    assert!(!beached(&game));
    game.wait("the ground", 100.0, |g| ship(g.unit()).aground);
    game.run(5);
    assert!(!beached(&game) && game.shows("AGROUND") && game.unit().health < game.unit().kind.def.health);
}
