//! What the pilot sees of the instruments in a cockpit: the parts that cover them, and free places for others.

use crate::glb::{self, Outline};
use crate::instrument::{Face, Instrument};
use crate::problem::Item;
use crate::{Model, Vec3};
use std::collections::BTreeMap;

/// Distance in metres before an instrument within which a surface does not cover it.
const TOUCHING: f64 = 0.001;
/// Places on a face that have to be visible, as shares of the way from its middle to its edges. The rim of a recess may cover a little of what lies in it.
const EDGE: f64 = 0.85;
/// Distance between two tested places of a panel, room beside other instruments, and shortest side of a free place.
const STEP: f64 = 0.01;
const GAP: f64 = 0.004;
const LEAST: f64 = 0.05;
/// Width of the area around the instruments of a panel in which free places are sought.
const AROUND: f64 = 0.12;
/// Distance up to which instruments belong to the same panel, and up to which the surface of the panel lies behind them.
const DEPTH: f64 = 0.03;
/// Most free places of one panel.
const MOST: usize = 6;

/// Surface that the pilot sees.
struct Wall {
    part: usize,
    corners: [Vec3; 3],
}

/// A cockpit at rest, seen from the mount "eye".
pub struct Cockpit<'a> {
    model: &'a Model,
    outline: &'a Outline,
    eye: Vec3,
    walls: Vec<Wall>,
}

/// Share of a line at which it goes through a triangle.
fn crossing(from: Vec3, line: Vec3, [a, b, c]: [Vec3; 3]) -> Option<f64> {
    let (p, q) = (b - a, c - a);
    let across = line.cross(q);
    let scale = p.dot(across);
    if scale.abs() < 1e-15 {
        return None;
    }
    let offset = from - a;
    let u = offset.dot(across) / scale;
    let turned = offset.cross(p);
    let v = line.dot(turned) / scale;
    (u >= 0.0 && v >= 0.0 && u + v <= 1.0).then(|| q.dot(turned) / scale)
}

/// Nearest crossing of a line with walls between two shares of it.
fn nearest(walls: &[Wall], from: Vec3, line: Vec3, [low, high]: [f64; 2]) -> Option<(&Wall, f64)> {
    let all = walls.iter().filter_map(|w| Some((w, crossing(from, line, w.corners).filter(|t| *t > low && *t < high)?)));
    all.min_by(|a, b| a.1.total_cmp(&b.1))
}

/// Places on a face with their names: the middle, the edges and the corners.
fn places(face: &Face) -> [(&'static str, Vec3); 9] {
    let all = [("middle", 0, 0), ("upper left corner", -1, 1), ("upper edge", 0, 1), ("upper right corner", 1, 1), ("left edge", -1, 0), ("right edge", 1, 0), ("lower left corner", -1, -1), ("lower edge", 0, -1), ("lower right corner", 1, -1)];
    all.map(|(name, x, y)| {
        let (name, reach) = match (face.round, x * y != 0) {
            (true, true) => (name.trim_end_matches(" corner"), EDGE * std::f64::consts::FRAC_1_SQRT_2),
            _ => (name, EDGE),
        };
        (name, face.at + (face.right * face.half[0] * x as f64 + face.up * face.half[1] * y as f64) * reach)
    })
}

/// Surfaces of a model that someone sees from its seat.
fn walls(model: &Model, outline: &Outline, faces: &[glb::Face], eye: Vec3) -> impl Iterator<Item = Wall> {
    // A hidden part hides everything that it carries.
    let hidden: Vec<bool> = (0..outline.parts.len()).map(|p| outline.chain(p).any(|i| [&model.hidden, &model.hidden_from_cockpit].into_iter().flatten().any(|h| *h == outline.parts[i].name))).collect();
    let front = move |[a, b, c]: [Vec3; 3]| (b - a).cross(c - a).dot(eye - a) > 0.0;
    faces.iter().filter(move |f| !f.clear && !hidden[f.part] && (f.both || front(f.corners))).map(|f| Wall { part: f.part, corners: f.corners })
}

/// Angle in degrees below the direction straight ahead down to which the pilot sees past the glare shield and the nose. In a descent, a runway is visible while it lies above this angle.
pub fn view_down(model: &Model, outline: &Outline, faces: &[glb::Face]) -> Option<f64> {
    let eye = model.mounts.get("eye")?.at;
    let middle: Vec<Wall> = walls(model, outline, faces, eye).filter(|w| w.corners.iter().any(|c| c.x <= eye.x) && w.corners.iter().any(|c| c.x >= eye.x)).collect();
    let covered = |tenth: &i32| {
        let (sin, cos) = (*tenth as f64 / 10.0).to_radians().sin_cos();
        nearest(&middle, eye, Vec3::new(0.0, -sin, -cos), [1e-6, f64::MAX]).is_some()
    };
    Some((0..900).find(covered).unwrap_or(900) as f64 / 10.0)
}

impl<'a> Cockpit<'a> {
    /// Cockpit of a model with a seat, whose surface has been read.
    pub fn new(model: &'a Model, outline: &'a Outline, faces: &[glb::Face]) -> Option<Cockpit<'a>> {
        let eye = model.mounts.get("eye")?.at;
        // Only what lies between the seat and the panels matters.
        let panels = model.instruments.values().flat_map(|i| places(&i.face())).map(|(_, at)| at).chain([eye]);
        let (low, high) = panels.fold((eye, eye), |(low, high), at| (low.min(at), high.max(at)));
        let (low, high) = (low - 2.0 * AROUND, high + 2.0 * AROUND);
        let near = |corners: &[Vec3; 3]| corners.iter().copied().reduce(Vec3::min).is_some_and(|a| a.cmple(high).all()) && corners.iter().copied().reduce(Vec3::max).is_some_and(|b| b.cmpge(low).all());
        Some(Cockpit { model, outline, eye, walls: walls(model, outline, faces, eye).filter(|w| near(&w.corners)).collect() })
    }

    /// Wall before a place, as the pilot sees it, and the point on it.
    fn cover(&self, place: Vec3) -> Option<(&Wall, Vec3)> {
        let line = place - self.eye;
        nearest(&self.walls, self.eye, line, [1e-6, 1.0 - TOUCHING / line.length()]).map(|(wall, t)| (wall, self.eye + line * t))
    }

    fn faces_eye(&self, face: &Face) -> bool {
        (self.eye - face.at).dot(face.normal) > 0.0
    }

    /// Finds instruments of which the pilot does not see everything. Those that look away from the seat are left out. Of the entries that decide about an instrument, `cause` chooses the one to blame.
    pub(crate) fn check(&self, cause: &dyn Fn(&[Item]) -> Item) -> Vec<(Item, String)> {
        let mut found = vec![];
        for (name, instrument) in &self.model.instruments {
            let face = instrument.face();
            if !self.faces_eye(&face) {
                continue;
            }
            let mut covers: BTreeMap<usize, Vec<(&str, Vec3)>> = BTreeMap::new();
            for (place, at) in places(&face) {
                if let Some((wall, at)) = self.cover(at) {
                    covers.entry(wall.part).or_default().push((place, at));
                }
            }
            // The part that covers the most is the likely cause.
            let Some((part, covered)) = covers.iter().max_by_key(|(_, c)| c.len()) else { continue };
            let what = match covered.iter().map(|(place, _)| *place).collect::<Vec<_>>().as_slice() {
                all if all.len() == 9 => "all of it".to_string(),
                [one] => format!("its {one}"),
                [first @ .., last] => format!("its {} and {last}", first.join(", ")),
                [] => continue,
            };
            let [x, y, z] = covered[0].1.to_array();
            let own = Item::default().key("instruments").key(name);
            found.push((cause(&["at", "size", "facing"].map(|entry| own.key(entry))),format!("seen from the mount \"eye\", the part \"{}\" covers {what} at [{x:.3}, {y:.3}, {z:.3}]; move the instrument beside that place or nearer to the pilot", self.outline.parts[*part].name)));
        }
        found
    }

    /// Rectangles on the panels beside the instruments that the pilot sees completely, the largest of every panel first.
    pub fn free(&self) -> Vec<Face> {
        let taken: Vec<Face> = self.model.instruments.values().filter(|i| !matches!(i, Instrument::HeadUp(_)) && i.part().is_none()).map(|i| i.face()).filter(|f| self.faces_eye(f)).collect();
        let mut panels: Vec<(Face, Vec<Face>)> = vec![];
        for face in &taken {
            match panels.iter_mut().find(|(p, _)| p.normal.dot(face.normal) > 0.9999 && (face.at - p.at).dot(p.normal).abs() < DEPTH) {
                Some((_, members)) => members.push(*face),
                None => panels.push((*face, vec![*face])),
            }
        }
        panels.iter().flat_map(|(panel, members)| self.free_on(panel, members, &taken)).collect()
    }

    fn free_on(&self, panel: &Face, members: &[Face], taken: &[Face]) -> Vec<Face> {
        let flat = |at: Vec3| [(at - panel.at).dot(panel.right), (at - panel.at).dot(panel.up)];
        let (mut low, mut high) = ([f64::MAX; 2], [f64::MIN; 2]);
        for (axis, member) in (0..2).flat_map(|axis| members.iter().map(move |m| (axis, m))) {
            let middle = flat(member.at)[axis];
            low[axis] = low[axis].min(middle - member.half[axis] - AROUND);
            high[axis] = high[axis].max(middle + member.half[axis] + AROUND);
        }
        let place = |x: f64, y: f64| panel.at + panel.right * x + panel.up * y;
        let beside = |at: Vec3| {
            taken.iter().all(|f| {
                let way = at - f.at;
                let [x, y] = [way.dot(f.right).abs(), way.dot(f.up).abs()];
                let outside = if f.round { x.hypot(y) > f.half[0] + GAP } else { x > f.half[0] + GAP || y > f.half[1] + GAP };
                outside || way.dot(f.normal).abs() > DEPTH
            })
        };
        let is_free = |at: Vec3| beside(at) && nearest(&self.walls, at, -panel.normal * DEPTH, [-0.1, 1.0]).is_some() && self.cover(at).is_none();
        let count = [0, 1].map(|i| ((high[i] - low[i]) / STEP) as usize + 1);
        let mut free: Vec<Vec<bool>> = (0..count[1]).map(|y| (0..count[0]).map(|x| is_free(place(low[0] + x as f64 * STEP, low[1] + y as f64 * STEP))).collect()).collect();
        let mut found = vec![];
        while let Some([x, y]) = largest(&free, (LEAST / STEP).round() as usize).filter(|_| found.len() < MOST) {
            free[y[0]..=y[1]].iter_mut().for_each(|row| row[x[0]..=x[1]].fill(false));
            let middle = |low: f64, [a, b]: [usize; 2]| low + (a + b) as f64 / 2.0 * STEP;
            let half = |[a, b]: [usize; 2]| (b - a) as f64 / 2.0 * STEP;
            let face = Face { at: place(middle(low[0], x), middle(low[1], y)), half: [half(x), half(y)], round: false, ..*panel };
            // A narrow part may lie between the tested places.
            if places(&face).iter().all(|(_, at)| self.cover(*at).is_none()) {
                found.push(face);
            }
        }
        found
    }
}

/// First and last column and row of the largest rectangle that is free everywhere and has at least a number of steps in both directions.
fn largest(free: &[Vec<bool>], least: usize) -> Option<[[usize; 2]; 2]> {
    let mut best: Option<(usize, [[usize; 2]; 2])> = None;
    let mut heights = vec![0; free.first().map_or(0, Vec::len)];
    for (y, row) in free.iter().enumerate() {
        heights.iter_mut().zip(row).for_each(|(h, free)| *h = if *free { *h + 1 } else { 0 });
        for first in 0..heights.len() {
            let mut lowest = usize::MAX;
            for (last, height) in heights.iter().enumerate().skip(first) {
                lowest = lowest.min(*height);
                if lowest <= least {
                    break;
                }
                let size = (last - first) * (lowest - 1);
                if last - first >= least && best.is_none_or(|(b, _)| size > b) {
                    best = Some((size, [[first, last], [y + 1 - lowest, y]]));
                }
            }
        }
    }
    best.map(|b| b.1)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A panel from -0.5 to 0.5 at the depth 4.0, and a bar of a part of its own nearer to the pilot, which hides what lies behind it.
    fn faces() -> (Outline, Vec<glb::Face>) {
        let part = |name: &str| glb::Part::named(name);
        let outline = Outline { parts: vec![part("body"), part("handle")], files: vec![] };
        let sheet = |part: usize, [left, right]: [f64; 2], [low, high]: [f64; 2], z: f64| {
            let corner = |x, y| Vec3::new(x, y, z);
            [[corner(left, low), corner(right, low), corner(right, high)], [corner(left, low), corner(right, high), corner(left, high)]].map(|corners| glb::Face { part, corners, color: [0.5; 3], clear: false, both: false })
        };
        let all = [sheet(0, [-0.5, 0.5], [2.5, 3.0], 4.0), sheet(1, [-0.21, -0.19], [2.4, 2.8], 4.1)].concat();
        (outline, all)
    }

    fn model(instruments: &str) -> Model {
        toml::from_str(&format!("file = 'a.glb'\nmounts.eye = {{ at = [0, 3.0, 5.0] }}\n[instruments]\n{instruments}")).unwrap()
    }

    fn first(items: &[Item]) -> Item {
        items[0].clone()
    }

    fn check(instruments: &str) -> Vec<String> {
        let (outline, faces) = faces();
        let model = model(instruments);
        Cockpit::new(&model, &outline, &faces).unwrap().check(&first).into_iter().map(|(item, message)| format!("{item}: {message}")).collect()
    }

    #[test]
    fn covered_instruments_are_reported_with_the_part_before_them() {
        let gauge = |x: f64, z: f64| check(&format!("a = {{ type = 'attitude', at = [{x}, 2.7, {z}], size = '0.1m' }}"));
        assert_eq!(gauge(0.2, 4.003), Vec::<String>::new());
        // The bar stands before the gauge, and nearer to the pilot than its own place on the panel.
        let [hidden] = &gauge(-0.22, 4.003)[..] else { panic!("{:?}", gauge(-0.22, 4.003)) };
        assert!(hidden.starts_with("instruments.a.at: seen from the mount \"eye\", the part \"handle\" covers its middle"), "{hidden}");
        let [sunk] = &gauge(0.2, 3.98)[..] else { panic!("{:?}", gauge(0.2, 3.98)) };
        assert!(sunk.contains("the part \"body\" covers all of it at [0.196, 2.706, 4.000]"), "{sunk}");
        assert_eq!(gauge(-0.22, 5.2), Vec::<String>::new(), "it looks away, which is another mistake");
        let screen = check("a = { type = 'screen', at = [0.45, 2.7, 4.003], size = ['0.1m', '0.1m'], pages = ['map'] }");
        assert_eq!(screen, Vec::<String>::new());
        let screen = check("a = { type = 'screen', at = [-0.27, 2.75, 4.003], size = ['0.1m', '0.1m'], pages = ['map'] }");
        assert!(screen.len() == 1 && screen[0].contains("covers its right edge and lower right corner at"), "{screen:?}");
    }

    #[test]
    fn glass_and_hidden_parts_cover_nothing() {
        let (outline, mut faces) = faces();
        let mut model = model("a = { type = 'attitude', at = [-0.22, 2.7, 4.003], size = '0.1m' }");
        let count = |model: &Model, faces: &[glb::Face]| Cockpit::new(model, &outline, faces).unwrap().check(&first).len();
        assert_eq!(count(&model, &faces), 1);
        model.hidden_from_cockpit = vec!["handle".into()];
        assert_eq!(count(&model, &faces), 0);
        model.hidden_from_cockpit.clear();
        faces[2..].iter_mut().for_each(|f| f.clear = true);
        assert_eq!(count(&model, &faces), 0);
        // Of a part without a back, the pilot sees nothing from behind.
        faces[2..].iter_mut().for_each(|f| (f.clear, f.corners) = (false, [f.corners[0], f.corners[2], f.corners[1]]));
        assert_eq!(count(&model, &faces), 0);
        faces[2..].iter_mut().for_each(|f| f.both = true);
        assert_eq!(count(&model, &faces), 1);
    }

    #[test]
    fn the_view_ends_at_the_highest_surface_ahead() {
        let (outline, mut faces) = faces();
        let mut model = model("");
        // The panel ends as high as the eye, one metre before it.
        assert_eq!(view_down(&model, &outline, &faces), Some(0.0));
        model.mounts.get_mut("eye").unwrap().at.y = 3.2;
        let seen = view_down(&model, &outline, &faces).unwrap();
        assert!((seen - 0.2f64.atan2(1.0).to_degrees()).abs() < 0.11, "{seen}");
        faces.iter_mut().for_each(|f| f.clear = true);
        assert_eq!(view_down(&model, &outline, &faces), Some(90.0));
    }

    #[test]
    fn free_places_can_be_used() {
        let (outline, faces) = faces();
        let own = "a = { type = 'attitude', at = [-0.05, 2.75, 4.003], size = '0.1m' }\nb = { type = 'screen', at = [0.2, 2.75, 4.003], size = ['0.16m', '0.16m'], pages = ['map'] }";
        let filled = model(own);
        let free = Cockpit::new(&filled, &outline, &faces).unwrap().free();
        assert!(free.len() > 2 && free.iter().all(|f| f.half.iter().all(|h| *h >= LEAST / 2.0 - 1e-9)), "{free:?}");
        // All of them together with the instruments that were there have no mistakes.
        let more: String = free.iter().enumerate().map(|(i, f)| format!("\nfree_{i} = {{ type = 'screen', at = {:?}, size = ['{}m', '{}m'], pages = ['map'] }}", f.at.to_array(), f.half[0] * 2.0, f.half[1] * 2.0)).collect();
        let all = format!("{own}{more}");
        assert_eq!(check(&all), Vec::<String>::new());
        assert_eq!(crate::instrument::mistakes(&model(&all), &first), vec![]);
        // The room to the right of the screen reaches to the end of the panel.
        assert!(free.iter().any(|f| f.at.x + f.half[0] > 0.38 && f.at.x + f.half[0] < 0.5));
    }

    #[test]
    fn the_largest_free_rectangle_is_found() {
        let rows = ["..####", "..####", "######", "###.##"];
        let free: Vec<Vec<bool>> = rows.iter().map(|r| r.bytes().map(|b| b == b'#').collect()).collect();
        assert_eq!(largest(&free, 1), Some([[2, 5], [0, 2]]));
        assert_eq!(largest(&free, 3), None);
    }
}
