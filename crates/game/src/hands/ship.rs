//! Engine telegraph, rudder and automatic defence of a ship.

use super::Hands;
use crate::session::Session;
use bevy::prelude::*;
use kazakiri_sim::{Defence, Drive, Order, UnitId};

/// Settings of the engine telegraph of a ship as shares of the highest speed, from full astern to flank speed.
pub const TELEGRAPH: [f64; 8] = [-1.0, -0.5, 0.0, 0.2, 0.4, 0.6, 0.8, 1.0];

/// The setting of the telegraph that is nearest to a share of the highest speed.
pub fn notch(throttle: f64) -> usize {
    let far = |i: &usize| (TELEGRAPH[*i] - throttle).abs();
    (0..TELEGRAPH.len()).min_by(|a, b| far(a).total_cmp(&far(b))).unwrap()
}

/// The next setting of the telegraph above or below a share of the highest speed.
fn move_telegraph(throttle: f64, up: bool) -> f64 {
    const NEAR: f64 = 0.01;
    let next = if up { TELEGRAPH.iter().find(|t| **t > throttle + NEAR) } else { TELEGRAPH.iter().rev().find(|t| **t < throttle - NEAR) };
    next.copied().unwrap_or(throttle)
}

/// What an automatic defence may do after the key has been pressed once more.
fn next_defence(defence: Defence) -> Defence {
    match defence {
        Defence::Free => Defence::Target,
        Defence::Target => Defence::Hold,
        Defence::Hold => Defence::Free,
    }
}

/// Orders a submarine one stage deeper or higher.
pub(super) fn dive(keys: &ButtonInput<KeyCode>, session: &mut Session) {
    let Some(unit) = session.player().filter(|u| u.alive()) else { return };
    let Some((state, spec)) = unit.dive() else { return };
    let pressed = [(KeyCode::KeyQ, true), (KeyCode::KeyE, false)].into_iter().filter(|(key, _)| keys.just_pressed(*key));
    let depths: Vec<f64> = pressed.filter_map(|(_, deeper)| state.next(spec, deeper)).collect();
    let id = unit.id;
    depths.into_iter().for_each(|depth| session.order(id, Order::Dive(depth)));
}

/// Moves the telegraph and the rudder, and changes what the automatic defence of the ship may do.
pub(super) fn steer(keys: &ButtonInput<KeyCode>, hands: &mut Hands, session: &mut Session, (id, defence): (UnitId, Defence), turn: f64) {
    let mut throttle = hands.drive.throttle;
    for (key, up) in [(KeyCode::KeyW, true), (KeyCode::KeyS, false)] {
        if keys.just_pressed(key) {
            throttle = move_telegraph(throttle, up);
        }
    }
    hands.drive = Drive { throttle, turn, brake: false };
    if keys.just_pressed(KeyCode::KeyB) {
        session.order(id, Order::Defend(next_defence(defence)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn telegraph_moves_one_setting_at_a_time_from_any_speed() {
        assert_eq!((move_telegraph(0.0, true), move_telegraph(0.0, false)), (0.2, -0.5));
        assert_eq!((move_telegraph(1.0, true), move_telegraph(-1.0, false)), (1.0, -1.0));
        // A ship that was taken over at an odd speed keeps it until the first key.
        assert_eq!((move_telegraph(0.53, true), move_telegraph(0.53, false)), (0.6, 0.4));
        assert_eq!((move_telegraph(0.395, true), notch(0.395)), (0.6, 4), "a speed that is nearly reached counts as reached");
    }
}
