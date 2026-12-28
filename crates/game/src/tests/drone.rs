//! Reconnaissance with a drone in both ways of control, flown by the keys and the mouse alone.

use super::*;
use crate::settings::Piloting;
use crate::view::Gaze;
use kazakiri_sim::Way;

const SCOUTING: &str = "
name = 'Scouting'
order = 903
map = 'std:lowlands'
player = 'heron'
[sides.blue]
name = 'Blue'
color = '#4f9dff'
enemies = ['red']
[sides.red]
name = 'Red'
color = '#ff5a4f'
[units.heron]
unit = 'std:drone'
side = 'blue'
start = { runway = 'west' }
[units.tank]
unit = 'std:red_tank'
side = 'red'
start = { at = [-3500, -2000], heading = '270deg' }
orders = { hold_fire = true }
";

impl Game {
    fn scouting(piloting: Piloting, mission: &str) -> (tempfile::TempDir, Game) {
        let folder = packs(&[("missions/scouting.toml", mission)]);
        let mut game = Game::new(folder.path());
        game.0.world_mut().resource_mut::<Settings>().helicopter = piloting;
        game.fly("extra:scouting");
        (folder, game)
    }

    /// Horizontal distance to the tank.
    fn off(&self) -> f64 {
        (self.unit().position - self.named("tank").position).with_y(0.0).length()
    }

    /// Points the view at the tank as a player would, by the mouse.
    fn look_at_the_tank(&mut self) {
        for _ in 0..40 {
            let pose = self.get::<View>().pose(self.get::<Session>(), self.get::<Posts>());
            let (wanted, now) = (self.named("tank").position - pose.eye, pose.forward());
            let right = |d: DVec3| d.x.atan2(-d.z);
            let error = [(right(wanted) - right(now) + 9.0 * std::f64::consts::PI).rem_euclid(std::f64::consts::TAU) - std::f64::consts::PI, now.y.asin() - wanted.normalize().y.asin()];
            let slower = if self.get::<View>().magnified { self.get::<View>().power } else { 1.0 };
            let speed = self.get::<Settings>().aim_speed / slower;
            self.shove(Vec2::new(error[0] as f32, error[1] as f32) / speed * 0.5);
        }
        let gaze = self.get::<Gaze>().0;
        assert!(gaze.distance(self.named("tank").position) < 60.0, "the camera shows {gaze}");
    }
}

#[test]
fn keys_guide_a_drone_and_the_camera_stays_on_its_place() {
    let (_folder, mut game) = Game::scouting(Piloting::Keys, SCOUTING);
    assert!(game.unit().grounded() && game.shows("hold Shift to lift off"));
    game.keep(KeyCode::ShiftLeft, "the wish to climb", 20, |g| matches!(g.get::<Hands>().course, Some(c) if c.altitude > 330.0));
    game.until("the takeoff", 90, |g| g.unit().position.y > 200.0);
    // The runway leads to the north, and the tank stands in the southeast.
    game.keep(KeyCode::KeyD, "the turn", 40, |g| {
        let to = (g.named("tank").position - g.unit().position).with_y(0.0);
        let Way::Heading(wanted) = g.get::<Hands>().course.unwrap().way else { panic!("it flies straight on") };
        DVec3::new(wanted.sin(), 0.0, -wanted.cos()).angle_between(to) < 0.05
    });
    game.keep(KeyCode::KeyW, "more speed", 10, |g| g.get::<Hands>().course.unwrap().speed > 55.0);
    game.wait("the way to the tank", 120.0, |g| g.off() < 1500.0);
    assert!(game.unit().position.y > 300.0 && !game.shows("CIRCLES"));

    // Circles around the place that the camera shows.
    game.press(KeyCode::KeyV);
    game.look_at_the_tank();
    game.press(KeyCode::KeyB);
    assert!(matches!(game.get::<Hands>().course.unwrap().way, Way::Around { radius, .. } if (1200.0..1700.0).contains(&radius)) && game.shows("CIRCLES"));
    let place = game.get::<Gaze>().0;
    for part in 0..6 {
        // The first part passes in real time.
        let next = game.time() + 15.0;
        if part == 0 { game.run(60 * 15) } else { game.wait("a part of the circle", 16.0, |g| g.time() >= next) }
        assert!((1100.0..1900.0).contains(&game.off()), "{:.0} m off", game.off());
        assert!(game.get::<Gaze>().0.distance(place) < 40.0, "the camera has drifted by {:.0} m", game.get::<Gaze>().0.distance(place));
    }
    game.press(KeyCode::KeyT);
    game.run(10);
    assert_eq!(victim(&game), "tank");
    // The same key ends the circle.
    game.press(KeyCode::KeyB);
    game.wait("the way out", 90.0, |g| g.off() > 2500.0);
}

#[test]
fn a_stick_flies_a_drone_until_the_player_looks_through_the_camera() {
    let start = SCOUTING.replace("{ runway = 'west' }", "{ at = [-6500, -2000], heading = '90deg', altitude = '500m', speed = '45m/s' }");
    let (_folder, mut game) = Game::scouting(Piloting::Stick, &start);
    game.run(60 * 3);
    assert!(game.shows("KEEPS COURSE") && (game.unit().position.y - 500.0).abs() < 20.0);
    // The mouse banks the drone, which then turns.
    game.shove(Vec2::X * 120.0);
    game.run(90);
    assert!(game.get::<Hands>().course.is_none() && (game.unit().attitude * DVec3::X).y < -0.1 && !game.shows("KEEPS COURSE"));

    // While the player looks through the camera, it flies level by itself.
    game.button(MouseButton::Right, ButtonState::Pressed);
    game.look_at_the_tank();
    let (height, place) = (game.unit().position.y, game.get::<Gaze>().0);
    game.run(60 * 20);
    assert!((game.unit().position.y - height).abs() < 60.0 && (game.unit().attitude * DVec3::X).y.abs() < 0.1 && game.shows("KEEPS COURSE"));
    assert!(game.get::<Gaze>().0.distance(place) < 40.0 && game.get::<Hands>().stick == Vec2::ZERO);
    // The keys of the power lever still work, as speeds that the automatic pilot keeps.
    let wanted = |g: &Game| g.get::<Hands>().course.unwrap().speed;
    let before = wanted(&game);
    game.keep(KeyCode::ShiftLeft, "the wish to fly faster", 5, |g| wanted(g) > before + 6.0);
    game.until("more speed", 30, |g| g.unit().velocity.length() > before + 4.0);
    game.keep(KeyCode::ControlLeft, "the wish to fly slower", 5, |g| wanted(g) < before);
    game.button(MouseButton::Right, ButtonState::Released);
    game.run(60);
    assert!(game.get::<Hands>().course.is_some(), "it flies on until the stick moves");
    game.shove(Vec2::Y * 100.0);
    game.run(60);
    assert!(game.get::<Hands>().course.is_none() && game.unit().forward().y > 0.03);
}
