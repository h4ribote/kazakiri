//! How closely things pass each other on their present courses.

use glam::DVec3;

/// Time until something that moves in a straight line is closest, negative if that is over, and its distance then. The line to it and its velocity are relative to the one that it approaches.
pub(crate) fn closest(line: DVec3, velocity: DVec3) -> (f64, f64) {
    let time = -line.dot(velocity) / velocity.length_squared().max(1.0);
    (time, (line + velocity * time).length())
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
