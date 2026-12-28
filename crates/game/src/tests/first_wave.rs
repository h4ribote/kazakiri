//! The beginning of the mission about the landing, played with the keys alone.

use super::*;

#[test]
fn keys_lead_from_the_first_ping_to_the_swept_way() {
    let mut game = Game::standard();
    game.fly("std:first_wave");
    game.until("the welcome", 5, |g| g.tells("find its place with a ping (P)"));
    assert_eq!(game.unit().name, "cormorant");
    game.press(KeyCode::KeyP);
    game.until("the echo", 10, |g| g.tells("Choose it with T"));
    game.press(KeyCode::Digit3);
    game.press(KeyCode::KeyT);
    for left in [2, 1] {
        game.until("the aim", 30, |g| g.shows("READY TO LAUNCH"));
        game.press(KeyCode::Space);
        game.run(10);
        assert_eq!(game.equipment("torpedo_r").count, left);
    }
    // The boat answers, and the corvette turns its stern to the torpedo at full speed.
    game.wait("the torpedo of the boat", 120.0, |g| g.tells("Torpedo in the water!"));
    game.hold(KeyCode::KeyW, ButtonState::Pressed);
    game.hold(KeyCode::KeyA, ButtonState::Pressed);
    for _ in 0..4 {
        game.run(60 * 15);
        game.press(KeyCode::KeyC);
    }
    game.hold(KeyCode::KeyA, ButtonState::Released);
    game.hold(KeyCode::KeyW, ButtonState::Released);
    game.run(60 * 60);
    assert!(game.unit().alive(), "it gets away");
    // Noisemakers draw torpedoes away, so that the hunt goes on with ping after ping.
    for tubes in [KeyCode::Digit3, KeyCode::Digit2, KeyCode::Digit4, KeyCode::Digit4, KeyCode::Digit4, KeyCode::Digit4] {
        if game.has_done("submarine") {
            break;
        }
        game.press(KeyCode::KeyP);
        game.run(60);
        game.press(tubes);
        game.press(KeyCode::KeyT);
        game.run(60 * 3);
        game.hold(KeyCode::Space, ButtonState::Pressed);
        game.run(60 * 6);
        game.hold(KeyCode::Space, ButtonState::Released);
        game.press(KeyCode::KeyC);
        for _ in 0..30 {
            if !game.has_done("submarine") {
                game.run(60);
            }
        }
    }
    game.wait("the end of the submarine", 300.0, |g| g.has_done("submarine"));
    game.until("the next task", 5, |g| g.tells("go through the swept way"));

    // The other seats at sea follow with N, and the tanks are none before they are ashore.
    let mut seats = vec![];
    while seats.last().is_none_or(|name| name != "cormorant") {
        assert!(seats.len() < 6, "{seats:?}");
        game.press(KeyCode::KeyN);
        game.run(20);
        seats.push(game.unit().name.clone());
    }
    assert!(seats.len() > 3 && !seats.iter().any(|name| name.contains("anvil")), "{seats:?}");
    assert_eq!(game.phase(), Some(Phase::Running));
}
