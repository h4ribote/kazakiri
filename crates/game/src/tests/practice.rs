//! The first steps of the practice without an enemy, played with the keys alone.

use super::*;
use kazakiri_sim::event::Status;

impl Game {
    pub(super) fn has_done(&self, objective: &str) -> bool {
        let progress = self.get::<Session>().world.mission();
        progress.objectives[progress.mission.objectives.get_index_of(objective).unwrap()] == Status::Complete
    }

    /// Whether the radio shows some words, wherever its lines break.
    pub(super) fn tells(&mut self, words: &str) -> bool {
        let world = self.0.world_mut();
        world.query::<(&Text, &Visibility)>().iter(world).any(|(t, v)| *v != Visibility::Hidden && t.0.replace('\n', " ").contains(words))
    }
}

#[test]
fn keys_lead_through_the_first_lessons_of_the_practice() {
    let mut game = Game::standard();
    game.fly("std:practice");
    game.until("the welcome", 5, |g| g.tells("Hold Shift"));

    // The helicopter rises, hovers by itself, flies to the circle in the north, and lands by itself.
    game.keep(KeyCode::ShiftLeft, "the climb", 60, |g| g.unit().position.y > 75.0);
    game.until("the hover", 15, |g| g.has_done("rise"));
    game.run(5);
    assert!(game.tells("hold W to fly ahead") && game.tells("Fly to the circle in the north"));
    game.keep(KeyCode::KeyW, "the way north", 60, |g| g.has_done("field"));
    game.run(30);
    assert!(game.tells("Return to the airfield"));
    game.press(KeyCode::KeyL);
    game.until("the landing", 120, |g| g.unit().grounded());

    // The next seat but one is the carrier of the teams, which drives straight ahead into its circle.
    game.press(KeyCode::KeyN);
    game.until("the lesson about the drone", 5, |g| g.tells("a drone that you guide from afar"));
    game.press(KeyCode::KeyN);
    game.until("the lesson about the carrier", 5, |g| g.tells("Badger carries two teams"));
    game.keep(KeyCode::KeyW, "the drive", 90, |g| g.tells("Stop and press F"));
    game.keep(KeyCode::KeyB, "the halt", 10, |g| g.unit().velocity.length() < 0.1);
    for team in ["team_1", "team_2"] {
        game.press(KeyCode::KeyF);
        game.until("the team to get out", 30, |g| g.get::<Session>().world.find(team).is_some());
        game.run(120);
    }
    game.until("the end of the lesson", 10, |g| g.has_done("teams"));
    assert_eq!(game.phase(), Some(Phase::Running), "the practice goes on");
}
