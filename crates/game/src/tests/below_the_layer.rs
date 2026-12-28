//! The mission in a submarine up to the first torpedo, played with the keys that the radio names.

use super::*;
use crate::combat::target;
use kazakiri_sim::event::Status;
use std::f64::consts::PI;

impl Game {
    /// Whether the bow points to a heading in degrees.
    fn heads(&self, heading: f64) -> bool {
        let bow = self.unit().forward();
        let off = heading.to_radians() - bow.x.atan2(-bow.z);
        ((off + PI).rem_euclid(2.0 * PI) - PI).abs() < 0.1
    }

    /// Holds the rudder until the bow points to a heading, by the side that the key stands for.
    fn turn_to(&mut self, key: KeyCode, heading: f64) {
        self.hold(key, ButtonState::Pressed);
        self.wait("the turn", 400.0, |g| g.heads(heading));
        self.hold(key, ButtonState::Released);
    }

    fn is(&self, objective: &str, status: Status) -> bool {
        let progress = self.get::<Session>().world.mission();
        progress.objectives[progress.mission.objectives.get_index_of(objective).unwrap()] == status
    }

    fn sunk(&self) -> f64 {
        self.unit().dive().unwrap().0.sunk
    }

    fn knots(&self) -> f64 {
        self.unit().velocity.length() * 3600.0 / 1852.0
    }

    fn finds(&self, name: &str) -> bool {
        let world = &self.get::<Session>().world;
        let at = world.find(name).map(|u| u.position.with_y(0.0));
        world.known(self.unit().id).iter().any(|c| at.is_some_and(|at| c.at(world.time()).with_y(0.0).distance(at) < 1500.0))
    }
}

#[test]
fn keys_lead_from_the_first_sound_to_the_torpedoes_at_the_carrier() {
    let mut game = Game::standard();
    game.fly("std:below_the_layer");
    game.until("the welcome", 5, |g| g.tells("Press W once and go at 6 knots"));
    game.press(KeyCode::KeyW);
    game.until("the first sound", 40, |g| g.tells("One slow screw in the north"));

    // The turn tells the distance, or else a second one does.
    game.turn_to(KeyCode::KeyA, 265.0);
    game.wait("the next report", 200.0, |g| g.has_done("listen") || g.tells("Please turn to the other side"));
    if !game.has_done("listen") {
        game.turn_to(KeyCode::KeyD, 30.0);
    }
    game.wait("the place of the freighter", 300.0, |g| g.has_done("listen"));

    // The escorts come, and the boat hides.
    game.wait("the corvettes", 150.0, |g| g.tells("Let us dive below the layer with Q"));
    game.press(KeyCode::KeyQ);
    game.wait("the depth", 120.0, |g| g.sunk() > 75.0);
    game.wait("the carrier", 60.0, |g| g.is("ambush", Status::Open));
    let mark = |g: &Game| {
        let (x, z) = g.get::<Session>().world.mission().mission.zones["ambush"].at.xz();
        (DVec3::new(x, 0.0, z) - g.unit().position).with_y(0.0)
    };
    // Now and then the player corrects the course.
    while !game.has_done("ambush") {
        assert!(game.time() < 1200.0, "{:.0} m to the mark", mark(&game).length());
        let (to, bow) = (mark(&game), game.unit().forward());
        let key = if to.cross(bow).y > 0.0 { KeyCode::KeyD } else { KeyCode::KeyA };
        if to.angle_between(bow) > 0.15 {
            game.turn_to(key, to.x.atan2(-to.z).to_degrees());
        }
        let end = game.time() + 20.0;
        game.wait("the way", 30.0, |g| g.time() > end || g.has_done("ambush"));
    }
    game.wait("the place", 10.0, |g| g.tells("Stop the engines with S"));
    assert!((game.knots() - 6.0).abs() < 1.5, "at {:.1} kt", game.knots());
    game.press(KeyCode::KeyS);
    // The key for the time works, and the next report of the crew ends the haste.
    game.0.world_mut().resource_mut::<Pace>().budget = f64::INFINITY;
    (0..3).for_each(|_| game.press(KeyCode::Period));
    assert_eq!(game.get::<Pace>().rate, 8);
    game.until("the next report", 90, |g| g.get::<Pace>().rate == 1);
    game.wait("the carrier", 900.0, |g| g.tells("Press W once for 6 knots") || g.tells("The carrier comes within reach"));

    // Two turns tell its distance.
    if !game.tells("The carrier comes within reach") {
        game.press(KeyCode::KeyW);
        for (key, heading) in [(KeyCode::KeyA, 270.0), (KeyCode::KeyD, 90.0)].into_iter().cycle().take(6) {
            let end = game.time() + 130.0;
            game.hold(key, ButtonState::Pressed);
            game.wait("a part of the turn", 140.0, |g| g.time() > end || g.heads(heading) || g.finds("carrier"));
            game.hold(key, ButtonState::Released);
            game.wait("the rest of the leg", 140.0, |g| g.time() > end || g.finds("carrier"));
        }
    }
    game.wait("the carrier within reach", 500.0, |g| g.tells("it is the LOUD SHIP"));
    let carrier = game.named("carrier").position.with_y(0.0);
    let chosen = |g: &Game| target(g.get::<Session>(), g.unit()).is_some_and(|c| c.position.with_y(0.0).distance(carrier) < 2000.0);
    for _ in 0..4 {
        if !(chosen(&game) && game.shows("LOUD SHIP")) {
            game.press(KeyCode::KeyT);
            game.run(20);
        }
    }
    assert!(chosen(&game) && game.shows("LOUD SHIP"), "the display names the carrier");
    let tubes = game.unit().kind.component("torpedo").unwrap();
    for left in (12..16).rev() {
        // The radio also shows these words.
        game.until("a loaded tube", 20, |g| g.shows("READY TO LAUNCH") && g.get::<Session>().world.can_launch(g.unit().id, tubes).is_ok());
        game.press(KeyCode::Space);
        game.run(5);
        assert_eq!(game.equipment("torpedo").count, left);
    }
    game.until("the advice", 20, |g| g.tells("The torpedoes run on their wires"));
    assert!(game.is("unfound", Status::Open), "nobody has noticed the boat");
}
