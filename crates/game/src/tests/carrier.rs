//! The training on the carrier, played with keys and the mouse, with landings by hand and by the automatic pilot.

use super::*;
use kazakiri_sim::deck::{Area, Deck};
use kazakiri_sim::random::Random;

/// What a player sees of the approach at one moment.
#[derive(Clone, Copy)]
struct Look {
    /// Angles in radians from the mark of the flight path to the place to touch down, to the right and up.
    aside: f64,
    above: f64,
    /// Angle above the slope, as the ball of the lamp shows it.
    high: f64,
    /// Bank to the right in radians, and speed relative to the wanted one in knots.
    bank: f64,
    fast: f64,
    way: f64,
    on_deck: bool,
}

/// Player who looks several times a second, answers late, and moves the mouse with errors.
struct Player {
    /// Frames between two looks, and until the hand answers one.
    pace: usize,
    late: usize,
    /// Share by which the hand misses the wanted movement of the mouse.
    clumsy: f64,
    luck: Random,
}

impl Game {
    fn deck(&self) -> Area {
        Deck::of(self.named("carrier")).unwrap().area().unwrap()
    }

    fn look(&self) -> Look {
        let (u, area) = (self.unit(), self.deck());
        let (state, craft) = (u.flight().unwrap(), u.kind.aircraft.as_ref().unwrap());
        let offset = area.begin + area.ahead * area.aim - (state.position - DVec3::Y * craft.spec.center.y);
        let way = offset.dot(area.ahead);
        let right = u.velocity.cross(DVec3::Y).normalize();
        let forward = DVec3::Y.cross(right);
        let climb = |d: DVec3| d.y.atan2(d.with_y(0.0).length());
        Look {
            aside: offset.dot(right).atan2(offset.dot(forward)),
            above: climb(offset) - climb(u.velocity),
            high: (-offset.y).atan2(way) - area.slope.atan(),
            bank: -(state.attitude * DVec3::X).y.asin(),
            fast: (u.velocity.length() - 1.02 * craft.approach_speed(state.mass(craft))) * 3600.0 / 1852.0,
            way,
            on_deck: state.on_wheels,
        }
    }

    /// Lands by hand. Tells whether a wire has caught the aircraft before the player has flown past the deck or is lost.
    fn land_by_hand(&mut self, player: &mut Player) -> bool {
        let start = self.unit().id;
        let mut seen = vec![];
        for frame in 0..60 * 150 {
            if !self.get::<Session>().player().is_some_and(|u| u.alive() && u.id == start) {
                return false;
            }
            seen.push(self.look());
            let now = *seen.last().unwrap();
            if self.unit().lashed().is_some() {
                return true;
            }
            if now.way < -400.0 {
                return false;
            }
            if frame % player.pace != 0 || frame < player.late {
                self.run(1);
                continue;
            }
            let look = seen[seen.len() - 1 - player.late];
            // The mark of the path belongs on the place, a little below it while the ball is high, and above it while the ball is low.
            let up = look.above - 1.5 * look.high;
            let bank = (4.0 * look.aside).clamp(-0.35, 0.35);
            let near = look.way < 60.0;
            let goal = if near { Vec2::ZERO } else { Vec2::new((bank - look.bank) as f32 * 0.35, up as f32 * 2.2).clamp_length_max(0.35) };
            let travel = self.get::<Settings>().stick_travel;
            let miss = 1.0 + player.clumsy * (2.0 * player.luck.roll() - 1.0);
            // A mouse moves by whole steps.
            let delta = ((goal - self.get::<Hands>().stick) * travel * miss as f32).round();
            self.shove(delta);
            let key = if look.on_deck || look.fast < -3.0 { Some(KeyCode::ShiftLeft) } else if look.fast > 3.0 { Some(KeyCode::ControlLeft) } else { None };
            if let Some(key) = key {
                self.hold(key, ButtonState::Pressed);
                self.run(if look.on_deck { 6 } else { 1 });
                self.hold(key, ButtonState::Released);
                seen.resize(seen.len() + if look.on_deck { 8 } else { 3 }, now);
            }
        }
        false
    }
}

#[test]
fn keys_lead_through_the_training_on_the_carrier() {
    let mut game = Game::standard();
    game.fly("std:carrier_training");
    game.until("the welcome", 5, |g| g.tells("Lower the flaps with F"));
    game.press(KeyCode::KeyF);
    game.keep(KeyCode::ShiftLeft, "full power", 6, |g| g.unit().controls.lever >= 1.0);
    game.until("the launch", 20, |g| g.unit().flies());
    game.keep(KeyCode::KeyS, "the climb", 12, |g| g.unit().forward().y > 0.12);
    game.until("the end of the first lesson", 5, |g| g.has_done("launch") && g.tells("You are flying"));

    // The helicopter rises from the same deck and comes back by itself.
    game.press(KeyCode::KeyN);
    game.press(KeyCode::KeyN);
    game.until("the lesson about the helicopter", 5, |g| g.tells("Heron rises with Shift"));
    game.keep(KeyCode::ShiftLeft, "the climb of the helicopter", 40, |g| g.unit().flies() && g.unit().position.y > 32.0);
    game.press(KeyCode::KeyL);
    game.until("the landing of the helicopter", 90, |g| g.has_done("helicopter"));
    assert_eq!(game.phase(), Some(Phase::Running), "the training goes on");
}

#[test]
fn a_mouse_and_keys_land_on_the_wires_again_and_again() {
    let mut game = Game::standard();
    game.fly("std:carrier_training");
    game.run(30);
    game.press(KeyCode::KeyN);
    game.until("the lesson about the slope", 5, |g| g.tells("Kite is 4 km behind the ship"));
    let mut player = Player { pace: 18, late: 24, clumsy: 0.4, luck: Random::new(7) };
    for _ in 0..2 {
        assert!(game.look().way > 3000.0 && !game.shows("AUTOPILOT HOLDS LEVEL"), "the way down is in the hands of the player");
        assert!(game.shows("APPROACH 138") && game.shows("HOOK"));
        assert!(game.land_by_hand(&mut player), "it has missed the wires");
        let id = game.unit().id;
        game.until("the next approach", 10, |g| g.unit().id != id);
    }
    assert!(game.has_done("wire"));
}
