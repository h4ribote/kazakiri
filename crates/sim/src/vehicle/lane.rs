//! Roads under the ways of vehicles: a way that passes the cells of a road follows its right side.

use super::block::flat;
use glam::DVec2;
use kazakiri_terrain::Layout;
use kazakiri_terrain::layout::Road;

/// Distance beyond the shoulders of a road within which a place belongs to it.
const VERGE: f64 = 10.0;
/// Shortest way along a road that counts as driving on it instead of crossing it.
const SHORTEST: f64 = 30.0;
/// Largest way along a road between two cells of a way that follows it.
const LEAP: f64 = 60.0;
/// Longest gap in the way along a road, at a crossing with a wider one, that is closed.
const GAP: f64 = 100.0;
/// Distance from a crossing within which a way that changes the road is led over it.
const JUNCTION: f64 = 80.0;
/// Way before a goal beside the road on which a vehicle moves over to it.
const MOVING_OVER: f64 = 10.0;

/// Point of a way.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Knot {
    pub at: DVec2,
    /// It lies on a road that the way follows.
    pub paved: bool,
}

/// Part of a way that follows a road, given by the ways along the road at its ends, or that leads over open ground.
#[derive(Clone, Copy, Debug)]
struct Run {
    road: Option<usize>,
    from: f64,
    to: f64,
    /// Its places among those of the way.
    first: usize,
    last: usize,
}

impl Run {
    fn follows(&self) -> Option<usize> {
        self.road.filter(|_| (self.to - self.from).abs() >= SHORTEST)
    }
}

/// Road to which a place belongs, with the way along the road.
fn on_road(layout: &Layout, p: DVec2) -> Option<(usize, f64)> {
    layout.road_at(p, VERGE).map(|on| (on.road, on.way))
}

/// Point of a road at a way along it, at a distance to the right of its middle.
fn point(road: &Road, way: f64, aside: f64) -> DVec2 {
    let next = road.points.partition_point(|p| p.way <= way).clamp(1, road.points.len() - 1);
    let (a, b) = (&road.points[next - 1], &road.points[next]);
    let share = ((way - a.way) / (b.way - a.way).max(1e-9)).clamp(0.0, 1.0);
    flat(a.at).lerp(flat(b.at), share) + a.right.lerp(b.right, share) * aside
}

/// Middle of the road at a place that belongs to one.
pub(super) fn paved(layout: &Layout, p: DVec2) -> Option<DVec2> {
    on_road(layout, p).map(|(road, way)| point(&layout.roads[road], way, 0.0))
}

/// The same, or else the place itself.
pub(super) fn spot(layout: &Layout, p: DVec2) -> DVec2 {
    paved(layout, p).unwrap_or(p)
}

/// Parts of a way with the roads that they follow.
fn runs(layout: &Layout, places: &[DVec2]) -> Vec<Run> {
    let mut runs: Vec<Run> = vec![];
    for (i, p) in places.iter().enumerate() {
        let (road, way) = on_road(layout, *p).map_or((None, 0.0), |(road, way)| (Some(road), way));
        if let Some(run) = runs.last_mut().filter(|r| r.road == road && (way - r.to).abs() <= LEAP) {
            (run.to, run.last) = (way, i);
            continue;
        }
        runs.push(Run { road, from: way, to: way, first: i, last: i });
        // The cells in which another road crosses belong to the wider one.
        if let Some(n) = runs.len().checked_sub(3)
            && let [a, b, c] = runs[n..]
            && c.road.is_some()
            && a.road == c.road
            && (c.from - a.to).abs() <= GAP
            && b.follows().is_none()
        {
            runs.truncate(n);
            runs.push(Run { to: c.to, last: c.last, ..a });
        }
    }
    runs
}

/// Points of a way for a vehicle of a given half width, from the places that a search has found, to a goal that takes the place of the last one.
pub(super) fn follow(layout: &Layout, places: &[DVec2], goal: DVec2, half_width: f64) -> Vec<Knot> {
    let open = |at: DVec2| Knot { at, paved: false };
    let mut runs = runs(layout, places);
    // Where the way changes from one road to another, it keeps out of the middle of the crossing.
    for i in 1..runs.len() {
        let (Some(a), Some(b)) = (runs[i - 1].follows(), runs[i].follows()) else { continue };
        let meeting = |c: &kazakiri_terrain::layout::Crossing| {
            let at = |road: usize, way: f64| c.arms.iter().filter(|arm| arm.road == road).map(|arm| arm.way).min_by(|a, b| (a - way).abs().total_cmp(&(b - way).abs()));
            let (x, y) = (at(a, runs[i - 1].to)?, at(b, runs[i].from)?);
            Some(((x - runs[i - 1].to).abs() + (y - runs[i].from).abs(), x, y, c.radius))
        };
        let Some((_, x, y, radius)) = layout.crossings.iter().filter_map(meeting).min_by(|a, b| a.0.total_cmp(&b.0)).filter(|m| m.0 < JUNCTION) else { continue };
        runs[i - 1].to = x - radius * (x - runs[i - 1].from).signum();
        runs[i].from = y + radius * (runs[i].to - y).signum();
    }
    let mut way: Vec<Knot> = vec![];
    let last = runs.len() - 1;
    for (i, run) in runs.iter().enumerate() {
        let Some(road) = run.follows().map(|r| &layout.roads[r]) else {
            // Where a road is only crossed, its middle is a point like any other.
            way.extend(places[run.first..=run.last].iter().map(|p| open(spot(layout, *p))));
            continue;
        };
        let mut to = run.to;
        if i == last && let Some((_, end)) = on_road(layout, goal).filter(|(r, _)| Some(*r) == run.road) {
            to = end - MOVING_OVER.min((end - run.from).abs()) * (end - run.from).signum();
        }
        let ahead = if to < run.from { -1.0 } else { 1.0 };
        let aside = (road.half / 2.0).min((road.half - half_width).max(0.0)) * ahead;
        let between = |p: &f64| (*p - run.from) * ahead > 1.0 && (to - *p) * ahead > 1.0;
        let mut ways: Vec<f64> = road.points.iter().map(|p| p.way).filter(between).collect();
        if ahead < 0.0 {
            ways.reverse();
        }
        way.extend([run.from].into_iter().chain(ways).chain([to]).map(|w| Knot { at: point(road, w, aside), paved: true }));
    }
    // The goal takes the place of the last cell, which lies near it.
    if way.last().is_some_and(|k| !k.paved) && way.len() > 1 {
        way.pop();
    }
    let paved = runs[last].follows().is_some() && on_road(layout, goal).is_some();
    way.push(Knot { at: goal, paved });
    way
}

#[cfg(test)]
mod tests {
    use super::*;
    use kazakiri_terrain::Terrain;

    fn grounds() -> Terrain {
        let library = kazakiri_testing::library();
        Terrain::new(&library.maps[&"test:grounds".into()], &library).unwrap()
    }

    /// Middles of the cells along straight lines between places.
    fn cells(places: &[DVec2]) -> Vec<DVec2> {
        let mut cells: Vec<DVec2> = places.windows(2).flat_map(|w| (0..200).map(|i| ((w[0].lerp(w[1], i as f64 / 200.0) / 20.0).floor() + 0.5) * 20.0)).collect();
        cells.dedup();
        cells
    }

    /// Points in the middle of a road from its beginning, as far as they lie between two limits to the east.
    fn middle(layout: &Layout, road: &str, east: [f64; 2]) -> Vec<DVec2> {
        let road = layout.roads.iter().find(|r| r.name == road).unwrap();
        road.points.iter().map(|p| flat(p.at)).filter(|p| (east[0]..east[1]).contains(&p.x)).collect()
    }

    #[test]
    fn ways_keep_to_the_right_side_of_a_road_and_turn_at_crossings() {
        let terrain = grounds();
        let layout = terrain.layout();
        // Along the main road from the west to the east, where the other road crosses it, and back.
        let there = cells(&middle(layout, "main", [-1300.0, 700.0]));
        let back: Vec<DVec2> = there.iter().rev().copied().collect();
        for places in [there, back] {
            let goal = *places.last().unwrap();
            let way = follow(layout, &places, goal, 1.8);
            let paved: Vec<&Knot> = way.iter().filter(|k| k.paved).collect();
            assert!(paved.len() > 30, "{} points on the road", paved.len());
            for w in paved.windows(2).filter(|w| w[1].at != goal) {
                let middle = w[0].at.lerp(w[1].at, 0.5);
                let on = layout.road_at(middle, 0.0).expect("on the road");
                let road = &layout.roads[on.road];
                let ahead = (w[1].at - w[0].at).normalize();
                let along = flat(road.points[on.piece + 1].at) - flat(road.points[on.piece].at);
                let right = on.offset * along.dot(ahead).signum();
                assert!(road.name == "main" && (right - 2.0).abs() < 0.3, "{right:.2} m to the right of the middle at {middle}");
                assert!(w[0].at.distance(w[1].at) < 30.0);
            }
        }
    }

    #[test]
    fn a_way_changes_the_road_without_a_loop() {
        let terrain = grounds();
        let layout = terrain.layout();
        // From the north down the narrow road and then on the main road, to the east and to the west.
        let mut north = middle(layout, "across", [-600.0, -200.0]);
        north.retain(|p| p.y < -20.0);
        north.reverse();
        let mut west = middle(layout, "main", [-900.0, -310.0]);
        west.reverse();
        for turn in [middle(layout, "main", [-290.0, 600.0]), west] {
            let line = [north.clone(), turn].concat();
            let places = cells(&line);
            let way = follow(layout, &places, *places.last().unwrap(), 1.3);
            assert!(way[..way.len() - 1].iter().all(|k| k.paved));
            assert!(way[..way.len() - 1].windows(3).all(|w| (w[1].at - w[0].at).angle_to(w[2].at - w[1].at).abs() < 1.2), "{way:?}");
            let length = |points: &[DVec2]| points.windows(2).map(|w| w[0].distance(w[1])).sum::<f64>();
            let (long, wanted) = (length(&way.iter().map(|k| k.at).collect::<Vec<_>>()), length(&line));
            assert!((long / wanted - 1.0).abs() < 0.05, "{long:.0} m instead of {wanted:.0} m");
        }
    }

    #[test]
    fn a_road_that_is_crossed_is_not_followed() {
        let terrain = grounds();
        let places = cells(&[DVec2::new(300.0, -400.0), DVec2::new(420.0, 400.0)]);
        let way = follow(terrain.layout(), &places, *places.last().unwrap(), 1.8);
        assert!(way.iter().all(|k| !k.paved) && way.len() + 1 >= places.len());
    }
}
