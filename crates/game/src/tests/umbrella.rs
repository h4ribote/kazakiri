//! The beginning of the mission about the air defence of an island, played with the keys alone.

use super::*;

impl Game {
    /// Whether missiles of the battery are in the air.
    fn defends(&self) -> bool {
        self.get::<Session>().world.units().iter().any(|u| u.alive() && u.kind.id.0 == "std:condor")
    }

    fn lives(&self, name: &str) -> bool {
        self.get::<Session>().world.find(name).is_some_and(|u| u.alive())
    }
}

#[test]
fn keys_lead_through_the_battery_to_the_first_fighters() {
    let mut game = Game::standard();
    game.fly("std:umbrella");
    game.until("the welcome", 5, |g| g.tells("set up with G"));
    game.press(KeyCode::KeyG);
    game.wait("the antenna", 60.0, |g| g.unit().is_set_up());
    game.wait("the next lesson", 5.0, |g| g.tells("Now try the launcher, with N"));
    assert!(game.equipment("radar").works());

    // The drone comes when the player sits in the launcher, whose crew leaves the missiles to the player.
    game.press(KeyCode::KeyN);
    game.wait("the launcher", 5.0, |g| g.tells("This is the launcher"));
    assert_eq!(game.unit().name, "quiver_1");
    game.wait("the drone", 60.0, |g| g.tells("a reconnaissance drone"));
    game.press(KeyCode::KeyT);
    game.run(5);
    assert_eq!(victim(&game), "snoop");
    // It is far beyond the land, and the map reaches it.
    game.press(KeyCode::Tab);
    game.keep(KeyCode::PageDown, "the wide map", 10, |g| g.get::<Atlas>().half > 40_000.0);
    let drone = game.named("snoop").position;
    assert!(game.get::<Atlas>().plot(DVec2::new(drone.x, drone.z)).abs().max_element() < 1.0);
    game.press(KeyCode::Tab);
    game.wait("its approach", 200.0, |g| g.tells("press Space when you are ready to fire"));
    let launcher = game.unit().kind.component("launcher").unwrap();
    for left in [3, 2] {
        game.until("the aim", 30, |g| g.get::<Session>().world.can_launch(g.unit().id, launcher).is_ok());
        game.press(KeyCode::Space);
        game.run(10);
        assert_eq!(game.equipment("launcher").count, left);
    }
    game.wait("the hit", 60.0, |g| !g.lives("snoop"));
    game.wait("the end of the lesson", 20.0, |g| g.tells("That was the drone"));

    // Its crew has silenced the radar vehicle, and the player goes on there and waits until the fighters are near.
    game.hold(KeyCode::ShiftLeft, ButtonState::Pressed);
    game.press(KeyCode::KeyN);
    game.hold(KeyCode::ShiftLeft, ButtonState::Released);
    game.run(5);
    assert!(game.unit().name == "lantern" && !game.equipment("radar").on);
    game.wait("the fighters", 240.0, |g| g.tells("Now, radar on with R"));
    assert!(!game.defends() && !game.equipment("radar").on);
    game.press(KeyCode::KeyR);
    game.wait("the fire of the battery", 40.0, |g| g.defends());
    assert_eq!(game.phase(), Some(Phase::Running));
}
