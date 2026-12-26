//! Lets the land follow the place that is seen through a magnified sight, in steps that neither flicker nor pile up work.

use kazakiri_sim::glam::DVec3;

/// Distance on the map that the place may move before the land follows.
const SLACK: f64 = 30.0;
/// Time in seconds for which the line of sight has to stay within an angle in radians before the land follows, and the shortest time between two steps.
const CALM: f64 = 0.25;
const STEADY: f64 = 0.02;

#[derive(Default)]
pub struct Gaze {
    /// Place around which the land is fine.
    pub place: Option<DVec3>,
    /// Line of sight since which the sight has been calm.
    direction: DVec3,
    calm: f64,
}

/// What the land has to do for the sight.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Step {
    Stay,
    /// The place has moved away, but the sight still sweeps or the last step is not complete.
    Wait,
    Follow,
}

impl Gaze {
    /// Takes in the place that is aimed at in this frame. The work of the last step may still be going on.
    pub fn update(&mut self, aimed: Option<DVec3>, eye: DVec3, seconds: f64, working: bool) -> Step {
        let Some(aimed) = aimed else {
            *self = Gaze::default();
            return Step::Stay;
        };
        let direction = (aimed - eye).normalize_or_zero();
        if direction.distance(self.direction) > STEADY {
            (self.direction, self.calm) = (direction, 0.0);
        } else {
            self.calm += seconds;
        }
        if self.place.is_some_and(|p| (p - aimed).with_y(0.0).length() < SLACK) {
            return Step::Stay;
        }
        if working || self.calm < CALM {
            return Step::Wait;
        }
        (self.place, self.calm) = (Some(aimed), 0.0);
        Step::Follow
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRAME: f64 = 1.0 / 60.0;
    const EYE: DVec3 = DVec3::new(0.0, 2.5, 0.0);

    /// Number of steps while the place moves for a number of frames.
    fn steps(gaze: &mut Gaze, frames: usize, working: bool, place: impl Fn(f64) -> DVec3) -> usize {
        (0..frames).filter(|i| gaze.update(Some(place(*i as f64 * FRAME)), EYE, FRAME, working) == Step::Follow).count()
    }

    #[test]
    fn a_sweeping_sight_changes_nothing_until_it_rests() {
        let mut gaze = Gaze::default();
        // A turn of 30 degrees per second at a distance of 2 km.
        let sweep = |t: f64| DVec3::new((t * 0.52).sin(), 0.0, -(t * 0.52).cos()) * 2000.0;
        assert_eq!(steps(&mut gaze, 600, false, sweep), 0);
        assert_eq!(steps(&mut gaze, 600, false, |_| sweep(10.0)), 1);
        assert_eq!(gaze.place, Some(sweep(10.0)));
    }

    #[test]
    fn a_moving_target_is_followed_and_a_trembling_sight_is_not() {
        let mut gaze = Gaze::default();
        let start = DVec3::new(0.0, 0.0, -1500.0);
        let drive = |t: f64| start + DVec3::X * 15.0 * t;
        let mut farthest = 0.0f64;
        let mut count = 0;
        for i in 0..1200 {
            let aimed = drive(i as f64 * FRAME);
            count += (gaze.update(Some(aimed), EYE, FRAME, false) == Step::Follow) as usize;
            if i > 30 {
                farthest = farthest.max(gaze.place.unwrap().distance(aimed));
            }
        }
        // 300 m in steps of a little more than the slack.
        assert!((7..=10).contains(&count) && farthest < 40.0, "{count} steps, {farthest:.0} m behind");
        let rest = gaze.place.unwrap();
        assert_eq!(steps(&mut gaze, 600, false, |t| rest + DVec3::new((t * 40.0).sin(), 0.0, (t * 31.0).cos()) * 14.0), 0);
    }

    #[test]
    fn steps_wait_for_each_other() {
        let mut gaze = Gaze::default();
        // The line of sight grazes a ridge and jumps between it and the ground behind.
        let jump = |t: f64| DVec3::new(0.0, 0.0, if ((t * 20.0) as usize).is_multiple_of(2) { -1000.0 } else { -2500.0 });
        let count = steps(&mut gaze, 600, false, jump);
        assert!((1..=40).contains(&count), "{count} steps in 10 seconds");
        assert_eq!(steps(&mut gaze, 600, true, |_| DVec3::new(0.0, 0.0, -1700.0)), 0);
        assert_eq!(gaze.update(Some(DVec3::new(0.0, 0.0, -1700.0)), EYE, FRAME, true), Step::Wait);
        assert_eq!(gaze.update(Some(DVec3::new(0.0, 0.0, -1700.0)), EYE, FRAME, false), Step::Follow);
        assert_eq!(gaze.update(None, EYE, FRAME, false), Step::Stay);
        assert_eq!(gaze.place, None);
    }
}
