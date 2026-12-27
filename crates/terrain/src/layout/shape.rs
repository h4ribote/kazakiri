//! Shapes on the map: rectangles in any direction, the ground that they take, and convex areas that are cut into parts.

use super::way::simplify;
use glam::{DVec2, IVec2};
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// Rectangle on the map in any direction.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Slab {
    pub center: DVec2,
    /// Direction of its length.
    pub ahead: DVec2,
    /// Half of the width and of the length.
    pub half: DVec2,
}

impl Slab {
    /// Around a straight piece with a distance to both sides.
    pub fn along(a: DVec2, b: DVec2, side: f64) -> Slab {
        Slab { center: (a + b) / 2.0, ahead: (b - a).normalize_or(DVec2::X), half: DVec2::new(side, a.distance(b) / 2.0) }
    }

    pub fn grown(self, margin: f64) -> Slab {
        Slab { half: (self.half + margin).max(DVec2::ZERO), ..self }
    }

    /// Place at a distance to the right and ahead of the center.
    pub fn at(&self, right: f64, ahead: f64) -> DVec2 {
        self.center + self.ahead.perp() * right + self.ahead * ahead
    }

    /// Corners clockwise as seen from above.
    pub fn corners(&self) -> [DVec2; 4] {
        let h = self.half;
        [(-h.x, h.y), (h.x, h.y), (h.x, -h.y), (-h.x, -h.y)].map(|(x, y)| self.at(x, y))
    }

    pub fn bounds(&self) -> (DVec2, DVec2) {
        let reach = (self.ahead.perp() * self.half.x).abs() + (self.ahead * self.half.y).abs();
        (self.center - reach, self.center + reach)
    }

    /// Whether two rectangles have ground in common.
    pub fn touches(&self, other: &Slab) -> bool {
        let line = other.center - self.center;
        let apart = |axis: DVec2| {
            let reach = |s: &Slab| axis.dot(s.ahead.perp()).abs() * s.half.x + axis.dot(s.ahead).abs() * s.half.y;
            axis.dot(line).abs() >= reach(self) + reach(other)
        };
        ![self.ahead, self.ahead.perp(), other.ahead, other.ahead.perp()].into_iter().any(apart)
    }
}

/// Rectangles that have been taken so far, found by their place.
#[derive(Default)]
pub(crate) struct Taken {
    slabs: Vec<Slab>,
    cells: HashMap<IVec2, Vec<u32>>,
}

impl Taken {
    const SIDE: f64 = 24.0;

    fn cells(slab: &Slab) -> impl Iterator<Item = IVec2> + use<> {
        let (low, high) = slab.bounds();
        let [low, high] = [low, high].map(|p| (p / Self::SIDE).floor().as_ivec2());
        (low.x..=high.x).flat_map(move |x| (low.y..=high.y).map(move |y| IVec2::new(x, y)))
    }

    /// Takes a rectangle and returns its number.
    pub fn add(&mut self, slab: Slab) -> u32 {
        let i = self.slabs.len() as u32;
        for cell in Self::cells(&slab) {
            self.cells.entry(cell).or_default().push(i);
        }
        self.slabs.push(slab);
        i
    }

    /// Whether nothing but the rectangle with the given number touches this one.
    pub fn is_free(&self, slab: &Slab, except: Option<u32>) -> bool {
        Self::cells(slab).filter_map(|cell| self.cells.get(&cell)).flatten().all(|i| Some(*i) == except || !self.slabs[*i as usize].touches(slab))
    }

    /// Numbers of the rectangles that touch this one, each once and in their order.
    pub fn touching(&self, slab: &Slab) -> BTreeSet<u32> {
        Self::cells(slab).filter_map(|cell| self.cells.get(&cell)).flatten().copied().filter(|i| self.slabs[*i as usize].touches(slab)).collect()
    }

    /// Whether nothing touches an area.
    pub fn leaves(&self, area: &Convex) -> bool {
        Self::cells(&area.around()).filter_map(|cell| self.cells.get(&cell)).flatten().all(|i| !area.touches(&self.slabs[*i as usize]))
    }
}

/// Side of a convex area, from one corner to the next.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Side {
    pub from: DVec2,
    /// Distance that must be kept from it.
    pub inset: f64,
}

/// Convex area whose corners run clockwise as seen from above.
#[derive(Clone, Debug)]
pub(crate) struct Convex(pub Vec<Side>);

impl Convex {
    pub fn corners(&self) -> impl Iterator<Item = DVec2> + '_ {
        self.0.iter().map(|s| s.from)
    }

    /// Sides as their two ends.
    pub fn sides(&self) -> impl Iterator<Item = (DVec2, DVec2, f64)> + '_ {
        self.0.iter().zip(self.0.iter().cycle().skip(1)).map(|(a, b)| (a.from, b.from, a.inset))
    }

    pub fn area(&self) -> f64 {
        self.sides().map(|(a, b, _)| a.perp_dot(b)).sum::<f64>() / 2.0
    }

    pub fn center(&self) -> DVec2 {
        let (sum, area) = self.sides().fold((DVec2::ZERO, 0.0), |(sum, area), (a, b, _)| (sum + (a + b) * a.perp_dot(b), area + a.perp_dot(b)));
        if area.abs() < 1e-9 { self.corners().sum::<DVec2>() / self.0.len() as f64 } else { sum / (3.0 * area) }
    }

    pub fn contains(&self, p: DVec2) -> bool {
        self.sides().all(|(a, b, _)| (b - a).perp_dot(p - a) >= 0.0)
    }

    /// Rectangle around it that follows the axes of the map.
    pub fn around(&self) -> Slab {
        let ([west, east], [north, south]) = (self.extent(DVec2::X), self.extent(DVec2::Y));
        Slab { center: DVec2::new(west + east, north + south) / 2.0, ahead: DVec2::NEG_Y, half: DVec2::new(east - west, south - north) / 2.0 }
    }

    /// Whether it has ground in common with a rectangle.
    pub fn touches(&self, slab: &Slab) -> bool {
        let corners = slab.corners();
        // Either a side of the area or one of the rectangle separates them, if they are apart.
        let beside = self.sides().filter(|(a, b, _)| a.distance(*b) > 1e-6).any(|(a, b, _)| corners.iter().all(|p| (b - a).perp_dot(*p - a) <= 0.0));
        let beyond = [(slab.ahead, slab.half.y), (slab.ahead.perp(), slab.half.x)].into_iter().any(|(axis, half)| {
            let ([low, high], middle) = (self.extent(axis), slab.center.dot(axis));
            low >= middle + half || high <= middle - half
        });
        !beside && !beyond
    }

    /// Extent along a direction.
    pub fn extent(&self, axis: DVec2) -> [f64; 2] {
        self.corners().map(|p| p.dot(axis)).fold([f64::INFINITY, f64::NEG_INFINITY], |[low, high], x| [low.min(x), high.max(x)])
    }

    /// Part to the right of a line, whose new side has an inset.
    pub fn right_of(&self, at: DVec2, along: DVec2, inset: f64) -> Convex {
        let depth = |p: DVec2| along.perp_dot(p - at);
        let mut out: Vec<Side> = vec![];
        for (a, b, own) in self.sides() {
            let (from, to) = (depth(a), depth(b));
            if from >= 0.0 {
                out.push(Side { from: a, inset: own });
            }
            if (from >= 0.0) != (to >= 0.0) {
                let cut = a.lerp(b, from / (from - to));
                // The new side begins where the area is left, and ends where it is entered again.
                out.push(Side { from: cut, inset: if from >= 0.0 { inset } else { own } });
            }
        }
        out.dedup_by(|b, a| {
            let same = a.from.distance_squared(b.from) < 1e-6;
            if same {
                a.inset = b.inset;
            }
            same
        });
        Convex(out)
    }

    /// Part inside of a square around the center of the map, given by half of its side.
    pub fn within(self, half: f64) -> Convex {
        if self.corners().all(|p| p.abs().max_element() <= half) {
            return self;
        }
        [DVec2::X, DVec2::Y, DVec2::NEG_X, DVec2::NEG_Y].into_iter().fold(self, |part, along| part.right_of(-along.perp() * half, along, 0.0))
    }

    /// Both parts beside a line.
    pub fn split(&self, at: DVec2, along: DVec2, inset: f64) -> [Convex; 2] {
        [self.right_of(at, along, inset), self.right_of(at, -along, inset)]
    }

    /// The area without the insets of its sides.
    pub fn inner(&self) -> Convex {
        let mut out = Convex(self.0.iter().map(|s| Side { inset: 0.0, ..*s }).collect());
        for (a, b, inset) in self.sides().filter(|(a, b, _)| a.distance(*b) > 1e-3) {
            let along = (b - a).normalize();
            out = out.right_of(a + along.perp() * inset, along, 0.0);
            if out.0.len() < 3 {
                break;
            }
        }
        out
    }

    pub fn is_empty(&self) -> bool {
        self.0.len() < 3 || self.area() < 1.0
    }
}

/// Convex parts of an area with any outline.
pub(crate) fn convex_parts(outline: &[DVec2]) -> Vec<Convex> {
    let area: f64 = (0..outline.len()).map(|i| outline[i].perp_dot(outline[(i + 1) % outline.len()])).sum();
    let mut corners = outline.to_vec();
    if area < 0.0 {
        corners.reverse();
    }
    let turn = |a: DVec2, b: DVec2, c: DVec2| (b - a).perp_dot(c - b);
    // Triangles are cut off one after the other, and each joins a part with which it stays convex.
    let mut parts: Vec<Vec<DVec2>> = vec![];
    while corners.len() >= 3 {
        let n = corners.len();
        let is_ear = |i: usize| {
            let (a, b, c) = (corners[(i + n - 1) % n], corners[i], corners[(i + 1) % n]);
            let inside = |p: DVec2| turn(a, b, p) > 1e-9 && turn(b, c, p) > 1e-9 && turn(c, a, p) > 1e-9;
            turn(a, b, c) > 0.0 && !corners.iter().any(|p| inside(*p))
        };
        // An outline that crosses itself may have no ear, and its rest is left out.
        let Some(i) = (0..n).find(|i| is_ear(*i)) else { break };
        let ear = [corners[(i + n - 1) % n], corners[i], corners[(i + 1) % n]];
        corners.remove(i);
        let joined = parts.iter_mut().any(|part| {
            let found = (0..part.len()).find_map(|k| (0..3).find(|e| part[k] == ear[(e + 1) % 3] && part[(k + 1) % part.len()] == ear[*e]).map(|e| (k, ear[(e + 2) % 3])));
            let Some((k, tip)) = found else { return false };
            let mut wider = part.clone();
            wider.insert(k + 1, tip);
            let m = wider.len();
            let fits = (0..m).all(|i| turn(wider[i], wider[(i + 1) % m], wider[(i + 2) % m]) >= -1e-9);
            if fits {
                *part = wider;
            }
            fits
        });
        if !joined {
            parts.push(ear.to_vec());
        }
    }
    parts.into_iter().map(|p| Convex(p.into_iter().map(|from| Side { from, inset: 0.0 }).collect())).collect()
}

/// Outlines around all ground within a distance of some points. Ground that is enclosed belongs to it.
pub(crate) fn outlines(points: &[DVec2], reach: f64) -> Vec<Vec<DVec2>> {
    /// Side of the squares that make up the ground.
    const SIDE: f64 = 8.0;
    let mut squares: BTreeSet<[i32; 2]> = BTreeSet::new();
    for p in points {
        let [low, high] = [*p - reach, *p + reach].map(|p| (p / SIDE).floor().as_ivec2());
        let near = (low.x..=high.x).flat_map(|x| (low.y..=high.y).map(move |y| [x, y]));
        squares.extend(near.filter(|[x, y]| ((DVec2::new(*x as f64, *y as f64) + 0.5) * SIDE).distance(*p) < reach));
    }
    // Sides of the squares without a neighbour, from corner to corner with the ground on the same hand.
    let mut sides: BTreeMap<[i32; 2], Vec<[i32; 2]>> = BTreeMap::new();
    for [x, y] in squares.iter().copied() {
        let corners = [[x, y], [x + 1, y], [x + 1, y + 1], [x, y + 1]];
        for (i, beyond) in [[x, y - 1], [x + 1, y], [x, y + 1], [x - 1, y]].into_iter().enumerate() {
            if !squares.contains(&beyond) {
                sides.entry(corners[i]).or_default().push(corners[(i + 1) % 4]);
            }
        }
    }
    let mut out = vec![];
    while let Some(start) = sides.keys().next().copied() {
        let (mut at, mut ahead, mut middles) = (start, [0, 0], vec![]);
        while let Some(ends) = sides.get_mut(&at) {
            // Where two squares touch at a corner, the outline stays at the same square.
            let own = ends.iter().position(|e| [e[0] - at[0], e[1] - at[1]] == [-ahead[1], ahead[0]]).unwrap_or(0);
            let end = ends.swap_remove(own);
            if ends.is_empty() {
                sides.remove(&at);
            }
            middles.push(DVec2::new((at[0] + end[0]) as f64, (at[1] + end[1]) as f64) * SIDE / 2.0);
            ahead = [end[0] - at[0], end[1] - at[1]];
            at = end;
            if at == start {
                break;
            }
        }
        let area: f64 = (0..middles.len()).map(|i| middles[i].perp_dot(middles[(i + 1) % middles.len()])).sum();
        if area > 0.0 {
            middles.push(middles[0]);
            let mut outline = simplify(&middles, SIDE / 2.0);
            outline.pop();
            out.push(outline);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::noise::Dice;

    #[test]
    fn outlines_enclose_groups_of_points() {
        let ring: Vec<DVec2> = (0..24).map(|i| DVec2::from_angle(i as f64 / 24.0 * std::f64::consts::TAU) * 100.0).collect();
        let far = DVec2::new(400.0, -50.0);
        let all = outlines(&[ring.clone(), vec![far]].concat(), 25.0);
        assert_eq!(all.len(), 2, "{all:?}");
        let areas: Vec<Vec<Convex>> = all.iter().map(|o| convex_parts(o)).collect();
        let contains = |i: usize, p: DVec2| areas[i].iter().any(|part| part.contains(p));
        // The middle of the ring belongs to it.
        assert!(ring.iter().chain([&DVec2::ZERO]).all(|p| contains(0, *p)) && contains(1, far));
        assert!(!contains(0, DVec2::new(140.0, 0.0)) && !contains(1, DVec2::new(360.0, -50.0)));
        assert!(all.iter().all(|o| (4..60).contains(&o.len())));
        assert!(outlines(&[], 25.0).is_empty());
    }

    fn polygon(points: &[[f64; 2]]) -> Vec<DVec2> {
        points.iter().map(|p| DVec2::from(*p)).collect()
    }

    #[test]
    fn rectangles_touch_where_they_have_a_point_in_common() {
        let mut dice = Dice::new(3);
        let mut slab = || {
            let mut roll = |low: f32, high: f32| dice.between(low, high) as f64;
            Slab { center: DVec2::new(roll(-20.0, 20.0), roll(-20.0, 20.0)), ahead: DVec2::from_angle(roll(0.0, 6.0)), half: DVec2::new(roll(1.0, 6.0), roll(1.0, 9.0)) }
        };
        let contains = |s: &Slab, p: DVec2| (p - s.center).dot(s.ahead).abs() <= s.half.y && (p - s.center).dot(s.ahead.perp()).abs() <= s.half.x;
        let mut touching = 0;
        for _ in 0..400 {
            let (a, b) = (slab(), slab());
            let common = (-20..=20).flat_map(|i| (-20..=20).map(move |k| [i, k])).any(|[i, k]| contains(&b, a.at(a.half.x * i as f64 / 20.0, a.half.y * k as f64 / 20.0)));
            // Corners that touch by less than the steps of this search are left open.
            assert!(!common || a.touches(&b));
            assert!(common || !a.grown(-0.7).touches(&b.grown(-0.7)));
            let mut taken = Taken::default();
            let number = taken.add(a);
            assert_eq!(taken.is_free(&b, None), !a.touches(&b));
            assert!(taken.is_free(&b, Some(number)));
            touching += common as usize;
        }
        assert!((60..300).contains(&touching));
    }

    #[test]
    fn areas_with_any_outline_are_divided_without_loss() {
        let outline = polygon(&[[0.0, 0.0], [10.0, 0.0], [10.0, 4.0], [4.0, 4.0], [4.0, 10.0], [12.0, 10.0], [12.0, 14.0], [0.0, 14.0]]);
        for outline in [outline.clone(), outline.into_iter().rev().collect()] {
            let parts = convex_parts(&outline);
            assert!(parts.len() <= 4 && (parts.iter().map(Convex::area).sum::<f64>() - (40.0 + 24.0 + 48.0)).abs() < 1e-9, "{parts:?}");
            assert!(parts.iter().any(|p| p.contains(DVec2::new(2.0, 7.0))) && !parts.iter().any(|p| p.contains(DVec2::new(7.0, 7.0))));
        }
    }

    #[test]
    fn cuts_keep_the_sides_and_their_insets() {
        let square = Convex(polygon(&[[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]]).into_iter().map(|from| Side { from, inset: 1.0 }).collect());
        let [a, b] = square.split(DVec2::new(3.0, 0.0), DVec2::Y, 2.0);
        assert_eq!((a.area(), b.area()), (30.0, 70.0));
        // Three sides keep their inset of 1, and the new one has 2.
        assert!(a.inner().area() < 1e-9 && (b.inner().area() - 4.0 * 8.0).abs() < 1e-9);
        assert_eq!(b.center(), DVec2::new(6.5, 5.0));
        assert!(square.right_of(DVec2::new(-1.0, 0.0), DVec2::Y, 0.0).is_empty());
    }

    #[test]
    fn areas_end_at_the_edge_of_the_map() {
        let area = |points: &[[f64; 2]]| Convex(polygon(points).into_iter().map(|from| Side { from, inset: 0.0 }).collect());
        let wide = area(&[[-900.0, -5.0], [900.0, -5.0], [900.0, 700.0], [-900.0, 700.0]]).within(10.0);
        assert!((wide.area() - 20.0 * 15.0).abs() < 1e-6 && wide.corners().all(|p| p.abs().max_element() <= 10.0 + 1e-9), "{wide:?}");
        assert_eq!(area(&[[0.0, 0.0], [9.0, 0.0], [0.0, 9.0]]).within(10.0).area(), 40.5);
        assert!(area(&[[20.0, 20.0], [30.0, 20.0], [20.0, 30.0]]).within(10.0).is_empty());
    }

    #[test]
    fn areas_touch_rectangles_that_reach_into_them() {
        let triangle = Convex(polygon(&[[0.0, 0.0], [10.0, 0.0], [0.0, 10.0]]).into_iter().map(|from| Side { from, inset: 0.0 }).collect());
        let slab = |x: f64, y: f64, turn: f64| Slab { center: DVec2::new(x, y), ahead: DVec2::from_angle(turn), half: DVec2::new(1.0, 2.0) };
        assert!(triangle.touches(&slab(3.0, 3.0, 0.4)) && triangle.touches(&slab(-0.5, 5.0, 1.0)) && triangle.touches(&slab(5.5, 5.5, 0.0)));
        assert!(!triangle.touches(&slab(8.0, 8.0, 0.0)) && !triangle.touches(&slab(-2.5, 5.0, 0.0)) && !triangle.touches(&slab(7.2, 7.2, -std::f64::consts::FRAC_PI_4)));
        let mut taken = Taken::default();
        taken.add(slab(3.0, 3.0, 0.4));
        assert!(!taken.leaves(&triangle) && taken.leaves(&triangle.right_of(DVec2::new(6.0, 0.0), DVec2::NEG_Y, 0.0)));
    }
}
