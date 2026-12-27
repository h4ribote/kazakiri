//! How far cannons and guns shoot, and the mistakes in what their definitions promise.

use crate::air::{self, GRAVITY};
use crate::ballistics::{Shell, stage_at};
use crate::kind::Kind;
use glam::DVec2;
use kazakiri_data::problem::Item;
use kazakiri_data::unit::component::{Turret, UNLIMITED};
use kazakiri_data::unit::{Component, Motion};
use kazakiri_data::Library;

/// Highest angle above the target at which cannons fire.
const HIGHEST: f64 = 0.8;
/// Angles that are tried between the limits of a turret.
const ANGLES: usize = 60;
/// Time in seconds between two points of the calculated flight.
const STEP: f64 = 0.05;

/// Horizontal way of a shot with its full charge until it falls to the sea from a height, or `None` if it does not come down in time.
fn way(shot: Shell, height: f64, elevation: f64) -> Option<f64> {
    let (mut at, mut velocity) = (DVec2::new(0.0, height), DVec2::from_angle(elevation) * shot.speed);
    for i in 0..(shot.lifetime / STEP).ceil() as usize {
        let before = at;
        let push = stage_at(shot.stages, (i as f64 + 0.5) * STEP).map_or(0.0, |(s, _)| *s.acceleration);
        // Drag takes at most the whole speed within a step.
        let change = (velocity * (0.5 * air::at(at.y).density * shot.drag * velocity.length()).min(1.0 / STEP) + DVec2::Y * GRAVITY - velocity.normalize_or_zero() * push) * STEP;
        at += (velocity - change / 2.0) * STEP;
        velocity -= change;
        if at.y <= 0.0 {
            return Some(before.x + (at.x - before.x) * before.y / (before.y - at.y));
        }
    }
    None
}

/// Longest distance near the sea at which a shot on a flat path strikes a target before it destroys itself, which is none for rockets. The mount lies at a height, and the barrel moves between two angles above the horizon.
fn reach(shot: Shell, height: f64, limits: [f64; 2]) -> f64 {
    if !shot.stages.is_empty() {
        return 0.0;
    }
    let way = |angle: f64| way(shot, height, angle);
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

/// Finds cannons and guns with a turret whose `range` ends beyond the reach of what they fire. Those of aircraft and helicopters are left out, because their reach depends on the altitude.
pub fn check(library: &Library, kind: &Kind) -> Vec<(Item, String)> {
    if matches!(kind.def.motion, Motion::Aircraft(_) | Motion::Helicopter(_)) {
        return vec![];
    }
    let mistake = |i: usize| {
        let e = &kind.equipment[i];
        let turret: &Turret = e.turret.as_ref()?;
        let (shot, wanted, name, lob) = match &e.spec {
            Component::Launcher(l) => {
                let m = l.fires(&library.units.get(&l.unit)?.value)?;
                (Shell { speed: *l.speed, drag: m.drag, lifetime: *m.lifetime, stages: &m.stages }, *l.range[1], format!("the shell \"{}\"", l.unit), l.lob.as_ref())
            }
            Component::Gun(g) => (Shell { speed: *g.speed, drag: g.drag, lifetime: *g.lifetime, stages: &[] }, *g.range, "a round".into(), None),
            _ => return None,
        };
        let reaches = e.mounts.iter().map(|m| {
            let (tilt, height) = (m.direction.y.asin(), (m.at + kind.center).y.max(0.0));
            let flat = reach(shot, height, [tilt + *turret.elevation[0], tilt + *turret.elevation[1]]);
            flat.max(lob.and_then(|l| way(shot, height, *l.elevation)).unwrap_or(0.0))
        });
        let farthest = reaches.fold(0.0, f64::max);
        let at = Item::default().key("components").key(&e.name);
        let item = library.cause("unit", &kind.id, &[at.key("range"), at.key("unit"), at.key("speed"), at.key("lifetime"), at.key("drag"), at.key("turret").key("elevation")]);
        // The shown distance is rounded down, so that it is accepted.
        let show = |way: f64| if way < 1000.0 { format!("{:.0}m", way.floor()) } else { format!("{}km", (way / 100.0).floor() / 10.0) };
        // A launcher without a range has no end that could be wrong.
        (wanted > farthest && wanted < UNLIMITED).then(|| (item, format!("the \"range\" ends at {}, but {name} only reaches {} within its \"lifetime\" and the \"elevation\" of the turret", show(wanted), show(farthest))))
    };
    (0..kind.equipment.len()).filter_map(mistake).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gunnery::Mark;
    use crate::lob::lob;
    use glam::DVec3;
    use kazakiri_data::quantity::{Acceleration, Angle, Duration};
    use kazakiri_data::unit::component::Lob;
    use kazakiri_data::unit::motion::Stage;

    #[test]
    fn reach_without_drag_is_that_of_the_parabola() {
        let ideal = |angle: f64| 200.0f64.powi(2) / GRAVITY * (2.0 * angle).sin();
        for angle in [0.1, 0.3, std::f64::consts::FRAC_PI_4] {
            let way = reach(Shell { speed: 200.0, drag: 0.0, lifetime: 90.0, stages: &[] }, 0.0, [-0.1, angle]);
            assert!((way / ideal(angle) - 1.0).abs() < 0.01, "{way} instead of {}", ideal(angle));
        }
    }

    #[test]
    fn the_reach_of_a_high_arc_is_that_with_which_cannons_are_laid() {
        let engine = [Stage { acceleration: Acceleration(300.0), time: Duration(2.8), speed: None }];
        for (elevation, drag, speed, stages) in [(50f64, 1e-4, 800.0, &[][..]), (45.0, 0.0, 800.0, &[]), (65.0, 2e-4, 800.0, &[]), (50.0, 1.1e-4, 50.0, &engine)] {
            let shell = Shell { speed, drag, lifetime: 200.0, stages };
            let arc = Lob { elevation: Angle(elevation.to_radians()), least: 0.2, scatter: 0.0, error: 0.0 };
            let lands = |way: f64| lob(&shell, &arc, 1.4, DVec3::Y * 5.0, DVec3::ZERO, &Mark::place(DVec3::NEG_Z * way)).is_some();
            let farthest = way(shell, 5.0, elevation.to_radians()).unwrap();
            assert!(farthest > 10_000.0 && lands(farthest * 0.995) && !lands(farthest * 1.005), "{farthest} at {elevation} degrees");
        }
        assert_eq!(reach(Shell { speed: 50.0, drag: 1.1e-4, lifetime: 200.0, stages: &engine }, 5.0, [0.0, 1.0]), 0.0, "rockets need a high arc");
    }

    #[test]
    fn drag_and_lifetime_shorten_the_reach() {
        let shell = |drag: f64, lifetime: f64| Shell { speed: 800.0, drag, lifetime, stages: &[] };
        let far = reach(shell(0.0, 90.0), 5.0, [-0.1, 1.2]);
        let slowed = reach(shell(1e-4, 90.0), 5.0, [-0.1, 1.2]);
        let short = reach(shell(1e-4, 10.0), 5.0, [-0.1, 1.2]);
        assert!(far > 2.0 * slowed && slowed > 1.5 * short, "{far} {slowed} {short}");
        // Within ten seconds, a shell flies at most ten times its first speed.
        assert!((4000.0..8000.0).contains(&short), "{short}");
        assert_eq!(reach(shell(1e-4, 1.0), 5.0, [0.5, 1.2]), 0.0);
    }
}
