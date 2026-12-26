//! Round map around the player's unit with its heading at the top, and the ring that shows where radars look from.

use super::combat::paint;
use super::{AMBER, BLUE, DIM, Frame, GREEN, RED};
use crate::canvas::{Align, Canvas, LINE, turned};
use crate::combat::{known, target};
use crate::session::Session;
use crate::words::degrees;
use bevy::prelude::{Alpha, Color, Res, ResMut, Resource, Vec2};
use kazakiri_data::unit::Class;
use kazakiri_data::unit::component::RadarRole;
use kazakiri_sim::glam::{DVec2, DVec3};
use kazakiri_sim::picture::Threat;
use kazakiri_terrain::Terrain;

/// Selectable ranges in metres. The smallest one that shows the target and the objective is used.
const RANGES: [f64; 5] = [10_000.0, 20_000.0, 40_000.0, 80_000.0, 160_000.0];

/// Coastlines of the map as pairs of points in world coordinates.
#[derive(Resource, Default)]
pub struct Coast {
    all: Vec<[DVec2; 2]>,
    /// Those near the place of the last search, which is kept with its radius.
    near: Vec<[DVec2; 2]>,
    around: (DVec2, f64),
}

impl Coast {
    fn new(all: Vec<[DVec2; 2]>) -> Coast {
        Coast { all, ..Default::default() }
    }

    /// Lines of which a part can lie within a range. They are searched again only after some movement.
    fn within(&mut self, place: DVec2, range: f64) -> &[[DVec2; 2]] {
        let (middle, radius) = self.around;
        let spare = radius - range;
        if middle.distance(place) > spare || spare > range {
            self.around = (place, range * 1.3);
            let far = |p: DVec2| p.distance(place) > range * 1.3;
            self.near = self.all.iter().filter(|[a, b]| !far(*a) || !far(*b)).copied().collect();
        }
        &self.near
    }
}

pub fn survey(session: Res<Session>, mut coast: ResMut<Coast>) {
    *coast = Coast::new(coastline(&session.world.terrain, 180));
}

/// Border between land and sea on a square grid with the given number of cells per side.
fn coastline(terrain: &Terrain, cells: usize) -> Vec<[DVec2; 2]> {
    let step = terrain.half_size * 2.0 / cells as f64;
    if step <= 0.0 {
        return vec![];
    }
    let row = cells + 1;
    let place = |i: usize, k: usize| DVec2::new(i as f64, k as f64) * step - terrain.half_size;
    let heights: Vec<f64> = (0..row * row).map(|n| place(n % row, n / row)).map(|p| terrain.ground(p.x, p.y)).collect();
    let mut lines = vec![];
    for (i, k) in (0..cells).flat_map(|k| (0..cells).map(move |i| (i, k))) {
        let corners = [(i, k), (i + 1, k), (i + 1, k + 1), (i, k + 1)].map(|(i, k)| (place(i, k), heights[k * row + i]));
        let crossings: Vec<DVec2> = (0..4)
            .filter_map(|n| {
                let ((a, ha), (b, hb)) = (corners[n], corners[(n + 1) % 4]);
                ((ha > 0.0) != (hb > 0.0)).then(|| a.lerp(b, ha / (ha - hb)))
            })
            .collect();
        lines.extend_from_slice(crossings.as_chunks::<2>().0);
    }
    lines
}

fn range_for(farthest: f64) -> f64 {
    RANGES.into_iter().find(|r| *r * 0.95 >= farthest).unwrap_or(RANGES[4])
}

/// Position on the display relative to its middle, in shares of its radius.
fn plot(offset: DVec3, heading: f64, range: f64) -> Vec2 {
    let (sin, cos) = heading.to_radians().sin_cos();
    (DVec2::new(offset.x * cos + offset.z * sin, -offset.x * sin + offset.z * cos) / range).as_vec2()
}

/// Part of a line that lies within the circle of radius 1.
fn clip(a: Vec2, b: Vec2) -> Option<(Vec2, Vec2)> {
    let d = b - a;
    let (p, q) = (a.dot(d) / d.length_squared(), (a.length_squared() - 1.0) / d.length_squared());
    let root = p * p - q;
    if root <= 0.0 || !root.is_finite() {
        return None;
    }
    let (from, to) = ((-p - root.sqrt()).max(0.0), (-p + root.sqrt()).min(1.0));
    (from < to).then(|| (a + d * from, a + d * to))
}

/// Room for the names of radars between the ring and the edges of the canvas.
const BORDER: Vec2 = Vec2::new(98.0, 46.0);

pub fn draw(canvas: &mut Canvas, frame: &Frame, coast: &mut Coast) {
    let radius = if frame.show.large_map { canvas.size.y * 0.26 } else { 104.0 };
    let middle = canvas.size - radius - BORDER;
    canvas.reserve(middle - radius - 10.0, middle + radius + 10.0);
    let now = frame.session.time();
    let heading = degrees(frame.unit.forward());
    let own = frame.position;
    let flat = |p: DVec3| (p - own).with_y(0.0);

    let chosen = target(frame.session, frame.unit).map(|c| (c.id, c.at(now)));
    let farthest = chosen.iter().map(|c| c.1).chain(frame.goal.iter().map(|g| g.at)).map(|p| flat(p).length()).fold(0.0, f64::max);
    let range = if farthest > 0.0 { range_for(farthest) } else { RANGES[2] };
    let at = |p: DVec3| plot(flat(p), heading, range);

    canvas.disc(middle, radius, Color::srgba(0.01, 0.06, 0.07, 0.62));
    let origin = DVec2::new(own.x, own.z);
    for line in coast.within(origin, range) {
        let [a, b] = line.map(|p| at(DVec3::new(p.x, 0.0, p.y)));
        if let Some((a, b)) = clip(a, b) {
            canvas.line(middle + a * radius, middle + b * radius, 1.0, Color::srgba(0.62, 0.74, 0.58, 0.75));
        }
    }
    canvas.circle(middle, radius, 1.4, DIM);
    canvas.circle(middle, radius / 2.0, 1.0, DIM.with_alpha(0.3));
    let north = turned(-heading.to_radians() as f32);
    canvas.line(middle + north * (radius - 8.0), middle + north * radius, 2.0, GREEN);
    canvas.text(middle + north * (radius - 18.0) - Vec2::Y * 8.0, Align::Center, 13.0, GREEN, frame.words.north);
    // The range stands at the lower end, or at the upper one while north is there.
    let place = if north.y > 0.75 { 7.0 - radius } else { radius - 23.0 };
    canvas.text(middle + Vec2::Y * place, Align::Center, 13.0, DIM, format!("{:.0} km", range / 1000.0));

    if let Some(goal) = &frame.goal {
        diamond(canvas, middle + at(goal.at).clamp_length_max(1.0) * radius, 6.0, AMBER);
    }
    for c in known(frame.session, frame.unit) {
        let place = at(c.at(now));
        let selected = chosen.is_some_and(|t| t.0 == c.id);
        if place.length() > 1.0 && !selected {
            continue;
        }
        let p = middle + place.clamp_length_max(1.0) * radius;
        let color = paint(c, now);
        let course = plot(c.velocity.with_y(0.0), heading, 1.0);
        symbol(canvas, p, course, c.class, color);
        if selected {
            canvas.circle(p, 10.0, 1.6, color);
        }
    }
    for m in frame.session.world.units().iter().filter(|u| u.alive() && u.class() == Class::Missile && u.side == frame.unit.side) {
        let place = at(m.position);
        if place.length() <= 1.0 {
            symbol(canvas, middle + place * radius, plot(m.velocity.with_y(0.0), heading, 1.0), Class::Missile, BLUE);
        }
    }
    canvas.path(&[Vec2::new(-5.0, 6.0), Vec2::new(0.0, -7.0), Vec2::new(5.0, 6.0)].map(|d| middle + d), 1.8, GREEN);
    ring(canvas, frame, middle, radius, heading);
}

fn diamond(canvas: &mut Canvas, at: Vec2, r: f32, color: Color) {
    canvas.path(&[at - Vec2::Y * r, at + Vec2::X * r, at + Vec2::Y * r, at - Vec2::X * r, at - Vec2::Y * r], 1.8, color);
}

/// Shape for the class of a contact, with a line that points along its course.
fn symbol(canvas: &mut Canvas, at: Vec2, course: Vec2, class: Class, color: Color) {
    let along = course.normalize_or_zero();
    let r = 4.5;
    match class {
        Class::Aircraft => canvas.fill(&[Vec2::new(-r, r), Vec2::new(0.0, -r), Vec2::new(r, r)].map(|d| at + d), color),
        Class::Missile => canvas.line(at - along * 2.0, at + along * 7.0, 2.2, color),
        Class::Decoy => canvas.line(at - Vec2::X * 2.0, at + Vec2::X * 2.0, 2.0, color.with_alpha(0.4)),
        Class::Ship | Class::Vehicle | Class::Structure => canvas.fill(&[Vec2::new(-r, -r), Vec2::new(r, -r), Vec2::new(r, r), Vec2::new(-r, r)].map(|d| at + d), color),
    }
    if class != Class::Missile && course.length() > 1.0 {
        canvas.line(at + along * r, at + along * 14.0, 1.4, color);
    }
}

/// Angle between two directions in degrees, up to 180.
fn apart(a: f64, b: f64) -> f64 {
    ((a - b + 180.0).rem_euclid(360.0) - 180.0).abs()
}

/// Directions relative to the nose in degrees for each kind of radar, with nearly equal ones merged.
fn bearings(threats: &[Threat], heading: f64) -> Vec<(RadarRole, f64)> {
    let mut found: Vec<(RadarRole, f64)> = vec![];
    for t in threats {
        let angle = (degrees(t.direction) - heading).rem_euclid(360.0);
        if !found.iter().any(|(role, a)| *role == t.role && apart(*a, angle) < 7.0) {
            found.push((t.role, angle));
        }
    }
    // The most dangerous ones are drawn last and lie on top.
    found.sort_by_key(|f| f.0);
    found
}

/// Size of the names of radars.
const NAME: f32 = 12.0;

/// Place of a name outside of the ring, which grows away from it.
fn outward(middle: Vec2, distance: f32, out: Vec2) -> (Vec2, Align) {
    let align = match out.x {
        x if x > 0.35 => Align::Left,
        x if x < -0.35 => Align::Right,
        _ => Align::Center,
    };
    // At the sides the name begins close to the ring, and above and below it half its height is in the way.
    let gap = if align == Align::Center { distance } else { distance - 10.0 * out.x.abs() };
    (middle + out * gap - Vec2::Y * NAME * LINE / 2.0, align)
}

fn ring(canvas: &mut Canvas, frame: &Frame, middle: Vec2, radius: f32, heading: f64) {
    let r = radius + 7.0;
    let marks = bearings(&frame.session.world.threats(frame.unit.id), heading);
    for (i, &(role, degrees)) in marks.iter().enumerate() {
        let angle = degrees.to_radians() as f32;
        let (out, side) = (turned(angle), turned(angle).perp());
        // Of several marks side by side only the most dangerous one has a name.
        let named = !marks[i + 1..].iter().any(|(_, other)| apart(*other, degrees) < 28.0);
        let label = |canvas: &mut Canvas, distance: f32, color: Color| {
            if named {
                let (at, align) = outward(middle, distance, out);
                canvas.text(at, align, NAME, color, frame.words.radar(role));
            }
        };
        match role {
            RadarRole::Search => {
                canvas.arc(middle, r, angle - 0.09, angle + 0.09, 2.4, GREEN);
                label(canvas, r + 16.0, GREEN);
            }
            RadarRole::Fire => {
                canvas.arc(middle, r, angle - 0.16, angle + 0.16, 4.0, AMBER);
                canvas.fill(&[middle + out * (r - 14.0), middle + out * r + side * 7.0, middle + out * r - side * 7.0], AMBER);
                label(canvas, r + 20.0, AMBER);
            }
            RadarRole::Seeker if frame.blink() => {
                canvas.arc(middle, r + 2.0, angle - 0.22, angle + 0.22, 7.0, RED);
                canvas.line(middle + out * 14.0, middle + out * r, 2.4, RED);
                canvas.fill(&[middle + out * (r - 24.0), middle + out * r + side * 11.0, middle + out * r - side * 11.0], RED);
                label(canvas, r + 24.0, RED);
            }
            RadarRole::Seeker => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kazakiri_data::Library;

    #[test]
    fn heading_points_up() {
        // Flying east, something in the east is ahead and something in the south is on the right.
        assert!(plot(DVec3::X * 10_000.0, 90.0, 20_000.0).distance(Vec2::new(0.0, -0.5)) < 1e-6);
        assert!(plot(DVec3::Z * 10_000.0, 90.0, 20_000.0).distance(Vec2::new(0.5, 0.0)) < 1e-6);
        assert!(plot(DVec3::NEG_Z * 10_000.0, 0.0, 10_000.0).distance(Vec2::new(0.0, -1.0)) < 1e-6);
    }

    #[test]
    fn range_grows_with_the_farthest_mark() {
        assert_eq!([0.0, 9_000.0, 9_800.0, 45_000.0, 900_000.0].map(range_for), [10_000.0, 10_000.0, 20_000.0, 80_000.0, 160_000.0]);
    }

    #[test]
    fn lines_end_at_the_rim() {
        let (a, b) = clip(Vec2::new(-3.0, 0.0), Vec2::new(0.5, 0.0)).unwrap();
        assert!(a.distance(Vec2::NEG_X) < 1e-6 && b.distance(Vec2::X * 0.5) < 1e-6);
        assert_eq!(clip(Vec2::new(-3.0, 2.0), Vec2::new(3.0, 2.0)), None);
        assert_eq!(clip(Vec2::new(2.0, 0.0), Vec2::new(3.0, 0.0)), None);
    }

    #[test]
    fn coast_follows_the_sea_level() {
        let library = Library::load(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packs")).unwrap();
        let terrain = Terrain::new(&library.maps[&"std:archipelago".into()]).unwrap();
        let coast = coastline(&terrain, 180);
        assert!(coast.len() > 200);
        // Interpolation between grid points stays near the shore.
        let near = coast.iter().filter(|[a, _]| (0..8).any(|i| (terrain.ground(a.x, a.y) > 0.0) != (terrain.ground(a.x + 300.0 * (i as f64).cos(), a.y + 300.0 * (i as f64).sin()) > 0.0))).count();
        assert!(near * 10 > coast.len() * 9, "{near} of {}", coast.len());
        assert!(coastline(&Terrain::sea(), 10).is_empty());
    }

    #[test]
    fn nearby_coast_is_complete() {
        let all: Vec<[DVec2; 2]> = (0..400).map(|i| DVec2::from_angle(i as f64) * i as f64 * 200.0).map(|p| [p, p + 250.0]).collect();
        let mut coast = Coast::new(all.clone());
        let mut searches = 0;
        for (i, range) in (0..300).map(|i| (i, if i < 200 { 20_000.0 } else { 10_000.0 })) {
            let place = DVec2::new(i as f64 * 100.0, 0.0);
            let before = coast.around;
            let near = coast.within(place, range).to_vec();
            searches += (coast.around != before) as usize;
            assert!(all.iter().filter(|[a, b]| a.distance(place).min(b.distance(place)) < range).all(|l| near.contains(l)), "at {place}");
        }
        assert!((2..15).contains(&searches), "{searches} searches");
    }

    #[test]
    fn names_of_radars_stay_visible_outside_of_the_ring() {
        let radius = 104.0;
        for words in ["ja", "en"].map(crate::words::Words::of) {
            for role in [RadarRole::Search, RadarRole::Fire, RadarRole::Seeker] {
                for degrees in 0..360 {
                    let (at, align) = outward(Vec2::ZERO, radius + 7.0 + 24.0, turned((degrees as f32).to_radians()));
                    let area = crate::canvas::area(at, align, NAME, words.radar(role));
                    let limit = radius + BORDER;
                    assert!(area.min.cmpge(-limit).all() && area.max.cmple(limit).all(), "{} at {degrees}: {area:?}", words.radar(role));
                    let nearest = Vec2::ZERO.clamp(area.min, area.max);
                    assert!(nearest.length() > radius + 10.0, "{} at {degrees} covers the ring", words.radar(role));
                }
            }
        }
    }

    #[test]
    fn angles_wrap_at_the_nose() {
        assert_eq!([(350.0, 10.0), (10.0, 350.0), (90.0, 300.0), (0.0, 180.0)].map(|(a, b)| apart(a, b)), [20.0, 20.0, 150.0, 180.0]);
    }

    #[test]
    fn threats_from_one_direction_share_a_mark() {
        let threat = |role, x: f64, z: f64| Threat { direction: DVec3::new(x, 0.1, z), role, band: "x".into(), strength: 2.0 };
        let all = [threat(RadarRole::Seeker, 1.0, 0.0), threat(RadarRole::Search, 0.01, -1.0), threat(RadarRole::Search, -0.01, -1.0), threat(RadarRole::Fire, 0.0, -1.0)];
        let marks = bearings(&all, 350.0);
        assert_eq!(marks.iter().map(|m| (m.0, m.1.round())).collect::<Vec<_>>(), [(RadarRole::Search, 11.0), (RadarRole::Fire, 10.0), (RadarRole::Seeker, 100.0)]);
    }
}
