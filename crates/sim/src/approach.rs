//! How closely things pass each other on their present courses, and the missiles and torpedoes that come near a unit.

use crate::picture::Contact;
use crate::unit::UnitId;
use crate::world::World;
use glam::DVec3;
use kazakiri_data::unit::Class;

/// Time in seconds within which a missile passes that counts as an attack on a unit, and its distance in metres then.
const SOON: f64 = 15.0;
const CLOSELY: f64 = 1000.0;
/// Distance in metres within which a torpedo alarms a unit, and that beyond which one that runs away does so no longer.
const NEAR: f64 = 6000.0;
const PASSED: f64 = 500.0;
/// Time in seconds without a sound after which a torpedo counts as gone.
const FORGOTTEN: f64 = 10.0;

/// Time until something that moves in a straight line is closest, negative if that is over, and its distance then. The line to it and its velocity are relative to the one that it approaches.
pub(crate) fn closest(line: DVec3, velocity: DVec3) -> (f64, f64) {
    let time = -line.dot(velocity) / velocity.length_squared().max(1.0);
    (time, (line + velocity * time).length())
}

impl World {
    /// Hostile missiles that a unit knows of and that will pass it closely within seconds, the first one to arrive first.
    pub fn incoming(&self, unit: UnitId) -> Vec<&Contact> {
        let Some(unit) = self.get(unit) else { return vec![] };
        let now = self.time();
        let missiles = self.known(unit.id).iter().filter(|c| c.hostile && c.class == Class::Missile);
        let mut all: Vec<(f64, &Contact)> = missiles
            .map(|c| (closest(c.at(now) - unit.position, c.velocity_at(now) - unit.velocity), c))
            .filter(|((time, passes), _)| (0.0..SOON).contains(time) && *passes < CLOSELY)
            .map(|((time, _), c)| (time, c))
            .collect();
        all.sort_by(|a, b| a.0.total_cmp(&b.0));
        all.into_iter().map(|(_, c)| c).collect()
    }

    /// Ways to the places at which a unit expects the hostile torpedoes that it hears near it and that do not clearly run away from it, the nearest one first.
    pub fn torpedoes_near(&self, unit: UnitId) -> Vec<DVec3> {
        let Some(unit) = self.get(unit) else { return vec![] };
        let now = self.time();
        let heard = self.sounds(unit.id).iter().filter(|s| s.class == Some(Class::Torpedo) && s.hostile == Some(true) && now - s.time < FORGOTTEN);
        let mut all: Vec<DVec3> = heard
            .filter_map(|s| {
                let plot = s.plot(now);
                let (line, velocity) = (DVec3::new(plot.at.x - unit.position.x, 0.0, plot.at.y - unit.position.z), DVec3::new(plot.velocity.x, 0.0, plot.velocity.y) - unit.velocity.with_y(0.0));
                let leaves = s.is_fixed() && line.dot(velocity) > 0.0 && line.length() > PASSED;
                (line.length() < NEAR && !leaves).then_some(line)
            })
            .collect();
        all.sort_by(|a, b| a.length().total_cmp(&b.length()));
        all
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn courses_tell_the_closest_place() {
        assert_eq!(closest(DVec3::new(300.0, 0.0, -1000.0), DVec3::Z * 100.0), (10.0, 300.0));
        assert_eq!(closest(DVec3::new(300.0, 0.0, 1000.0), DVec3::Z * 100.0), (-10.0, 300.0), "it has passed");
        assert_eq!(closest(DVec3::NEG_Z * 500.0, DVec3::ZERO), (0.0, 500.0), "it does not move");
    }
}
