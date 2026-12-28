//! The first half of the mission in the shadow of the ridge, played with the keys and the mouse alone.

use super::*;

impl Game {
    /// Direction to a place with its distance, and the turn to the right that leads there.
    fn way_to(&self, place: DVec3) -> (f64, f64) {
        let (to, nose) = ((place - self.unit().position).with_y(0.0), self.unit().forward());
        (to.length(), nose.cross(to).dot(-DVec3::Y).atan2(nose.dot(to)))
    }

    fn face(&mut self, place: DVec3) {
        let key = if self.way_to(place).1 > 0.0 { KeyCode::KeyD } else { KeyCode::KeyA };
        self.keep(key, "the turn", 20, |g| g.way_to(place).1.abs() < 0.04);
        self.run(60);
    }

    fn circle(&self, name: &str) -> DVec3 {
        let (x, z) = self.get::<Session>().world.mission().mission.zones[name].at.xz();
        DVec3::new(x, 0.0, z)
    }

    /// Flies into a circle and stops there, always this high above the ground.
    fn hide_in(&mut self, name: &str, height: f64) {
        let place = self.circle(name);
        self.face(place);
        self.hold(KeyCode::KeyW, ButtonState::Pressed);
        for _ in 0..60 * 120 {
            // The way that a helicopter needs to stop grows with the square of its speed.
            if self.way_to(place).0 < self.unit().velocity.length_squared() / 15.0 {
                break;
            }
            let ahead = (0..=6).map(|s| self.above_ground(self.unit().velocity * s as f64)).fold(f64::INFINITY, f64::min);
            let rises = if ahead < height { KeyCode::ShiftLeft } else { KeyCode::ControlLeft };
            let turn = self.way_to(place).1;
            let keys = [Some(rises), (turn.abs() > 0.03).then_some(if turn > 0.0 { KeyCode::KeyD } else { KeyCode::KeyA })];
            keys.iter().flatten().for_each(|k| self.hold(*k, ButtonState::Pressed));
            self.run(4);
            keys.iter().flatten().for_each(|k| self.hold(*k, ButtonState::Released));
        }
        self.hold(KeyCode::KeyW, ButtonState::Released);
        self.press(KeyCode::KeyB);
        self.until("the stop", 20, |g| g.unit().velocity.length() < 0.5);
        self.duck();
        assert!(self.has_done(name), "{name}: {:?}", self.way_to(place));
    }

    fn above_ground(&self, ahead: DVec3) -> f64 {
        let at = self.unit().position;
        assert!(self.unit().alive(), "it is lost at {at} with {:?}", self.unit().crash());
        at.y - self.get::<Session>().world.terrain.ground(at.x + ahead.x, at.z + ahead.z)
    }

    fn scouts(&self) -> usize {
        let world = &self.get::<Session>().world;
        ["scout_1", "scout_2", "scout_3"].iter().filter(|s| world.find(s).is_some_and(|u| u.alive())).count()
    }

    /// Rises until a missile can leave, destroys one of the scouts, and sinks again.
    fn rise_and_shoot(&mut self) {
        let before = self.scouts();
        let scout = ["scout_1", "scout_2", "scout_3"].into_iter().find(|s| self.get::<Session>().world.find(s).is_some_and(|u| u.alive())).unwrap();
        self.face(self.named(scout).position);
        self.press(KeyCode::KeyT);
        self.run(30);
        assert!(victim(self).starts_with("scout"), "{}", victim(self));
        assert!(self.shows("NO CLEAR SHOT"), "the ridge does not hide it at {}", self.unit().position);
        self.keep(KeyCode::ShiftLeft, "the rise", 40, |g| !g.shows("NO CLEAR SHOT"));
        for _ in 0..3 {
            if self.scouts() < before {
                break;
            }
            let lance = self.unit().kind.component("lance").unwrap();
            self.until("the missile", 15, |g| g.scouts() < before || g.get::<Session>().world.can_launch(g.unit().id, lance).is_ok());
            let left = self.equipment("lance").count;
            self.press(KeyCode::Space);
            self.run(10);
            assert_eq!(self.equipment("lance").count, left - 1);
            let fly = |g: &mut Game| g.scouts() == before && g.get::<Session>().world.units().iter().any(|u| u.launch.is_some_and(|l| l.by == g.unit().id));
            self.until("the hit", 30, |g| !fly(g));
        }
        assert_eq!(self.scouts(), before - 1);
        self.run(90);
        self.duck();
    }

    /// Sinks as low as the slope below allows for the rotor.
    fn duck(&mut self) {
        if self.above_ground(DVec3::ZERO) > 40.0 {
            self.keep(KeyCode::ControlLeft, "the way down", 40, |g| g.above_ground(DVec3::ZERO) < 40.0);
        }
        self.until("the hover", 10, |g| g.unit().velocity.length() < 0.5);
        let height = self.above_ground(DVec3::ZERO);
        assert!((12.0..41.0).contains(&height), "it stops {height:.0} m above the slope");
    }
}

#[test]
fn keys_lead_from_shadow_to_shadow_and_into_the_seat_of_the_drone() {
    let mut game = Game::standard();
    game.fly("std:ridge");
    game.until("the welcome", 5, |g| g.tells("Hold Shift to start the engine"));
    game.keep(KeyCode::ShiftLeft, "the start", 60, |g| g.above_ground(DVec3::ZERO) > 25.0);
    game.until("the way", 5, |g| g.tells("Fly east with W"));
    game.hide_in("shadow_1", 50.0);
    game.until("the first lesson", 5, |g| g.tells("choose the anti-tank missile with 2 and a vehicle with T"));
    game.press(KeyCode::Digit2);
    game.rise_and_shoot();
    assert!(game.tells("Move east to the circle of shadow 2"));
    game.hide_in("shadow_2", 50.0);
    while game.scouts() > 0 {
        game.rise_and_shoot();
    }
    let unit = game.unit();
    assert_eq!(unit.health, unit.kind.def.health, "nobody has hit it");

    // The drone shows what stands behind the hill once it has climbed.
    game.wait("the column", 60.0, |g| g.tells("The column has left the town"));
    game.wait("the search", 90.0, |g| g.tells("Come to my seat with N"));
    game.press(KeyCode::KeyN);
    game.until("the seat", 5, |g| g.tells("You have control"));
    assert!(!game.has_done("found"));
    game.keep(KeyCode::ShiftLeft, "the wish to climb", 60, |g| g.get::<Hands>().course.is_some_and(|c| c.altitude > 1300.0));
    game.hold(KeyCode::KeyA, ButtonState::Pressed);
    game.wait("the view behind the hill", 150.0, |g| g.has_done("found"));
    game.hold(KeyCode::KeyA, ButtonState::Released);
    game.wait("its place", 10.0, |g| g.tells("The anti-aircraft vehicle stands in the gap"));
    assert_eq!(game.phase(), Some(Phase::Running));
}
