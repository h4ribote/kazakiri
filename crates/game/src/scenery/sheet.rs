//! Shape of the land in a square. The levels below 0 divide the triangles of level 0, so that all of them show the same outlines. The edges of roads and fields cut the triangles of every level, and those below 0 are divided further where they would miss the ground.

use super::cuts::Web;
use super::paint::{Canvas, pixel};
use super::tiles::Square;
use bevy::platform::collections::{HashMap, HashSet};
use kazakiri_sim::glam::{DVec2, DVec3};
use kazakiri_terrain::Terrain;
use kazakiri_terrain::noise::{Dice, noise};

/// Cells per side of a square.
const CELLS: usize = 32;
/// Cells of level 0 per side of a square of the finest level.
const FINEST_CELLS: usize = CELLS >> -Square::FINEST;
/// Error in metres at which an edge of the finest level is divided. Every coarser level allows four times as much, like the squares of its cells.
const TOLERANCE: f64 = 0.04;
/// Greatest distance by which painted ground may miss its exact shape to save triangles: in metres at the finest level, on which wheels stand, and in pixels at all others.
const SLACK: [f64; 2] = [0.015, 0.25];
/// Slope of the ground beyond which no vehicle comes close enough to notice an error.
const CLIMBABLE: f64 = 0.85;
/// Times that an edge may be divided because of its error.
const PASSES: usize = 3;

/// Triangle with its corners counterclockwise as seen from above.
#[derive(Clone, Copy)]
pub struct Facet {
    pub corners: [u32; 3],
    /// Brightness of the undivided triangle that it is part of.
    pub shade: f32,
    /// Index in `Sheet::middles` of the triangle that it was part of before lines cut it.
    pub whole: u32,
}

pub struct Sheet {
    /// World positions on the ground.
    pub points: Vec<DVec3>,
    pub facets: Vec<Facet>,
    /// Middles of the triangles before lines cut them. The parts of one of them share its color.
    pub middles: Vec<DVec3>,
}

/// Side of the cells in a square that are drawn with a color of their own.
pub fn patch(square: Square) -> f64 {
    square.parent(square.level.max(0)).side() / CELLS as f64
}

impl Sheet {
    /// Shape of a square with edges between everything that is painted on it. Painted ground of one color gets only as many triangles as its shape needs.
    pub fn new(terrain: &Terrain, square: Square, canvas: &Canvas) -> Sheet {
        let mut sheet = Sheet::patches(terrain, square);
        for _ in square.level..0 {
            sheet.divide(&mut HashMap::default(), |a, b| Some(middle(terrain, a, b)));
        }
        sheet.middles = sheet.facets.iter().map(|f| f.corners.map(|c| sheet.points[c as usize]).iter().sum::<DVec3>() / 3.0).collect();
        sheet.facets.iter_mut().enumerate().for_each(|(i, f)| f.whole = i as u32);
        let known = sheet.points.len();
        if !canvas.is_empty() {
            sheet.connected(square, |web| canvas.outlines().for_each(|l| web.cut(&l)));
        }
        // The coarser levels keep their shape, and the finer ones get exact points.
        if square.level <= 0 {
            sheet.points[known..].iter_mut().for_each(|p| p.y = terrain.ground(p.x, p.z));
        }
        if square.level < 0 {
            let tolerance = TOLERANCE * 4f64.powi(square.level - Square::FINEST);
            let mut known = HashMap::default();
            let mut passes = 0;
            while passes < PASSES && sheet.divide(&mut known, |a, b| bend(terrain, a, b, tolerance)) {
                passes += 1;
            }
        }
        if !canvas.is_empty() {
            let slack = if square.level == Square::FINEST { SLACK[0] } else { SLACK[1] * pixel(square.level) };
            // The strips of fields cross few triangles after the first step.
            sheet.connected(square, |web| {
                web.simplify(slack, |p, whole| canvas.sight(p, whole, false));
                canvas.strips().for_each(|l| web.cut(&l));
                web.simplify(slack / 3.0, |p, whole| canvas.sight(p, whole, true));
            });
        }
        sheet
    }

    /// Hands the triangles, which know their neighbours, to a function.
    fn connected(&mut self, square: Square, change: impl FnOnce(&mut Web)) {
        let mut web = Web::new(std::mem::take(&mut self.points), std::mem::take(&mut self.facets), square.corner(), square.corner() + square.side());
        change(&mut web);
        (self.points, self.facets) = web.finish();
    }

    /// Triangles of level 0 or above, or the part of them that lies in a finer square.
    fn patches(terrain: &Terrain, square: Square) -> Sheet {
        let whole = square.parent(square.level.max(0));
        let parts = 1 << (whole.level - square.level);
        let cells = CELLS / parts;
        let row = cells + 1;
        // First cell of this square in the undivided one.
        let first = |n: i32| n.rem_euclid(parts as i32) as usize * cells;
        let (west, north) = (first(square.x), first(square.z));
        let points: Vec<DVec3> = (0..row * row)
            .map(|n| {
                let (i, k) = (west + n % row, north + n / row);
                let (mut p, even) = (whole.point(i, k, CELLS), whole.corner() + DVec2::new(i as f64, k as f64) * patch(whole));
                // The borders of finer squares are straight as well.
                if whole.level == 0 {
                    p.x = if i % FINEST_CELLS == 0 { even.x } else { p.x };
                    p.y = if k % FINEST_CELLS == 0 { even.y } else { p.y };
                }
                DVec3::new(p.x, terrain.ground(p.x, p.y), p.y)
            })
            .collect();
        let mut facets = Vec::with_capacity(2 * cells * cells);
        for (i, k) in (0..cells).flat_map(|i| (0..cells).map(move |k| (i, k))) {
            let [a, b, c, d] = [(i, k), (i, k + 1), (i + 1, k + 1), (i + 1, k)].map(|(i, k)| k * row + i);
            let fall = |a: usize, b: usize| (points[a].y - points[b].y).abs();
            // Cells are divided along the smaller difference in height, so that ridges and coasts have no teeth.
            let pair = if fall(a, c) <= fall(b, d) { [[a, b, c], [a, c, d]] } else { [[a, b, d], [b, c, d]] };
            let cell = |square: i32, n: usize| square as i64 * CELLS as i64 + n as i64;
            let mut dice = Dice::at(cell(whole.x, west + i), cell(whole.z, north + k), 1 + whole.level as u64);
            facets.extend(pair.map(|corners| Facet { corners: corners.map(|n| n as u32), shade: dice.between(0.93, 1.07), whole: 0 }));
        }
        Sheet { points, facets, middles: vec![] }
    }

    /// Divides every edge for which the function returns a point, and returns whether there was any. The function sees the ends of an edge in the same order from both sides, so that neighbouring triangles and squares agree. Edges that are already known with their middle or without one are not asked for again.
    fn divide(&mut self, known: &mut HashMap<[u32; 2], Option<u32>>, split: impl Fn(DVec3, DVec3) -> Option<DVec3>) -> bool {
        let points = &mut self.points;
        let before = points.len();
        let mut between = |a: u32, b: u32| {
            *known.entry([a.min(b), a.max(b)]).or_insert_with(|| {
                let (p, q) = (points[a as usize], points[b as usize]);
                let ends = if (p.x, p.z) < (q.x, q.z) { (p, q) } else { (q, p) };
                split(ends.0, ends.1).map(|middle| {
                    points.push(middle);
                    points.len() as u32 - 1
                })
            })
        };
        let mut parts = Vec::with_capacity(self.facets.len() * 4);
        for Facet { corners, shade, whole } in self.facets.drain(..) {
            let middles = [0, 1, 2].map(|i| between(corners[i], corners[(i + 1) % 3]));
            // The corners are turned so that the divided edges come first, and after a pair of them the undivided one.
            let turn = match middles {
                [None, Some(_), _] => 1,
                [_, None, Some(_)] => 2,
                _ => 0,
            };
            let ([a, b, c], [ab, bc, ca]) = ([0, 1, 2].map(|i| corners[(i + turn) % 3]), [0, 1, 2].map(|i| middles[(i + turn) % 3]));
            let mut add = |corners: [u32; 3]| parts.push(Facet { corners, shade, whole });
            match (ab, bc, ca) {
                (Some(ab), Some(bc), Some(ca)) => [[a, ab, ca], [ab, b, bc], [ca, bc, c], [ab, bc, ca]].into_iter().for_each(add),
                (Some(ab), Some(bc), None) => [[ab, b, bc], [a, ab, bc], [a, bc, c]].into_iter().for_each(add),
                (Some(ab), ..) => [[ab, b, c], [a, ab, c]].into_iter().for_each(add),
                _ => add([a, b, c]),
            }
        }
        self.facets = parts;
        self.points.len() > before
    }

    /// Edges at the border of the square with the index of the facet that they belong to. The square lies on their left as seen from above.
    pub fn border(&self) -> Vec<([u32; 2], usize)> {
        let edges = || self.facets.iter().enumerate().flat_map(|(n, f)| [0, 1, 2].map(|i| ([f.corners[i], f.corners[(i + 1) % 3]], n)));
        let all: HashSet<[u32; 2]> = edges().map(|(e, _)| e).collect();
        edges().filter(|([a, b], _)| !all.contains(&[*b, *a])).collect()
    }
}

/// Point on the ground about halfway along an edge, moved at random to hide the even division.
fn middle(terrain: &Terrain, a: DVec3, b: DVec3) -> DVec3 {
    let at = DVec2::new(a.x + b.x, a.z + b.z) * 0.71;
    on_ground(terrain, a, b, 0.5 + (noise(at) - 0.5) * 0.3)
}

/// Point on the ground above or below an edge. A coordinate that both ends share stays exactly the same.
fn on_ground(terrain: &Terrain, a: DVec3, b: DVec3, along: f64) -> DVec3 {
    let p = a + (b - a) * along;
    p.with_y(terrain.ground(p.x, p.z))
}

/// Point on the ground at which an edge misses it most, if a vehicle could notice that. On a ridge this is the point where the edge crosses it.
fn bend(terrain: &Terrain, a: DVec3, b: DVec3, tolerance: f64) -> Option<DVec3> {
    if a.y.max(b.y) < 0.0 {
        return None;
    }
    let error = |along: f64| {
        let p = a.lerp(b, along);
        (terrain.ground(p.x, p.z) - p.y).abs()
    };
    // The banks of roads pass below an edge on one half and above it on the other one, so that the middle alone tells nothing.
    let looks = [0.25, 0.5, 0.75].map(|along| (along, error(along)));
    let (nearest, most) = looks.into_iter().fold((0.0, 0.0), |a, b| if b.1 > a.1 { b } else { a });
    // Between two straight slopes the error at one of these places is at least three quarters of the greatest one.
    if most < tolerance * 0.75 || !(climbable(terrain, a) || climbable(terrain, b)) {
        return None;
    }
    let (along, greatest) = highest(error, f64::max(nearest - 0.25, 0.02), f64::min(nearest + 0.25, 0.98));
    (greatest > tolerance).then(|| on_ground(terrain, a, b, along))
}

/// Place and value of the single peak of a function between two places, found by golden sections.
fn highest(f: impl Fn(f64) -> f64, mut low: f64, mut high: f64) -> (f64, f64) {
    const RATIO: f64 = 0.618_033_988_749_895;
    let (mut a, mut b) = (high - (high - low) * RATIO, low + (high - low) * RATIO);
    let (mut fa, mut fb) = (f(a), f(b));
    while high - low > 0.02 {
        if fa > fb {
            (high, b, fb) = (b, a, fa);
            a = high - (high - low) * RATIO;
            fa = f(a);
        } else {
            (low, a, fa) = (a, b, fb);
            b = low + (high - low) * RATIO;
            fb = f(b);
        }
    }
    if fa > fb { (a, fa) } else { (b, fb) }
}

fn climbable(terrain: &Terrain, p: DVec3) -> bool {
    const REACH: f64 = 0.5;
    let rise = |x: f64, z: f64| terrain.ground(p.x + x, p.z + z) - terrain.ground(p.x - x, p.z - z);
    rise(REACH, 0.0).hypot(rise(0.0, REACH)) < 2.0 * REACH * CLIMBABLE
}

#[cfg(test)]
mod tests {
    use super::super::paint::Paint;
    use super::*;

    fn map(id: &str) -> Terrain {
        let library = kazakiri_testing::library();
        Terrain::new(&library.maps[&id.into()], &library).unwrap()
    }

    fn archipelago() -> Terrain {
        map("test:archipelago")
    }

    /// Shape of a square on which nothing is painted.
    fn bare(t: &Terrain, square: Square) -> Sheet {
        Sheet::new(t, square, &Paint::new(&Terrain::sea(), square.level..=square.level).on(square))
    }

    /// Whether a vehicle can stand at a place: nowhere around it does the ground rise or fall by more than 35 degrees.
    fn accessible(t: &Terrain, p: DVec3) -> bool {
        let slope = |i: usize| {
            let q = DVec2::from_angle(i as f64 * std::f64::consts::FRAC_PI_4);
            (t.ground(p.x + q.x, p.z + q.y) - t.ground(p.x, p.z)).abs()
        };
        (0..8).all(|i| slope(i) < 0.7)
    }

    /// Repeatable squares of a level that contain dry land.
    fn land(t: &Terrain, level: i32, count: usize) -> Vec<Square> {
        let mut dice = Dice::new(5);
        let mut place = || DVec2::new(dice.between(-36_000.0, 36_000.0) as f64, dice.between(-36_000.0, 36_000.0) as f64);
        std::iter::from_fn(|| Some(place())).filter(|p| t.ground(p.x, p.y) > 0.0).map(|p| Square::at(level, p)).take(count).collect()
    }

    /// Horizontal extent of all triangles, which face up.
    fn area(sheet: &Sheet) -> f64 {
        let areas = sheet.facets.iter().map(|f| {
            let [a, b, c] = f.corners.map(|n| sheet.points[n as usize]);
            let area = (b - a).cross(c - a).y / 2.0;
            assert!(area > 0.0, "a triangle at {a} has an area of {area}: {} and {}", b - a, c - a);
            area
        });
        areas.sum()
    }

    /// Places on all roads of a map a few metres apart.
    fn on_roads(t: &Terrain) -> Vec<DVec2> {
        let pieces = t.layout().roads.iter().flat_map(|r| r.points.windows(2));
        pieces.flat_map(|w| (0..8).map(|i| w[0].at.lerp(w[1].at, i as f64 / 8.0))).map(|p| DVec2::new(p.x, p.z)).collect()
    }

    #[test]
    fn squares_of_a_level_fit_together() {
        let (natural, built) = (archipelago(), map("test:grounds"));
        let paint = Paint::new(&built, Square::FINEST..=0);
        let crossings = built.layout().crossings.iter().map(|c| Square::at(0, DVec2::new(c.at.x, c.at.z)));
        let roads = on_roads(&built).into_iter().step_by(101).map(|p| Square::at(0, p));
        for (t, whole) in land(&natural, 0, 6).into_iter().map(|s| (&natural, s)).chain(crossings.chain(roads).map(|s| (&built, s))) {
            for level in [-1, Square::FINEST] {
                let parts = 1 << -level;
                let squares = (0..parts).flat_map(|x| (0..parts).map(move |z| Square { level, x: whole.x * parts + x, z: whole.z * parts + z }));
                let sheets: Vec<Sheet> = squares.map(|s| if std::ptr::eq(t, &built) { Sheet::new(t, s, &paint.on(s)) } else { bare(t, s) }).collect();
                assert!((sheets.iter().map(area).sum::<f64>() - whole.side().powi(2)).abs() < 1.0);
                // Every edge between two squares belongs to both of them, with the same points.
                let bits = |p: DVec3| p.to_array().map(f64::to_bits);
                let edges: HashSet<[[u64; 3]; 2]> = sheets.iter().flat_map(|s| s.border().into_iter().map(|(e, _)| e.map(|n| bits(s.points[n as usize]))).collect::<Vec<_>>()).collect();
                let (low, high) = (whole.corner(), whole.corner() + whole.side());
                let outside = |[a, b]: &[[u64; 3]; 2]| {
                    let (a, b) = (a.map(f64::from_bits), b.map(f64::from_bits));
                    [0, 2].iter().zip([[low.x, high.x], [low.y, high.y]]).any(|(i, ends)| a[*i] == b[*i] && ends.contains(&a[*i]))
                };
                for e in &edges {
                    assert_eq!(outside(e), !edges.contains(&[e[1], e[0]]), "level {level}: {:?}", e.map(|p| p.map(f64::from_bits)));
                }
                assert!(edges.iter().filter(|e| !outside(e)).count() >= 2 * 2 * 32 * (parts as usize - 1) * parts as usize);
            }
        }
    }

    #[test]
    fn finer_squares_keep_the_outlines() {
        let t = archipelago();
        for whole in land(&t, 0, 20) {
            let (coarse, part) = (bare(&t, whole), Square::at(Square::FINEST, whole.corner() + 200.0));
            let fine = bare(&t, part);
            let points: HashSet<[u64; 3]> = fine.points.iter().map(|p| p.to_array().map(f64::to_bits)).collect();
            let inside = |p: &DVec3| Square::at(part.level, DVec2::new(p.x, p.z)) == part;
            let kept = coarse.points.iter().filter(|p| inside(p)).filter(|p| points.contains(&p.to_array().map(f64::to_bits))).count();
            assert_eq!(kept, 9 * 9 - 17, "points on the western and northern border and all inside belong to the square");
            assert!(fine.facets.iter().all(|f| coarse.facets.iter().any(|c| c.shade == f.shade)));
        }
    }

    /// Differences between the drawn ground and that on which vehicles stand, at the wanted places in some triangles of a sheet.
    fn errors<'a>(t: &'a Terrain, sheet: &'a Sheet, wanted: impl Fn(DVec3) -> bool + 'a) -> impl Iterator<Item = f64> + 'a {
        let places = sheet.facets.iter().step_by(3).flat_map(|f| {
            let [a, b, c] = f.corners.map(|n| sheet.points[n as usize]);
            [(a + b + c) / 3.0, (a + b) / 2.0, a * 0.2 + b * 0.2 + c * 0.6]
        });
        places.filter(move |p| wanted(*p)).map(|p| (p.y - t.ground(p.x, p.z)).abs())
    }

    #[test]
    fn wheels_touch_the_drawn_roads() {
        let t = map("test:grounds");
        let paint = Paint::new(&t, Square::FINEST..=0);
        let squares: HashSet<Square> = on_roads(&t).into_iter().map(|p| Square::at(Square::FINEST, p)).collect();
        assert!(squares.len() > 60);
        let (mut paved, mut beside) = (vec![], vec![]);
        for square in squares {
            let sheet = Sheet::new(&t, square, &paint.on(square));
            let on_road = |p: DVec3| t.layout().road_at(DVec2::new(p.x, p.z), 0.0).is_some();
            paved.extend(errors(&t, &sheet, on_road));
            beside.extend(errors(&t, &sheet, |p| !on_road(p) && accessible(&t, p)));
        }
        for errors in [&mut paved, &mut beside] {
            errors.sort_by(f64::total_cmp);
        }
        let at = |errors: &[f64], share: f64| errors[((errors.len() - 1) as f64 * share) as usize];
        assert!(paved.len() > 10_000 && beside.len() > 100_000);
        // Nothing hides a gap below a wheel on asphalt.
        assert!(at(&paved, 0.99) < 0.01 && at(&paved, 1.0) < 0.04, "on roads: 99 % {:.3} m, most {:.3} m", at(&paved, 0.99), at(&paved, 1.0));
        assert!(at(&beside, 0.99) < 0.035 && at(&beside, 1.0) < 0.08, "beside them: 99 % {:.3} m, most {:.3} m", at(&beside, 0.99), at(&beside, 1.0));
    }

    #[test]
    fn wheels_touch_the_drawn_ground() {
        let t = archipelago();
        let mut errors: Vec<f64> = vec![];
        for square in land(&t, Square::FINEST, 400) {
            errors.extend(self::errors(&t, &bare(&t, square), |p| t.ground(p.x, p.z) > 0.0 && accessible(&t, p)));
        }
        errors.sort_by(f64::total_cmp);
        let at = |share: f64| errors[((errors.len() - 1) as f64 * share) as usize];
        assert!(errors.len() > 100_000);
        // A road wheel has a radius of 0.35 m. A tenth of it disappears in the grass, and a fifth of it still looks like a wheel on soft ground.
        assert!(at(0.99) < 0.035 && at(1.0) < 0.07, "median {:.3} m, 99 % {:.3} m, most {:.3} m", at(0.5), at(0.99), at(1.0));
    }
}
