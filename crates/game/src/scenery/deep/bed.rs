//! Bottom of the sea: facets of sand, mud and rock with boulders, and with plants where light reaches it.
//!
//! It consists of squares around a viewer under water. New ones are made a few at a time as the viewer moves.

use super::super::Look;
use super::super::facets::{Facets, Rgb, linear, mix, scaled};
use super::Deep;
use crate::place::{Anchor, Screen, Viewpoint};
use crate::session::Session;
use bevy::light::{NotShadowCaster, NotShadowReceiver};
use bevy::prelude::*;
use kazakiri_sim::glam::{DVec2, DVec3};
use kazakiri_terrain::Terrain;
use kazakiri_terrain::noise::{Dice, noise, smooth};

/// Side of a cell in metres, and cells along the side of a square.
const CELL: f64 = 16.0;
const CELLS: i64 = 12;
const SIDE: f64 = CELL * CELLS as f64;
/// Distance in metres up to which the bottom is shown, a little beyond what can be seen through the water.
const REACH: f64 = 420.0;
/// Squares that are made in one frame.
const AT_ONCE: usize = 3;
/// Largest distance of a corner from the regular grid in cells, and height of small rises above the bottom in metres.
const UNEVEN: f32 = 0.32;
const RISES: f64 = 0.9;
/// Sizes in metres of patches of rock and of plants, and the share of the noise from which they begin.
const ROCKY: [f64; 2] = [90.0, 0.6];
const GREEN: [f64; 2] = [55.0, 0.46];
/// Depths in metres between which plants grow, the last metres over which they become fewer, and their greatest height.
const LIT: [f64; 2] = [4.0, 55.0];
const THINNING: f64 = 30.0;
const TALLEST: f64 = 7.0;
/// Depth in metres at which mud has replaced the sand.
const MUDDY: f64 = 150.0;

/// Square of the bottom by its place among all squares.
#[derive(Component)]
pub struct Bed([i64; 2]);

fn middle([i, k]: [i64; 2]) -> DVec2 {
    (DVec2::new(i as f64, k as f64) + 0.5) * SIDE
}

/// Horizontal distance from a place to the nearest point of a square.
fn away(square: [i64; 2], from: DVec2) -> f64 {
    ((from - middle(square)).abs() - SIDE / 2.0).max(DVec2::ZERO).length()
}

/// Squares within reach of a place, the nearest first.
fn around(place: DVec2) -> Vec<[i64; 2]> {
    let [low, high] = [-REACH, REACH].map(|r| ((place + r) / SIDE).floor().as_i64vec2());
    let mut all: Vec<[i64; 2]> = (low.y..=high.y).flat_map(|k| (low.x..=high.x).map(move |i| [i, k])).filter(|s| away(*s, place) < REACH).collect();
    all.sort_by(|a, b| away(*a, place).total_cmp(&away(*b, place)));
    all
}

/// Shows the bottom around a viewer under water, and takes it away above.
pub fn lay(mut commands: Commands, view: Res<Viewpoint>, look: Res<Look>, session: Res<Session>, deep: Res<Deep>, mut meshes: ResMut<Assets<Mesh>>, beds: Query<(Entity, &Bed)>) {
    let place = DVec2::new(view.0.x, view.0.z);
    let under = view.0.y < 0.0;
    for (entity, bed) in &beds {
        // Squares at the edge stay for a while, so that a viewer who turns back finds them.
        if !under || away(bed.0, place) > REACH + SIDE / 2.0 {
            commands.entity(entity).despawn();
        }
    }
    if !under {
        return;
    }
    let new = around(place).into_iter().filter(|s| beds.iter().all(|(_, b)| b.0 != *s)).take(AT_ONCE);
    for square in new {
        let at = middle(square);
        let mesh = meshes.add(facets(&session.world.terrain, &look, square).mesh());
        commands.spawn((Bed(square), Mesh3d(mesh), MeshMaterial3d(deep.ground.clone()), Anchor(DVec3::new(at.x, 0.0, at.y)), Transform::default(), NotShadowCaster, NotShadowReceiver, DespawnOnExit(Screen::Mission)));
    }
}

/// Corner of the grid of the whole sea. Neighbouring squares agree about it.
fn corner(terrain: &Terrain, i: i64, k: i64) -> DVec3 {
    let mut dice = Dice::at(i, k, 71);
    let mut off = || dice.between(-UNEVEN, UNEVEN) as f64;
    let p = DVec2::new(i as f64 + off(), k as f64 + off()) * CELL;
    let ground = terrain.ground(p.x, p.y);
    let rise = (noise(p / 23.0) - 0.5) * RISES * (-ground / 10.0).clamp(0.0, 1.0);
    DVec3::new(p.x, (ground + rise).min(1.0), p.y)
}

/// Share of rock and of plants at a place, each from 0 to 1.
fn growth(p: DVec2, depth: f64) -> [f64; 2] {
    let [rock, green] = [(ROCKY, 0.0), (GREEN, 371.0)].map(|([size, from], shift)| smooth((noise(p / size + shift) - from) / 0.12));
    [rock, if depth > LIT[0] { green * smooth((LIT[1] - depth) / THINNING) } else { 0.0 }]
}

struct Paint {
    sand: Rgb,
    mud: Rgb,
    rock: Rgb,
    leaf: Rgb,
}

impl Paint {
    fn of(look: &Look) -> Paint {
        let [sand, rock, leaf] = [look.ground.beach, look.ground.cliff, look.ground.forest].map(linear);
        Paint { sand: scaled(sand, 0.6), mud: mix(scaled(sand, 0.5), scaled(rock, 0.6), 0.5), rock: scaled(rock, 0.42), leaf: scaled(leaf, 0.8) }
    }

    fn ground(&self, p: DVec2, depth: f64) -> Rgb {
        let soft = mix(self.sand, self.mud, (depth / MUDDY + (noise(p / 60.0 + 97.0) - 0.5) * 0.8) as f32);
        mix(soft, self.rock, 0.75 * growth(p, depth)[0] as f32)
    }
}

/// Everything on a square, relative to its middle at the height of the sea.
fn facets(terrain: &Terrain, look: &Look, square: [i64; 2]) -> Facets {
    let row = (CELLS + 1) as usize;
    let (first, origin, paint) = (square.map(|n| n * CELLS), middle(square), Paint::of(look));
    let origin = DVec3::new(origin.x, 0.0, origin.y);
    let points: Vec<Vec3> = (0..row * row).map(|n| (corner(terrain, first[0] + (n % row) as i64, first[1] + (n / row) as i64) - origin).as_vec3()).collect();
    let mut f = Facets::default();
    for (i, k) in (0..row - 1).flat_map(|k| (0..row - 1).map(move |i| (i, k))) {
        let [a, b, c, d] = [(i, k), (i, k + 1), (i + 1, k + 1), (i + 1, k)].map(|(i, k)| points[k * row + i]);
        // Dry land hides what lies below it.
        if [a, b, c, d].iter().all(|p| p.y > 0.5) {
            continue;
        }
        let mut dice = Dice::at(first[0] + i as i64, first[1] + k as i64, 72);
        let halves = if dice.roll() < 0.5 { [[a, b, c], [a, c, d]] } else { [[a, b, d], [b, c, d]] };
        for t in halves {
            let p = (t[0] + t[1] + t[2]) / 3.0;
            let color = paint.ground(DVec2::new(origin.x + p.x as f64, origin.z + p.z as f64), -p.y as f64);
            f.tri(t, scaled(color, 1.0 + dice.between(-0.1, 0.1)));
        }
        // What stands on a cell stands on one of its halves.
        let on = |dice: &mut Dice| {
            let (t, mut u, mut v) = (halves[(dice.roll() < 0.5) as usize], dice.roll(), dice.roll());
            if u + v > 1.0 {
                (u, v) = (1.0 - u, 1.0 - v);
            }
            t[0] + (t[1] - t[0]) * u + (t[2] - t[0]) * v
        };
        let here = (a + c) / 2.0;
        let [rock, green] = growth(DVec2::new(origin.x + here.x as f64, origin.z + here.z as f64), -here.y as f64);
        // Stones lie in heaps, and here and there alone.
        let heap = if rock > 0.0 && dice.roll() < 0.3 { 6.0 * rock as f32 } else { 0.0 };
        for _ in 0..(heap + dice.roll() * 1.05) as usize {
            let at = on(&mut dice);
            boulder(&mut f, at, &mut dice, paint.rock);
        }
        for _ in 0..(green as f32 * 3.0 + dice.roll()) as usize {
            let at = on(&mut dice);
            tuft(&mut f, at, &mut dice, paint.leaf);
        }
    }
    f
}

/// Stone with a blunt top, partly sunk into the ground, which stays below the surface. Most are small.
fn boulder(f: &mut Facets, at: Vec3, dice: &mut Dice, color: Rgb) {
    const SIDES: usize = 6;
    let radius = 0.4 + 2.6 * dice.roll().powi(3);
    let high = radius * dice.between(0.5, 1.0);
    if at.y + high > -0.5 {
        return;
    }
    let turn = dice.between(0.0, std::f32::consts::TAU);
    let mut ring = |share: f32, y: f32| -> [Vec3; SIDES] {
        std::array::from_fn(|n| {
            let angle = turn + n as f32 / SIDES as f32 * std::f32::consts::TAU;
            at + Vec3::new(angle.cos(), 0.0, -angle.sin()) * radius * share * dice.between(0.75, 1.15) + Vec3::Y * y
        })
    };
    let (low, up) = (ring(1.0, -0.4 * radius), ring(0.62, high * 0.75));
    let top = at + Vec3::new(dice.between(-0.2, 0.2) * radius, high, dice.between(-0.2, 0.2) * radius);
    for n in 0..SIDES {
        let m = (n + 1) % SIDES;
        let mut shade = || scaled(color, dice.between(0.85, 1.2));
        f.quad([low[n], low[m], up[m], up[n]], shade());
        f.tri([up[n], up[m], top], shade());
    }
}

/// Some long leaves that lean in the same direction and end below the surface.
fn tuft(f: &mut Facets, at: Vec3, dice: &mut Dice, color: Rgb) {
    let highest = (-at.y - 1.0).min(TALLEST as f32);
    if highest < 1.0 {
        return;
    }
    let tall = dice.between(0.3, 1.0) * highest;
    let lean = Vec3::new(0.35, 0.0, 0.2) * tall * dice.between(0.4, 1.0);
    for _ in 0..5 {
        let root = at + Vec3::new(dice.between(-1.0, 1.0), -0.2, dice.between(-1.0, 1.0));
        let angle = dice.between(0.0, std::f32::consts::PI);
        let across = Vec3::new(angle.cos(), 0.0, angle.sin()) * (0.1 + 0.035 * tall);
        let (tip, shade) = (root + lean + Vec3::Y * tall * dice.between(0.7, 1.0), dice.between(0.7, 1.25));
        let bend = root + lean * 0.3 + Vec3::Y * tall * 0.5;
        // Light falls on the leaves from above, and more of it reaches their ends.
        let [dark, light] = [0.55, 1.25].map(|k| scaled(color, k * shade));
        f.shaded([root - across, root + across, bend + across], Vec3::Y, [dark, dark, color]);
        f.shaded([root - across, bend + across, bend - across], Vec3::Y, [dark, color, color]);
        f.shaded([bend - across, bend + across, tip], Vec3::Y, [color, color, light]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kazakiri_data::map::{Environment, Ground};

    fn look() -> Look {
        Look { environment: Environment::default(), ground: Ground::default() }
    }

    #[test]
    fn squares_reach_as_far_as_the_viewer_sees() {
        for place in [DVec2::new(0.0, 0.0), DVec2::new(-31_234.5, 812.0), DVec2::new(SIDE / 2.0, -SIDE)] {
            let all = around(place);
            assert!(all.len() < 40 && away(all[0], place) == 0.0);
            for n in 0..64 {
                let p = place + DVec2::from_angle(n as f64) * (REACH - 1.0) * (n as f64 / 63.0);
                assert!(all.iter().any(|s| away(*s, p) == 0.0), "{p} around {place}");
            }
        }
    }

    #[test]
    fn neighbouring_squares_meet_without_a_gap() {
        let session = crate::session::tests::afloat();
        // Corners on the common side of two squares, whose lowest triangle corners must be the same.
        let side = |square: [i64; 2], x: i64| {
            let line = (0..=CELLS).map(|k| corner(&session.world.terrain, x * CELLS, square[1] * CELLS + k));
            let own: Vec<DVec3> = facets(&session.world.terrain, &look(), square).corners().iter().map(|p| p.as_dvec3() + DVec3::new(middle(square).x, 0.0, middle(square).y)).collect();
            line.filter(|p| own.iter().any(|q| q.distance(*p) < 0.01)).count()
        };
        assert_eq!([side([-80, 5], -79), side([-79, 5], -79)], [CELLS as usize + 1; 2]);
    }

    #[test]
    fn plants_grow_only_in_the_light_and_below_the_surface() {
        let session = crate::session::tests::afloat();
        let terrain = &session.world.terrain;
        let mut grown = 0;
        for square in (-6..6).flat_map(|i| (-6..6).map(move |k| [-24 + i * 3, 41 + k * 3])) {
            let found = facets(terrain, &look(), square);
            let highest = found.corners().iter().map(|p| p.y).fold(f32::MIN, f32::max);
            assert!(highest <= 1.0, "{highest} m in {square:?}");
            grown += found.corners().len();
        }
        assert!(grown > 0);
        assert_eq!(growth(DVec2::new(10.0, 10.0), 60.0)[1], 0.0);
        assert!((0..400).any(|n| growth(DVec2::new(n as f64 * 25.0, 0.0), 15.0)[1] > 0.9) && (0..400).any(|n| growth(DVec2::new(n as f64 * 25.0, 0.0), 15.0)[1] == 0.0));
    }

    #[test]
    fn a_square_is_small() {
        let session = crate::session::tests::afloat();
        let most = (0..200).map(|n| facets(&session.world.terrain, &look(), [-90 + n, 60]).corners().len() / 3).max().unwrap();
        assert!((300..6000).contains(&most), "{most} triangles");
    }
}
