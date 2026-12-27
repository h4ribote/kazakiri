//! The sea: flat facets whose shading suggests waves, with paler water where the bottom is near.

use super::Look;
use super::facets::{Facets, Piece, Rgb, linear, mix, scaled};
use super::lost::Lost;
use super::tiles::{Builder, Square};
use crate::place::{Origin, Screen, Viewpoint};
use bevy::light::{NotShadowCaster, NotShadowReceiver};
use bevy::prelude::*;
use kazakiri_sim::glam::DVec2;
use kazakiri_terrain::Terrain;
use kazakiri_terrain::noise::{Dice, noise};
use std::sync::Arc;

/// Cells per side of the finest squares and of all others.
const CELLS: [usize; 2] = [32, 16];
/// Depth in metres at which the bottom can no longer be seen.
const CLEAR: f64 = 24.0;
/// Whitecaps per square kilometre.
const WHITECAPS: f64 = 80.0;

pub struct Sea {
    terrain: Arc<Terrain>,
    deep: Rgb,
    bright: Rgb,
    shallow: Rgb,
}

/// Lies a little below the sea and closes the hairlines between squares of different detail.
#[derive(Component)]
pub struct Backing;

impl Sea {
    pub fn new(terrain: Arc<Terrain>, look: &Look) -> Sea {
        let g = &look.ground;
        Sea { terrain, deep: linear(g.sea_deep), bright: linear(g.sea_bright), shallow: linear(g.sea_shallow) }
    }

    /// Color of water of the given depth, with patches that are larger than the given cells.
    fn color(&self, p: DVec2, depth: f64, cell: f64) -> Rgb {
        let patches: f64 = [500.0, 1700.0, 6000.0, 21_000.0].iter().filter(|size| **size > cell * 3.0).map(|size| (noise(p / *size) - 0.5) * 0.45).sum();
        let clear = (1.0 - depth / CLEAR).clamp(0.0, 1.0);
        mix(mix(self.deep, self.bright, 0.5 + patches as f32), self.shallow, clear.powi(3) as f32)
    }

    /// Short streaks of foam give a sense of speed and height above the water. Those that a camera can come close to are torn into flakes, which stay small in the picture.
    fn whitecaps(&self, f: &mut Facets, square: Square, dice: &mut Dice) {
        const FOAM: Rgb = [0.68, 0.79, 0.83];
        /// Flakes of a streak, and the shortest and longest half of a flake in metres.
        const FLAKES: usize = 9;
        const FLAKE: [f32; 2] = [0.4, 1.6];
        let side = square.side();
        for _ in 0..(WHITECAPS * (side / 1000.0).powi(2)) as usize {
            let p = DVec2::new(dice.roll() as f64, dice.roll() as f64) * side;
            let (long, wide, turn) = (dice.between(5.0, 17.0), dice.between(0.8, 2.2), dice.between(-0.5, 0.5));
            let q = square.corner() + p;
            if self.terrain.ground(q.x, q.y) >= -3.0 {
                continue;
            }
            let p = Vec3::new(p.x as f32, 0.2, p.y as f32);
            let (along, across) = (Vec3::new(turn.cos(), 0.0, turn.sin()), Vec3::new(-turn.sin(), 0.0, turn.cos()));
            if square.level > 0 {
                f.shaded([p - along * long, p + Vec3::Z * wide, p + along * long], Vec3::Y, [FOAM; 3]);
                continue;
            }
            for _ in 0..FLAKES {
                let place = dice.between(-1.0, 1.0);
                // The streak is a shallow bow whose ends are thin.
                let center = p + along * place * long + across * ((1.0 - place * place) * wide + dice.between(-0.3, 0.3));
                let half = dice.between(FLAKE[0], FLAKE[1]) * (1.2 - place.abs()).min(1.0);
                let (ahead, beside) = (along * half, across * half * dice.between(0.12, 0.26));
                f.shaded([center - ahead, center + beside, center + ahead], Vec3::Y, [FOAM; 3]);
                f.shaded([center - ahead, center + ahead, center - beside * 0.6], Vec3::Y, [FOAM; 3]);
            }
        }
    }

    /// Large sheet under the squares.
    pub fn backing(&self) -> Mesh {
        const REACH: f32 = 160_000.0;
        let mut f = Facets::default();
        let corner = |x: f32, z: f32| Vec3::new(x * REACH, -4.0, z * REACH);
        f.quad([corner(-1.0, -1.0), corner(-1.0, 1.0), corner(1.0, 1.0), corner(1.0, -1.0)], mix(self.deep, self.bright, 0.5));
        f.mesh()
    }
}

impl Builder for Sea {
    fn piece(&self, square: Square, _: &Lost) -> Piece {
        let corner = square.corner();
        let cells = CELLS[(square.level > 0) as usize];
        let row = cells + 1;
        let cell = square.side() / cells as f64;
        // Water is left out where the land covers it with certainty. Large cells may hide a bay between higher banks.
        let covered = 3.0 + cell * 0.15;
        let points: Vec<(Vec3, Rgb, bool)> = (0..row * row)
            .map(|n| {
                let q = square.point(n % row, n / row, cells);
                let p = q - corner;
                let height = self.terrain.ground(q.x, q.y);
                (Vec3::new(p.x as f32, 0.0, p.y as f32), self.color(q, -height, cell), height > covered)
            })
            .collect();
        let at = |i: usize, k: usize| points[k * row + i];
        let mut f = Facets::default();
        let mut dice = Dice::at(square.x as i64, square.z as i64, 50 + square.level as u64);
        // Distant facets cover many waves, whose tilts cancel out.
        let calm = 0.75f32.powi(square.level);
        for (i, k) in (0..cells).flat_map(|i| (0..cells).map(move |k| (i, k))) {
            let (a, b, c, d) = (at(i, k), at(i, k + 1), at(i + 1, k + 1), at(i + 1, k));
            for t in if dice.roll() < 0.5 { [[a, b, c], [a, c, d]] } else { [[a, b, d], [b, c, d]] } {
                if t.iter().all(|c| c.2) {
                    continue;
                }
                let mut tilt = || dice.between(-0.07, 0.07) * calm;
                let normal = Vec3::new(tilt(), 1.0, tilt()).normalize();
                let shade = 1.0 + dice.between(-0.09, 0.09) * calm;
                f.shaded(t.map(|c| c.0), normal, t.map(|c| scaled(c.1, shade)));
            }
        }
        if square.level <= 1 {
            self.whitecaps(&mut f, square, &mut dice);
        }
        f.mesh().into()
    }
}

pub fn spawn_backing(commands: &mut Commands, mesh: Handle<Mesh>, water: Handle<StandardMaterial>) {
    commands.spawn((Mesh3d(mesh), MeshMaterial3d(water), Backing, NotShadowCaster, NotShadowReceiver, Transform::default(), DespawnOnExit(Screen::Mission)));
}

pub fn move_backing(origin: Res<Origin>, view: Res<Viewpoint>, mut backing: Query<&mut Transform, With<Backing>>) {
    for mut t in &mut backing {
        t.translation = origin.local(view.0.with_y(0.0));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kazakiri_data::map::{Environment, Ground};

    #[test]
    fn foam_near_the_camera_consists_of_small_flakes() {
        let library = kazakiri_testing::library();
        let terrain = Arc::new(Terrain::new(&library.maps[&"test:archipelago".into()], &library).unwrap());
        let sea = Sea::new(terrain, &Look { environment: Environment::default(), ground: Ground::default() });
        // Longest edge of the foam in a square on the open sea.
        let longest = |level: i32| {
            let square = Square::at(level, DVec2::new(-44_000.0, 44_000.0));
            let mut f = Facets::default();
            sea.whitecaps(&mut f, square, &mut Dice::new(3));
            let corners = f.corners();
            assert!(corners.len() > 60, "{} corners on level {level}", corners.len());
            corners.as_chunks::<3>().0.iter().flat_map(|t| [t[0].distance(t[1]), t[1].distance(t[2]), t[2].distance(t[0])]).fold(0.0, f32::max)
        };
        assert!(longest(0) < 3.5, "{} m", longest(0));
        assert!(longest(1) > 10.0, "far away a streak is one facet");
    }
}
