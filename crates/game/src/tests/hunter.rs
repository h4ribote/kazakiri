//! The practice with the helicopter that looks for submarines, flown by the keys alone as the instructor says.

use super::*;
use kazakiri_data::unit::Class;

impl Game {
    /// Way to a place that is given by its coordinates to the east and to the north, like those of a mission.
    fn offset(&self, [east, north]: [f64; 2]) -> DVec2 {
        let at = self.unit().position;
        DVec2::new(east - at.x, -north - at.z)
    }

    /// Angle in radians by which the nose has to turn to the right toward a place.
    fn aside(&self, place: [f64; 2]) -> f64 {
        let ahead = self.unit().forward();
        DVec2::new(ahead.x, ahead.z).angle_to(self.offset(place))
    }

    /// Turns to a place, flies there and stops within some metres of it.
    fn visit(&mut self, place: [f64; 2]) {
        let key = if self.aside(place) > 0.0 { KeyCode::KeyD } else { KeyCode::KeyA };
        self.keep(key, "the turn", 20, |g| g.aside(place).abs() < 0.06);
        self.run(30);
        self.keep(KeyCode::KeyW, "the way", 150, |g| g.offset(place).length() < 30.0 + g.unit().velocity.length_squared() / 7.0 || g.aside(place).abs() > 1.5);
        self.until("the stop", 25, |g| g.unit().velocity.length() < 0.5);
    }

    fn buoys(&self) -> usize {
        self.get::<Session>().world.listeners(self.unit()).count()
    }

    /// Chooses the submarine and drops a torpedo at it.
    fn sink_the_boat(&mut self) {
        self.press(KeyCode::Digit2);
        self.press(KeyCode::KeyT);
        self.until("the torpedo", 20, |g| g.shows("READY TO LAUNCH"));
        self.press(KeyCode::Space);
        self.run(120);
        assert!(self.get::<Session>().world.units().iter().any(|u| u.class() == Class::Torpedo));
    }
}

#[test]
fn the_keys_that_the_instructor_names_lead_through_the_practice() {
    let mut game = Game::standard();
    game.fly("std:hunter_training");
    game.until("the welcome", 5, |g| g.tells("Hold Shift to rise from the deck"));
    assert!(game.unit().grounded() && game.shows("DIPPED SONAR") && game.shows("NOT OVER WATER"));
    game.keep(KeyCode::ShiftLeft, "the start", 40, |g| g.unit().position.y > 70.0);
    game.visit([-13600.0, -2300.0]);
    game.press(KeyCode::Digit3);
    game.run(5);
    assert!(game.shows("Sonobuoy  16") && game.shows("READY TO LAUNCH") && game.shows("below 25 m"));
    game.press(KeyCode::Space);
    game.until("the buoy on the water", 15, |g| g.buoys() == 1);
    game.wait("the sound of the boat", 60.0, |g| g.has_done("hear"));
    game.until("the lesson about the line", 6, |g| g.tells("drop a second buoy"));
    // The display tells the same, from outside as well as from the cockpit.
    game.wait("the notice about the sound", 30.0, |g| g.tells("SOUND HEARD Another buoy off the line"));
    game.press(KeyCode::KeyV);
    game.run(2);
    assert!(game.tells("SOUND HEARD Another buoy off the line"));
    game.press(KeyCode::KeyV);
    game.visit([-14500.0, -1300.0]);
    game.press(KeyCode::Space);
    game.wait("the place of the boat", 180.0, |g| g.has_done("place"));

    // From too high the torpedo stays, and the display names the limits.
    game.keep(KeyCode::ShiftLeft, "the climb", 40, |g| g.unit().position.y > 190.0);
    game.press(KeyCode::Digit2);
    game.press(KeyCode::KeyT);
    game.until("the refusal", 10, |g| g.shows("TOO HIGH") && g.shows("below 150 m and 119 kt"));
    game.press(KeyCode::Space);
    assert_eq!(game.equipment("torpedo").count, 2);
    game.keep(KeyCode::ControlLeft, "the descent", 40, |g| g.unit().position.y < 100.0);
    game.press(KeyCode::KeyT);
    game.sink_the_boat();
    game.wait("the end of the shallow boat", 400.0, |g| g.has_done("shallow"));

    game.until("the lesson about the sonar", 6, |g| g.tells("let go of W to stop"));
    game.visit([-12900.0, -500.0]);
    // The key stays down all the time, and the helicopter stops above the water.
    game.hold(KeyCode::ControlLeft, ButtonState::Pressed);
    game.until("the end of the descent", 40, |g| g.shows("STAYS ABOVE THE WATER"));
    game.until("the sonar to go down", 10, |g| g.shows("GOES DOWN"));
    game.until("the sonar", 40, |g| g.shows("100 m  BELOW LAYER"));
    game.hold(KeyCode::ControlLeft, ButtonState::Released);
    game.run(60);
    assert!((14.0..17.0).contains(&game.unit().height_over_water()) && !game.shows("STAYS ABOVE THE WATER"));
    game.press(KeyCode::KeyP);
    game.until("the echo", 5, |g| g.has_done("dip"));
    game.sink_the_boat();
    game.wait("the end of the deep boat", 400.0, |g| g.has_done("deep"));

    game.press(KeyCode::KeyL);
    game.run(10);
    assert!(game.shows("LANDS BY ITSELF: Cormorant"));
    game.wait("the landing", 300.0, |g| g.has_done("home"));
    assert!(game.unit().grounded() && game.unit().alive());
}
