//! Ballistic missiles as others see them. They are told from other missiles by their flight alone: how high and fast they are, and where and when those that fall already will come down.

use glam::DVec3;

/// Least speed in m/s, and height in metres above which only such missiles fly so fast.
const FAST: f64 = 600.0;
const HIGH: f64 = 11_000.0;
/// Least sines of the angles below and above the horizon at which a missile counts as falling and as climbing.
const STEEP: f64 = 0.4;
const CLIMBS: f64 = 0.3;
/// Speed in m/s from which a climbing missile is no longer one of those that skim the sea after an upright launch.
const BOOSTED: f64 = 400.0;

/// Where and in how many seconds a missile comes down.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Impact {
    pub place: DVec3,
    pub seconds: f64,
}

/// What the flight of a missile tells: nothing special, a ballistic missile that still flies on, or one that falls.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Flight {
    Other,
    Ahead,
    Falls(Impact),
}

fn falls(velocity: DVec3) -> bool {
    -velocity.y >= STEEP * velocity.length()
}

/// Judges a missile by its place and velocity over a ground whose height is given for every place.
pub fn flight(at: DVec3, velocity: DVec3, ground: impl Fn(DVec3) -> f64) -> Flight {
    if velocity.length() < FAST {
        return Flight::Other;
    }
    if !falls(velocity) {
        return if at.y > HIGH { Flight::Ahead } else { Flight::Other };
    }
    // The line of the fall meets the ground, whose height at the place becomes known better with every round.
    let seconds = (0..4).fold(0.0, |s, _| ((at.y - ground(at + velocity * s)) / -velocity.y).max(0.0));
    let place = at + velocity * seconds;
    Flight::Falls(Impact { place: place.with_y(ground(place)), seconds })
}

/// Whether a fast missile still climbs or passes high above, so that nobody can foretell where it will turn down.
pub(crate) fn is_undecided(at: DVec3, velocity: DVec3) -> bool {
    let speed = velocity.length();
    !falls(velocity) && ((speed >= FAST && at.y > HIGH) || (speed >= BOOSTED && velocity.y > CLIMBS * speed))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_flies_high_or_falls_steeply_is_ballistic() {
        let level = |height: f64, speed: f64| flight(DVec3::Y * height, DVec3::X * speed, |_| 0.0);
        assert_eq!([level(14_000.0, 1200.0), level(14_000.0, 300.0), level(6000.0, 1200.0)], [Flight::Ahead, Flight::Other, Flight::Other]);
        // A missile that climbs after an aircraft is none.
        assert_eq!(flight(DVec3::Y * 6000.0, DVec3::new(600.0, 900.0, 0.0), |_| 0.0), Flight::Other);
    }

    #[test]
    fn a_fall_tells_the_place_and_the_time() {
        let fall = |ground: fn(DVec3) -> f64| match flight(DVec3::Y * 10_000.0, DVec3::new(800.0, -1000.0, 0.0), ground) {
            Flight::Falls(i) => i,
            other => panic!("{other:?}"),
        };
        assert_eq!(fall(|_| 0.0), Impact { place: DVec3::X * 8000.0, seconds: 10.0 });
        let hill = fall(|p| if p.x > 5000.0 { 500.0 } else { 0.0 });
        assert!((hill.seconds - 9.5).abs() < 1e-9 && (hill.place - DVec3::new(7600.0, 500.0, 0.0)).length() < 1e-6, "{hill:?}");
    }

    #[test]
    fn nobody_can_foretell_the_way_of_a_fast_missile_before_it_falls() {
        let judge = |height: f64, velocity: [f64; 3]| is_undecided(DVec3::Y * height, DVec3::from_array(velocity));
        assert!(judge(3000.0, [800.0, 600.0, 0.0]) && judge(14_000.0, [1200.0, 0.0, 0.0]));
        assert!(!judge(14_000.0, [900.0, -900.0, 0.0]) && !judge(30.0, [900.0, 0.0, 0.0]) && !judge(200.0, [100.0, 250.0, 0.0]));
    }
}
