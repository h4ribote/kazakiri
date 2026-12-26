//! How far cannons shoot, and the mistakes in what their definitions promise.

use crate::air::{self, GRAVITY};
use crate::kind::Kind;
use glam::DVec2;
use kazakiri_data::problem::Item;
use kazakiri_data::unit::component::{Launcher, UNLIMITED};
use kazakiri_data::unit::motion::Missile;
use kazakiri_data::unit::{Component, Motion};
use kazakiri_data::{Library, fit};

/// Highest angle above the target at which cannons fire.
const HIGHEST: f64 = 0.8;
/// Angles that are tried between the limits of a turret.
const ANGLES: usize = 60;
/// Time in seconds between two points of the calculated flight.
const STEP: f64 = 0.05;

/// Horizontal way of a shell until it falls to the sea from a height, or `None` if it does not come down in time.
fn way(shell: &Missile, speed: f64, height: f64, elevation: f64) -> Option<f64> {
    let (mut at, mut velocity) = (DVec2::new(0.0, height), DVec2::from_angle(elevation) * speed);
    for _ in 0..(*shell.lifetime / STEP).ceil() as usize {
        let before = at;
        let change = (velocity * (0.5 * air::at(at.y).density * shell.drag * velocity.length()) + DVec2::Y * GRAVITY) * STEP;
        at += (velocity - change / 2.0) * STEP;
        velocity -= change;
        if at.y <= 0.0 {
            return Some(before.x + (at.x - before.x) * before.y / (before.y - at.y));
        }
    }
    None
}

/// Longest distance near the sea at which a shell strikes a target before it destroys itself. The mount lies at a height, and the barrel moves between two angles above the horizon.
pub fn reach(shell: &Missile, speed: f64, height: f64, limits: [f64; 2]) -> f64 {
    let way = |angle: f64| way(shell, speed, height, angle);
    let (low, mut high) = (limits[0].max(-HIGHEST), limits[1].min(HIGHEST));
    if low > high || way(low).is_none() {
        return 0.0;
    }
    // The higher the barrel, the longer the flight, which has to end within the lifetime.
    if way(high).is_none() {
        let mut fits = low;
        for _ in 0..30 {
            let middle = (fits + high) / 2.0;
            if way(middle).is_some() { fits = middle } else { high = middle }
        }
        high = fits;
    }
    (0..=ANGLES).filter_map(|i| way(low + (high - low) * i as f64 / ANGLES as f64)).fold(0.0, f64::max)
}

/// Finds cannons whose `range` ends beyond the reach of their shells. Those of aircraft are left out, because their reach depends on the altitude.
pub fn check(library: &Library, kind: &Kind) -> Vec<(Item, String)> {
    if matches!(kind.def.motion, Motion::Aircraft(_)) {
        return vec![];
    }
    let cannon = |(i, launcher): (usize, &Launcher)| {
        let (shell, turret) = (fit::shell(library, launcher)?, launcher.turret.as_ref()?);
        let Motion::Missile(spec) = &shell.motion else { return None };
        let e = &kind.equipment[i];
        let reaches = e.mounts.iter().map(|m| {
            let tilt = m.direction.y.asin();
            reach(spec, *launcher.speed, (m.at + kind.center).y.max(0.0), [tilt + *turret.elevation[0], tilt + *turret.elevation[1]])
        });
        let (farthest, wanted) = (reaches.fold(0.0, f64::max), *launcher.range[1]);
        let at = Item::default().key("components").key(&e.name);
        let item = library.cause("unit", &kind.id, &[at.key("range"), at.key("unit"), at.key("speed"), at.key("turret").key("elevation")]);
        // The shown distance is rounded down, so that it is accepted.
        let show = |way: f64| if way < 1000.0 { format!("{:.0}m", way.floor()) } else { format!("{}km", (way / 100.0).floor() / 10.0) };
        // A launcher without a range has no end that could be wrong.
        (wanted > farthest && wanted < UNLIMITED).then(|| (item, format!("the \"range\" ends at {}, but the shell \"{}\" only reaches {} within its \"lifetime\" and the \"elevation\" of the turret", show(wanted), launcher.unit, show(farthest))))
    };
    let launchers = kind.equipment.iter().enumerate().filter_map(|(i, e)| if let Component::Launcher(l) = &e.spec { Some((i, l)) } else { None });
    launchers.filter_map(cannon).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use kazakiri_data::quantity::Duration;

    fn shell(drag: f64, lifetime: f64) -> Missile {
        let mut shell: Missile = toml::from_str("drag = 0\nmax_load = 0\nlifetime = '90s'").unwrap();
        (shell.drag, shell.lifetime) = (drag, Duration(lifetime));
        shell
    }

    #[test]
    fn reach_without_drag_is_that_of_the_parabola() {
        let ideal = |angle: f64| 200.0f64.powi(2) / GRAVITY * (2.0 * angle).sin();
        for angle in [0.1, 0.3, std::f64::consts::FRAC_PI_4] {
            let way = reach(&shell(0.0, 90.0), 200.0, 0.0, [-0.1, angle]);
            assert!((way / ideal(angle) - 1.0).abs() < 0.01, "{way} instead of {}", ideal(angle));
        }
    }

    #[test]
    fn drag_and_lifetime_shorten_the_reach() {
        let far = reach(&shell(0.0, 90.0), 800.0, 5.0, [-0.1, 1.2]);
        let slowed = reach(&shell(1e-4, 90.0), 800.0, 5.0, [-0.1, 1.2]);
        let short = reach(&shell(1e-4, 10.0), 800.0, 5.0, [-0.1, 1.2]);
        assert!(far > 2.0 * slowed && slowed > 1.5 * short, "{far} {slowed} {short}");
        // Within ten seconds, a shell flies at most ten times its first speed.
        assert!((4000.0..8000.0).contains(&short), "{short}");
        assert_eq!(reach(&shell(1e-4, 1.0), 800.0, 5.0, [0.5, 1.2]), 0.0);
    }
}
