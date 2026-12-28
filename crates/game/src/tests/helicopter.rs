//! A whole sortie with a helicopter in both ways of control, flown by the keys and the mouse alone.

use super::*;
use crate::settings::Piloting;

/// A tank stands behind a low ridge east of the field on which the helicopter waits.
const SORTIE: &str = "
name = 'Sortie'
order = 902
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
unit = 'std:helicopter'
side = 'blue'
start = { at = [-5900, -2000], heading = '90deg' }
[units.tank]
unit = 'std:red_tank'
side = 'red'
start = { at = [-3500, -2000], heading = '270deg' }
orders = { hold_fire = true }
";

impl Game {
    fn sortie(piloting: Piloting) -> (tempfile::TempDir, Game) {
        let folder = packs(&[("missions/sortie.toml", SORTIE)]);
        let mut game = Game::new(folder.path());
        game.0.world_mut().resource_mut::<Settings>().helicopter = piloting;
        game.fly("extra:sortie");
        (folder, game)
    }

    /// Lets time pass until something is true, for at most a number of seconds.
    pub(super) fn until(&mut self, what: &str, seconds: usize, holds: impl Fn(&mut Game) -> bool) {
        for _ in 0..60 * seconds {
            if holds(self) {
                return;
            }
            self.run(1);
        }
        let unit = self.unit();
        panic!("{what} takes too long: at {} with {} and {:?}", unit.position, unit.velocity, unit.controls.wish);
    }

    /// The same for a long wait, in accelerated time.
    pub(super) fn wait(&mut self, what: &str, seconds: f64, holds: impl Fn(&mut Game) -> bool) {
        let end = self.time() + seconds;
        while !holds(self) {
            assert!(self.time() < end, "{what} takes too long: at {} with {}", self.unit().position, self.unit().velocity);
            // A new event returns to real time, and a slow machine would do so as well.
            let mut pace = self.0.world_mut().resource_mut::<Pace>();
            (pace.rate, pace.budget) = (8, f64::INFINITY);
            self.run(1);
        }
        self.0.world_mut().resource_mut::<Pace>().rate = 1;
    }

    /// Holds a key until something is true.
    pub(super) fn keep(&mut self, key: KeyCode, what: &str, seconds: usize, holds: impl Fn(&mut Game) -> bool) {
        self.hold(key, ButtonState::Pressed);
        self.until(what, seconds, holds);
        self.hold(key, ButtonState::Released);
    }

    /// Height above the ground.
    fn height(&self) -> f64 {
        let at = self.unit().position;
        at.y - self.get::<Session>().world.terrain.ground(at.x, at.z)
    }

    fn pace(&self) -> f64 {
        self.unit().velocity.length()
    }

    /// Goes down behind the ridge, comes up again until the tank is in sight, and hits it with a missile.
    fn shoot_over_the_ridge(&mut self, aim: impl Fn(&mut Game)) {
        self.keep(KeyCode::ControlLeft, "the descent behind the ridge", 30, |g| g.height() < 9.0);
        self.until("the hover behind the ridge", 10, |g| g.pace() < 0.5);
        self.arm("lance");
        let sees = |g: &Game| {
            let (eye, tank) = (g.unit().position, g.named("tank").position + DVec3::Y);
            !g.get::<Session>().world.terrain.blocks(eye, tank)
        };
        assert!(!sees(self), "the ridge hides the helicopter");
        self.keep(KeyCode::ShiftLeft, "the climb over the ridge", 30, |g| sees(g) && g.height() > 25.0);
        self.until("the hover above the ridge", 10, |g| g.pace() < 0.5);
        aim(self);
        self.press(KeyCode::KeyT);
        self.run(30);
        assert_eq!(victim(self), "tank");
        self.until("the missile", 15, |g| g.shows("READY TO LAUNCH"));
        self.press(KeyCode::Space);
        self.run(10);
        assert_eq!(self.equipment("lance").count, 11, "a missile leaves");
        self.until("the hit", 30, |g| g.named("tank").health < 0.5 * g.named("tank").kind.def.health);
    }

    fn land(&mut self) {
        self.keep(KeyCode::ControlLeft, "the landing", 90, |g| g.unit().grounded());
        self.run(120);
        let unit = self.unit();
        assert!(unit.alive() && unit.grounded() && unit.health == unit.kind.def.health, "the helicopter stands unharmed");
        assert!(self.pace() < 0.1);
    }
}

#[test]
fn keys_fly_a_helicopter_over_a_ridge_and_back() {
    let (_folder, mut game) = Game::sortie(Piloting::Keys);
    assert!(game.unit().grounded() && game.shows("hold Shift to lift off"));
    game.keep(KeyCode::ShiftLeft, "the start", 40, |g| g.height() > 35.0);
    // The mouse looks around without turning the helicopter.
    let heading = game.unit().forward();
    game.shove(Vec2::X * 600.0);
    game.run(60);
    assert!(game.unit().forward().angle_between(heading) < 0.05);
    game.shove(Vec2::X * -600.0);
    // In the cockpit the gun points along the look and not at the panel, toward which the head bends.
    game.press(KeyCode::KeyV);
    game.run(60);
    let pose = game.get::<View>().pose(game.get::<Session>(), game.get::<Posts>());
    let unit = game.unit();
    let barrel = unit.muzzle(unit.kind.component("gun").unwrap()).1;
    assert!(pose.forward().y < -0.08 && barrel.angle_between(pose.aim()) < 0.05 && barrel.y > -0.06, "{} along {}", barrel, pose.aim());
    game.press(KeyCode::KeyV);

    // While the large map is open, the mouse moves its cursor and not the view.
    game.press(KeyCode::Tab);
    let (cursor, look) = (game.get::<Atlas>().point(), game.get::<View>().look);
    game.shove(Vec2::X * 100.0);
    assert!(game.get::<Atlas>().point().x > cursor.x && game.get::<View>().look.distance(look) < 0.01);
    game.press(KeyCode::Tab);

    // A key moves the helicopter only while it is held, and pressed twice it keeps it going.
    game.keep(KeyCode::KeyW, "the dash", 20, |g| g.unit().velocity.x > 20.0);
    game.until("the stop", 15, |g| g.pace() < 1.0);
    game.press(KeyCode::KeyW);
    game.press(KeyCode::KeyW);
    game.until("the flight to the ridge", 60, |g| g.unit().position.x > -5000.0);
    assert!(game.shows("KEEPS GOING") && game.pace() > 40.0);
    game.press(KeyCode::KeyB);
    game.until("the stop before the ridge", 20, |g| g.pace() < 1.0);

    game.shoot_over_the_ridge(|_| {});
    // Turns on the spot and goes back a little before it lands.
    game.keep(KeyCode::KeyA, "the turn", 20, |g| g.unit().forward().x < -0.95);
    game.keep(KeyCode::KeyW, "the way back", 30, |g| g.unit().position.x < -5200.0);
    game.until("the stop", 20, |g| g.pace() < 1.0);
    game.land();
}

#[test]
fn a_helicopter_takes_a_team_along() {
    let mate = "[units.mate]\nunit = 'std:red_team_lance'\nside = 'blue'\nname = 'Hammer'\nstart = { at = [-5900, -2014] }\n[units.other]\nunit = 'std:red_team_lance'\nside = 'blue'\nname = 'Anvil'\nstart = { at = [-5900, -2020] }\n";
    let folder = packs(&[("missions/sortie.toml", &(SORTIE.replace("std:helicopter", "std:red_helicopter") + mate))]);
    let mut game = Game::new(folder.path());
    game.fly("extra:sortie");
    let mate = game.named("mate").id;
    let outside = |game: &Game| game.get::<Session>().world.get(mate).is_some();
    assert!(game.shows("load, unload") && game.shows("Hammer") && game.shows("LOAD"));
    game.press(KeyCode::KeyF);
    game.run(60 * 5);
    assert!(outside(&game) && game.shows("LOADING: Hammer"));
    game.run(60 * 6);
    assert!(!outside(&game) && game.shows("UNLOAD"));
    // The cockpit has no list of the systems, but tells what the key does.
    game.press(KeyCode::KeyV);
    game.run(10);
    assert!(game.shows("Hammer") && game.shows("UNLOAD"));
    game.press(KeyCode::KeyV);
    // Another key takes a second team, without a key that would lift the helicopter off.
    assert!(game.shows("Anvil") && game.shows("LOAD"));
    game.press(KeyCode::KeyK);
    game.run(60 * 12);
    assert!(game.unit().cargo.len() == 2 && game.unit().grounded(), "{} aboard", game.unit().cargo.len());

    game.keep(KeyCode::ShiftLeft, "the start", 40, |g| g.height() > 25.0);
    game.keep(KeyCode::KeyW, "the way", 30, |g| g.unit().position.x > -5700.0);
    game.until("the stop", 20, |g| g.pace() < 0.3);
    assert!(!game.shows("UNLOAD"));
    game.press(KeyCode::KeyF);
    game.run(5);
    assert!(!outside(&game) && game.shows("COME DOWN TO THE GROUND"));
    game.land();
    game.press(KeyCode::KeyF);
    game.run(60 * 11);
    assert!(outside(&game) && game.named("mate").position.x > -5800.0);
}

#[test]
fn a_stick_flies_a_helicopter_over_a_ridge_and_back() {
    let (_folder, mut game) = Game::sortie(Piloting::Stick);
    game.keep(KeyCode::ShiftLeft, "the start", 40, |g| g.height() > 35.0);
    assert!(game.shows("HOVERS"));
    // Pushed away from the pilot, the mouse lowers the nose and the helicopter gathers speed. The large map leaves it the stick.
    game.press(KeyCode::Tab);
    let cursor = game.get::<Atlas>().point();
    game.shove(Vec2::Y * -150.0);
    assert!(game.get::<Atlas>().point() == cursor && game.get::<Hands>().stick.y < -0.3);
    game.press(KeyCode::Tab);
    game.run(120);
    assert!(game.unit().forward().y < -0.1 && !game.shows("HOVERS"));
    game.until("the flight to the ridge", 90, |g| g.unit().position.x > -5100.0);
    game.press(KeyCode::KeyB);
    game.until("the stop before the ridge", 25, |g| g.pace() < 1.0);
    assert!(game.unit().position.x < -4600.0, "it stops before the ridge");

    // The right button hovers and gives the mouse to the sight.
    game.shoot_over_the_ridge(|g| {
        g.button(MouseButton::Right, ButtonState::Pressed);
        let look = g.get::<View>().look;
        g.shove(Vec2::X * 80.0);
        g.run(30);
        assert!(g.get::<View>().look != look && g.pace() < 1.0 && g.get::<Hands>().stick == Vec2::ZERO);
        g.button(MouseButton::Right, ButtonState::Released);
    });
    // Bank moves it aside, and the keys turn it.
    game.shove(Vec2::X * 200.0);
    game.until("the slide", 20, |g| g.unit().velocity.z > 4.0);
    game.press(KeyCode::KeyB);
    game.keep(KeyCode::KeyQ, "the turn", 20, |g| g.unit().forward().x < -0.95);
    game.until("the stop", 20, |g| g.pace() < 1.0);
    game.land();
}
