//! Straight lines between two points: where they come nearest to another point, and their part between two limits.

use glam::DVec2;

/// Share of a line at which it is nearest to a point. Both are given from the beginning of the line.
#[inline]
pub fn nearest(line: DVec2, point: DVec2) -> f64 {
    (point.dot(line) / line.length_squared().max(1e-12)).clamp(0.0, 1.0)
}

/// Distance of a point from the line between two others, and the share of the line at which it is nearest.
pub fn distance_to_segment(p: DVec2, a: DVec2, b: DVec2) -> (f64, f64) {
    let line = b - a;
    let share = nearest(line, p - a);
    (p.distance(a + line * share), share)
}

/// Part of a span of a line, given in shares of its length, in which a coordinate that goes from `a` to `b` lies between two limits.
#[inline]
pub fn clip([start, end]: [f64; 2], a: f64, b: f64, [low, high]: [f64; 2]) -> Option<[f64; 2]> {
    let way = b - a;
    if way.abs() < 1e-9 {
        return (low < a && a < high && start < end).then_some([start, end]);
    }
    let (s, t) = ((low - a) / way, (high - a) / way);
    let (start, end) = (start.max(s.min(t)), end.min(s.max(t)));
    (start < end).then_some([start, end])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_are_nearest_beside_a_point_or_at_an_end() {
        let to = |x: f64, y: f64| distance_to_segment(DVec2::new(x, y), DVec2::new(10.0, 0.0), DVec2::new(30.0, 0.0));
        assert_eq!([to(15.0, 4.0), to(7.0, 4.0), to(33.0, -4.0)], [(4.0, 0.25), (5.0, 0.0), (5.0, 1.0)]);
        assert_eq!(distance_to_segment(DVec2::new(3.0, 4.0), DVec2::ZERO, DVec2::ZERO), (5.0, 0.0), "a line without a length");
    }

    #[test]
    fn spans_end_where_a_coordinate_leaves_its_limits() {
        let whole = [0.0, 1.0];
        assert_eq!([clip(whole, 0.0, 10.0, [2.0, 5.0]), clip(whole, 10.0, 0.0, [2.0, 5.0])], [Some([0.2, 0.5]), Some([0.5, 0.8])]);
        assert_eq!([clip([0.3, 1.0], 0.0, 10.0, [2.0, 5.0]), clip([0.6, 1.0], 0.0, 10.0, [2.0, 5.0])], [Some([0.3, 0.5]), None]);
        assert_eq!([clip(whole, 3.0, 3.0, [2.0, 5.0]), clip(whole, 6.0, 6.0, [2.0, 5.0])], [Some(whole), None]);
        assert_eq!(clip(whole, 0.0, 10.0, [f64::NEG_INFINITY, 5.0]), Some([0.0, 0.5]));
    }
}
